// Types for head-assets.mjs (server-only module, imported by the TypeScript tests).
export interface HeadAsset {
  id: string;
  label: string;
  html: string;
  sortOrder: number;
  updatedAt: string;
}

export interface HeadAssetLogger {
  info?: (event: string, fields: Record<string, unknown>) => void;
  warn?: (event: string, fields: Record<string, unknown>) => void;
}

export interface HeadAssetClientOptions {
  endpoint?: string;
  fetchImpl?: (input: string, init?: RequestInit) => Promise<Response>;
  now?: () => number;
  logger?: HeadAssetLogger;
}

export function createHeadAssetClient(options?: HeadAssetClientOptions): {
  getAssets(): Promise<HeadAsset[]>;
};

export const headAssetCacheLimits: { freshMs: number; staleMs: number; requestTimeoutMs: number };
