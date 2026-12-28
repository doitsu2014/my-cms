import { isolateHistory } from '@codemirror/commands';
import type { Text } from '@codemirror/state';
import type { EditorView, ViewUpdate } from '@codemirror/view';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useAuth } from '@/auth/AuthContext';
import { AiApiError, type SuggestionField } from '@/domains/ai';
import { requestAiSuggestion } from '@/infrastructure/ai/ai-client';
import { captureAiContext } from './ai-context';
import { useAiSuggestionPreference } from './ai-suggestion-preference';
import {
  classifySuggestionKey,
  type KeyEventLike,
  type SuggestionKeyAction,
} from './suggestion-bindings';

export const PAUSE_DEBOUNCE_MS = 1200;

export type AiSuggestionPhase =
  | 'off'
  | 'ready'
  | 'debouncing'
  | 'loading'
  | 'preview'
  | 'rateLimited'
  | 'error'
  | 'accepted';

export interface AiRateLimitState {
  message: string;
  retryAfterSeconds: number;
}

export interface AiSuggestionPreview {
  anchor: number;
  doc: Text;
  sentence: string;
}

export interface UseAiSuggestionOptions {
  aiTarget?: SuggestionField;
  getView: () => EditorView | null;
}

export interface AiSuggestionController {
  consent: boolean;
  setConsent: (value: boolean) => void;
  suggestionEnabled: boolean;
  setSuggestionEnabled: (value: boolean) => void;
  preview: AiSuggestionPreview | null;
  phase: AiSuggestionPhase;
  errorMessage: string | null;
  rateLimit: AiRateLimitState | null;
  accept: () => void;
  dismiss: () => void;
  handleKeyDown: (event: KeyEventLike) => SuggestionKeyAction;
  handleEditorUpdate: (update: ViewUpdate) => void;
  handleModeChange: () => void;
}

