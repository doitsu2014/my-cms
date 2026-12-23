import { EditorSelection, type ChangeSpec, type EditorState, type TransactionSpec } from '@codemirror/state';
import { imageMarkdown } from './markdown-text';
import { youtubeEmbedHtml, type YoutubeVideo } from './youtube';

/** Reads the document and the selection, and says what to change. Changes nothing itself. */
export type MarkdownCommand = (state: EditorState) => TransactionSpec;

const PLACEHOLDER = 'text';
/** What can stand before the text of a line: quote, heading, list and task marks. */
const LINE_MARKS = /^\s*(?:>\s?|#{1,6}\s+|[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+)*/;

const selectedLines = ({ doc, selection: { main } }: EditorState) => {
  const first = doc.lineAt(main.from).number;
  const last = doc.lineAt(main.to).number;
  return Array.from({ length: last - first + 1 }, (_, index) => doc.line(first + index));
};

/** Puts marks around the selected text, or takes them away. Marks cannot span lines, so each line gets its own. */
const wrap = (open: string, close = open): MarkdownCommand => (state) => {
  const { from, to, empty } = state.selection.main;
  if (empty) {
    return {
      changes: { from, insert: open + PLACEHOLDER + close },
      selection: EditorSelection.single(from + open.length, from + open.length + PLACEHOLDER.length),
    };
  }
  const before = state.sliceDoc(Math.max(0, from - open.length), from);
  const after = state.sliceDoc(to, to + close.length);
  // `*` around `*text*` of `**text**` would take half of the bold marks.
  const isPartOfLongerMark = open === '*' && state.sliceDoc(from - 2, from) === '**' && state.sliceDoc(from - 3, from) !== '***';
  if (before === open && after === close && !isPartOfLongerMark) {
    return { changes: [{ from: from - open.length, to: from }, { from: to, to: to + close.length }] };
  }
  const changes = selectedLines(state).flatMap((line): ChangeSpec[] => {
    const textStart = line.from + (LINE_MARKS.exec(line.text)?.[0].length ?? 0);
    const start = Math.max(from, Math.min(textStart, to));
    const end = Math.min(to, line.to);
    const text = state.sliceDoc(start, end);
    if (!text.trim()) return [];
    const spaceBefore = text.length - text.trimStart().length;
    const spaceAfter = text.length - text.trimEnd().length;
    return [{ from: start + spaceBefore, insert: open }, { from: end - spaceAfter, insert: close }];
  });
  const changeSet = state.changes(changes);
  return {
    changes: changeSet,
    selection: EditorSelection.single(changeSet.mapPos(from, 1), changeSet.mapPos(to, -1)),
  };
};

const inlineCode: MarkdownCommand = (state) => {
  const { from, to } = state.selection.main;
  const runs = state.sliceDoc(from, to).match(/`+/g) ?? [];
  if (runs.length === 0) return wrap('`')(state);
  const fence = '`'.repeat(Math.max(...runs.map((run) => run.length)) + 1);
  return wrap(`${fence} `, ` ${fence}`)(state);
};

/** Gives the selected lines a mark, or takes it away when all of them have it already. */
const markLines = (own: RegExp, replaced: RegExp, mark: (index: number) => string): MarkdownCommand => (state) => {
  const all = selectedLines(state);
  const lines = all.length === 1 ? all : all.filter((line) => line.text.trim());
  const isMarked = lines.every((line) => own.test(line.text));
  const changes = state.changes(lines.map((line, index) => ({
    from: line.from,
    to: line.from + ((isMarked ? own : replaced).exec(line.text)?.[0].length ?? 0),
    insert: isMarked ? '' : mark(index),
  })));
  return { changes, selection: state.selection.map(changes, 1) };
};

const HEADING = /^#{1,6}(?:\s+|$)/;
const LIST = /^(?:[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+)/;

export const heading = (level: number): MarkdownCommand =>
  markLines(new RegExp(`^#{${level}}(?:\\s+|$)`), HEADING, () => `${'#'.repeat(level)} `);

/** Puts text on lines of its own, with a blank line on each side. `selected` is the part that typing replaces. */
const insertBlock = (opening: string, selected = '', closing = ''): MarkdownCommand => (state) => {
  const { from, to } = state.selection.main;
  const textBefore = state.sliceDoc(0, from);
  const textAfter = state.sliceDoc(to);
  const missingBreaks = (breaks: string) => '\n'.repeat(Math.max(0, 2 - breaks.split('\n').length + 1));
  const before = textBefore.trim() ? missingBreaks(/\s*$/.exec(textBefore)?.[0] ?? '') : '';
  const after = textAfter.trim() ? missingBreaks(/^\s*/.exec(textAfter)?.[0] ?? '') : '';
  const start = from + before.length + opening.length;
  return {
    changes: { from, to, insert: before + opening + selected + closing + after },
    selection: EditorSelection.single(start, start + selected.length),
  };
};

const selectedText = (state: EditorState): string => state.sliceDoc(state.selection.main.from, state.selection.main.to);

const codeBlock = (language: string, example: string): MarkdownCommand => (state) => {
  const code = selectedText(state).replace(/^\n+|\n+$/g, '') || example;
  const longestRun = Math.max(2, ...(code.match(/`+/g) ?? []).map((run) => run.length));
  const fence = '`'.repeat(longestRun + 1);
  return insertBlock(`${fence}${language}\n`, code, `\n${fence}`)(state);
};

const align = (alignment: string): MarkdownCommand => (state) => {
  const text = selectedText(state).trim() || PLACEHOLDER;
  // The blank lines make Markdown read the text inside the element.
  return insertBlock(`<div align="${alignment}">\n\n`, text, '\n\n</div>')(state);
};

const link: MarkdownCommand = (state) => {
  const { from, to } = state.selection.main;
  const text = selectedText(state) || PLACEHOLDER;
  const address = 'https://';
  const addressFrom = from + text.length + 3;
  return {
    changes: { from, to, insert: `[${text}](${address})` },
    selection: EditorSelection.single(addressFrom, addressFrom + address.length),
  };
};

export const insertVideo = (video: YoutubeVideo): MarkdownCommand => insertBlock(youtubeEmbedHtml(video));

const fileName = (address: string): string => {
  const name = address.split(/[?#]/)[0].split('/').pop() ?? '';
  try {
    return decodeURIComponent(name);
  } catch {
    return name;
  }
};

export const imagesMarkdown = (addresses: string[]): string =>
  addresses.map((address) => imageMarkdown(address, fileName(address))).join('\n\n');

/** The toolbar commands that need no further input, by the name of their button. */
export const markdownCommands = {
  'Heading 1': heading(1),
  'Heading 2': heading(2),
  'Heading 3': heading(3),
  'Heading 4': heading(4),
  'Heading 5': heading(5),
  'Heading 6': heading(6),
  Bold: wrap('**'),
  Italic: wrap('*'),
  Strikethrough: wrap('~~'),
  Underline: wrap('<u>', '</u>'),
  Highlight: wrap('<mark>', '</mark>'),
  Superscript: wrap('<sup>', '</sup>'),
  Subscript: wrap('<sub>', '</sub>'),
  'Inline code': inlineCode,
  'Bullet list': markLines(/^[-*+]\s+(?!\[[ xX]\]\s)/, LIST, () => '- '),
  'Numbered list': markLines(/^\d+[.)]\s+/, LIST, (index) => `${index + 1}. `),
  'Task list': markLines(/^[-*+]\s+\[[ xX]\]\s+/, LIST, () => '- [ ] '),
  Blockquote: markLines(/^>\s?/, /^/, () => '> '),
  'Align centre': align('center'),
  'Align right': align('right'),
  Justify: align('justify'),
  Link: link,
  Table: insertBlock('| ', 'Column 1', ' | Column 2 |\n| --- | --- |\n| Text | Text |'),
  'Code block': codeBlock('', 'code'),
  'Mermaid diagram': codeBlock('mermaid', 'flowchart LR\n  A[Start] --> B[End]'),
  'Horizontal rule': insertBlock('---'),
} satisfies Record<string, MarkdownCommand>;

export type MarkdownCommandName = keyof typeof markdownCommands;
