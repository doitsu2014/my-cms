import type { z } from 'zod';
import { authenticatedFetch, getApiUrl } from '@/config/api.config';
import {
  AiApiError,
  aiErrorBodySchema,
  aiModelsResponseSchema,
  aiSettingsSchema,
  aiSuggestionResponseSchema,
  isAiErrorCode,
  type AiModelsResponse,
  type AiSettings,
  type AiSettingsUpdate,
  type AiSuggestionRequest,
  type AiSuggestionResponse,
} from '@/domains/ai';

/** HTTP adapter for the server-side AI endpoints. The browser never receives the provider key. */

async function errorFromResponse(response: Response): Promise<AiApiError> {
  let body: unknown;
  try {
    body = await response.json();
  } catch {
    return new AiApiError(response.status, undefined);
  }
  const parsed = aiErrorBodySchema.safeParse(body);
  if (!parsed.success) return new AiApiError(response.status, undefined);
  const { errorCode, message, retryAfterSeconds } = parsed.data;
  return new AiApiError(
    response.status,
    isAiErrorCode(errorCode) ? errorCode : undefined,
    message,
    retryAfterSeconds,
  );
}

async function parseResponse<T>(response: Response, schema: z.ZodType<T>): Promise<T> {
  if (!response.ok) throw await errorFromResponse(response);
  let body: unknown;
  try {
    body = await response.json();
  } catch {
    throw new AiApiError(response.status, undefined, 'Unexpected AI response.');
  }
  const parsed = schema.safeParse(body);
  if (!parsed.success) {
    throw new AiApiError(response.status, undefined, 'Unexpected AI response.');
  }
  return parsed.data;
}

export async function getAiSettings(token: string | null): Promise<AiSettings> {
  const response = await authenticatedFetch(getApiUrl('/ai/settings'), token, { cache: 'no-store' });
  return parseResponse(response, aiSettingsSchema);
}

export async function saveAiSettings(
  token: string | null,
  values: AiSettingsUpdate,
): Promise<AiSettings> {
  const response = await authenticatedFetch(getApiUrl('/ai/settings'), token, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(values),
  });
  return parseResponse(response, aiSettingsSchema);
}

export async function fetchAiModels(token: string | null): Promise<AiModelsResponse> {
  const response = await authenticatedFetch(getApiUrl('/ai/models'), token, { cache: 'no-store' });
  return parseResponse(response, aiModelsResponseSchema);
}

export async function requestAiSuggestion(
  token: string | null,
  request: AiSuggestionRequest,
  signal?: AbortSignal,
): Promise<AiSuggestionResponse> {
  const response = await authenticatedFetch(getApiUrl('/ai/suggestions'), token, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(request),
    signal,
  });
  return parseResponse(response, aiSuggestionResponseSchema);
}
