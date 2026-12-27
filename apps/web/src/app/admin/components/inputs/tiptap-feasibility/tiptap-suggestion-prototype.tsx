import type { JSONContent } from '@tiptap/core';
import type { EditorProps } from '@tiptap/pm/view';
import { EditorContent, useEditor } from '@tiptap/react';
import StarterKit from '@tiptap/starter-kit';
import { useEffect, useMemo, useRef, useState } from 'react';
import { getVimMode, VimMode } from 'vim-prose/tiptap';
import type { Mode } from 'vim-prose/tiptap';
import 'vim-prose/style.css';
import './tiptap-feasibility.css';
import { handleSuggestionKey, type SuggestionBindingHandlers } from './suggestion-bindings';

export type FeasibilityEditorMode = 'plain' | 'vim';

export interface TipTapSuggestionPrototypeProps {
  mode: FeasibilityEditorMode;
  /** Synthetic text only: this fixture never loads drafts or calls a provider. */
  initialText: string;
  /** Synthetic preview, or null while no suggestion is shown. */
  previewText: string | null;
  onRequest: () => void;
  onAccept: () => void;
  onDismiss: () => void;
}

const paragraphDocument = (text: string): JSONContent => ({
  type: 'doc',
  content: [
    {
      type: 'paragraph',
      content: text.length === 0 ? undefined : [{ type: 'text', text }],
    },
  ],
});

const editorAttributes: EditorProps['attributes'] = {
  'aria-label': 'Feasibility editor',
  'aria-multiline': 'true',
  spellcheck: 'false',
};

export function TipTapSuggestionPrototype({
  mode,
  initialText,
  previewText,
  onRequest,
  onAccept,
  onDismiss,
}: TipTapSuggestionPrototypeProps) {
  const handlersRef = useRef<SuggestionBindingHandlers>({ previewText, onRequest, onAccept, onDismiss });
  useEffect(() => {
    handlersRef.current = { previewText, onRequest, onAccept, onDismiss };
  }, [previewText, onRequest, onAccept, onDismiss]);

  const extensions = useMemo(() => (mode === 'vim' ? [StarterKit, VimMode] : [StarterKit]), [mode]);
  const content = useMemo(() => paragraphDocument(initialText), [initialText]);
  const editorProps = useMemo<EditorProps>(
    () => ({
      attributes: editorAttributes,
      handleKeyDown: (view, event) => handleSuggestionKey(view, event, handlersRef.current),
    }),
    [],
  );
  const editor = useEditor({ extensions, content, editorProps });
  const [vimMode, setVimMode] = useState<Mode>('normal');

  useEffect(() => {
    if (mode !== 'vim') return;
    const syncVimMode = () => setVimMode(getVimMode(editor));
    syncVimMode();
    editor.on('transaction', syncVimMode);
    return () => {
      editor.off('transaction', syncVimMode);
    };
  }, [editor, mode]);

  const modeLabel = mode === 'vim' ? `VIM ${vimMode.toUpperCase()}` : 'PLAIN';

  return (
    <section className="tiptap-feasibility" aria-label="TipTap feasibility prototype">
      <header className="tiptap-feasibility__header">
        <span>TipTap feasibility prototype</span>
        <span role="status" aria-label="Editor mode" className="tiptap-feasibility__mode">
          {modeLabel}
        </span>
      </header>
      <EditorContent editor={editor} className="tiptap-feasibility__content" />
      {previewText !== null && (
        <aside role="region" aria-label="Suggestion preview" className="tiptap-feasibility__preview">
          <p>{previewText}</p>
          <p className="tiptap-feasibility__hint">Alt-Enter accepts · Escape dismisses</p>
        </aside>
      )}
    </section>
  );
}
