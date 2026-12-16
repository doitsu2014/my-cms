import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { UserRoleEnum } from '@/domains/user';

const auth = {
  authenticated: true,
  loading: false,
  userInfo: { roles: [UserRoleEnum.Writer] as string[] },
};

vi.mock('@/auth/AuthContext', () => ({
  useAuth: () => auth,
}));

vi.mock('@/infrastructure/utilities.auth', () => ({
  getAuthHeaders: async () => ({ Authorization: 'Bearer gotrue', 'Content-Type': 'application/json' }),
}));

vi.mock('@/config/api.config', () => ({
  getApiUrl: (path: string) => path,
}));

import AdminMcpConnectPage from './page';

function renderPage() {
  return render(
    <MemoryRouter initialEntries={['/admin/mcp']}>
      <Routes>
        <Route path="/admin/mcp" element={<AdminMcpConnectPage />} />
        <Route path="/admin/login" element={<div>login page content</div>} />
      </Routes>
    </MemoryRouter>,
  );
}

type FetchInit = RequestInit | undefined;
type Route = (url: string, init: FetchInit) => unknown;

const grantX = {
  client_id: 'app-x',
  name: 'Claude Desktop',
  connected_at: '2026-12-14T09:12:00Z',
  last_used_at: null,
  status: 'active',
  verified: false,
};
const grantExpired = {
  client_id: 'app-y',
  name: 'Cursor',
  connected_at: '2026-12-10T16:40:00Z',
  last_used_at: null,
  status: 'expired',
  verified: false,
};

/** fetch stub: `routes` answers by URL; credentials and grants default to empty lists. */
function stubFetch(routes: Record<string, Route> = {}) {
  const fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
    const key = `${init?.method ?? 'GET'} ${url}`;
    const route = routes[key];
    if (route) return route(url, init);
    if (init?.method === 'POST' && url === '/mcp/credentials') {
      return {
        ok: true,
        json: async () => ({ credential: 'mcp_id.secret', expiresAt: '2099-01-01T00:00:00Z' }),
      };
    }
    return { ok: true, status: 200, json: async () => [] };
  });
  vi.stubGlobal('fetch', fetchMock);
  return fetchMock;
}

const json = (body: unknown, status = 200) => () => ({
  ok: status < 400,
  status,
  json: async () => body,
});

