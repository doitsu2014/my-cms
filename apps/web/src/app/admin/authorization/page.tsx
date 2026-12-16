import { useEffect, useRef, useState } from 'react';
import { Link, Navigate } from 'react-router-dom';
import { BadgeCheck, Copy, Eye, EyeOff, ShieldQuestion } from 'lucide-react';
import { useAuth } from '@/auth/AuthContext';
import { UserRoleEnum } from '@/domains/user';
import { useMcpCredentials, type ListedCredential } from './use-mcp-credentials';
import { useOAuthGrants, type OAuthGrant } from './use-oauth-grants';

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

export default function AdminAuthorizationPage() {
  const { authenticated, loading, userInfo } = useAuth();
  const roles = userInfo?.roles ?? [];
  const isAdmin = roles.includes(UserRoleEnum.Administrator);
  const allowed = roles.includes(UserRoleEnum.Writer) || isAdmin;
  const { listed, secret, error, busy, issue, revoke, dismiss } = useMcpCredentials(
    authenticated && allowed,
  );
  const grants = useOAuthGrants(authenticated && allowed);
  const [pending, setPending] = useState<OAuthGrant | null>(null);
  const [showSecret, setShowSecret] = useState(false);

  if (loading) {
    return (
      <div className="p-4" aria-busy="true" aria-live="polite">
        Loading authorization…
      </div>
    );
  }

  if (!authenticated) {
    return <Navigate to="/admin/login?from=/admin/authorization" replace />;
  }

  if (!allowed) {
    return (
      <div className="alert alert-error m-4" role="alert">
        Insufficient current role. Writer or administrator is required to manage authorization.
      </div>
    );
  }

  const confirm = async () => {
    const grant = pending;
    setPending(null);
    if (grant) await grants.revoke(grant.client_id);
  };

  return (
    <div className="max-w-7xl mx-auto w-full flex flex-col gap-6">
      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold mb-1">Authorization</h1>
          <p className="text-base-content/60">Apps and credentials that can act on your CMS on your behalf.</p>
        </div>
        <Link to="/admin/mcp" className="btn btn-sm min-h-11">
          Connect an app
        </Link>
      </div>

      <section aria-labelledby="mcp-apps-heading" className="card bg-base-100 border border-base-300">
        <div className="card-body">
          <div className="flex items-center gap-2">
            <h2 id="mcp-apps-heading" className="card-title">
              Connected apps
            </h2>
            {!grants.loading && <span className="badge badge-sm badge-ghost">{grants.grants.length}</span>}
          </div>
          {grants.error && (
            <div className="alert alert-error" role="alert">
              {grants.error}
            </div>
          )}
          {grants.loading ? (
            <p aria-busy="true">Loading connected apps…</p>
          ) : grants.grants.length === 0 && !grants.error ? (
            <div className="flex flex-col items-start gap-3 py-4">
              <p className="text-base-content/60">No apps are connected yet.</p>
              <Link to="/admin/mcp" className="btn btn-sm btn-primary min-h-11">
                Connect an app
              </Link>
            </div>
          ) : (
            <ul className="divide-y divide-base-300">
              {grants.grants.map((grant) => (
                <li key={grant.client_id} className="py-4 flex flex-col md:flex-row md:items-center gap-3">
                  <div className="flex-1 min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-medium break-all">{grant.name}</span>
                      {grant.verified ? (
                        <span className="badge badge-success badge-outline badge-sm gap-1">
                          <BadgeCheck className="w-3 h-3" aria-hidden="true" />
                          verified by your admin
                        </span>
                      ) : (
                        <span className="badge badge-warning badge-outline badge-sm gap-1">
                          <ShieldQuestion className="w-3 h-3" aria-hidden="true" />
                          not verified
                        </span>
                      )}
                    </div>
                    <dl className="mt-1 flex flex-wrap gap-x-6 gap-y-1 text-sm">
                      <div className="flex gap-1">
                        <dt className="text-base-content/60">Connected</dt>
                        <dd>{grant.connected_at ? formatDate(grant.connected_at) : '—'}</dd>
                      </div>
                      <div className="flex gap-1">
                        <dt className="text-base-content/60">Last used</dt>
                        <dd>
                          {grant.status === 'expired'
                            ? 'expired'
                            : grant.last_used_at
                              ? formatDate(grant.last_used_at)
                              : 'Never'}
                        </dd>
                      </div>
                    </dl>
                  </div>
                  <div className="flex items-center justify-between gap-6 md:min-w-64">
                    {isAdmin ? (
                      <button
                        type="button"
                        className="btn btn-ghost btn-sm"
                        aria-label={`${grant.verified ? 'Remove approval of' : 'Approve'} ${grant.name}`}
                        onClick={() => void grants.setVerified(grant.client_id, !grant.verified)}
                      >
                        {grant.verified ? 'Remove approval' : 'Approve'}
                      </button>
                    ) : (
                      <span />
                    )}
                    <button
                      type="button"
                      className="btn btn-error btn-outline btn-sm"
                      onClick={() => setPending(grant)}
                    >
                      {grant.status === 'expired' ? 'Remove' : 'Revoke'}
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>

      <details className="card bg-base-100 border border-base-300">
        <summary className="card-body cursor-pointer">
          <h2 className="card-title">Fallback credentials</h2>
          <span className="text-sm text-base-content/60">For apps without OAuth support</span>
        </summary>
        <div className="px-8 pb-6 space-y-3">
          <p>
            Short-lived <code>mcp_</code> credential (TTL 8 hours) for Streamable HTTP. It is not a
            GoTrue JWT. Prefer OAuth in the client.
          </p>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => {
              setShowSecret(false);
              void issue();
            }}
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
            <div className="alert alert-warning flex-col items-start gap-2">
              <label htmlFor="mcp-secret" className="font-semibold">
                MCP credential (shown once)
              </label>
              <div className="join w-full">
                <input
                  id="mcp-secret"
                  type={showSecret ? 'text' : 'password'}
                  className="input input-bordered join-item w-full font-mono"
                  readOnly
                  value={secret}
                />
                <button
                  type="button"
                  className="btn join-item"
                  aria-label={showSecret ? 'Hide credential' : 'Show credential'}
                  onClick={() => setShowSecret((shown) => !shown)}
                >
                  {showSecret ? <EyeOff className="w-4 h-4" aria-hidden="true" /> : <Eye className="w-4 h-4" aria-hidden="true" />}
                </button>
                <button type="button" className="btn join-item gap-1" onClick={() => void navigator.clipboard.writeText(secret)}>
                  <Copy className="w-4 h-4" aria-hidden="true" />
                  Copy
                </button>
              </div>
              <p className="text-sm">{"Copy it now — you won't be able to see it again."}</p>
              <button
                type="button"
                className="btn btn-sm min-h-11"
                onClick={() => {
                  setShowSecret(false);
                  dismiss();
                }}
              >
                {"I've copied it"}
              </button>
            </div>
          )}
          {listed.length > 0 && (
            <div className="overflow-x-auto rounded-lg border border-base-300">
              <table className="table table-sm">
                <thead>
                  <tr>
                    <th>Status</th>
                    <th>Created</th>
                    <th>Expires</th>
                    <th>
                      <span className="sr-only">Actions</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {listed.map((row) => {
                    const status = credentialStatus(row);
                    return (
                      <tr key={row.id}>
                        <td>
                          <span className={`badge ${BADGE[status]}`}>{status}</span>
                        </td>
                        <td>{formatDate(row.createdAt)}</td>
                        <td>{formatDate(row.expiresAt)}</td>
                        <td className="text-right">
                          {status === 'active' && (
                            <button
                              type="button"
                              className="btn btn-error btn-outline btn-sm"
                              disabled={busy}
                              onClick={() => void revoke(row.id)}
                            >
                              Revoke
                            </button>
                          )}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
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
