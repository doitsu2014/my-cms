import { render, screen, waitFor, within } from '@testing-library/react';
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

import AdminAuthorizationPage from './page';

function renderPage() {
  return render(
    <MemoryRouter initialEntries={['/admin/authorization']}>
      <Routes>
        <Route path="/admin/authorization" element={<AdminAuthorizationPage />} />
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
describe('Authorization page', () => {
  beforeEach(() => {
    auth.authenticated = true;
    auth.loading = false;
    auth.userInfo.roles = [UserRoleEnum.Writer];
    stubFetch();
  });

  it('shows the Authorization heading, both sections and no set-up content', () => {
    renderPage();
    for (const name of ['Authorization', 'Connected apps', 'Fallback credentials']) {
      expect(screen.getByRole('heading', { name })).toBeInTheDocument();
    }
    expect(screen.queryByRole('heading', { name: 'Connect an app' })).not.toBeInTheDocument();
    expect(screen.queryByLabelText('MCP server URL')).not.toBeInTheDocument();
  });

  it('shows insufficient role and requests nothing', () => {
    auth.userInfo.roles = [];
    const fetchMock = stubFetch();
    renderPage();
    expect(screen.getByRole('alert')).toHaveTextContent(/insufficient current role/i);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it('redirects unauthenticated visitors to login with from', () => {
    auth.authenticated = false;
    renderPage();
    expect(screen.getByText('login page content')).toBeInTheDocument();
  });

  it('shows loading', () => {
    auth.loading = true;
    renderPage();
    expect(screen.getByText(/loading authorization/i)).toBeInTheDocument();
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
    await waitFor(() => expect(fallback.querySelectorAll('tbody tr')).toHaveLength(3));
    for (const badge of ['active', 'expired', 'revoked']) {
      expect(fallback).toHaveTextContent(badge);
    }
    const firstRow = within(fallback.querySelector('tbody tr') as HTMLElement);
    expect(within(fallback).getByRole('columnheader', { name: 'Created' })).toBeInTheDocument();
    expect(within(fallback).getByRole('columnheader', { name: 'Expires' })).toBeInTheDocument();
    expect(firstRow.getByText(new Date(activeRow.createdAt).toLocaleString())).toBeInTheDocument();
    expect(firstRow.getByText(new Date(activeRow.expiresAt).toLocaleString())).toBeInTheDocument();
  });

  it('keeps the row and shows an error when revoke fails', async () => {
    stubFetch({
      'GET /mcp/credentials': json([activeRow]),
      'POST /mcp/credentials/cred-1/revoke': json({}, 500),
    });
    const user = userEvent.setup();
    renderPage();
    const fallback = screen.getByRole('heading', { name: 'Fallback credentials' }).closest('details')!;
    await waitFor(() => expect(fallback.querySelectorAll('tbody tr')).toHaveLength(1));
    const revoke = fallback.querySelector('tbody tr button') as HTMLButtonElement;
    await user.click(revoke);
    expect(await screen.findByRole('alert')).toHaveTextContent(/could not revoke/i);
    expect(fallback.querySelectorAll('tbody tr')).toHaveLength(1);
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

  // AC-25
  it('ac25_lists_apps_as_rows_with_verification_icon_and_dates', async () => {
    stubFetch({
      'GET /oauth/grants': json([
        { ...grantX, verified: true, last_used_at: '2026-12-15T10:00:00Z' },
        { ...grantExpired, client_id: 'app-z', name: 'Other App', status: 'active' },
      ]),
    });
    renderPage();
    const row = (await screen.findByText('Claude Desktop')).closest('li')!;
    const badge = within(row).getByText('verified by your admin');
    expect(badge.querySelector('svg')).not.toBeNull();
    expect(row).toHaveTextContent(`Connected${new Date(grantX.connected_at).toLocaleString()}`);
    expect(row).toHaveTextContent(`Last used${new Date('2026-12-15T10:00:00Z').toLocaleString()}`);
    const other = screen.getByText('Other App').closest('li')!;
    expect(within(other).getByText('not verified').querySelector('svg')).not.toBeNull();
    expect(screen.getByText('Connected apps').parentElement).toHaveTextContent('2');
    expect(screen.getByRole('link', { name: 'Connect an app' })).toHaveAttribute('href', '/admin/mcp');
  });

  it('ac25_empty_state_links_to_mcp_connect', async () => {
    renderPage();
    const empty = (await screen.findByText('No apps are connected yet.')).parentElement!;
    expect(within(empty).getByRole('link', { name: 'Connect an app' })).toHaveAttribute('href', '/admin/mcp');
  });

  it('standalone actions meet the 44px touch target', async () => {
    renderPage();
    await screen.findByText('No apps are connected yet.');
    for (const link of screen.getAllByRole('link', { name: 'Connect an app' })) expect(link).toHaveClass('min-h-11');
  });

  // AC-26
  it('ac26_approve_is_neutral_and_revoke_is_destructive', async () => {
    auth.userInfo.roles = [UserRoleEnum.Administrator];
    stubFetch({ 'GET /oauth/grants': json([grantX]) });
    renderPage();
    const approve = await screen.findByRole('button', { name: 'Approve Claude Desktop' });
    expect(approve).not.toHaveClass('btn-error');
    expect(approve).toHaveClass('btn-ghost');
    expect(screen.getByRole('button', { name: 'Revoke' })).toHaveClass('btn-error');
  });

  // AC-27
  it('ac27_fallback_is_collapsed_with_text_badges_and_revoke_only_for_active', async () => {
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
    await waitFor(() => expect(fallback.querySelectorAll('tbody tr')).toHaveLength(3));
    const badges = Array.from(fallback.querySelectorAll('tbody .badge')).map((b) => b.textContent);
    expect(badges).toEqual(['active', 'expired', 'revoked']);
    expect(within(fallback).getAllByRole('button', { name: 'Revoke' })).toHaveLength(1);
    expect(within(fallback.querySelector('tbody tr') as HTMLElement).getByRole('button', { name: 'Revoke' })).toBeInTheDocument();
  });

  // AC-28
  it('ac28_one_time_reveal_is_gone_after_i_have_copied_it', async () => {
    let n = 0;
    stubFetch({
      'POST /mcp/credentials': () => {
        n += 1;
        return { ok: true, status: 200, json: async () => ({ credential: `mcp_id.secret${n}`, expiresAt: '2099-01-01T00:00:00Z' }) };
      },
    });
    const user = userEvent.setup();
    renderPage();
    await user.click(screen.getByRole('button', { name: /issue mcp credential/i }));
    const field = await screen.findByLabelText(/mcp credential \(shown once\)/i);
    expect(field).toHaveValue('mcp_id.secret1');
    expect(field).toHaveAttribute('type', 'password');
    expect(screen.getByText(/won't be able to see it again/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Show credential' }));
    expect(field).toHaveAttribute('type', 'text');

    expect(screen.getByRole('button', { name: "I've copied it" })).toHaveClass('min-h-11');
    await user.click(screen.getByRole('button', { name: "I've copied it" }));
    expect(document.body.innerHTML).not.toContain('mcp_id.secret');
    expect(Array.from(document.querySelectorAll('input')).some((i) => i.value.includes('mcp_id.secret'))).toBe(false);
    expect(screen.queryByRole('button', { name: /show credential|hide credential/i })).not.toBeInTheDocument();
    expect(screen.queryByLabelText(/mcp credential \(shown once\)/i)).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /issue mcp credential/i }));
    await waitFor(() => expect(screen.getByLabelText(/mcp credential \(shown once\)/i)).toHaveValue('mcp_id.secret2'));
    expect(document.body.innerHTML).not.toContain('mcp_id.secret1');
  });
});
