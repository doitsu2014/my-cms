import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { search, searchKeymap } from '@codemirror/search';
import type { Extension } from '@codemirror/state';
import { drawSelection, EditorView, highlightActiveLine, keymap } from '@codemirror/view';
import { tags } from '@lezer/highlight';

/** daisyUI variables, so that the editor follows the theme of the page. */
const theme = EditorView.theme({
  '&': { backgroundColor: 'var(--color-base-100)', color: 'var(--color-base-content)', fontSize: '0.875rem' },
  '&.cm-focused': { outline: '2px solid var(--color-primary)', outlineOffset: '-2px' },
  '.cm-scroller': { minHeight: '20rem', maxHeight: '70vh', fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace', lineHeight: '1.6' },
  '.cm-content': { padding: '0.875rem 0', caretColor: 'var(--color-base-content)' },
  '.cm-line': { padding: '0 0.875rem' },
  '.cm-activeLine': { backgroundColor: 'color-mix(in oklab, var(--color-base-200) 50%, transparent)' },
  '.cm-cursor': { borderLeftColor: 'var(--color-base-content)' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground': {
    backgroundColor: 'color-mix(in oklab, var(--color-info) 35%, transparent)',
  },
  '&.cm-focused .cm-fat-cursor': { background: 'var(--color-base-content)', color: 'var(--color-base-100) !important' },
  '&:not(.cm-focused) .cm-fat-cursor': { outline: '1px solid var(--color-base-content)' },
  '.cm-searchMatch': { backgroundColor: 'color-mix(in oklab, var(--color-warning) 45%, transparent)' },
  '.cm-panels': { backgroundColor: 'var(--color-base-200)', color: 'var(--color-base-content)', borderColor: 'var(--color-base-300)' },
  '.cm-textfield': { backgroundColor: 'var(--color-base-100)', borderColor: 'var(--color-base-300)' },
  '.cm-button': { backgroundImage: 'none', backgroundColor: 'var(--color-base-300)', borderColor: 'var(--color-base-300)' },
});

const muted = 'color-mix(in oklab, var(--color-base-content) 75%, var(--color-base-100))';
const highlighting = HighlightStyle.define([
  { tag: tags.heading, fontWeight: '700' },
  { tag: tags.strong, fontWeight: '700' },
  { tag: tags.emphasis, fontStyle: 'italic' },
  { tag: tags.strikethrough, textDecoration: 'line-through' },
  { tag: [tags.link, tags.url], textDecoration: 'underline' },
  { tag: [tags.processingInstruction, tags.tagName, tags.angleBracket, tags.comment], color: muted },
]);

/** Everything but the Vim keys. `Tab` is not bound, so that keyboard users can leave the editor. */
export const editorSetup: Extension = [
  history(),
  drawSelection(),
  highlightActiveLine(),
  search({ top: true }),
  markdown({ base: markdownLanguage }),
  syntaxHighlighting(highlighting),
  keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap]),
  EditorView.lineWrapping,
  theme,
];
