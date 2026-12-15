import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./oauth-handoff', () => ({ oauthHandoffBase: () => 'https://cms.example' }));
vi.mock('@/config/api.config', () => ({ getApiUrl: (path: string) => `https://api.example${path}` }));
vi.mock('./supabase', () => ({ getSupabaseClient: () => ({ auth: { signOut: vi.fn() } }) }));

import * as oauth from './admin-oauth';
import { AuthProvider, useAuth } from './AuthContext';
import { ProtectedRoute } from './ProtectedRoute';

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
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status });
}

/** A page with unsaved edits that calls the API through `cmsFetch`. */
function Editor() {
  const { userInfo } = useAuth();
  return (
    <div>
      <p>editing as {userInfo?.email}</p>
      <label htmlFor="title">Title</label>
      <input id="title" />
      <button type="button" onClick={() => void oauth.cmsFetch('https://api.example/posts')}>
        Save
      </button>
    </div>
  );
}

function renderEditor() {
  return render(
    <MemoryRouter initialEntries={['/admin/posts/edit']}>
      <AuthProvider>
        <Routes>
          <Route
            path="/admin/posts/edit"
            element={
              <ProtectedRoute>
                <Editor />
              </ProtectedRoute>
            }
          />
        </Routes>
      </AuthProvider>
    </MemoryRouter>,
  );
}

let calls: string[] = [];
let respond: (url: string, init?: RequestInit) => Response;
const assign = vi.fn();

beforeEach(() => {
  oauth.resetForTests();
  sessionStorage.clear();
  FakeChannel.all = [];
  calls = [];
  assign.mockReset();
  vi.stubGlobal('BroadcastChannel', FakeChannel);
  vi.stubGlobal('location', { ...window.location, origin: 'https://admin.example', assign });
  vi.stubGlobal(
    'fetch',
    vi.fn(async (url: string, init?: RequestInit) => {
      calls.push(String(url));
      return respond(String(url), init);
    }),
  );
});

afterEach(() => vi.unstubAllGlobals());

describe('AuthContext session modal (AC32)', () => {
  it('keeps typed text when the session expires, and after re-authorization', async () => {
    oauth.storeTokens({ access_token: 'access-1', refresh_token: 'refresh-1', expires_in: 3600 });
    let me = { sub: 'sub-a', email: 'a@example.com', roles: ['my-headless-cms-writer'] };
    respond = (url) => {
      if (url.endsWith('/oauth/me')) return json(me);
      if (url.endsWith('/oauth/token') && calls.filter((c) => c.endsWith('/oauth/token')).length === 1) {
        return json({ error: 'invalid_grant' }, 400);
      }
      if (url.endsWith('/oauth/token')) {
        return json({ access_token: 'access-2', refresh_token: 'refresh-2', expires_in: 3600 });
      }
      return json({}, 401);
    };
    const user = userEvent.setup();
    renderEditor();
    expect(await screen.findByText('editing as a@example.com')).toBeInTheDocument();
    await user.type(screen.getByLabelText('Title'), 'unsaved draft');

    await user.click(screen.getByRole('button', { name: 'Save' }));
    const dialog = await screen.findByRole('dialog', { name: 'Your session expired' });
    expect(dialog).toBeInTheDocument();
    expect(screen.getByLabelText('Title')).toHaveValue('unsaved draft');
    expect(assign).not.toHaveBeenCalled();

    const open = vi.fn(() => ({}) as Window);
    vi.stubGlobal('open', open);
    await user.click(screen.getByRole('button', { name: 'Sign in again' }));
    await vi.waitFor(() => expect(open).toHaveBeenCalled());
    const [url, name] = open.mock.calls[0] as unknown as [string, string];
    expect(name).toBe('cms-reauth');
    const state = new URL(url).searchParams.get('state')!;
    expect(state).toMatch(/^r\./);
    expect(JSON.parse(sessionStorage.getItem('cms_admin_reauth')!).state).toBe(state);
    expect(screen.getByRole('dialog')).toHaveTextContent('Finish signing in in the other window or tab');

    me = { ...me };
    await act(async () => {
      for (const ch of FakeChannel.all) {
        ch.onmessage?.({ data: { type: 'cms-admin-callback', code: 'c', state } } as MessageEvent);
      }
    });
    await vi.waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(screen.getByLabelText('Title')).toHaveValue('unsaved draft');
    expect(oauth.getCmsAccessToken()).toBe('access-2');
    expect(assign).not.toHaveBeenCalled();
  });

  it('shows "Your access changed" on a role 403', async () => {
    oauth.storeTokens({ access_token: 'access-1', refresh_token: 'refresh-1', expires_in: 3600 });
    respond = (url) =>
      url.endsWith('/oauth/me')
        ? json({ sub: 'sub-a', email: 'a@example.com', roles: [] })
        : json({ error: 'Insufficient permissions' }, 403);
    const user = userEvent.setup();
    renderEditor();
    await user.click(await screen.findByRole('button', { name: 'Save' }));
    const dialog = await screen.findByRole('dialog', { name: 'Your access changed' });
    expect(dialog).toHaveTextContent('Go to dashboard');
    expect(dialog).toHaveTextContent('Sign out');
  });
});
