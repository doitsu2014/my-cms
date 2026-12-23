import { EditorSelection, EditorState } from '@codemirror/state';
import { renderArticleHtml } from 'editor-prose';
import { describe, expect, it } from 'vitest';
import { imagesMarkdown, insertVideo, markdownCommands, type MarkdownCommand, type MarkdownCommandName } from './markdown-commands';
import { parseYoutubeUrl } from './youtube';

/** `⟦` and `⟧` in `source` are the ends of the selection. */
const run = (command: MarkdownCommand, source: string) => {
  const from = source.indexOf('⟦');
  const plain = source.replace('⟦', '');
  const to = plain.indexOf('⟧');
  const state = EditorState.create({ doc: plain.replace('⟧', ''), selection: EditorSelection.single(from, to) });
  const next = state.update(command(state)).state;
  const { main } = next.selection;
  return { text: next.doc.toString(), selected: next.sliceDoc(main.from, main.to) };
};

const element = (markdown: string, selector: string) => {
  const body = document.createElement('div');
  body.innerHTML = renderArticleHtml(markdown, 'markdown');
  return body.querySelector(selector);
};

describe('toolbar commands', () => {
  const cases: [MarkdownCommandName, string, string, string][] = [
    ['Heading 1', 'Ti⟦⟧tle', '# Title', 'h1'],
    ['Heading 2', 'Title⟦⟧', '## Title', 'h2'],
    ['Heading 3', '⟦⟧Title', '### Title', 'h3'],
    ['Heading 4', '⟦Title⟧', '#### Title', 'h4'],
    ['Heading 5', '# ⟦Title⟧', '##### Title', 'h5'],
    ['Heading 6', '###### x\n⟦Title⟧', '###### x\n###### Title', 'h6 + h6'],
    ['Bold', 'a ⟦b⟧ c', 'a **b** c', 'strong'],
    ['Italic', 'a ⟦b⟧ c', 'a *b* c', 'em'],
    ['Strikethrough', 'a ⟦b⟧ c', 'a ~~b~~ c', 'del'],
    ['Underline', 'a ⟦b⟧ c', 'a <u>b</u> c', 'u'],
    ['Highlight', 'a ⟦b⟧ c', 'a <mark>b</mark> c', 'mark'],
    ['Superscript', 'a⟦b⟧', 'a<sup>b</sup>', 'sup'],
    ['Subscript', 'a⟦b⟧', 'a<sub>b</sub>', 'sub'],
    ['Inline code', 'a ⟦b⟧ c', 'a `b` c', 'code'],
    ['Bullet list', '⟦a\nb⟧', '- a\n- b', 'ul > li + li'],
    ['Numbered list', '⟦a\n\nb⟧', '1. a\n\n2. b', 'ol > li + li'],
    ['Task list', '⟦a\n- b⟧', '- [ ] a\n- [ ] b', 'li + li > input[type="checkbox"]'],
    ['Blockquote', '⟦a\n\nb⟧', '> a\n\n> b', 'blockquote'],
    ['Align centre', '⟦**a**⟧', '<div align="center">\n\n**a**\n\n</div>', 'div[align="center"] strong'],
    ['Align right', '⟦a⟧', '<div align="right">\n\na\n\n</div>', 'div[align="right"] > p'],
    ['Justify', '⟦a⟧', '<div align="justify">\n\na\n\n</div>', 'div[align="justify"] > p'],
    ['Link', 'a ⟦b⟧', 'a [b](https://)', 'a[href="https://"]'],
    ['Table', 'a⟦⟧', 'a\n\n| Column 1 | Column 2 |\n| --- | --- |\n| Text | Text |', 'table td'],
    ['Code block', '⟦a\nb⟧', '```\na\nb\n```', 'pre > code'],
    ['Mermaid diagram', 'a\n⟦⟧\nb', 'a\n\n```mermaid\nflowchart LR\n  A[Start] --> B[End]\n```\n\nb', 'pre > code.language-mermaid'],
    ['Horizontal rule', 'a⟦⟧b', 'a\n\n---\n\nb', 'hr'],
  ];

  it.each(cases)('%s changes %j to %j', (name, source, expected, selector) => {
    expect(run(markdownCommands[name], source).text).toBe(expected);
    expect(element(expected, selector)).not.toBeNull();
  });

  it('covers every command of the toolbar', () => {
    expect(cases.map(([name]) => name).sort()).toEqual(Object.keys(markdownCommands).sort());
  });

  it.each<[MarkdownCommandName, string, string]>([
    ['Heading 2', '## Ti⟦⟧tle', 'Title'],
    ['Bold', 'a **⟦b⟧** c', 'a b c'],
    ['Italic', '*⟦b⟧*', 'b'],
    ['Italic', '**⟦b⟧**', '***b***'],
    ['Underline', '<u>⟦b⟧</u>', 'b'],
    ['Bullet list', '⟦- a\n- b⟧', 'a\nb'],
    ['Task list', '⟦- [x] a⟧', 'a'],
    ['Blockquote', '⟦> a⟧', 'a'],
  ])('%s used on %j gives %j', (name, source, expected) => {
    expect(run(markdownCommands[name], source).text).toBe(expected);
  });

  it('selects the example text, so that typing replaces it', () => {
    expect(run(markdownCommands.Bold, 'a ⟦⟧')).toEqual({ text: 'a **text**', selected: 'text' });
    expect(run(markdownCommands['Align right'], '⟦div⟧').selected).toBe('div');
    expect(run(markdownCommands.Link, '⟦⟧')).toEqual({ text: '[text](https://)', selected: 'https://' });
  });

  it('marks each line of a selection, behind its list and quote marks', () => {
    expect(run(markdownCommands.Bold, '⟦- a \n\n> b⟧').text).toBe('- **a** \n\n> **b**');
  });

  it('uses longer fences around code that has backticks', () => {
    expect(run(markdownCommands['Inline code'], '⟦a`b⟧').text).toBe('`` a`b ``');
    expect(run(markdownCommands['Code block'], '⟦```\na\n```⟧').text).toBe('````\n```\na\n```\n````');
  });

  it('does not add blank lines that are there already', () => {
    expect(run(markdownCommands['Horizontal rule'], 'a\n\n⟦⟧\n\nb').text).toBe('a\n\n---\n\nb');
  });
});

