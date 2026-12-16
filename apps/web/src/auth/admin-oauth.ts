/**
 * The admin site as an OAuth client of the CMS authorization server (UX P3, D7).
 *
 * - PKCE with `crypto.subtle`, the first-party client `cms-admin`, callback
 *   `/admin/auth/callback` (S7).
 * - The access token lives in module memory only; the refresh token in
 *   `sessionStorage['cms_admin_refresh']` (accepted risk, §6.6-6).
 * - Silent refresh 60 s before expiry, one refresh and one retry on a 401.
 * - Re-authorization (S8) runs in a pop-up or a new tab; this tab redeems the code it
 *   receives over a same-origin `BroadcastChannel` and never navigates.
 */

import { getApiUrl } from '@/config/api.config';
import { oauthHandoffBase } from './oauth-handoff';
import { getSupabaseClient } from './supabase';

export const ADMIN_CLIENT_ID = 'cms-admin';
export const AUTH_CHANNEL = 'cms-admin-auth';
export const REAUTH_WINDOW = 'cms-reauth';
const PKCE_KEY = 'cms_admin_pkce';
const REAUTH_KEY = 'cms_admin_reauth';
const REFRESH_KEY = 'cms_admin_refresh';
const REFRESH_EARLY_SECS = 60;
const INSUFFICIENT = 'Insufficient permissions';

export type TokenPair = {
  access_token: string;
  refresh_token: string;
  expires_in: number;
  scope?: string;
};

export type Me = { sub: string; email: string | null; roles: string[] };

export type AuthEvents = {
  token: string | null;
  expired: undefined;
  'access-changed': undefined;
  'popup-blocked': string;
  'wrong-account': { newEmail: string | null; oldEmail: string | null };
  'reauth-done': Me;
};

/** Why a code or token request failed: refused by the server, or not reachable. */
export class TokenError extends Error {
  constructor(public readonly kind: 'invalid' | 'network') {
    super(kind);
  }
}

// ---- events ----------------------------------------------------------------

type Listener<K extends keyof AuthEvents> = (payload: AuthEvents[K]) => void;
const listeners: { [K in keyof AuthEvents]?: Set<Listener<K>> } = {};

export function on<K extends keyof AuthEvents>(event: K, fn: Listener<K>): () => void {
  const set = (listeners[event] ?? new Set()) as Set<Listener<K>>;
  (listeners as Record<string, Set<Listener<K>>>)[event] = set;
  set.add(fn);
  return () => set.delete(fn);
}

function emit<K extends keyof AuthEvents>(event: K, payload: AuthEvents[K]) {
  for (const fn of (listeners[event] ?? []) as Set<Listener<K>>) fn(payload);
}

// ---- PKCE ------------------------------------------------------------------

export function base64url(bytes: Uint8Array): string {
  let text = '';
  for (const b of bytes) text += String.fromCharCode(b);
  return btoa(text).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

function random(bytes: number): string {
  return base64url(crypto.getRandomValues(new Uint8Array(bytes)));
}

async function challengeOf(verifier: string): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier));
  return base64url(new Uint8Array(digest));
}

export function callbackUrl(): string {
  return `${window.location.origin}/admin/auth/callback`;
}

/** No resource or scope: the server binds them for the first-party client. */
async function authorizeUrl(state: string, verifier: string): Promise<string> {
  const query = new URLSearchParams({
    response_type: 'code',
    client_id: ADMIN_CLIENT_ID,
    redirect_uri: callbackUrl(),
    code_challenge: await challengeOf(verifier),
    code_challenge_method: 'S256',
    state,
  });
  return `${oauthHandoffBase()}/oauth/authorize?${query}`;
}

function safeReturnTo(returnTo: string): string {
  return returnTo.startsWith('/admin') && !returnTo.startsWith('//') ? returnTo : '/admin';
}

function readJson<T>(key: string): T | null {
  try {
    return JSON.parse(sessionStorage.getItem(key) ?? 'null') as T | null;
  } catch {
    return null;
  }
}

type PendingSignIn = { verifier: string; state: string; returnTo: string };
type PendingReauth = { verifier: string; state: string; sub: string | null };

/** The `returnTo` of the pending sign-in, for "Start again". */
export function pendingReturnTo(): string {
  return readJson<PendingSignIn>(PKCE_KEY)?.returnTo ?? '/admin';
}

