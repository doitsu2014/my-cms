import { beforeEach, describe, expect, it, vi } from 'vitest';

const api = vi.hoisted(() => ({
  fetch: vi.fn<(url: string, token: string | null, options?: RequestInit) => Promise<Response>>(),
}));

vi.mock('@/config/api.config', () => ({
  getApiUrl: (path: string) => path,
  authenticatedFetch: api.fetch,
}));

import { AiApiError } from '@/domains/ai';
import {
  fetchAiModels,
  getAiSettings,
  requestAiSuggestion,
  saveAiSettings,
} from './ai-client';

const settings = {
  provider: 'openai',
  endpointUrl: 'https://api.openai.com/v1',
  model: 'gpt-5',
  hasCredential: true,
  credentialKeyId: 'ai-key-1',
  credentialUpdatedAt: '2026-12-28T00:00:00Z',
  keyStorageAvailable: true,
};

beforeEach(() => {
  api.fetch.mockReset();
  localStorage.clear();
  sessionStorage.clear();
});

describe('AI client', () => {
  it('loads settings with the bearer token and never touches browser storage', async () => {
    api.fetch.mockResolvedValue(new Response(JSON.stringify(settings)));
    const result = await getAiSettings('token-1');
    expect(result).toEqual(settings);
    expect(api.fetch).toHaveBeenCalledWith('/ai/settings', 'token-1', { cache: 'no-store' });
    expect(localStorage.length).toBe(0);
    expect(sessionStorage.length).toBe(0);
  });

  it('saves settings as JSON and parses metadata without any key material', async () => {
    api.fetch.mockResolvedValue(new Response(JSON.stringify(settings)));
    const result = await saveAiSettings('token-1', {
      provider: 'openai',
      endpointUrl: 'https://api.openai.com/v1',
      model: 'gpt-5',
      apiKey: 'sk-write-only',
    });
    expect(result).toEqual(settings);
    const [url, token, options] = api.fetch.mock.calls[0];
    expect(url).toBe('/ai/settings');
    expect(token).toBe('token-1');
    expect(options?.method).toBe('PUT');
    expect(options?.headers).toEqual({ 'Content-Type': 'application/json' });
    const body = JSON.parse(String(options?.body));
    expect(body).toEqual({
      provider: 'openai',
      endpointUrl: 'https://api.openai.com/v1',
      model: 'gpt-5',
      apiKey: 'sk-write-only',
    });
    expect(String(options?.body)).not.toMatch(/localStorage|sessionStorage/);
    expect(localStorage.length).toBe(0);
    expect(sessionStorage.length).toBe(0);
  });

  it('fetches models from the server-side endpoint', async () => {
    api.fetch.mockResolvedValue(new Response(JSON.stringify({ models: ['gpt-4o', 'gpt-5'] })));
    await expect(fetchAiModels('token-1')).resolves.toEqual({ models: ['gpt-4o', 'gpt-5'] });
    expect(api.fetch).toHaveBeenCalledWith('/ai/models', 'token-1', { cache: 'no-store' });
  });

  it('requests a suggestion with consent, JSON body and AbortSignal', async () => {
    api.fetch.mockResolvedValue(new Response(JSON.stringify({ suggestion: 'One sentence.' })));
    const controller = new AbortController();
    const request = {
      field: 'article_body' as const,
      contextBefore: 'before',
      contextAfter: 'after',
      draftConsent: true,
    };
    await expect(requestAiSuggestion('token-1', request, controller.signal)).resolves.toEqual({
      suggestion: 'One sentence.',
    });
    const [url, token, options] = api.fetch.mock.calls[0];
    expect(url).toBe('/ai/suggestions');
    expect(token).toBe('token-1');
    expect(options?.method).toBe('POST');
    expect(options?.signal).toBe(controller.signal);
    expect(options?.headers).toEqual({ 'Content-Type': 'application/json' });
    expect(JSON.parse(String(options?.body))).toEqual(request);
  });

  it('throws typed errors for consent, validation, rate limit and auth failures', async () => {
    api.fetch.mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          errorCode: 'DRAFT_CONSENT_REQUIRED',
          message: 'Explicit consent is required before sending draft text to the AI provider.',
        }),
        { status: 403 },
      ),
    );
    await expect(requestAiSuggestion('t', { field: 'article_body', contextBefore: 'a', contextAfter: '', draftConsent: false })).rejects.toMatchObject({
      status: 403,
      code: 'DRAFT_CONSENT_REQUIRED',
      message: 'Explicit consent is required before sending draft text to the AI provider.',
    });

    api.fetch.mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          errorCode: 'AI_RATE_LIMITED',
          message: 'Too many AI suggestion requests. Try again in 23 seconds.',
          retryAfterSeconds: 23,
        }),
        { status: 429 },
      ),
    );
    const error = await requestAiSuggestion('t', { field: 'article_body', contextBefore: 'a', contextAfter: '', draftConsent: true }).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(AiApiError);
    expect(error).toMatchObject({
      status: 429,
      code: 'AI_RATE_LIMITED',
      retryAfterSeconds: 23,
      message: 'Too many AI suggestion requests. Try again in 23 seconds.',
    });

    api.fetch.mockResolvedValueOnce(new Response(JSON.stringify({ errorCode: 'AI_VALIDATION_ERROR', message: 'invalid' }), { status: 400 }));
    await expect(saveAiSettings('t', { provider: 'openai', endpointUrl: 'bad' })).rejects.toMatchObject({
      status: 400,
      code: 'AI_VALIDATION_ERROR',
      message: 'invalid',
    });
  });

  it('falls back to safe errors for malformed error or success bodies', async () => {
    api.fetch.mockResolvedValueOnce(new Response('<html>upstream failure</html>', { status: 502 }));
    await expect(getAiSettings('t')).rejects.toMatchObject({
      status: 502,
      code: undefined,
      message: 'AI request failed (HTTP 502)',
    });

    api.fetch.mockResolvedValueOnce(new Response(JSON.stringify({ unexpected: true })));
    await expect(getAiSettings('t')).rejects.toMatchObject({
      status: 200,
      message: 'Unexpected AI response.',
    });
  });

  it('parses 401 and 403 error bodies into typed failures', async () => {
    api.fetch.mockResolvedValueOnce(
      new Response(JSON.stringify({ errorCode: 'NOT_A_KNOWN_CODE', message: 'Unauthorized' }), { status: 401 }),
    );
    await expect(fetchAiModels('t')).rejects.toMatchObject({
      status: 401,
      code: undefined,
      message: 'Unauthorized',
    });

    api.fetch.mockResolvedValueOnce(
      new Response(
        JSON.stringify({ errorCode: 'DRAFT_CONSENT_REQUIRED', message: 'Explicit consent is required.' }),
        { status: 403 },
      ),
    );
    await expect(
      requestAiSuggestion('t', {
        field: 'translation_body',
        contextBefore: 'a',
        contextAfter: '',
        draftConsent: true,
      }),
    ).rejects.toMatchObject({
      status: 403,
      code: 'DRAFT_CONSENT_REQUIRED',
      message: 'Explicit consent is required.',
    });
  });
});
