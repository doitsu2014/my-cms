/** Pure keyboard classification for AI suggestion shortcuts. */

export type SuggestionKeyAction = 'request' | 'accept' | 'dismiss' | null;

/** The keyboard event fields the classifier reads. */
export interface KeyEventLike {
  key: string;
  code?: string;
  ctrlKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
  metaKey?: boolean;
  isComposing?: boolean;
  keyCode?: number;
  getModifierState?: (key: string) => boolean;
}

/**
 * Classifies one keydown event:
 * - request: Ctrl+Alt+Shift+Enter (Numpad Enter reports key "Enter"; Meta must be absent)
 * - accept: Alt+Enter only
 * - dismiss: Escape without modifiers
 * IME composition, Process/Dead keys and AltGraph/AltGr modifier state never match.
 */
export function classifySuggestionKey(event: KeyEventLike): SuggestionKeyAction {
  if (
    event.isComposing === true ||
    event.keyCode === 229 ||
    event.key === 'Process' ||
    event.key === 'Dead'
  ) {
    return null;
  }
  if (event.getModifierState?.('AltGraph') === true) return null;

  const ctrl = event.ctrlKey === true;
  const alt = event.altKey === true;
  const shift = event.shiftKey === true;
  const meta = event.metaKey === true;

  if (event.key === 'Enter') {
    if (ctrl && alt && shift && !meta) return 'request';
    if (alt && !ctrl && !shift && !meta) return 'accept';
    return null;
  }
  if (event.key === 'Escape') {
    if (!ctrl && !alt && !shift && !meta) return 'dismiss';
  }
  return null;
}
