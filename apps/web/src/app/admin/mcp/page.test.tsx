import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { UserRoleEnum } from '@/domains/user';

const auth = {
  authenticated: true,
  loading: false,
  user: { app_metadata: { roles: [UserRoleEnum.Writer] as string[] } },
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

describe('MCP connect page', () => {
  beforeEach(() => {
    auth.authenticated = true;
    auth.loading = false;
    auth.user.app_metadata.roles = [UserRoleEnum.Writer];
    vi.stubGlobal(
      'fetch',
      vi.fn(async (url: string, init?: RequestInit) => {
        if (init?.method === 'POST' && url === '/mcp/credentials') {
          return {
            ok: true,
            json: async () => ({
              credential: 'mcp_id.secret',
              expiresAt: '2099-01-01T00:00:00Z',
            }),
          };
        }
        return { ok: true, json: async () => [] };
      }),
    );
  });

  it('documents oauth discovery and forbids gotrue jwt paste', () => {
    renderPage();
    expect(screen.getByText(/MCP Authorization 2025-06-18/i)).toBeInTheDocument();
    expect(screen.getByText(/oauth-protected-resource/i)).toBeInTheDocument();
    expect(screen.getByText(/Do not paste a GoTrue JWT/i)).toBeInTheDocument();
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
    auth.user.app_metadata.roles = [];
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
    expiresAt: '2099-01-01T00:00:00Z',
    revokedAt: null,
    expired: false,
  };

  it('keeps the row and shows an error when revoke fails', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (url: string, init?: RequestInit) => {
        if (init?.method === 'POST' && url === '/mcp/credentials/cred-1/revoke') {
          return { ok: false, status: 500, json: async () => ({}) };
        }
        return { ok: true, json: async () => [activeRow] };
      }),
    );
    const user = userEvent.setup();
    renderPage();
    await user.click(await screen.findByRole('button', { name: /revoke/i }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/could not revoke/i);
    expect(screen.getByText(/Expires 2099-01-01T00:00:00Z/)).toBeInTheDocument();
  });

  it('reports a list request that rejects', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new TypeError('network down');
      }),
    );
    renderPage();
    expect(await screen.findByRole('alert')).toHaveTextContent(/Could not list credentials/);
  });

  it('shows the MCP server URL with a labelled copy button', async () => {
    const user = userEvent.setup();
    renderPage();
    expect(screen.getByLabelText('MCP server URL')).toHaveValue('/mcp');
    await user.click(screen.getByRole('button', { name: /copy mcp server url/i }));
    expect(await navigator.clipboard.readText()).toBe('/mcp');
  });

  it('shows the initialize upgrade note', () => {
    renderPage();
    expect(screen.getByRole('note')).toHaveTextContent(/initialize.*requires a Bearer token/i);
  });
});
