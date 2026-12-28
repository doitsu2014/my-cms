import { describe, expect, it } from 'vitest';
import {
  AiApiError,
  aiErrorBodySchema,
  aiModelsResponseSchema,
  aiSettingsFormSchema,
  aiSettingsSchema,
  aiSuggestionResponseSchema,
  isAiErrorCode,
  settingsToFormValues,
  AI_PROVIDER_DEFAULT_ENDPOINTS,
  AI_PROVIDER_OPTIONS,
} from './ai';

describe('AI settings schemas', () => {
  it('parses settings metadata and rejects credential fields or missing fields', () => {
    const parsed = aiSettingsSchema.parse({
      provider: 'openai',
      endpointUrl: 'https://api.openai.com/v1',
      model: 'gpt-5',
      hasCredential: true,
      credentialKeyId: 'ai-key-1',
      credentialUpdatedAt: '2026-12-28T00:00:00Z',
      keyStorageAvailable: true,
    });
    expect(parsed.provider).toBe('openai');
    expect(settingsToFormValues(parsed)).toEqual({
      provider: 'openai',
      endpointUrl: 'https://api.openai.com/v1',
      model: 'gpt-5',
      apiKey: '',
    });
    expect(
      aiSettingsSchema.safeParse({
        provider: 'openai',
        endpointUrl: 'https://api.openai.com/v1',
        model: '',
        hasCredential: false,
        credentialKeyId: null,
        credentialUpdatedAt: null,
        keyStorageAvailable: false,
        apiKey: 'must-not-be-accepted',
      }).success,
    ).toBe(false);
  });

  it('validates provider, endpoint, model characters and API key length in the form schema', () => {
    const valid = aiSettingsFormSchema.safeParse({
      provider: 'anthropic',
      endpointUrl: 'https://api.anthropic.com',
      model: 'claude-sonnet-4-5@2025',
      apiKey: '',
    });
    expect(valid.success).toBe(true);
    expect(aiSettingsFormSchema.safeParse({
      provider: 'other',
      endpointUrl: 'https://api.anthropic.com',
      model: '',
      apiKey: '',
    }).success).toBe(false);
    for (const endpointUrl of ['', 'not-a-url', 'ftp://api.example.com', 'https://user:pw@api.example.com', 'https://api.example.com/v1?x=1', 'https://api.example.com/v1#x']) {
      expect(
        aiSettingsFormSchema.safeParse({ provider: 'openai', endpointUrl, model: '', apiKey: '' }).success,
        endpointUrl,
      ).toBe(false);
    }
    expect(
      aiSettingsFormSchema.safeParse({ provider: 'openai', endpointUrl: 'https://api.openai.com/v1', model: 'bad model', apiKey: '' }).success,
    ).toBe(false);
    expect(
      aiSettingsFormSchema.safeParse({ provider: 'openai', endpointUrl: 'https://api.openai.com/v1', model: '', apiKey: 'k'.repeat(4097) }).success,
    ).toBe(false);
  });

  it('exposes provider labels and default endpoints', () => {
    expect(AI_PROVIDER_OPTIONS.map((option) => option.label)).toEqual(['OpenAI API', 'Anthropic API']);
    expect(AI_PROVIDER_DEFAULT_ENDPOINTS).toEqual({
      openai: 'https://api.openai.com/v1',
      anthropic: 'https://api.anthropic.com',
    });
  });
});

describe('AI response and error schemas', () => {
  it('parses models and suggestion responses strictly', () => {
    expect(aiModelsResponseSchema.parse({ models: ['gpt-5', 'claude'] })).toEqual({ models: ['gpt-5', 'claude'] });
    expect(aiModelsResponseSchema.safeParse({ models: [], extra: true }).success).toBe(false);
    expect(aiSuggestionResponseSchema.parse({ suggestion: 'One sentence.' })).toEqual({ suggestion: 'One sentence.' });
    expect(aiSuggestionResponseSchema.safeParse({ suggestion: 1 }).success).toBe(false);
  });

  it('parses error codes and retry seconds and identifies known codes', () => {
    const body = aiErrorBodySchema.parse({
      errorCode: 'AI_RATE_LIMITED',
      message: 'Too many AI suggestion requests. Try again in 12 seconds.',
      retryAfterSeconds: 12,
    });
    expect(body.retryAfterSeconds).toBe(12);
    expect(isAiErrorCode('AI_RATE_LIMITED')).toBe(true);
    expect(isAiErrorCode('SOMETHING_ELSE')).toBe(false);
  });

  it('AiApiError keeps status, code, message and retry seconds', () => {
    const error = new AiApiError(429, 'AI_RATE_LIMITED', 'Wait 12 seconds', 12);
    expect(error).toBeInstanceOf(Error);
    expect([error.status, error.code, error.message, error.retryAfterSeconds]).toEqual([
      429,
      'AI_RATE_LIMITED',
      'Wait 12 seconds',
      12,
    ]);
  });
});
