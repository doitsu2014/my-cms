import { useEffect, useRef, useState } from 'react';
import { Navigate } from 'react-router-dom';
import { useAuth } from '@/auth/AuthContext';
import { UserRoleEnum } from '@/domains/user';
import { getApiUrl } from '@/config/api.config';
import { useMcpCredentials, type ListedCredential } from './use-mcp-credentials';
import { useOAuthGrants, type OAuthGrant } from './use-oauth-grants';

async function copyText(text: string) {
  await navigator.clipboard.writeText(text);
}

function formatDate(iso: string): string {
  return new Date(iso).toLocaleString();
}

function credentialStatus(row: ListedCredential): 'active' | 'expired' | 'revoked' {
  if (row.revokedAt) return 'revoked';
  return row.expired ? 'expired' : 'active';
}

const BADGE: Record<string, string> = {
  active: 'badge-success',
  expired: 'badge-ghost',
  revoked: 'badge-error',
};

/** Revoke / Remove confirmation: an alert dialog with Cancel focused first. */
function ConfirmRevoke({
  grant,
  onCancel,
  onConfirm,
}: {
  grant: OAuthGrant;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  useEffect(() => cancelRef.current?.focus(), []);
  const remove = grant.status === 'expired';
  return (
    <div className="modal modal-open" role="presentation">
      <div
        className="modal-box"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="confirm-revoke-title"
        aria-describedby="confirm-revoke-body"
      >
        <h3 id="confirm-revoke-title" className="font-bold text-lg">
          {remove ? `Remove ${grant.name}?` : `Revoke access for ${grant.name}?`}
        </h3>
        <p id="confirm-revoke-body" className="py-4">
          {remove
            ? 'Its expired access is removed from this list.'
            : 'The app loses access right away and must be connected again to use your CMS.'}
        </p>
        <div className="modal-action">
          <button ref={cancelRef} type="button" className="btn" onClick={onCancel}>
            Cancel
          </button>
          <button type="button" className="btn btn-error" onClick={onConfirm}>
            {remove ? 'Remove' : 'Revoke'}
          </button>
        </div>
      </div>
    </div>
  );
}

export default function AdminMcpConnectPage() {
  const { authenticated, loading, userInfo } = useAuth();
  const roles = userInfo?.roles ?? [];
  const isAdmin = roles.includes(UserRoleEnum.Administrator);
  const allowed = roles.includes(UserRoleEnum.Writer) || isAdmin;
  const { listed, secret, error, busy, issue, revoke } = useMcpCredentials(
    authenticated && allowed,
  );
  const grants = useOAuthGrants(authenticated && allowed);
  const [pending, setPending] = useState<OAuthGrant | null>(null);
  const serverUrl = getApiUrl('/mcp');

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

  const confirm = async () => {
    const grant = pending;
    setPending(null);
    if (grant) await grants.revoke(grant.client_id);
  };

  return (
    <div className="p-4 max-w-3xl mx-auto w-full space-y-6">
      <div>
        <h1 className="text-2xl font-bold mb-1">MCP connect</h1>
        <p className="text-gray-500">Let AI apps read and edit your CMS content on your behalf.</p>
      </div>

      <section aria-labelledby="mcp-connect-heading" className="card bg-base-100 border">
        <div className="card-body">
          <h2 id="mcp-connect-heading" className="card-title">
            Connect an app
          </h2>
          <label htmlFor="mcp-server-url" className="font-semibold block">
            MCP server URL
          </label>
          <div className="join w-full">
            <input
              id="mcp-server-url"
              className="input input-bordered join-item w-full"
              readOnly
              value={serverUrl}
            />
            <button
              type="button"
              className="btn join-item"
              aria-label="Copy MCP server URL"
              onClick={() => void copyText(serverUrl)}
            >
              Copy
            </button>
          </div>
          <ol className="list-decimal list-inside space-y-1" aria-label="Connect steps">
            <li>Add the URL as a remote MCP server in your app.</li>
            <li>Your app opens a browser window: sign in and click Allow.</li>
            <li>Done. The app appears under Connected apps below.</li>
          </ol>
          <details className="text-sm">
            <summary className="cursor-pointer">Technical details</summary>
            <p className="mt-2">
              MCP clients use OAuth (MCP Authorization 2025-06-18) with PKCE and dynamic client
              registration against this CMS issuer. Discover{' '}
              <code>/.well-known/oauth-protected-resource/mcp</code> and{' '}
              <code>/.well-known/oauth-authorization-server</code>. Resource URL is this CMS{' '}
              <code>/mcp</code> endpoint (<code>MCP_RESOURCE_URL</code>). Do not paste a GoTrue JWT
              into an MCP client.
            </p>
            <p className="mt-2">
              Upgrade note: the MCP <code>initialize</code> call requires a Bearer token. Clients
              that connected without one must reconnect and complete the OAuth sign-in (or use a
              fallback credential below).
            </p>
          </details>
        </div>
      </section>

      <section aria-labelledby="mcp-apps-heading" className="card bg-base-100 border">
        <div className="card-body">
          <h2 id="mcp-apps-heading" className="card-title">
            Connected apps
          </h2>
          {grants.error && (
            <div className="alert alert-error" role="alert">
              {grants.error}
            </div>
          )}
          {grants.loading ? (
            <p aria-busy="true">Loading connected apps…</p>
          ) : grants.grants.length === 0 && !grants.error ? (
            <p className="text-gray-500">No apps are connected yet.</p>
          ) : (
            <table className="table">
              <thead>
                <tr>
                  <th>App</th>
                  <th>Connected</th>
                  <th>Last used</th>
                  <th>
                    <span className="sr-only">Actions</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {grants.grants.map((grant) => (
                  <tr key={grant.client_id}>
                    <td>
                      <span className="font-medium break-all">{grant.name}</span>{' '}
                      {grant.verified ? (
                        <span className="badge badge-success badge-outline badge-sm">
                          verified by your admin
                        </span>
                      ) : (
                        <span className="badge badge-warning badge-outline badge-sm">
                          not verified
                        </span>
                      )}
                    </td>
                    <td>{grant.connected_at ? formatDate(grant.connected_at) : '—'}</td>
                    <td>
                      {grant.status === 'expired'
                        ? 'expired'
                        : grant.last_used_at
                          ? formatDate(grant.last_used_at)
                          : 'Never'}
                    </td>
                    <td className="text-right space-x-2 whitespace-nowrap">
                      {isAdmin && (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          aria-label={`${grant.verified ? 'Remove approval of' : 'Approve'} ${grant.name}`}
                          onClick={() => void grants.setVerified(grant.client_id, !grant.verified)}
                        >
                          {grant.verified ? 'Remove approval' : 'Approve'}
                        </button>
                      )}
                      <button
                        type="button"
                        className="btn btn-outline btn-sm"
                        onClick={() => setPending(grant)}
                      >
                        {grant.status === 'expired' ? 'Remove' : 'Revoke'}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </section>

      <details className="card bg-base-100 border">
        <summary className="card-body cursor-pointer">
          <h2 className="card-title inline">Fallback credentials</h2>
          <span className="text-sm text-gray-500">(for apps without OAuth support)</span>
        </summary>
        <div className="px-8 pb-6 space-y-3">
          <p>
            Short-lived <code>mcp_</code> credential (TTL 8 hours) for Streamable HTTP. It is not a
            GoTrue JWT. Prefer OAuth in the client.
          </p>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => void issue()}
            disabled={busy}
          >
            Issue MCP credential
          </button>
          {error && (
            <div className="alert alert-error" role="alert">
              {error}
            </div>
          )}
          {secret && (
            <div className="alert alert-success flex-col items-start">
              <label htmlFor="mcp-secret" className="font-semibold">
                MCP credential (shown once)
              </label>
              <input
                id="mcp-secret"
                className="input input-bordered w-full"
                readOnly
                value={secret}
              />
              <button type="button" className="btn btn-sm" onClick={() => void copyText(secret)}>
                Copy
              </button>
            </div>
          )}
          <ul className="space-y-2">
            {listed.map((row) => {
              const status = credentialStatus(row);
              return (
                <li
                  key={row.id}
                  className="border rounded p-3 flex flex-col sm:flex-row gap-2 justify-between"
                >
                  <div>
                    <span className={`badge ${BADGE[status]}`}>{status}</span>
                    <div>Created {formatDate(row.createdAt)}</div>
                    <div>Expires {formatDate(row.expiresAt)}</div>
                  </div>
                  {status === 'active' && (
                    <button
                      type="button"
                      className="btn btn-outline btn-sm"
                      disabled={busy}
                      onClick={() => void revoke(row.id)}
                    >
                      Revoke
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
        </div>
      </details>

      {pending && (
        <ConfirmRevoke
          grant={pending}
          onCancel={() => setPending(null)}
          onConfirm={() => void confirm()}
        />
      )}
    </div>
  );
}
