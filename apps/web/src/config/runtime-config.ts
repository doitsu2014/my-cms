/**
 * Runtime Configuration
 *
 * This module provides runtime configuration that can be injected at container startup.
 * The config is loaded from window.__APP_CONFIG__ which is populated by /config.js
 *
 * For development: Uses import.meta.env values (build-time)
 * For production: Uses injected JSON config (runtime)
 */

export interface AppConfig {
  supabaseUrl: string;
  supabaseAnonKey: string;

  // Backend API Configuration
  graphqlApiUrl: string;
  graphqlCacheApiUrl?: string;
  restApiUrl: string;
  mediaUploadApiUrl?: string;
  /** CMS OAuth server origin for the MCP sign-in handoff; defaults to `restApiUrl`. */
  oauthIssuerUrl?: string;
}

declare global {
  interface Window {
    __APP_CONFIG__?: AppConfig;
  }
}

/**
 * Get runtime configuration
 * Priority: window.__APP_CONFIG__ > import.meta.env > defaults
 */
export const getConfig = (): AppConfig => {
  // If runtime config is injected (production), use it
  if (window.__APP_CONFIG__) {
    return window.__APP_CONFIG__;
  }

  // Fall back to build-time env vars (development)
  return {
    supabaseUrl: import.meta.env.PUBLIC_SUPABASE_URL || 'http://localhost:8001',
    supabaseAnonKey: import.meta.env.PUBLIC_SUPABASE_ANON_KEY || '',
    graphqlApiUrl: import.meta.env.PUBLIC_GRAPHQL_API_URL || 'http://localhost:8989/posts/graphql/mutable',
    graphqlCacheApiUrl: import.meta.env.PUBLIC_GRAPHQL_CACHE_API_URL,
    restApiUrl: import.meta.env.PUBLIC_REST_API_URL || '',
    mediaUploadApiUrl: import.meta.env.PUBLIC_MEDIA_UPLOAD_API_URL,
    oauthIssuerUrl: import.meta.env.PUBLIC_OAUTH_ISSUER_URL,
  };
};

// Export a singleton config instance
let configInstance: AppConfig | null = null;

export const config = (): AppConfig => {
  if (!configInstance) {
    configInstance = getConfig();
  }
  return configInstance;
};
