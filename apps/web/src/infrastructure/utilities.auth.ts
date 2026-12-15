import { getCmsAccessToken, refresh } from "../auth/admin-oauth";

/** Headers carry the in-memory CMS access token (D7), never a GoTrue token. */
export async function getAuthorizationHeader(): Promise<{
  Authorization: string;
} | null> {
  const token = getCmsAccessToken();
  if (!token) return null;
  return { Authorization: `Bearer ${token}` };
}

export const getAuthHeaders = async () => {
  const token = getCmsAccessToken();
  if (!token) {
    console.warn("No authentication token available");
    return { "Content-Type": "application/json" };
  }
  return {
    Authorization: `Bearer ${token}`,
    "Content-Type": "application/json",
  };
};

export const buildHeader = async (
  includeAuthorizedToken: boolean = true,
  isContentTypeJson: boolean = true
) => {
  const header: Record<string, string> = {};

  if (includeAuthorizedToken) {
    const token = getCmsAccessToken();
    if (token) {
      header["Authorization"] = `Bearer ${token}`;
    }
  }

  if (isContentTypeJson) {
    header["Content-Type"] = "application/json";
  }

  return header;
};

export const isAuthenticated = async (): Promise<boolean> => !!getCmsAccessToken();

export const getToken = async (): Promise<string | undefined> => getCmsAccessToken() ?? undefined;

export const refreshToken = async (): Promise<boolean> => refresh();