describe('video and images', () => {
  it.each([
    ['https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1m30s', '?start=90'],
    ['https://youtu.be/dQw4w9WgXcQ?t=42', '?start=42'],
    ['https://www.youtube.com/shorts/dQw4w9WgXcQ', ''],
    ['https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?start=5', '?start=5'],
  ])('embeds %s', (address, start) => {
    const video = parseYoutubeUrl(address);
    if (!video) throw new Error('not read');
    const { text } = run(insertVideo(video), 'a⟦⟧');
    expect(text).toBe(`a\n\n<iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ${start}" width="640" height="360" allowfullscreen></iframe>`);
    expect(element(text, 'iframe')?.getAttribute('src')).toBe(`https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ${start}`);
  });

  it.each(['', 'nonsense', 'https://vimeo.com/1', 'https://youtube.com.e.test/embed/dQw4w9WgXcQ', 'https://www.youtube.com/watch?v=short'])(
    'does not take %j for a video',
    (address) => expect(parseYoutubeUrl(address)).toBeUndefined(),
  );

  it('names images from the library after their file', () => {
    const markdown = imagesMarkdown(['https://media.example.test/a%20[1].png?x=1', 'https://media.example.test/b.png']);
    expect(markdown).toBe('![a \\[1\\].png](https://media.example.test/a%20[1].png?x=1)\n\n![b.png](https://media.example.test/b.png)');
    expect(element(markdown, 'img[alt="a [1].png"]')).not.toBeNull();
  });
});
