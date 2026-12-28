import type { AiRateLimitState, AiSuggestionPhase } from './use-ai-suggestion';

export interface AiSuggestionPanelProps {
  suggestionEnabled: boolean;
  onSuggestionEnabledChange: (value: boolean) => void;
  consent: boolean;
  onConsentChange: (value: boolean) => void;
  preview: string | null;
  phase: AiSuggestionPhase;
  errorMessage: string | null;
  rateLimit: AiRateLimitState | null;
  onAccept: () => void;
  onDismiss: () => void;
}

/** Presentational controls and non-document preview for AI suggestions. */
export function AiSuggestionPanel({
  suggestionEnabled,
  onSuggestionEnabledChange,
  consent,
  onConsentChange,
  preview,
  phase,
  errorMessage,
  rateLimit,
  onAccept,
  onDismiss,
}: AiSuggestionPanelProps) {
  return (
    <section
      aria-label="AI suggestions panel"
      className="space-y-2 border-t border-base-300 bg-base-100 px-3 py-2 text-sm"
    >
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <label className="flex cursor-pointer items-center gap-2">
          <input
            type="checkbox"
            role="switch"
            aria-checked={suggestionEnabled}
            className="toggle toggle-sm"
            checked={suggestionEnabled}
            onChange={(event) => onSuggestionEnabledChange(event.target.checked)}
          />
          <span>AI suggestions</span>
        </label>
        <label className="flex cursor-pointer items-center gap-2">
          <input
            type="checkbox"
            className="checkbox checkbox-sm"
            checked={consent}
            onChange={(event) => onConsentChange(event.target.checked)}
          />
          <span>Allow sending this draft body to the AI provider</span>
        </label>
      </div>

      {phase === 'loading' && (
        <p role="status" className="text-base-content/70">
          Generating a suggestion…
        </p>
      )}

      {preview !== null && (
        <div
          role="region"
          aria-label="AI suggestion preview"
          aria-live="polite"
          className="alert alert-info items-start"
        >
          <div className="space-y-2">
            <p>{preview}</p>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                className="btn btn-sm btn-primary"
                onMouseDown={(event) => event.preventDefault()}
                onClick={onAccept}
              >
                Insert suggestion
              </button>
              <button
                type="button"
                className="btn btn-sm"
                onMouseDown={(event) => event.preventDefault()}
                onClick={onDismiss}
              >
                Dismiss suggestion
              </button>
            </div>
          </div>
        </div>
      )}

      {phase === 'error' && errorMessage && (
        <div role="alert" className="alert alert-error">
          <span>{errorMessage}</span>
        </div>
      )}

      {phase === 'rateLimited' && rateLimit && (
        <div role="alert" className="alert alert-warning">
          <span>{rateLimit.message}</span>
          <span>Retry after {rateLimit.retryAfterSeconds} seconds.</span>
        </div>
      )}
    </section>
  );
}
