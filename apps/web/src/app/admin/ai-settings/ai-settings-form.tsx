import { zodResolver } from '@hookform/resolvers/zod';
import { useCallback, useEffect, useState } from 'react';
import { useForm } from 'react-hook-form';
import { useAuth } from '@/auth/AuthContext';
import {
  AiApiError,
  AI_PROVIDER_DEFAULT_ENDPOINTS,
  AI_PROVIDER_OPTIONS,
  aiSettingsFormSchema,
  settingsToFormValues,
  type AiProvider,
  type AiSettings,
  type AiSettingsFormInput,
  type AiSettingsFormValues,
  type AiSettingsUpdate,
} from '@/domains/ai';
import { fetchAiModels, getAiSettings, saveAiSettings } from '@/infrastructure/ai/ai-client';

const DEFAULT_VALUES: AiSettingsFormInput = {
  provider: 'openai',
  endpointUrl: AI_PROVIDER_DEFAULT_ENDPOINTS.openai,
  model: '',
  apiKey: '',
};

export default function AiSettingsForm() {
  const { token } = useAuth();
  const [settings, setSettings] = useState<AiSettings | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [successMessage, setSuccessMessage] = useState<string | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [models, setModels] = useState<string[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const [modelError, setModelError] = useState<string | null>(null);

  const {
    register,
    reset,
    watch,
    handleSubmit,
    formState: { errors, isSubmitting },
  } = useForm<AiSettingsFormInput, unknown, AiSettingsFormValues>({
    resolver: zodResolver(aiSettingsFormSchema),
    defaultValues: DEFAULT_VALUES,
  });

  const selectedProvider = watch('provider') === 'anthropic' ? 'anthropic' : 'openai';
  const providerLabel =
    AI_PROVIDER_OPTIONS.find((option) => option.value === selectedProvider)?.label ?? 'OpenAI API';
  const isBusy = loading || isSubmitting || isFetchingModels;

  const load = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const loaded = await getAiSettings(token);
      setSettings(loaded);
      reset(settingsToFormValues(loaded));
    } catch (error) {
      setLoadError(error instanceof AiApiError ? error.message : 'Unable to load AI settings.');
    } finally {
      setLoading(false);
    }
  }, [token, reset]);

  useEffect(() => {
    void load();
  }, [load]);

  const save = async (values: AiSettingsFormValues, mode: 'settings' | 'model') => {
    setSuccessMessage(null);
    setErrorMessage(null);
    const payload: AiSettingsUpdate = {
      provider: values.provider,
      endpointUrl: values.endpointUrl,
      model: values.model,
    };
    if (mode === 'model') {
      payload.apiKey = '';
    } else if (values.apiKey !== '') {
      payload.apiKey = values.apiKey;
    }
    try {
      const saved = await saveAiSettings(token, payload);
      setSettings(saved);
      reset(settingsToFormValues(saved));
      setSuccessMessage(mode === 'model' ? 'Model saved.' : 'AI settings saved.');
    } catch (error) {
      setErrorMessage(error instanceof AiApiError ? error.message : 'Unable to save AI settings.');
    }
  };

  const saveSettings = handleSubmit((values) => save(values, 'settings'));
  const saveModel = handleSubmit((values) => save(values, 'model'));

  const loadModels = async () => {
    setIsFetchingModels(true);
    setModelError(null);
    setSuccessMessage(null);
    try {
      const response = await fetchAiModels(token);
      setModels(response.models);
    } catch (error) {
      setModelError(error instanceof AiApiError ? error.message : 'Unable to fetch models.');
    } finally {
      setIsFetchingModels(false);
    }
  };

  if (loading) {
    return <div role="status" className="loading loading-spinner" aria-label="Loading AI settings" />;
  }
  if (loadError) {
    return (
      <div role="alert" className="alert alert-error">
        <span>{loadError}</span>
        <button type="button" className="btn btn-sm" onClick={() => void load()}>
          Retry
        </button>
      </div>
    );
  }

  return (
    <form className="space-y-5 max-w-3xl" onSubmit={saveSettings} noValidate>
      {settings && !settings.keyStorageAvailable && (
        <div role="alert" className="alert alert-warning">
          <span>
            The AI encryption key is unavailable on the server. Saving an API key will fail until
            the server key is configured.
          </span>
        </div>
      )}
      {successMessage && (
        <div role="status" className="alert alert-success">
          <span>{successMessage}</span>
        </div>
      )}
      {errorMessage && (
        <div role="alert" className="alert alert-error">
          <span>{errorMessage}</span>
        </div>
      )}

      <div className="form-control">
        <label className="label" htmlFor="ai-provider">
          <span className="label-text">Provider</span>
        </label>
        <select
          id="ai-provider"
          className="select select-bordered w-full"
          {...register('provider')}
          aria-invalid={Boolean(errors.provider)}
          aria-describedby={errors.provider ? 'ai-provider-error' : undefined}
        >
          {AI_PROVIDER_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
        {errors.provider && (
          <p id="ai-provider-error" role="alert" className="text-error text-sm mt-1">
            {errors.provider.message}
          </p>
        )}
      </div>

      <div className="form-control">
        <label className="label" htmlFor="ai-endpoint-url">
          <span className="label-text">Endpoint URL</span>
        </label>
        <input
          id="ai-endpoint-url"
          type="url"
          className="input input-bordered w-full"
          {...register('endpointUrl')}
          aria-invalid={Boolean(errors.endpointUrl)}
          aria-describedby={errors.endpointUrl ? 'ai-endpoint-url-help ai-endpoint-url-error' : 'ai-endpoint-url-help'}
        />
        <p id="ai-endpoint-url-help" className="text-base-content/60 text-sm mt-1">
          Default for {providerLabel}: {AI_PROVIDER_DEFAULT_ENDPOINTS[selectedProvider as AiProvider]}
        </p>
        {errors.endpointUrl && (
          <p id="ai-endpoint-url-error" role="alert" className="text-error text-sm mt-1">
            {errors.endpointUrl.message}
          </p>
        )}
      </div>

      <div className="form-control">
        <label className="label" htmlFor="ai-api-key">
          <span className="label-text">API key</span>
        </label>
        <input
          id="ai-api-key"
          type="password"
          autoComplete="new-password"
          className="input input-bordered w-full"
          {...register('apiKey')}
          placeholder={settings?.hasCredential ? 'Configured — leave blank to keep existing' : 'Enter provider API key'}
          aria-invalid={Boolean(errors.apiKey)}
          aria-describedby={errors.apiKey ? 'ai-api-key-help ai-api-key-error' : 'ai-api-key-help'}
        />
        <p id="ai-api-key-help" className="text-base-content/60 text-sm mt-1">
          Write-only: the key is encrypted on the server and never shown again.
        </p>
        {errors.apiKey && (
          <p id="ai-api-key-error" role="alert" className="text-error text-sm mt-1">
            {errors.apiKey.message}
          </p>
        )}
      </div>

      <div className="form-control">
        <label className="label" htmlFor="ai-model">
          <span className="label-text">Model</span>
        </label>
        <div className="flex flex-wrap gap-2">
          <input
            id="ai-model"
            type="text"
            list="ai-model-options"
            className="input input-bordered flex-1"
            {...register('model')}
            aria-invalid={Boolean(errors.model)}
            aria-describedby={errors.model ? 'ai-model-help ai-model-error' : 'ai-model-help'}
          />
          <button
            type="button"
            className="btn btn-outline"
            onClick={() => void loadModels()}
            disabled={isBusy}
          >
            {isFetchingModels ? 'Fetching models…' : 'Fetch models'}
          </button>
        </div>
        <datalist id="ai-model-options">
          {models.map((model) => (
            <option key={model} value={model} />
          ))}
        </datalist>
        <p id="ai-model-help" className="text-base-content/60 text-sm mt-1">
          {models.length > 0
            ? `Fetched ${models.length} model(s). Choose one or type a model identifier.`
            : 'Fetch models from the saved endpoint or type a model identifier manually.'}
        </p>
        {modelError && (
          <p role="alert" className="text-error text-sm mt-1">
            {modelError}
          </p>
        )}
        {errors.model && (
          <p id="ai-model-error" role="alert" className="text-error text-sm mt-1">
            {errors.model.message}
          </p>
        )}
      </div>

      {settings && (
        <section aria-label="Credential status" className="rounded-box border border-base-300 p-3 text-sm">
          <p>Credential configured: {settings.hasCredential ? 'Yes' : 'No'}</p>
          {settings.credentialKeyId && <p>Key ID: {settings.credentialKeyId}</p>}
          {settings.credentialUpdatedAt && (
            <p>Updated: {new Date(settings.credentialUpdatedAt).toLocaleString()}</p>
          )}
        </section>
      )}

      <div className="flex flex-wrap gap-3">
        <button type="submit" className="btn btn-primary" disabled={isBusy}>
          {isSubmitting ? 'Saving…' : 'Save settings'}
        </button>
        <button
          type="button"
          className="btn btn-secondary"
          onClick={() => void saveModel()}
          disabled={isBusy}
        >
          {isSubmitting ? 'Saving…' : 'Save model'}
        </button>
      </div>
    </form>
  );
}