export function useAiSuggestion({
  aiTarget,
  getView,
}: UseAiSuggestionOptions): AiSuggestionController {
  const { token } = useAuth();
  const [suggestionEnabled, setSuggestionEnabledPreference] = useAiSuggestionPreference();
  const [consent, setConsentState] = useState(false);
  const [preview, setPreviewState] = useState<AiSuggestionPreview | null>(null);
  const [phase, setPhaseState] = useState<AiSuggestionPhase>('off');
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [rateLimit, setRateLimit] = useState<AiRateLimitState | null>(null);

  const requestSeqRef = useRef(0);
  const abortRef = useRef<AbortController | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const targetRef = useRef(aiTarget);
  const enabledRef = useRef(suggestionEnabled);
  const consentRef = useRef(consent);
  const tokenRef = useRef(token);
  const getViewRef = useRef(getView);
  const previewRef = useRef<AiSuggestionPreview | null>(preview);

  useEffect(() => {
    targetRef.current = aiTarget;
  }, [aiTarget]);
  useEffect(() => {
    enabledRef.current = suggestionEnabled;
  }, [suggestionEnabled]);
  useEffect(() => {
    consentRef.current = consent;
  }, [consent]);
  useEffect(() => {
    tokenRef.current = token;
  }, [token]);
  useEffect(() => {
    getViewRef.current = getView;
  }, [getView]);
  useEffect(() => {
    previewRef.current = preview;
  }, [preview]);

  const isActiveNow = useCallback(
    () => Boolean(targetRef.current && enabledRef.current && consentRef.current),
    [],
  );

  const updatePreview = useCallback((value: AiSuggestionPreview | null) => {
    previewRef.current = value;
    setPreviewState(value);
  }, []);

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const abortInFlight = useCallback(() => {
    if (abortRef.current) {
      abortRef.current.abort();
      abortRef.current = null;
    }
  }, []);

  const setConsent = useCallback((value: boolean) => {
    consentRef.current = value;
    setConsentState(value);
  }, []);

  const setSuggestionEnabled = useCallback(
    (value: boolean) => {
      enabledRef.current = value;
      setSuggestionEnabledPreference(value);
    },
    [setSuggestionEnabledPreference],
  );

  const startRequest = useCallback(() => {
    const target = targetRef.current;
    if (!target || !enabledRef.current || !consentRef.current) return;
    const view = getViewRef.current();
    if (!view) return;

    clearTimer();
    abortInFlight();
    const requestId = ++requestSeqRef.current;
    const controller = new AbortController();
    abortRef.current = controller;

    const captured = captureAiContext(view.state);
    updatePreview(null);
    setErrorMessage(null);
    setRateLimit(null);
    setPhaseState('loading');

    const request = {
      field: target,
      contextBefore: captured.contextBefore,
      contextAfter: captured.contextAfter,
      draftConsent: true,
    };

    void requestAiSuggestion(tokenRef.current, request, controller.signal).then(
      (response) => {
        if (controller.signal.aborted || requestId !== requestSeqRef.current) return;
        const currentView = getViewRef.current();
        if (!currentView || currentView.state.doc !== captured.doc) return;
        if (!targetRef.current || !enabledRef.current || !consentRef.current) return;
        updatePreview({ anchor: captured.anchor, doc: captured.doc, sentence: response.suggestion });
        setPhaseState('preview');
      },
      (error: unknown) => {
        if (controller.signal.aborted || requestId !== requestSeqRef.current) return;
        if (error instanceof Error && error.name === 'AbortError') return;
        if (
          error instanceof AiApiError &&
          (error.code === 'AI_RATE_LIMITED' || error.status === 429)
        ) {
          const retryAfterSeconds =
            error.retryAfterSeconds && error.retryAfterSeconds > 0
              ? error.retryAfterSeconds
              : 60;
          setRateLimit({
            message:
              error.message ||
              `Too many AI suggestion requests. Try again in ${retryAfterSeconds} seconds.`,
            retryAfterSeconds,
          });
          setPhaseState('rateLimited');
        } else {
          setErrorMessage(
            error instanceof AiApiError ? error.message : 'AI suggestion failed. Try again later.',
          );
          setPhaseState('error');
        }
      },
    );
  }, [abortInFlight, clearTimer, updatePreview]);

  const schedulePause = useCallback(() => {
    clearTimer();
    if (!isActiveNow()) return;
    setPhaseState('debouncing');
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      if (isActiveNow()) startRequest();
    }, PAUSE_DEBOUNCE_MS);
  }, [clearTimer, isActiveNow, startRequest]);

  const accept = useCallback(() => {
    const currentPreview = previewRef.current;
    const view = getViewRef.current();
    if (!currentPreview || !view) return;
    if (view.state.doc !== currentPreview.doc) {
      updatePreview(null);
      setPhaseState(isActiveNow() ? 'ready' : 'off');
      return;
    }
    const { anchor, sentence } = currentPreview;
    const main = view.state.selection.main;
    clearTimer();
    abortInFlight();
    requestSeqRef.current += 1;
    setErrorMessage(null);
    setRateLimit(null);
    // Spec's transient accepted state: the insertion completes immediately and returns to ready.
    setPhaseState('accepted');
    view.dispatch({
      changes: { from: anchor, insert: sentence },
      selection:
        main.empty && main.head === anchor ? { anchor: anchor + sentence.length } : undefined,
      annotations: isolateHistory.of('full'),
      userEvent: 'input.aiAccept',
    });
    updatePreview(null);
    setPhaseState(isActiveNow() ? 'ready' : 'off');
  }, [abortInFlight, clearTimer, isActiveNow, updatePreview]);

  const dismiss = useCallback(() => {
    clearTimer();
    abortInFlight();
    requestSeqRef.current += 1;
    updatePreview(null);
    setErrorMessage(null);
    setRateLimit(null);
    setPhaseState(isActiveNow() ? 'ready' : 'off');
  }, [abortInFlight, clearTimer, isActiveNow, updatePreview]);

  const handleKeyDown = useCallback(
    (event: KeyEventLike): SuggestionKeyAction => {
      if (!targetRef.current) return null;
      const action = classifySuggestionKey(event);
      if (action === 'request') {
        if (isActiveNow()) startRequest();
        return 'request';
      }
      if (action === 'accept') {
        if (previewRef.current) accept();
        return 'accept';
      }
      if (action === 'dismiss') {
        if (previewRef.current) {
          dismiss();
          return 'dismiss';
        }
        return null;
      }
      return null;
    },
    [accept, dismiss, isActiveNow, startRequest],
  );

  const handleEditorUpdate = useCallback(
    (update: ViewUpdate) => {
      if (!targetRef.current) return;
      if (!update.docChanged && !update.selectionSet) return;
      const isAiAccept = update.transactions.some((tx) => tx.isUserEvent('input.aiAccept'));
      const isUserInput = update.transactions.some(
        (tx) => tx.isUserEvent('input') && !tx.isUserEvent('input.aiAccept'),
      );

      clearTimer();
      abortInFlight();
      requestSeqRef.current += 1;
      updatePreview(null);
      setErrorMessage(null);
      setRateLimit(null);

      if (update.docChanged && isUserInput && !isAiAccept) {
        schedulePause();
      } else {
        setPhaseState(isActiveNow() ? 'ready' : 'off');
      }
    },
    [abortInFlight, clearTimer, isActiveNow, schedulePause, updatePreview],
  );

  const handleModeChange = useCallback(() => {
    if (!targetRef.current) return;
    clearTimer();
    abortInFlight();
    requestSeqRef.current += 1;
    updatePreview(null);
    setErrorMessage(null);
    setRateLimit(null);
    setPhaseState(isActiveNow() ? 'ready' : 'off');
  }, [abortInFlight, clearTimer, isActiveNow, updatePreview]);

  const isActive = Boolean(aiTarget && suggestionEnabled && consent);
  useEffect(() => {
    if (!isActive) {
      clearTimer();
      abortInFlight();
      requestSeqRef.current += 1;
    }
  }, [abortInFlight, clearTimer, isActive]);

  useEffect(
    () => () => {
      clearTimer();
      abortInFlight();
      requestSeqRef.current += 1;
    },
    [abortInFlight, clearTimer],
  );

  // React's state-adjustment pattern: deactivation/reactivation clears transient UI state
  // without a synchronous setState inside an effect.
  const [previousActive, setPreviousActive] = useState(isActive);
  if (previousActive !== isActive) {
    setPreviousActive(isActive);
    setPreviewState(null);
    setErrorMessage(null);
    setRateLimit(null);
    setPhaseState(isActive ? 'ready' : 'off');
  }

  return {
    consent,
    setConsent,
    suggestionEnabled,
    setSuggestionEnabled,
    preview,
    phase,
    errorMessage,
    rateLimit,
    accept,
    dismiss,
    handleKeyDown,
    handleEditorUpdate,
    handleModeChange,
  };
}
