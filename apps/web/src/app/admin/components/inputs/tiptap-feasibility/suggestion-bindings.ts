import type { EditorView } from '@tiptap/pm/view';

export type SuggestionBinding = 'request' | 'accept' | 'dismiss';

export interface SuggestionBindingHandlers {
  previewText: string | null;
  onRequest: () => void;
  onAccept: () => void;
  onDismiss: () => void;
}

/** Matches only the three agreed shortcut combinations; any extra modifier is ignored. */
export function suggestionBindingOf(event: KeyboardEvent): SuggestionBinding | null {
  if (event.metaKey) return null;

  if (event.key === 'Enter') {
    if (event.ctrlKey && event.altKey && event.shiftKey) return 'request';
    if (event.altKey && !event.ctrlKey && !event.shiftKey) return 'accept';
    return null;
  }

  if (event.key === 'Escape' && !event.ctrlKey && !event.altKey && !event.shiftKey) return 'dismiss';
  return null;
}

function acceptPreview(view: EditorView, handlers: SuggestionBindingHandlers): void {
  if (handlers.previewText === null) return;
  const { from, to } = view.state.selection;
  view.dispatch(view.state.tr.insertText(handlers.previewText, from, to));
  handlers.onAccept();
}

/**
 * Runs as a ProseMirror view prop (`editorProps.handleKeyDown`), so it sees a key before
 * TipTap keymaps, ProseMirror plugins and the VimMode plugin.
 */
export function handleSuggestionKey(
  view: EditorView,
  event: KeyboardEvent,
  handlers: SuggestionBindingHandlers,
): boolean {
  const binding = suggestionBindingOf(event);
  if (binding === null) return false;

  if (binding === 'request') {
    event.preventDefault();
    handlers.onRequest();
    return true;
  }

  if (binding === 'accept') {
    event.preventDefault();
    acceptPreview(view, handlers);
    return true;
  }

  // Escape keeps its editor/Vim meaning while no suggestion preview is shown.
  if (handlers.previewText === null) return false;
  event.preventDefault();
  handlers.onDismiss();
  return true;
}
