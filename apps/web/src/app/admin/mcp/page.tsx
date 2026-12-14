import { useCallback, useEffect, useState } from 'react';
import { Navigate } from 'react-router-dom';
import { useAuth } from '@/auth/AuthContext';
import { UserRoleEnum } from '@/domains/user';
import { getApiUrl } from '@/config/api.config';
import { getAuthHeaders } from '@/infrastructure/utilities.auth';

type Listed = {
  id: string;
  audience: string;
  expiresAt: string;
  revokedAt: string | null;
  expired: boolean;
};

export default function AdminMcpConnectPage() {
  const { authenticated, loading, user } = useAuth();
  const roles = (user?.app_metadata?.roles ?? []) as string[];
  const allowed =
    roles.includes(UserRoleEnum.Writer) || roles.includes(UserRoleEnum.Administrator);

  const [listed, setListed] = useState<Listed[]>([]);
  const [secret, setSecret] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    const headers = await getAuthHeaders();
    const res = await fetch(getApiUrl('/mcp/credentials'), { headers });
    if (!res.ok) {
      setError('Could not list credentials.');
      return;
    }
    setListed(await res.json());
  }, []);

  useEffect(() => {
    if (authenticated && allowed) {
      void load();
    }
  }, [authenticated, allowed, load]);

  if (loading) {
    return (
      <div className="p-4" aria-busy="true" aria-live="polite">
        Loading MCP connect…
      </div>
    );
  }

  if (!authenticated) {
    return <Navigate to="/admin/login?from=/admin/mcp" replace />;
  }

  if (!allowed) {
    return (
      <div className="alert alert-error m-4" role="alert">
        Insufficient current role. Writer or administrator is required to issue MCP credentials.
      </div>
    );
  }

  const issue = async () => {
    setBusy(true);
    setError(null);
    setSecret(null);
    try {
      const headers = await getAuthHeaders();
      const res = await fetch(getApiUrl('/mcp/credentials'), { method: 'POST', headers });
      if (!res.ok) {
        setError('Issue failed. Current GoTrue role may be missing writer or administrator.');
        return;
      }
      const body = await res.json();
      setSecret(body.credential);
      await load();
    } finally {
      setBusy(false);
    }
  };

  const revoke = async (id: string) => {
    setBusy(true);
    try {
      const headers = await getAuthHeaders();
      await fetch(getApiUrl(`/mcp/credentials/${id}/revoke`), { method: 'POST', headers });
      await load();
    } finally {
      setBusy(false);
    }
  };

  const copy = async () => {
    if (secret) {
      await navigator.clipboard.writeText(secret);
    }
  };

  return (
    <div className="p-4 max-w-3xl mx-auto w-full">
      <h1 className="text-2xl font-bold mb-2">MCP connect</h1>
      <p className="mb-4">
        MCP clients should use OAuth (MCP Authorization 2025-06-18) against this CMS issuer. Discover{' '}
        <code>/.well-known/oauth-protected-resource/mcp</code> and{' '}
        <code>/.well-known/oauth-authorization-server</code>. Resource URL is this CMS{' '}
        <code>/mcp</code> endpoint (<code>MCP_RESOURCE_URL</code>). Do not paste a GoTrue JWT into an
        MCP client.
      </p>
      <p className="mb-4">
        Fallback: this page can still issue a short-lived <code>mcp_</code> credential (TTL 8 hours)
        for Streamable HTTP. It is not a GoTrue JWT. Prefer OAuth in the client.
      </p>
      <button
        type="button"
        className="btn btn-primary mb-4"
        onClick={() => void issue()}
        disabled={busy}
      >
        Issue MCP credential
      </button>
      {error && (
        <div className="alert alert-error mb-4" role="alert">
          {error}
        </div>
      )}
      {secret && (
        <div className="alert alert-success mb-4">
          <label htmlFor="mcp-secret" className="font-semibold">
            MCP credential (shown once)
          </label>
          <input
            id="mcp-secret"
            className="input input-bordered w-full"
            readOnly
            value={secret}
          />
          <button type="button" className="btn btn-sm" onClick={() => void copy()}>
            Copy
          </button>
        </div>
      )}
      <h2 className="text-lg font-semibold mb-2">Active credentials</h2>
      <ul className="space-y-2">
        {listed.map((row) => (
          <li key={row.id} className="border rounded p-3 flex flex-col sm:flex-row gap-2 justify-between">
            <div>
              <div>Expires {row.expiresAt}</div>
              {row.revokedAt && <div>Revoked</div>}
              {row.expired && !row.revokedAt && <div>Expired</div>}
            </div>
            {!row.revokedAt && !row.expired && (
              <button type="button" className="btn btn-outline btn-sm" onClick={() => void revoke(row.id)}>
                Revoke
              </button>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}
