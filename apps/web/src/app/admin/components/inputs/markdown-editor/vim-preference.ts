import { useSyncExternalStore } from 'react';

const KEY = 'markdown-editor-vim';
const listeners = new Set<() => void>();
/** Holds the choice when the browser blocks storage. */
let choice: string | null = null;

const isVimOn = (): boolean => {
  try {
    choice = localStorage.getItem(KEY) ?? choice;
  } catch {
    // Storage is blocked. The choice lasts until the page is closed.
  }
  return choice !== 'off';
};

const setVimOn = (isOn: boolean) => {
  choice = isOn ? 'on' : 'off';
  try {
    localStorage.setItem(KEY, choice);
  } catch {
    // See above.
  }
  listeners.forEach((listener) => listener());
};

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

/** Whether the author wants Vim keys. One choice for all editors, on until switched off. */
export const useVimPreference = () => [useSyncExternalStore(subscribe, isVimOn), setVimOn] as const;
