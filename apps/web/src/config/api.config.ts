/**
 * API Configuration
 *
 * This file centralizes all API endpoint configurations using runtime config.
 * All API calls should use these helper functions instead of hardcoded URLs.
 */

import { config } from './runtime-config';
import { cmsFetch } from '@/auth/admin-oauth';

/**
 * Get the REST API base URL from runtime config
 * Falls back to relative path if not configured
 */
export const getRestApiBaseUrl = (): string => {
  return config().restApiUrl || '';
};

/**
 * Get the GraphQL API URL from runtime config
 */
export const getGraphQLApiUrl = (): string => {
  return config().graphqlApiUrl || 'http://localhost:8989/posts/graphql/mutable';
};

/**
 * Get the Media Upload API URL from runtime config
 *
 * The backend's media upload route is `POST /media` (see
 * apps/api/src/bin/my-cms-api.rs → protected_router()). The frontend
 * submits a multipart/form-data POST with a field named `file` or `image`.
 *
 *   - Mode A (subdomain):  return `${restApiUrl}/media`
 *   - Mode B (single-domain, no restApiUrl): return `/media`
 *
 * (Note: do NOT return `/media/images` — that's the GET read route, not
 * the POST create route. Earlier versions of this helper used
 * `baseUrl + '/media/images'`, which silently 405'd on upload for anyone
 * who deployed without explicitly setting `mediaUploadApiUrl`.)
 */
export const getMediaUploadApiUrl = (): string => {
  const baseUrl = getRestApiBaseUrl();
  if (config().mediaUploadApiUrl) {
    return config().mediaUploadApiUrl!;
  }
  return baseUrl ? `${baseUrl.replace(/\/$/, '')}/media` : '/media';
};

/**
 * Helper function to construct full API URL
 * @param path - API endpoint path (e.g., '/admin/blogs' or 'admin/blogs')
 * @returns Full API URL
 */
export const getApiUrl = (path: string): string => {
  const baseUrl = getRestApiBaseUrl();
  const cleanPath = path.startsWith('/') ? path : `/${path}`;

  // If baseUrl is empty, return the path as-is (relative)
  if (!baseUrl) {
    return `/api${cleanPath}`;
  }

  // Remove trailing slash from baseUrl and ensure path starts with /
  return `${baseUrl.replace(/\/$/, '')}${cleanPath}`;
};

/**
 * Get the URL for a backup endpoint (IF-01..IF-04, IF-11 under `/backup`)
 * @param path - path below `/backup`, for example `/jobs` or `/jobs/{id}?limit=20`
 */
export const getBackupApiUrl = (path: string): string => {
  const cleanPath = path.startsWith('/') ? path : `/${path}`;
  // Dev only: PUBLIC_BACKUP_API_URL="" calls /backup same-origin so the rsbuild dev proxy reaches the API
  // (the API's backup routes have no CORS by design). Unset elsewhere, so production URLs are unchanged.
  if (import.meta.env.PUBLIC_BACKUP_API_URL === '') return `/backup${cleanPath}`;
  return getApiUrl(`/backup${cleanPath}`);
};

/**
 * Create headers with authentication token
 * @param token - JWT access token
 * @param additionalHeaders - Additional headers to include
 * @returns Headers object with Authorization
 */
export const createAuthHeaders = (
  token: string | null,
  additionalHeaders?: HeadersInit
): HeadersInit => {
  const headers: Record<string, string> = {
    ...(additionalHeaders as Record<string, string>),
  };

  if (token) {
    headers['Authorization'] = `Bearer ${token}`;
  }

  return headers;
};

/**
 * Authenticated fetch wrapper
 * Automatically includes Authorization header with Bearer token
 * Token auto-refresh is handled by Supabase client internally
 *
 * @param url - API endpoint URL
 * @param token - JWT access token
 * @param options - Fetch options (method, body, headers, etc.)
 * @returns Promise<Response>
 *
 * @example
 * const response = await authenticatedFetch(
 *   getApiUrl('/posts?categoryType=Blog'),
 *   token,
 *   { method: 'GET' }
 * );
 */
export const authenticatedFetch = async (
  url: string,
  token: string | null,
  options?: RequestInit
): Promise<Response> => {
  const headers = createAuthHeaders(token, options?.headers);

  return cmsFetch(url, {
    ...options,
    headers,
  });
};

/**
 * Get the Media Image URL from a path
 * @param path - The image path returned from upload API
 * @returns Full URL to access the image via imgproxy
 */
export const getMediaImageUrl = (path: string): string => {
  const baseUrl = getRestApiBaseUrl();
  const cleanPath = path.startsWith('/') ? path.slice(1) : path;
  return baseUrl ? `${baseUrl.replace(/\/$/, '')}/media/images/${cleanPath}` : `/media/images/${cleanPath}`;
};

/**
 * Get the URL for the bucket collection endpoint
 * (GET/POST /api/media/buckets)
 */
export const getBucketsApiUrl = (): string => getApiUrl('/media/buckets');

/**
 * Get the URL for a single bucket endpoint
 * (GET/PUT/DELETE /api/media/buckets/{name})
 */
export const getBucketApiUrl = (name: string): string =>
  getApiUrl(`/media/buckets/${encodeURIComponent(name)}`);

/**
 * Get the URL for the empty bucket endpoint
 * (POST /api/media/buckets/{name}/empty)
 */
export const getEmptyBucketApiUrl = (name: string): string =>
  getApiUrl(`/media/buckets/${encodeURIComponent(name)}/empty`);

/**
 * API Configuration object for easy access
 */
export const API_CONFIG = {
  REST_BASE: getRestApiBaseUrl(),
  GRAPHQL: getGraphQLApiUrl(),
  MEDIA_UPLOAD: getMediaUploadApiUrl(),
} as const;
