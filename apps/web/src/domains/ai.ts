import { z } from 'zod';

/** Pure AI types, validation schemas and safe error shape. No React or network calls. */

export const AI_PROVIDERS = ['openai', 'anthropic'] as const;
export const aiProviderSchema = z.enum(AI_PROVIDERS);
export type AiProvider = z.infer<typeof aiProviderSchema>;

export const AI_PROVIDER_OPTIONS: ReadonlyArray<{ value: AiProvider; label: string }> = [
  { value: 'openai', label: 'OpenAI API' },
  { value: 'anthropic', label: 'Anthropic API' },
];

export const AI_PROVIDER_DEFAULT_ENDPOINTS: Record<AiProvider, string> = {
  openai: 'https://api.openai.com/v1',
  anthropic: 'https://api.anthropic.com',
};

export const AI_ERROR_CODES = [
  'AI_NOT_CONFIGURED',
  'AI_KEY_UNAVAILABLE',
  'AI_CREDENTIAL_UNREADABLE',
  'DRAFT_CONSENT_REQUIRED',
  'AI_RATE_LIMITED',
  'AI_PROVIDER_ERROR',
  'AI_VALIDATION_ERROR',
] as const;
export type AiErrorCode = (typeof AI_ERROR_CODES)[number];

export const isAiErrorCode = (value: string): value is AiErrorCode =>
  (AI_ERROR_CODES as readonly string[]).includes(value);

export const AI_MODEL_MAX_LENGTH = 128;
export const AI_API_KEY_MAX_LENGTH = 4096;
const MODEL_CHARACTERS = /^[A-Za-z0-9._:/@-]+$/;

const isValidEndpointUrl = (value: string): boolean => {
  try {
    const url = new URL(value);
    return (
      (url.protocol === 'http:' || url.protocol === 'https:') &&
      url.username === '' &&
      url.password === '' &&
      url.search === '' &&
      url.hash === ''
    );
  } catch {
    return false;
  }
};

export const aiSettingsFormSchema = z.object({
  provider: aiProviderSchema,
  endpointUrl: z
    .string()
    .trim()
    .min(1, 'Endpoint URL is required')
    .max(2048, 'Endpoint URL is too long')
    .refine(isValidEndpointUrl, 'Enter a valid http(s) endpoint URL without credentials, query or fragment'),
  model: z
    .string()
    .trim()
    .max(AI_MODEL_MAX_LENGTH, 'Model must be at most 128 characters')
    .refine((value) => value === '' || MODEL_CHARACTERS.test(value), 'Model contains invalid characters'),
  apiKey: z.string().max(AI_API_KEY_MAX_LENGTH, 'API key is too long'),
});

export type AiSettingsFormValues = z.infer<typeof aiSettingsFormSchema>;
export type AiSettingsFormInput = z.input<typeof aiSettingsFormSchema>;

export const aiSettingsSchema = z
  .object({
    provider: aiProviderSchema,
    endpointUrl: z.string(),
    model: z.string(),
    hasCredential: z.boolean(),
    credentialKeyId: z.string().nullable(),
    credentialUpdatedAt: z.string().nullable(),
    keyStorageAvailable: z.boolean(),
  })
  .strict();
export type AiSettings = z.infer<typeof aiSettingsSchema>;

export interface AiSettingsUpdate {
  provider: AiProvider;
  endpointUrl: string;
  model?: string;
  apiKey?: string;
}

export const aiModelsResponseSchema = z.object({ models: z.array(z.string()) }).strict();
export type AiModelsResponse = z.infer<typeof aiModelsResponseSchema>;

export const suggestionFieldSchema = z.enum(['article_body', 'translation_body']);
export type SuggestionField = z.infer<typeof suggestionFieldSchema>;
export type AiSuggestionRequest = {
  field: SuggestionField;
  contextBefore: string;
  contextAfter: string;
  draftConsent: boolean;
};

export const aiSuggestionResponseSchema = z.object({ suggestion: z.string() }).strict();
export type AiSuggestionResponse = z.infer<typeof aiSuggestionResponseSchema>;

export const aiErrorBodySchema = z.object({
  errorCode: z.string(),
  message: z.string(),
  retryAfterSeconds: z.number().int().positive().optional(),
});
export type AiErrorBody = z.infer<typeof aiErrorBodySchema>;

/** Safe typed failure from an AI endpoint; never carries key material or raw upstream bodies. */
export class AiApiError extends Error {
  constructor(
    public readonly status: number,
    public readonly code: AiErrorCode | undefined,
    message = `AI request failed (HTTP ${status})`,
    public readonly retryAfterSeconds?: number,
  ) {
    super(message);
    this.name = 'AiApiError';
  }
}

export const settingsToFormValues = (settings: AiSettings): AiSettingsFormValues => ({
  provider: settings.provider,
  endpointUrl: settings.endpointUrl,
  model: settings.model,
  apiKey: '',
});
