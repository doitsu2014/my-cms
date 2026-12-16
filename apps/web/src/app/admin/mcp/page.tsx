import { Link, Navigate } from 'react-router-dom';
import { useAuth } from '@/auth/AuthContext';
import { UserRoleEnum } from '@/domains/user';
import { getApiUrl } from '@/config/api.config';

async function copyText(text: string) {
  await navigator.clipboard.writeText(text);
}

export default function AdminMcpConnectPage() {
  const { authenticated, loading, userInfo } = useAuth();
  const roles = userInfo?.roles ?? [];
  const allowed =
    roles.includes(UserRoleEnum.Writer) || roles.includes(UserRoleEnum.Administrator);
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
        Insufficient current role. Writer or administrator is required to connect MCP apps.
      </div>
    );
  }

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
            <li>
              Done. The app appears under <strong>Connected apps</strong> on the{' '}
              <Link to="/admin/authorization" className="link">
                Authorization
              </Link>{' '}
              page.
            </li>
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
              fallback credential from the{' '}
              <Link to="/admin/authorization" className="link">
                Authorization
              </Link>{' '}
              page).
            </p>
          </details>
        </div>
      </section>
    </div>
  );
}