describe('MCP connect page', () => {
  beforeEach(() => {
    auth.authenticated = true;
    auth.loading = false;
    auth.userInfo.roles = [UserRoleEnum.Writer];
    stubFetch();
  });

  it('documents oauth discovery and forbids gotrue jwt paste inside Technical details', () => {
    renderPage();
    const details = screen.getByText('Technical details').closest('details')!;
    expect(details).not.toHaveAttribute('open');
    expect(details).toHaveTextContent(/MCP Authorization 2025-06-18/i);
    expect(details).toHaveTextContent(/oauth-protected-resource/i);
    expect(details).toHaveTextContent(/Do not paste a GoTrue JWT/i);
  });

  it('has the three blocks, numbered steps and no upgrade-note alert (S6)', () => {
    renderPage();
    for (const name of ['Connect an app', 'Connected apps', 'Fallback credentials']) {
      expect(screen.getByRole('heading', { name })).toBeInTheDocument();
    }
    const steps = screen.getByRole('list', { name: 'Connect steps' });
    expect(steps.tagName).toBe('OL');
    expect(steps.querySelectorAll('li')).toHaveLength(3);
    expect(screen.queryByRole('note')).not.toBeInTheDocument();
    const details = screen.getByText('Technical details').closest('details')!;
    expect(details).toHaveTextContent(/initialize.*requires a Bearer token/i);
  });

  it('shows issue success secret once labelled', async () => {
    const user = userEvent.setup();
    renderPage();
    await user.click(screen.getByRole('button', { name: /issue mcp credential/i }));
    await waitFor(() => {
      expect(screen.getByLabelText(/mcp credential \(shown once\)/i)).toHaveValue('mcp_id.secret');
    });
    expect(screen.queryByText(/eyJ/)).not.toBeInTheDocument();
  });

  it('shows insufficient role', () => {
    auth.userInfo.roles = [];
    renderPage();
    expect(screen.getByRole('alert')).toHaveTextContent(/insufficient current role/i);
  });

  it('redirects unauthenticated visitors to login with from', () => {
    auth.authenticated = false;
    renderPage();
    expect(screen.getByText('login page content')).toBeInTheDocument();
  });

  it('shows loading', () => {
    auth.loading = true;
    renderPage();
    expect(screen.getByText(/loading mcp connect/i)).toBeInTheDocument();
  });

  const activeRow = {
    id: 'cred-1',
    audience: '/mcp',
    createdAt: '2026-12-15T08:00:00Z',
    expiresAt: '2099-01-01T00:00:00Z',
    revokedAt: null,
    expired: false,
  };

  it('keeps fallback credentials collapsed, with badge, created and expiry dates', async () => {
    stubFetch({
      'GET /mcp/credentials': json([
        activeRow,
        { ...activeRow, id: 'cred-2', expired: true },
        { ...activeRow, id: 'cred-3', revokedAt: '2026-12-15T09:00:00Z' },
      ]),
    });
    renderPage();
    const fallback = screen.getByRole('heading', { name: 'Fallback credentials' }).closest('details')!;
    expect(fallback).not.toHaveAttribute('open');
    await waitFor(() => expect(fallback.querySelectorAll('li')).toHaveLength(3));
    for (const badge of ['active', 'expired', 'revoked']) {
      expect(fallback).toHaveTextContent(badge);
    }
    expect(fallback).toHaveTextContent(`Created ${new Date(activeRow.createdAt).toLocaleString()}`);
    expect(fallback).toHaveTextContent(`Expires ${new Date(activeRow.expiresAt).toLocaleString()}`);
  });

  it('keeps the row and shows an error when revoke fails', async () => {
    stubFetch({
      'GET /mcp/credentials': json([activeRow]),
      'POST /mcp/credentials/cred-1/revoke': json({}, 500),
    });
    const user = userEvent.setup();
    renderPage();
    const fallback = screen.getByRole('heading', { name: 'Fallback credentials' }).closest('details')!;
    await waitFor(() => expect(fallback.querySelectorAll('li')).toHaveLength(1));
    const revoke = fallback.querySelector('li button') as HTMLButtonElement;
    await user.click(revoke);
    expect(await screen.findByRole('alert')).toHaveTextContent(/could not revoke/i);
    expect(fallback.querySelectorAll('li')).toHaveLength(1);
  });

  it('reports a list request that rejects', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new TypeError('network down');
      }),
    );
    renderPage();
    expect(await screen.findByText(/Could not list credentials/)).toBeInTheDocument();
    expect(await screen.findByText(/Could not load connected apps/)).toBeInTheDocument();
  });

  it('shows the MCP server URL with a labelled copy button', async () => {
    const user = userEvent.setup();
    renderPage();
    expect(screen.getByLabelText('MCP server URL')).toHaveValue('/mcp');
    await user.click(screen.getByRole('button', { name: /copy mcp server url/i }));
    expect(await navigator.clipboard.readText()).toBe('/mcp');
  });

  it('lists connected apps with "—" and "Never" for missing dates', async () => {
    stubFetch({ 'GET /oauth/grants': json([{ ...grantX, connected_at: null }, grantExpired]) });
    renderPage();
    expect(await screen.findByText('Claude Desktop')).toBeInTheDocument();
    expect(screen.getByText('—')).toBeInTheDocument();
    expect(screen.getByText('Never')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Revoke' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Remove' })).toBeInTheDocument();
  });

  it('shows the empty state for no connected apps', async () => {
    renderPage();
    expect(await screen.findByText('No apps are connected yet.')).toBeInTheDocument();
  });

  it('shows an error state when connected apps cannot load', async () => {
    stubFetch({ 'GET /oauth/grants': json({}, 500) });
    renderPage();
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not load connected apps.');
  });

  it('revokes only after confirmation, with Cancel focused first', async () => {
    const fetchMock = stubFetch({
      'GET /oauth/grants': json([grantX]),
      'DELETE /oauth/grants/app-x': () => ({ ok: true, status: 204, json: async () => ({}) }),
    });
    const user = userEvent.setup();
    renderPage();
    await user.click(await screen.findByRole('button', { name: 'Revoke' }));
    const dialog = screen.getByRole('alertdialog');
    expect(dialog).toHaveTextContent('Revoke access for Claude Desktop?');
    expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
    const deletes = () =>
      fetchMock.mock.calls.filter(([, init]) => (init as FetchInit)?.method === 'DELETE');
    expect(deletes()).toHaveLength(0);

    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    expect(deletes()).toHaveLength(0);

    await user.click(screen.getByRole('button', { name: 'Revoke' }));
    const dialogButtons = screen.getByRole('alertdialog').querySelectorAll('button');
    await user.click(dialogButtons[1]);
    await waitFor(() => expect(deletes()).toHaveLength(1));
    expect(deletes()[0][0]).toBe('/oauth/grants/app-x');
  });

  it('shows the approval badge but no Approve action to writers', async () => {
    stubFetch({ 'GET /oauth/grants': json([{ ...grantX, verified: true }, grantExpired]) });
    renderPage();
    expect(await screen.findByText('verified by your admin')).toBeInTheDocument();
    expect(screen.getByText('not verified')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /approv/i })).not.toBeInTheDocument();
  });

  it('lets an administrator approve and withdraw approval of an app', async () => {
    auth.userInfo.roles = [UserRoleEnum.Administrator];
    let verified = false;
    const fetchMock = stubFetch({
      'GET /oauth/grants': () => ({ ok: true, status: 200, json: async () => [{ ...grantX, verified }] }),
      'PUT /oauth/clients/app-x/verified': () => {
        verified = true;
        return { ok: true, status: 204, json: async () => ({}) };
      },
      'DELETE /oauth/clients/app-x/verified': () => {
        verified = false;
        return { ok: true, status: 204, json: async () => ({}) };
      },
    });
    const user = userEvent.setup();
    renderPage();
    await user.click(await screen.findByRole('button', { name: 'Approve Claude Desktop' }));
    expect(await screen.findByText('verified by your admin')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Remove approval of Claude Desktop' }));
    expect(await screen.findByText('not verified')).toBeInTheDocument();
    const methods = fetchMock.mock.calls
      .filter(([url]) => String(url).startsWith('/oauth/clients/'))
      .map(([, init]) => (init as FetchInit)?.method);
    expect(methods).toEqual(['PUT', 'DELETE']);
  });

  it('shows an error when approval fails', async () => {
    auth.userInfo.roles = [UserRoleEnum.Administrator];
    stubFetch({
      'GET /oauth/grants': json([grantX]),
      'PUT /oauth/clients/app-x/verified': json({}, 403),
    });
    const user = userEvent.setup();
    renderPage();
    await user.click(await screen.findByRole('button', { name: 'Approve Claude Desktop' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not change the approval.');
  });
});
