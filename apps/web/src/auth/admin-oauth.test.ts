import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const supabaseSignOut = vi.fn();

vi.mock('./oauth-handoff', () => ({ oauthHandoffBase: () => 'https://cms.example' }));
vi.mock('@/config/api.config', () => ({ getApiUrl: (path: string) => `https://api.example${path}` }));
vi.mock('./supabase', () => ({
  getSupabaseClient: () => ({ auth: { signOut: supabaseSignOut } }),
}));

import * as oauth from './admin-oauth';

type Call = { url: string; init?: RequestInit };

/** A fake same-origin channel bus: every instance of a name sees the others' posts. */
class FakeChannel {
  static all: FakeChannel[] = [];
  onmessage: ((e: MessageEvent) => void) | null = null;
  posted: unknown[] = [];
  constructor(public name: string) {
    FakeChannel.all.push(this);
  }
  postMessage(data: unknown) {
    this.posted.push(data);
  }
  close() {}
  /** Deliver a message as another tab would. */
  static deliver(data: unknown) {
    for (const ch of FakeChannel.all) ch.onmessage?.({ data } as MessageEvent);
  }
}

let calls: Call[] = [];
let respond: (call: Call) => Response | Promise<Response>;

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

function pair(n: number, expiresIn = 3600) {
  return { access_token: `access-${n}`, refresh_token: `refresh-${n}`, expires_in: expiresIn };
}

function form(call: Call): URLSearchParams {
  return new URLSearchParams(String(call.init?.body ?? ''));
}

const tokenCalls = () => calls.filter((c) => c.url === 'https://cms.example/oauth/token');
const flush = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  oauth.resetForTests();
  sessionStorage.clear();
  calls = [];
  respond = () => json({}, 404);
  FakeChannel.all = [];
  supabaseSignOut.mockReset();
  vi.stubGlobal('BroadcastChannel', FakeChannel);
  vi.stubGlobal(
    'fetch',
    vi.fn(async (url: string, init?: RequestInit) => {
      const call = { url: String(url), init };
      calls.push(call);
      return respond(call);
    }),
  );
  vi.stubGlobal('location', { ...window.location, origin: 'https://admin.example', assign: vi.fn() });
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('beginSignIn (AC29)', () => {
  it('stores PKCE and navigates to the authorize URL for cms-admin', async () => {
    await oauth.beginSignIn('/admin/posts');
    const url = new URL(vi.mocked(window.location.assign).mock.calls[0][0] as string);
    expect(url.origin + url.pathname).toBe('https://cms.example/oauth/authorize');
    expect(url.searchParams.get('client_id')).toBe('cms-admin');
    expect(url.searchParams.get('code_challenge_method')).toBe('S256');
    expect(url.searchParams.get('code_challenge')).toHaveLength(43);
    expect(url.searchParams.get('redirect_uri')).toBe('https://admin.example/admin/auth/callback');
    expect(url.searchParams.has('resource')).toBe(false);
    expect(url.searchParams.has('scope')).toBe(false);
    const pending = JSON.parse(sessionStorage.getItem('cms_admin_pkce')!);
    expect(pending.returnTo).toBe('/admin/posts');
    expect(pending.state).toBe(url.searchParams.get('state'));
    expect(pending.state).not.toMatch(/^r\./);
  });

  it('refuses a returnTo outside the admin', async () => {
    await oauth.beginSignIn('//evil.example/admin');
    expect(JSON.parse(sessionStorage.getItem('cms_admin_pkce')!).returnTo).toBe('/admin');
  });
});

