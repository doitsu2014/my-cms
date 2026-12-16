import { useCallback, useEffect, useState } from 'react';
import { getApiUrl } from '@/config/api.config';
import { getAuthHeaders } from '@/infrastructure/utilities.auth';

export type OAuthGrant = {
  client_id: string;
  name: string;
  connected_at: string | null;
  last_used_at: string | null;
  status: 'active' | 'expired';
  /** Approved by an administrator: the consent page shows "verified by your admin". */
  verified: boolean;
};

export const GRANTS_LIST_FAILED = 'Could not load connected apps.';
export const GRANT_REVOKE_FAILED = 'Could not revoke access. The app is still connected.';
export const GRANT_VERIFY_FAILED = 'Could not change the approval. Try again.';

async function authorizedFetch(path: string, init?: RequestInit): Promise<Response> {
  const headers = (await getAuthHeaders()) as Record<string, string>;
  return fetch(getApiUrl(path), { ...init, headers });
}

/** The signed-in user's connected OAuth apps (`/oauth/grants`): list, revoke and, for
 * administrators, approve (`/oauth/clients/{id}/verified`). */
export function useOAuthGrants(enabled: boolean) {
  const [grants, setGrants] = useState<OAuthGrant[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const res = await authorizedFetch('/oauth/grants');
      if (!res.ok) {
        setError(GRANTS_LIST_FAILED);
        return;
      }
      setGrants(await res.json());
      setError(null);
    } catch {
      setError(GRANTS_LIST_FAILED);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (enabled) void load();
  }, [enabled, load]);

  const revoke = async (clientId: string) => {
    try {
      const res = await authorizedFetch(`/oauth/grants/${encodeURIComponent(clientId)}`, {
        method: 'DELETE',
      });
      if (!res.ok && res.status !== 404) {
        setError(GRANT_REVOKE_FAILED);
        return;
      }
      await load();
    } catch {
      setError(GRANT_REVOKE_FAILED);
    }
  };

  const setVerified = async (clientId: string, verified: boolean) => {
    try {
      const res = await authorizedFetch(
        `/oauth/clients/${encodeURIComponent(clientId)}/verified`,
        { method: verified ? 'PUT' : 'DELETE' },
      );
      if (!res.ok) {
        setError(GRANT_VERIFY_FAILED);
        return;
      }
      await load();
    } catch {
      setError(GRANT_VERIFY_FAILED);
    }
  };

  return { grants, loading, error, revoke, setVerified };
}