/** Initial sign-in: store fresh PKCE and go to the authorization endpoint. */
export async function beginSignIn(returnTo: string): Promise<void> {
  const pending: PendingSignIn = {
    verifier: random(32),
    state: random(16),
    returnTo: safeReturnTo(returnTo),
  };
  sessionStorage.setItem(PKCE_KEY, JSON.stringify(pending));
  window.location.assign(await authorizeUrl(pending.state, pending.verifier));
}

// ---- tokens ----------------------------------------------------------------

let accessToken: string | null = null;
let refreshTimer: ReturnType<typeof setTimeout> | null = null;
let current: { sub: string; email: string | null } | null = null;

function postForm(path: string, body: Record<string, string>): Promise<Response> {
  return fetch(`${oauthHandoffBase()}${path}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body: new URLSearchParams(body),
  });
}

/** POST the code grant and return the pair. Stores nothing. */
export async function redeemCode(code: string, verifier: string): Promise<TokenPair> {
  let res: Response;
  try {
    res = await postForm('/oauth/token', {
      grant_type: 'authorization_code',
      code,
      redirect_uri: callbackUrl(),
      client_id: ADMIN_CLIENT_ID,
      code_verifier: verifier,
    });
  } catch {
    throw new TokenError('network');
  }
  if (res.status >= 500) throw new TokenError('network');
  if (!res.ok) throw new TokenError('invalid');
  return (await res.json()) as TokenPair;
}

export function storeTokens(pair: TokenPair) {
  accessToken = pair.access_token;
  sessionStorage.setItem(REFRESH_KEY, pair.refresh_token);
  if (refreshTimer) clearTimeout(refreshTimer);
  const delay = Math.max(0, pair.expires_in - REFRESH_EARLY_SECS) * 1000;
  refreshTimer = setTimeout(() => void refresh(), delay);
  emit('token', accessToken);
}

export function clearTokens() {
  accessToken = null;
  sessionStorage.removeItem(REFRESH_KEY);
  if (refreshTimer) clearTimeout(refreshTimer);
  refreshTimer = null;
  emit('token', null);
}

/** Callback (S7): the `state` must match this tab's pending sign-in. Returns `returnTo`. */
export async function exchangeCode(code: string, state: string): Promise<string> {
  const pending = readJson<PendingSignIn>(PKCE_KEY);
  if (!pending || pending.state !== state) throw new TokenError('invalid');
  const pair = await redeemCode(code, pending.verifier);
  storeTokens(pair);
  sessionStorage.removeItem(PKCE_KEY);
  return pending.returnTo;
}

export function getCmsAccessToken(): string | null {
  return accessToken;
}

export function hasRefreshToken(): boolean {
  return sessionStorage.getItem(REFRESH_KEY) !== null;
}

let inflight: Promise<boolean> | null = null;

const REFRESH_RETRY_MS = 30_000;

/** Rotate the refresh token, single-flight. A refusal (4xx) ends the session; a network
 * or server error keeps the tokens and retries later. */
export function refresh(): Promise<boolean> {
  if (inflight) return inflight;
  inflight = (async () => {
    const refreshToken = sessionStorage.getItem(REFRESH_KEY);
    if (!refreshToken) return false;
    let res: Response | null = null;
    try {
      res = await postForm('/oauth/token', {
        grant_type: 'refresh_token',
        refresh_token: refreshToken,
        client_id: ADMIN_CLIENT_ID,
      });
    } catch {
      // network error: transient, handled below
    }
    if (res?.ok) {
      storeTokens((await res.json()) as TokenPair);
      return true;
    }
    if (!res || res.status >= 500) {
      if (refreshTimer) clearTimeout(refreshTimer);
      refreshTimer = setTimeout(() => void refresh(), REFRESH_RETRY_MS);
      return false;
    }
    clearTokens();
    emit('expired', undefined);
    return false;
  })().finally(() => {
    inflight = null;
  });
  return inflight;
}

/** `init` with `Authorization: Bearer`, keeping the caller's header shape. */
function withBearer(init: RequestInit, token: string): RequestInit {
  const bearer = `Bearer ${token}`;
  if (init.headers instanceof Headers || Array.isArray(init.headers)) {
    const headers = new Headers(init.headers);
    headers.set('Authorization', bearer);
    return { ...init, headers };
  }
  const rest = Object.entries(init.headers ?? {}).filter(([k]) => k.toLowerCase() !== 'authorization');
  return { ...init, headers: { ...Object.fromEntries(rest), Authorization: bearer } };
}

/** `fetch` with the CMS token: one refresh and one retry on 401; a role 403 emits
 * `access-changed`. The failed request is not replayed after re-authorization. */
export async function cmsFetch(input: RequestInfo | URL, init: RequestInit = {}): Promise<Response> {
  const send = () => fetch(input, accessToken ? withBearer(init, accessToken) : init);
  let res = await send();
  if (res.status === 401 && (await refresh())) res = await send();
  if (res.status === 403) {
    const body = (await res
      .clone()
      .json()
      .catch(() => null)) as { error?: string } | null;
    if (body?.error === INSUFFICIENT) emit('access-changed', undefined);
  }
  return res;
}

/** Who this tab is signed in as (from `/oauth/me`), for the re-auth identity check. */
export function setCurrentUser(me: Me | null) {
  current = me ? { sub: me.sub, email: me.email } : null;
}

export async function fetchMe(token: string | null = accessToken): Promise<Me> {
  const res = await fetch(getApiUrl('/oauth/me'), {
    headers: token ? { Authorization: `Bearer ${token}` } : {},
  });
  if (!res.ok) throw new TokenError(res.status >= 500 ? 'network' : 'invalid');
  return (await res.json()) as Me;
}

/** Sign out (S8): revoke the refresh token, end the GoTrue session, clear everything. */
export async function signOut(): Promise<void> {
  const refreshToken = sessionStorage.getItem(REFRESH_KEY);
  if (refreshToken) {
    try {
      await postForm('/oauth/revoke', { token: refreshToken });
    } catch {
      // ignored: the token expires anyway
    }
  }
  try {
    await getSupabaseClient().auth.signOut();
  } catch {
    // ignored
  }
  clearTokens();
  sessionStorage.removeItem(PKCE_KEY);
  sessionStorage.removeItem(REAUTH_KEY);
  setCurrentUser(null);
  window.location.assign('/admin/login?signed_out=1');
}

// ---- re-authorization (S8) ---------------------------------------------------

let channel: BroadcastChannel | null = null;

function listen() {
  if (channel) return;
  channel = new BroadcastChannel(AUTH_CHANNEL);
  channel.onmessage = (event: MessageEvent) => void onChannelMessage(event.data);
}

/** Open the sign-in pop-up; `switchAccount` shows the login form first ("Sign in again"
 * from "That's a different account"). A blocked pop-up emits `popup-blocked` with the
 * URL for a user-initiated new-tab link. */
export async function startReauth({ switchAccount = false } = {}): Promise<string> {
  const pending: PendingReauth = {
    verifier: random(32),
    state: `r.${random(16)}`,
    sub: current?.sub ?? null,
  };
  sessionStorage.setItem(REAUTH_KEY, JSON.stringify(pending));
  listen();
  let url = await authorizeUrl(pending.state, pending.verifier);
  if (switchAccount) {
    const authorizePath = url.slice(url.indexOf('/oauth/authorize'));
    url = `/admin/login?from=${encodeURIComponent(authorizePath)}&switch=1`;
  }
  const opened = window.open(url, REAUTH_WINDOW, 'popup,width=480,height=640');
  if (!opened) emit('popup-blocked', url);
  return url;
}

async function onChannelMessage(message: unknown) {
  const msg = message as { type?: string; code?: string; state?: string } | null;
  if (msg?.type !== 'cms-admin-callback' || !msg.code || !msg.state) return;
  const pending = readJson<PendingReauth>(REAUTH_KEY);
  if (!pending || msg.state !== pending.state) return;
  const { verifier, sub: expectedSub } = pending;
  sessionStorage.removeItem(REAUTH_KEY);
  let pair: TokenPair;
  try {
    pair = await redeemCode(msg.code, verifier);
  } catch {
    emit('expired', undefined);
    return;
  }
  channel?.postMessage({ type: 'cms-admin-reauth-done', state: msg.state });
  let me: Me;
  try {
    me = await fetchMe(pair.access_token);
  } catch {
    emit('expired', undefined);
    return;
  }
  // No recorded user means we can't prove it's the same account: refuse, don't install.
  if (!expectedSub || me.sub !== expectedSub) {
    try {
      await postForm('/oauth/revoke', { token: pair.refresh_token });
    } catch {
      // ignored: nothing was stored
    }
    emit('wrong-account', { newEmail: me.email, oldEmail: current?.email ?? null });
    return;
  }
  storeTokens(pair);
  setCurrentUser(me);
  emit('reauth-done', me);
}

/** Test seam: forget module state between tests. */
export function resetForTests() {
  accessToken = null;
  current = null;
  inflight = null;
  if (refreshTimer) clearTimeout(refreshTimer);
  refreshTimer = null;
  channel?.close();
  channel = null;
  for (const key of Object.keys(listeners) as (keyof AuthEvents)[]) delete listeners[key];
}
