import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/auth/oauth-handoff', () => ({ oauthHandoffBase: () => 'https://cms.example' }));
vi.mock('@/config/api.config', () => ({ getApiUrl: (path: string) => path }));
vi.mock('@/auth/supabase', () => ({ getSupabaseClient: () => ({ auth: { signOut: vi.fn() } }) }));

import * as oauth from '@/auth/admin-oauth';
import AdminAuthCallbackPage from './page';

class FakeChannel {
  static all: FakeChannel[] = [];
  onmessage: ((e: MessageEvent) => void) | null = null;
  posted: unknown[] = [];
  closed = false;
  constructor(public name: string) {
    FakeChannel.all.push(this);
  }
  postMessage(data: unknown) {
    this.posted.push(data);
  }
  close() {
    this.closed = true;
  }
}

let fetchMock: ReturnType<typeof vi.fn>;

function renderAt(entry: string) {
  return render(
    <MemoryRouter initialEntries={[entry]}>
      <Routes>
        <Route path="/admin/auth/callback" element={<AdminAuthCallbackPage />} />
        <Route path="/admin/posts" element={<div>posts page</div>} />
      </Routes>
    </MemoryRouter>,
  );
}

function pending(state: string) {
  sessionStorage.setItem(
    'cms_admin_pkce',
    JSON.stringify({ verifier: 'v', state, returnTo: '/admin/posts' }),
  );
}

const tokenCalls = () =>
  fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/oauth/token'));

beforeEach(() => {
  oauth.resetForTests();
  sessionStorage.clear();
  FakeChannel.all = [];
  vi.stubGlobal('BroadcastChannel', FakeChannel);
  fetchMock = vi.fn();
  vi.stubGlobal('fetch', fetchMock);
  window.name = '';
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('callback (S7)', () => {
  it('redeems a matching state, stores only the refresh token and navigates (AC29)', async () => {
    pending('s1');
    fetchMock.mockResolvedValue(
      new Response(JSON.stringify({ access_token: 'acc', refresh_token: 'ref', expires_in: 3600 })),
    );
    renderAt('/admin/auth/callback?code=c&state=s1');
    expect(await screen.findByText('posts page')).toBeInTheDocument();
    expect(sessionStorage.getItem('cms_admin_refresh')).toBe('ref');
    expect(JSON.stringify({ ...sessionStorage, ...localStorage })).not.toContain('acc');
    expect(oauth.getCmsAccessToken()).toBe('acc');
  });

  it('shows "Sign-in link expired" on a state mismatch without calling /oauth/token (AC30)', async () => {
    pending('s1');
    renderAt('/admin/auth/callback?code=c&state=s2');
    expect(await screen.findByText('Sign-in link expired')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Start again' })).toBeInTheDocument();
    expect(tokenCalls()).toHaveLength(0);
    expect(sessionStorage.getItem('cms_admin_refresh')).toBeNull();
  });

  it('shows the same screen for a reused code (invalid_grant) and stores nothing', async () => {
    pending('s1');
    fetchMock.mockResolvedValue(new Response(JSON.stringify({ error: 'invalid_grant' }), { status: 400 }));
    renderAt('/admin/auth/callback?code=c&state=s1');
    expect(await screen.findByText('Sign-in link expired')).toBeInTheDocument();
    expect(sessionStorage.getItem('cms_admin_refresh')).toBeNull();
  });

  it('shows the same screen for an error parameter', async () => {
    pending('s1');
    renderAt('/admin/auth/callback?error=access_denied&state=s1');
    expect(await screen.findByText('Sign-in link expired')).toBeInTheDocument();
    expect(tokenCalls()).toHaveLength(0);
  });

  it('shows "Can\'t reach the server" with Retry on a network error', async () => {
    pending('s1');
    fetchMock.mockRejectedValueOnce(new TypeError('offline'));
    fetchMock.mockResolvedValue(
      new Response(JSON.stringify({ access_token: 'acc', refresh_token: 'ref', expires_in: 3600 })),
    );
    renderAt('/admin/auth/callback?code=c&state=s1');
    expect(await screen.findByText("Can't reach the server")).toBeInTheDocument();
    expect(sessionStorage.getItem('cms_admin_refresh')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(await screen.findByText('posts page')).toBeInTheDocument();
  });
});

describe('callback re-auth handoff (AC32)', () => {
  it('broadcasts the code, never redeems, and shows "signed in again" on the reply (tab)', async () => {
    const replace = vi.spyOn(window.history, 'replaceState');
    renderAt('/admin/auth/callback?code=c&state=r.x');
    const channel = FakeChannel.all[0];
    expect(channel.name).toBe('cms-admin-auth');
    expect(channel.posted).toEqual([{ type: 'cms-admin-callback', code: 'c', state: 'r.x' }]);
    expect(replace).toHaveBeenCalled();
    expect(fetchMock).not.toHaveBeenCalled();
    act(() => channel.onmessage?.({ data: { type: 'cms-admin-reauth-done', state: 'r.x' } } as MessageEvent));
    expect(await screen.findByText("You're signed in again")).toBeInTheDocument();
    expect(sessionStorage.getItem('cms_admin_refresh')).toBeNull();
  });

  it('closes itself when it is the re-auth pop-up', () => {
    window.name = 'cms-reauth';
    const close = vi.spyOn(window, 'close').mockImplementation(() => {});
    renderAt('/admin/auth/callback?code=c&state=r.x');
    const channel = FakeChannel.all[0];
    act(() => channel.onmessage?.({ data: { type: 'cms-admin-reauth-done', state: 'r.other' } } as MessageEvent));
    expect(close).not.toHaveBeenCalled();
    act(() => channel.onmessage?.({ data: { type: 'cms-admin-reauth-done', state: 'r.x' } } as MessageEvent));
    expect(close).toHaveBeenCalledTimes(1);
  });

  it('explains when no tab answers within 5 s', () => {
    vi.useFakeTimers();
    renderAt('/admin/auth/callback?code=c&state=r.x');
    act(() => {
      vi.advanceTimersByTime(5000);
    });
    expect(screen.getByText("We couldn't find the tab that asked to sign in")).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Open the admin here' })).toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();
  });
});
