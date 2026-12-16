import { useCallback, useEffect, useState } from 'react';
import { getApiUrl } from '@/config/api.config';
import { getAuthHeaders } from '@/infrastructure/utilities.auth';

export type ListedCredential = {
  id: string;
  audience: string;
  createdAt: string;
  expiresAt: string;
  revokedAt: string | null;
  expired: boolean;
};

export const LIST_FAILED = 'Could not list credentials.';
export const ISSUE_FAILED =
  'Issue failed. Current GoTrue role may be missing writer or administrator.';
export const REVOKE_FAILED = 'Could not revoke the credential. It is still active.';

async function authorizedFetch(path: string, init?: RequestInit): Promise<Response> {
  const headers = (await getAuthHeaders()) as Record<string, string>;
  return fetch(getApiUrl(path), { ...init, headers });
}

/**
 * Fallback `mcp_` credentials of the signed-in user: list, issue, revoke. Non-OK
 * responses and network failures both surface as `error`.
 */
export function useMcpCredentials(enabled: boolean) {
  const [listed, setListed] = useState<ListedCredential[]>([]);
  const [secret, setSecret] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async (): Promise<boolean> => {
    try {
      const res = await authorizedFetch('/mcp/credentials');
      if (!res.ok) {
        setError(LIST_FAILED);
        return false;
      }
      setListed(await res.json());
      return true;
    } catch {
      setError(LIST_FAILED);
      return false;
    }
  }, []);

  useEffect(() => {
    if (enabled) {
      void load();
    }
  }, [enabled, load]);

  const issue = async () => {
    setBusy(true);
    setError(null);
    setSecret(null);
    try {
      const res = await authorizedFetch('/mcp/credentials', { method: 'POST' });
      if (!res.ok) {
        setError(ISSUE_FAILED);
        return;
      }
      const body = await res.json();
      setSecret(body.credential);
      await load();
    } catch {
      setError(ISSUE_FAILED);
    } finally {
      setBusy(false);
    }
  };

  const revoke = async (id: string) => {
    setBusy(true);
    setError(null);
    try {
      const res = await authorizedFetch(`/mcp/credentials/${id}/revoke`, { method: 'POST' });
      if (!res.ok) {
        setError(REVOKE_FAILED);
        return;
      }
      await load();
    } catch {
      setError(REVOKE_FAILED);
    } finally {
      setBusy(false);
    }
  };

  /** Forget the one-time value ("I've copied it"); it cannot be shown again. */
  const dismiss = () => setSecret(null);

  return { listed, secret, error, busy, issue, revoke, dismiss };
}
