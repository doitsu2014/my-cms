import { render, screen, waitFor, within } from '@testing-library/react';
import { toast } from 'sonner';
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

vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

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

  it('shows only set-up content and no authorization controls (S6)', async () => {
    auth.userInfo.roles = [UserRoleEnum.Administrator];
    const fetchMock = stubFetch({
      'GET /oauth/grants': json([grantX]),
      'GET /mcp/credentials': json([
        {
          id: 'cred-1',
          audience: '/mcp',
          createdAt: '2026-12-15T08:00:00Z',
          expiresAt: '2099-01-01T00:00:00Z',
          revokedAt: null,
          expired: false,
        },
      ]),
    });
    const check = async () => {
      expect(screen.getByRole('heading', { name: 'Connect an app' })).toBeInTheDocument();
      expect(screen.queryByRole('heading', { name: 'Connected apps' })).not.toBeInTheDocument();
      expect(screen.queryByRole('heading', { name: 'Fallback credentials' })).not.toBeInTheDocument();
      const steps = screen.getByRole('list', { name: 'Connect steps' });
      expect(steps.tagName).toBe('OL');
      expect(steps.querySelectorAll('li')).toHaveLength(3);
      expect(screen.queryByRole('note')).not.toBeInTheDocument();
      for (const name of [/^Revoke$/, /^Remove$/, /^Approve/, /^Remove approval/, /issue mcp credential/i]) {
        expect(screen.queryByRole('button', { name })).not.toBeInTheDocument();
      }
      await new Promise((r) => setTimeout(r, 0));
      expect(
        fetchMock.mock.calls.some(([u]) => /\/oauth\/grants|\/mcp\/credentials/.test(String(u))),
      ).toBe(false);
    };
    const { unmount } = renderPage();
    await check();
    unmount();
    auth.userInfo.roles = [UserRoleEnum.Writer];
    fetchMock.mockClear();
    renderPage();
    await check();
  });

  it('shows the initialize upgrade note', () => {
    renderPage();
    const steps = screen.getByRole('list', { name: 'Connect steps' });
    expect(within(steps).getByRole('link', { name: 'Authorization' })).toHaveAttribute(
      'href',
      '/admin/authorization',
    );
    const details = screen.getByText('Technical details').closest('details')!;
    expect(details).toHaveTextContent(/initialize.*requires a Bearer token/i);
    expect(details.querySelector('a[href="/admin/authorization"]')).not.toBeNull();
    expect(details).not.toHaveTextContent(/below/i);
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

  it('shows the MCP server URL with a labelled copy button', async () => {
    const user = userEvent.setup();
    renderPage();
    expect(screen.getByLabelText('MCP server URL')).toHaveValue('/mcp');
    await user.click(screen.getByRole('button', { name: /copy mcp server url/i }));
    expect(await navigator.clipboard.readText()).toBe('/mcp');
  });


  // AC-29
  it('ac29_copies_the_server_url_with_a_toast_and_reports_clipboard_failure', async () => {
    const user = userEvent.setup();
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
    renderPage();
    expect(screen.getByLabelText('MCP server URL')).toHaveValue('/mcp');
    const write = vi.spyOn(navigator.clipboard, 'writeText');
    await user.click(screen.getByRole('button', { name: 'Copy MCP server URL' }));
    expect(write).toHaveBeenCalledWith('/mcp');
    await waitFor(() => expect(toast.success).toHaveBeenCalledWith('Copied'));

    write.mockRejectedValueOnce(new Error('denied'));
    await user.click(screen.getByRole('button', { name: 'Copy MCP server URL' }));
    await waitFor(() => expect(toast.error).toHaveBeenCalledTimes(1));
    write.mockRestore();
  });

  // AC-30
  it('ac30_renders_the_three_production_steps_with_the_authorization_link', () => {
    renderPage();
    const steps = screen.getByRole('list', { name: 'Connect steps' });
    const items = within(steps).getAllByRole('listitem');
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent('Add the URL as a remote MCP server in your app.');
    expect(items[1]).toHaveTextContent('Your app opens a browser window: sign in and click Allow.');
    expect(items[2]).toHaveTextContent('Done. The app appears under Connected apps on the Authorization page.');
    expect(within(steps).getByRole('link', { name: 'Authorization' })).toHaveAttribute('href', '/admin/authorization');
  });

  // AC-31
  it('ac31_every_client_tab_uses_the_real_url_and_arrow_keys_move_between_tabs', async () => {
    const user = userEvent.setup();
    renderPage();
    const tabs = within(screen.getByRole('tablist', { name: 'Client setup' })).getAllByRole('tab');
    expect(tabs.map((tab) => tab.textContent)).toEqual(['Claude Desktop', 'Claude Code', 'Cursor', 'Generic']);
    for (const tab of tabs) {
      await user.click(tab);
      expect(tab).toHaveAttribute('aria-selected', 'true');
      const panel = screen.getByRole('tabpanel');
      expect(panel).toHaveTextContent('/mcp');
      expect(panel.textContent).not.toMatch(/example\.com/);
    }
    await user.click(tabs[0]);
    await user.keyboard('{ArrowRight}');
    expect(tabs[1]).toHaveAttribute('aria-selected', 'true');
    expect(tabs[1]).toHaveFocus();
    await user.keyboard('{ArrowLeft}');
    expect(tabs[0]).toHaveAttribute('aria-selected', 'true');
    expect(tabs[0]).toHaveFocus();
    expect(screen.getByText('Snippets are illustrative. Menu names and file paths can differ between app versions.')).toBeInTheDocument();
  });

  // AC-32
  it('ac32_links_to_connected_apps_and_keeps_the_technical_details', () => {
    renderPage();
    expect(screen.getByRole('link', { name: 'View connected apps' })).toHaveAttribute('href', '/admin/authorization');
    expect(screen.getByRole('link', { name: 'View connected apps' })).toHaveClass('min-h-11');
    const details = screen.getByText('Technical details').closest('details')!;
    expect(details).toHaveTextContent('/.well-known/oauth-protected-resource/mcp');
    expect(details).toHaveTextContent(/Upgrade note: the MCP initialize call requires a Bearer token/);
  });
});
