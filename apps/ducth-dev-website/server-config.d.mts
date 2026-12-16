// Types for server-config.mjs (server-only module, imported by the TypeScript tests).
/** Validate a required server-only endpoint without exposing its value. */
export function requiredServerUrl(name: string, raw: string | undefined): string;