describe('tokens (AC31)', () => {
  it('refreshes about 60 s before expiry and replaces the stored refresh token', async () => {
    vi.useFakeTimers();
    respond = () => json(pair(2));
    oauth.storeTokens(pair(1, 120));
    expect(sessionStorage.getItem('cms_admin_refresh')).toBe('refresh-1');
    await vi.advanceTimersByTimeAsync(59_000);
    expect(tokenCalls()).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(1_500);
    expect(tokenCalls()).toHaveLength(1);
    expect(form(tokenCalls()[0]).get('grant_type')).toBe('refresh_token');
    expect(form(tokenCalls()[0]).get('refresh_token')).toBe('refresh-1');
    expect(sessionStorage.getItem('cms_admin_refresh')).toBe('refresh-2');
    expect(oauth.getCmsAccessToken()).toBe('access-2');
  });

  it('refreshes once and retries once on a 401', async () => {
    oauth.storeTokens(pair(1));
    let apiCalls = 0;
    respond = (call) => {
      if (call.url.endsWith('/oauth/token')) return json(pair(2));
      apiCalls += 1;
      return apiCalls === 1 ? json({}, 401) : json({ ok: true });
    };
    const res = await oauth.cmsFetch('https://api.example/posts');
    expect(res.status).toBe(200);
    expect(tokenCalls()).toHaveLength(1);
    const api = calls.filter((c) => c.url === 'https://api.example/posts');
    expect(api).toHaveLength(2);
    expect(new Headers(api[1].init?.headers).get('Authorization')).toBe('Bearer access-2');
  });

  it('sends one refresh for concurrent 401s', async () => {
    oauth.storeTokens(pair(1));
    respond = (call) => {
      if (call.url.endsWith('/oauth/token')) return json(pair(2));
      const auth = new Headers(call.init?.headers).get('Authorization');
      return auth === 'Bearer access-2' ? json({}) : json({}, 401);
    };
    const results = await Promise.all([
      oauth.cmsFetch('https://api.example/a'),
      oauth.cmsFetch('https://api.example/b'),
      oauth.cmsFetch('https://api.example/c'),
    ]);
    expect(results.map((r) => r.status)).toEqual([200, 200, 200]);
    expect(tokenCalls()).toHaveLength(1);
  });

  it('a failed refresh clears tokens and emits expired', async () => {
    oauth.storeTokens(pair(1));
    const expired = vi.fn();
    oauth.on('expired', expired);
    respond = () => json({ error: 'invalid_grant' }, 400);
    expect(await oauth.refresh()).toBe(false);
    expect(expired).toHaveBeenCalledTimes(1);
    expect(oauth.getCmsAccessToken()).toBeNull();
    expect(sessionStorage.getItem('cms_admin_refresh')).toBeNull();
  });

  it.each([
    ['a 5xx', () => json({}, 503)],
    ['a network error', () => Promise.reject(new TypeError('offline'))],
  ])('%s on refresh keeps the session and retries later', async (_label, fail) => {
    vi.useFakeTimers();
    oauth.storeTokens(pair(1));
    const expired = vi.fn();
    oauth.on('expired', expired);
    respond = fail;
    expect(await oauth.refresh()).toBe(false);
    expect(expired).not.toHaveBeenCalled();
    expect(oauth.getCmsAccessToken()).toBe('access-1');
    expect(sessionStorage.getItem('cms_admin_refresh')).toBe('refresh-1');
    respond = () => json(pair(2));
    await vi.advanceTimersByTimeAsync(30_000);
    expect(tokenCalls()).toHaveLength(2);
    expect(oauth.getCmsAccessToken()).toBe('access-2');
  });
});

describe('access changed (AC34)', () => {
  it('emits access-changed on a role 403', async () => {
    oauth.storeTokens(pair(1));
    const changed = vi.fn();
    oauth.on('access-changed', changed);
    respond = () => json({ error: 'Insufficient permissions' }, 403);
    const res = await oauth.cmsFetch('https://api.example/users');
    expect(res.status).toBe(403);
    expect(changed).toHaveBeenCalledTimes(1);
  });
});

describe('signOut (AC35)', () => {
  it('revokes the refresh token, signs GoTrue out, clears and lands on signed_out', async () => {
    oauth.storeTokens(pair(1));
    respond = () => json({});
    await oauth.signOut();
    const revoke = calls.find((c) => c.url === 'https://cms.example/oauth/revoke')!;
    expect(form(revoke).get('token')).toBe('refresh-1');
    expect(supabaseSignOut).toHaveBeenCalledTimes(1);
    expect(sessionStorage.getItem('cms_admin_refresh')).toBeNull();
    expect(oauth.getCmsAccessToken()).toBeNull();
    expect(window.location.assign).toHaveBeenCalledWith('/admin/login?signed_out=1');
  });
});

