import { render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./oauth-handoff', () => ({ oauthHandoffBase: () => 'https://cms.example' }));
vi.mock('@/config/api.config', () => ({ getApiUrl: (path: string) => path }));
vi.mock('./supabase', () => ({ getSupabaseClient: () => ({ auth: { signOut: vi.fn() } }) }));

import * as oauth from './admin-oauth';
import { AuthProvider } from './AuthContext';
import { ProtectedRoute } from './ProtectedRoute';

const assign = vi.fn();

beforeEach(() => {
  oauth.resetForTests();
  sessionStorage.clear();
  assign.mockReset();
  vi.stubGlobal('location', { ...window.location, origin: 'https://admin.example', assign });
  vi.stubGlobal('fetch', vi.fn());
});

afterEach(() => vi.unstubAllGlobals());

describe('ProtectedRoute (AC29)', () => {
  it('sends a visitor without tokens to /oauth/authorize for cms-admin, returning to the page', async () => {
    render(
      <MemoryRouter initialEntries={['/admin/posts?page=2']}>
        <AuthProvider>
          <Routes>
            <Route path="/admin/posts" element={<ProtectedRoute><div>posts</div></ProtectedRoute>} />
            <Route path="/admin/login" element={<div>login</div>} />
          </Routes>
        </AuthProvider>
      </MemoryRouter>,
    );
    await vi.waitFor(() => expect(assign).toHaveBeenCalledTimes(1));
    const url = new URL(assign.mock.calls[0][0] as string);
    expect(url.origin + url.pathname).toBe('https://cms.example/oauth/authorize');
    expect(url.searchParams.get('client_id')).toBe('cms-admin');
    expect(url.searchParams.get('code_challenge_method')).toBe('S256');
    expect(url.searchParams.get('code_challenge')).toHaveLength(43);
    expect(url.searchParams.get('state')).toBeTruthy();
    expect(JSON.parse(sessionStorage.getItem('cms_admin_pkce')!).returnTo).toBe('/admin/posts?page=2');
    expect(screen.queryByText('posts')).not.toBeInTheDocument();
    expect(screen.queryByText('login')).not.toBeInTheDocument();
    expect(fetch).not.toHaveBeenCalled();
  });
});
