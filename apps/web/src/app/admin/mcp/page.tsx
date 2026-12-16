import { useRef, useState, type KeyboardEvent } from 'react';
import { Link, Navigate } from 'react-router-dom';
import { Copy } from 'lucide-react';
import { toast } from 'sonner';
import { useAuth } from '@/auth/AuthContext';
import { UserRoleEnum } from '@/domains/user';
import { getApiUrl } from '@/config/api.config';

async function copyServerUrl(text: string) {
  try {
    if (!navigator.clipboard) throw new Error('Clipboard unavailable');
    await navigator.clipboard.writeText(text);
    toast.success('Copied');
  } catch {
    toast.error('Could not copy. Select the URL and copy it manually.');
  }
}

const GENERIC = (url: string) =>
  `Open your app's MCP / connector settings and add a remote server with this URL: ${url}`;

/**
 * Client setup snippets, all built from the real server URL. Client-specific wording only where it was
 * checked against the client's official documentation; otherwise the generic instruction.
 * Claude Code: https://docs.anthropic.com/en/docs/claude-code/mcp (claude mcp add --transport http <name> <url>).
 */
const CLIENTS: { id: string; label: string; snippet: (url: string) => string }[] = [
  { id: 'claude-desktop', label: 'Claude Desktop', snippet: GENERIC },
  { id: 'claude-code', label: 'Claude Code', snippet: (url) => `claude mcp add --transport http my-cms ${url}` },
  { id: 'cursor', label: 'Cursor', snippet: GENERIC },
  { id: 'generic', label: 'Generic', snippet: GENERIC },
];

export default function AdminMcpConnectPage() {
  const { authenticated, loading, userInfo } = useAuth();
  const roles = userInfo?.roles ?? [];
  const allowed =
    roles.includes(UserRoleEnum.Writer) || roles.includes(UserRoleEnum.Administrator);
  const serverUrl = getApiUrl('/mcp');
  const [client, setClient] = useState(0);
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([]);

  const onTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const last = CLIENTS.length - 1;
    const next =
      event.key === 'ArrowRight' ? (client + 1) % CLIENTS.length
      : event.key === 'ArrowLeft' ? (client + last) % CLIENTS.length
      : event.key === 'Home' ? 0
      : event.key === 'End' ? last
      : null;
    if (next === null) return;
    event.preventDefault();
    setClient(next);
    tabRefs.current[next]?.focus();
  };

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

  const active = CLIENTS[client];

  return (
    <div className="max-w-7xl mx-auto w-full flex flex-col gap-6">
      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold mb-1">MCP connect</h1>
          <p className="text-base-content/60">Let AI apps read and edit your CMS content on your behalf.</p>
        </div>
        <Link to="/admin/authorization" className="btn btn-sm min-h-11">
          View connected apps
        </Link>
      </div>

      <section aria-labelledby="mcp-connect-heading" className="card bg-base-100 border border-base-300 border-t-4 border-t-primary">
        <div className="card-body gap-3">
          <h2 id="mcp-connect-heading" className="card-title">
            Connect an app
          </h2>
          <label htmlFor="mcp-server-url" className="font-semibold block">
            MCP server URL
          </label>
          <div className="flex flex-col sm:flex-row gap-2 w-full">
            <input
              id="mcp-server-url"
              className="input input-bordered font-mono text-lg w-full"
              readOnly
              value={serverUrl}
            />
            <button
              type="button"
              className="btn btn-primary gap-2"
              aria-label="Copy MCP server URL"
              onClick={() => void copyServerUrl(serverUrl)}
            >
              <Copy className="w-4 h-4" aria-hidden="true" />
              Copy
            </button>
          </div>
        </div>
      </section>

      <ol className="grid grid-cols-1 lg:grid-cols-3 gap-4" aria-label="Connect steps">
        <li className="card bg-base-100 border border-base-300 card-body">
          <span className="badge badge-primary">1</span>
          Add the URL as a remote MCP server in your app.
        </li>
        <li className="card bg-base-100 border border-base-300 card-body">
          <span className="badge badge-primary">2</span>
          Your app opens a browser window: sign in and click Allow.
        </li>
        <li className="card bg-base-100 border border-base-300 card-body">
          <span className="badge badge-primary">3</span>
          <span>
            Done. The app appears under <strong>Connected apps</strong> on the{' '}
            <Link to="/admin/authorization" className="link">
              Authorization
            </Link>{' '}
            page.
          </span>
        </li>
      </ol>

      <section aria-labelledby="mcp-clients-heading" className="card bg-base-100 border border-base-300">
        <div className="card-body gap-3">
          <h2 id="mcp-clients-heading" className="card-title">
            Client setup
          </h2>
          <div role="tablist" aria-label="Client setup" className="tabs tabs-border">
            {CLIENTS.map((item, index) => (
              <button
                key={item.id}
                ref={(element) => {
                  tabRefs.current[index] = element;
                }}
                type="button"
                role="tab"
                id={`mcp-client-tab-${item.id}`}
                aria-selected={client === index}
                aria-controls="mcp-client-panel"
                tabIndex={client === index ? 0 : -1}
                className={`tab ${client === index ? 'tab-active' : ''}`}
                onClick={() => setClient(index)}
                onKeyDown={onTabKeyDown}
              >
                {item.label}
              </button>
            ))}
          </div>
          <div role="tabpanel" id="mcp-client-panel" aria-labelledby={`mcp-client-tab-${active.id}`} tabIndex={0}>
            <pre className="bg-base-200 rounded-box p-4 text-sm whitespace-pre-wrap break-all">
              <code>{active.snippet(serverUrl)}</code>
            </pre>
          </div>
          <p className="text-sm text-base-content/60">
            Snippets are illustrative. Menu names and file paths can differ between app versions.
          </p>
        </div>
      </section>

      <details className="card bg-base-100 border border-base-300 text-sm">
        <summary className="card-body cursor-pointer font-semibold">Technical details</summary>
        <div className="px-8 pb-6">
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
        </div>
      </details>
    </div>
  );
}