describe('exchangeCode (S7)', () => {
  it('rejects a state mismatch without calling the token endpoint', async () => {
    sessionStorage.setItem(
      'cms_admin_pkce',
      JSON.stringify({ verifier: 'v', state: 's1', returnTo: '/admin/posts' }),
    );
    await expect(oauth.exchangeCode('c', 's2')).rejects.toMatchObject({ kind: 'invalid' });
    expect(tokenCalls()).toHaveLength(0);
  });

  it('redeems with the stored verifier, stores the refresh token and returns returnTo', async () => {
    sessionStorage.setItem(
      'cms_admin_pkce',
      JSON.stringify({ verifier: 'my-verifier', state: 's1', returnTo: '/admin/posts' }),
    );
    respond = () => json(pair(1));
    expect(await oauth.exchangeCode('code-1', 's1')).toBe('/admin/posts');
    const body = form(tokenCalls()[0]);
    expect(body.get('code_verifier')).toBe('my-verifier');
    expect(body.get('client_id')).toBe('cms-admin');
    expect(sessionStorage.getItem('cms_admin_refresh')).toBe('refresh-1');
    expect(JSON.stringify({ ...sessionStorage })).not.toContain('access-1');
  });
});

describe('re-authorization (AC32, D7 S8)', () => {
  async function signedInAs(sub: string, email: string) {
    oauth.storeTokens(pair(1));
    oauth.setCurrentUser({ sub, email, roles: [] });
  }

  function reauthState(): { verifier: string; state: string; sub: string | null } {
    return JSON.parse(sessionStorage.getItem('cms_admin_reauth')!);
  }

  function serveReauth(meSub: string, meEmail = 'new@example.com', meStatus = 200) {
    respond = (call) => {
      if (call.url.endsWith('/oauth/token')) return json(pair(9));
      if (call.url.endsWith('/oauth/me')) return json({ sub: meSub, email: meEmail, roles: [] }, meStatus);
      return json({});
    };
  }

  it('opens the pop-up with an r. state and redeems a matching channel message', async () => {
    await signedInAs('sub-a', 'a@example.com');
    const open = vi.fn(() => ({}) as Window);
    vi.stubGlobal('open', open);
    const done = vi.fn();
    oauth.on('reauth-done', done);
    await oauth.startReauth();
    const [url, name] = open.mock.calls[0] as unknown as [string, string];
    expect(name).toBe('cms-reauth');
    const state = new URL(url).searchParams.get('state')!;
    expect(state).toMatch(/^r\./);
    expect(reauthState().state).toBe(state);
    expect(reauthState().sub).toBe('sub-a');

    serveReauth('sub-a', 'a@example.com');
    FakeChannel.deliver({ type: 'cms-admin-callback', code: 'c', state });
    await vi.waitFor(() => expect(done).toHaveBeenCalled());
    expect(form(tokenCalls()[0]).get('code_verifier')).toBeTruthy();
    expect(FakeChannel.all[0].posted).toContainEqual({ type: 'cms-admin-reauth-done', state });
    const me = calls.find((c) => c.url.endsWith('/oauth/me'))!;
    expect(new Headers(me.init?.headers).get('Authorization')).toBe('Bearer access-9');
    expect(oauth.getCmsAccessToken()).toBe('access-9');
    expect(sessionStorage.getItem('cms_admin_reauth')).toBeNull();
    expect(window.location.assign).not.toHaveBeenCalled();
  });

  it('uses the verifier stored for the pending state', async () => {
    await signedInAs('sub-a', 'a@example.com');
    vi.stubGlobal('open', vi.fn(() => ({}) as Window));
    await oauth.startReauth();
    const { verifier, state } = reauthState();
    serveReauth('sub-a');
    FakeChannel.deliver({ type: 'cms-admin-callback', code: 'c', state });
    await vi.waitFor(() => expect(tokenCalls()).toHaveLength(1));
    expect(form(tokenCalls()[0]).get('code_verifier')).toBe(verifier);
  });

  it('refuses a different account: revokes, stores nothing, emits wrong-account', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    await signedInAs('sub-a', 'a@example.com');
    vi.stubGlobal('open', vi.fn(() => ({}) as Window));
    const wrong = vi.fn();
    oauth.on('wrong-account', wrong);
    await oauth.startReauth();
    const { state } = reauthState();
    serveReauth('sub-b', 'b@example.com');
    FakeChannel.deliver({ type: 'cms-admin-callback', code: 'c', state });
    await vi.waitFor(() => expect(wrong).toHaveBeenCalled());
    expect(wrong).toHaveBeenCalledWith({ newEmail: 'b@example.com', oldEmail: 'a@example.com' });
    const revoke = calls.find((c) => c.url.endsWith('/oauth/revoke'))!;
    expect(form(revoke).get('token')).toBe('refresh-9');
    expect(sessionStorage.getItem('cms_admin_refresh')).toBe('refresh-1');
    expect(oauth.getCmsAccessToken()).toBe('access-1');
    const withNewToken = calls.filter(
      (c) => new Headers(c.init?.headers).get('Authorization') === 'Bearer access-9',
    );
    expect(withNewToken.map((c) => c.url)).toEqual(['https://api.example/oauth/me']);
    // No timer for the discarded tokens: only the original pair's refresh is scheduled.
    expect(vi.getTimerCount()).toBe(1);
  });

  it('refuses to install tokens when no previous user was recorded', async () => {
    oauth.storeTokens(pair(1));
    vi.stubGlobal('open', vi.fn(() => ({}) as Window));
    const wrong = vi.fn();
    const done = vi.fn();
    oauth.on('wrong-account', wrong);
    oauth.on('reauth-done', done);
    await oauth.startReauth();
    expect(reauthState().sub).toBeNull();
    serveReauth('sub-b', 'b@example.com');
    FakeChannel.deliver({ type: 'cms-admin-callback', code: 'c', state: reauthState().state });
    await vi.waitFor(() => expect(wrong).toHaveBeenCalled());
    expect(wrong).toHaveBeenCalledWith({ newEmail: 'b@example.com', oldEmail: null });
    expect(done).not.toHaveBeenCalled();
    expect(form(calls.find((c) => c.url.endsWith('/oauth/revoke'))!).get('token')).toBe('refresh-9');
    expect(oauth.getCmsAccessToken()).toBe('access-1');
  });

  it('treats a 403 from /oauth/me as expired and stores nothing', async () => {
    await signedInAs('sub-a', 'a@example.com');
    vi.stubGlobal('open', vi.fn(() => ({}) as Window));
    const expired = vi.fn();
    oauth.on('expired', expired);
    await oauth.startReauth();
    serveReauth('sub-a', 'a@example.com', 403);
    FakeChannel.deliver({ type: 'cms-admin-callback', code: 'c', state: reauthState().state });
    await vi.waitFor(() => expect(expired).toHaveBeenCalled());
    expect(oauth.getCmsAccessToken()).toBe('access-1');
    expect(sessionStorage.getItem('cms_admin_refresh')).toBe('refresh-1');
  });

  it('ignores a message with another state', async () => {
    await signedInAs('sub-a', 'a@example.com');
    vi.stubGlobal('open', vi.fn(() => ({}) as Window));
    await oauth.startReauth();
    FakeChannel.deliver({ type: 'cms-admin-callback', code: 'c', state: 'r.other' });
    await flush();
    expect(tokenCalls()).toHaveLength(0);
    expect(sessionStorage.getItem('cms_admin_reauth')).not.toBeNull();
  });

  it('emits popup-blocked with the pending URL when window.open returns null', async () => {
    await signedInAs('sub-a', 'a@example.com');
    vi.stubGlobal('open', vi.fn(() => null));
    const blocked = vi.fn();
    oauth.on('popup-blocked', blocked);
    const url = await oauth.startReauth();
    expect(blocked).toHaveBeenCalledWith(url);
    expect(new URL(url).searchParams.get('state')).toBe(reauthState().state);
  });

  it('switchAccount opens the login form in switch mode carrying the pending request', async () => {
    await signedInAs('sub-a', 'a@example.com');
    const open = vi.fn(() => ({}) as Window);
    vi.stubGlobal('open', open);
    await oauth.startReauth({ switchAccount: true });
    const url = new URL((open.mock.calls[0] as unknown as [string])[0], 'https://admin.example');
    expect(url.pathname).toBe('/admin/login');
    expect(url.searchParams.get('switch')).toBe('1');
    const from = url.searchParams.get('from')!;
    expect(from.startsWith('/oauth/authorize?')).toBe(true);
    const inner = new URLSearchParams(from.split('?')[1]);
    expect(inner.get('client_id')).toBe('cms-admin');
    expect(inner.get('state')).toBe(reauthState().state);
  });
});
