import { useSyncExternalStore } from 'react';

const KEY = 'markdown-editor-ai-suggestions';
const listeners = new Set<() => void>();
/** Holds the choice when the browser blocks storage. */
let memoryChoice = false;

const isSuggestionsOn = (): boolean => {
  try {
    const stored = localStorage.getItem(KEY);
    memoryChoice = stored === 'on';
    return memoryChoice;
  } catch {
    return memoryChoice;
  }
};

const setSuggestionsOn = (isOn: boolean) => {
  memoryChoice = isOn;
  try {
    localStorage.setItem(KEY, isOn ? 'on' : 'off');
  } catch {
    // Storage is blocked. The choice lasts until the page is closed.
  }
  listeners.forEach((listener) => listener());
};

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

/** Whether the author wants AI suggestions. One per-browser choice, off by default. */
export const useAiSuggestionPreference = () =>
  [useSyncExternalStore(subscribe, isSuggestionsOn), setSuggestionsOn] as const;
