import { render, waitFor } from '@testing-library/react';
import { renderToStaticMarkup } from 'react-dom/server';
import { ArticleProse } from 'editor-prose';
import { describe, expect, it, vi } from 'vitest';
import { tiptapArticleHtml } from '../../../../../../../../packages/editor-prose/src/__fixtures__/tiptap-article';

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: null }) }));

import { TipTapEditor } from './tiptap-editor';

/** Uses every feature of the editor. */
const authored = `<h1>Sample: every editor feature</h1><h2 style="text-align: center">Centred heading</h2><h3>Three</h3><h4>Four</h4><h5>Five</h5><h6>Six</h6>
<p>Plain text with <strong>bold</strong>, <em>italic</em>, <s>struck</s>, <u>underlined</u>, <code>inline \`code\`</code>, H<sub>2</sub>O, x<sup>2</sup>, <mark>marked</mark> and <mark data-color="#ffff00" style="background-color: #ffff00">yellow</mark>.</p>
<p><span style="color: #ff0000">Red words</span> and a line<br>break. Characters that Markdown uses: 1. * _ | &lt; # [x] ~~</p>
<p style="text-align: right">Right aligned</p><p style="text-align: justify">Justified</p>
<p></p><p>A <a href="https://example.com/a?b=1&amp;c=2">link</a> and <a href="https://example.com/new" target="_blank" rel="nofollow">another</a>.</p>
<blockquote><p>Quoted</p><p>Twice</p></blockquote>
<ul><li><p>Bullet</p><ul><li><p>Nested bullet</p></li></ul></li><li><p>Second</p></li></ul>
<ol start="3"><li><p>Three</p></li><li><p>Four</p></li></ol>
<ul data-type="taskList"><li data-type="taskItem" data-checked="true"><p>Done</p></li><li data-type="taskItem" data-checked="false"><p>Open</p></li></ul>
<pre><code class="language-javascript">const html = '&lt;script&gt;';
const tick = \`x\`;</code></pre>
<pre><code class="language-mermaid">flowchart LR
  A[Start] --&gt; B[End]</code></pre>
<hr>
<img src="https://media.example.test/plain.png" alt="Plain" title="A title">
<img src="https://media.example.test/resized.png" alt="Resized" style="width: 320px; height: auto; cursor: pointer;" width="320">
<table><tbody><tr><th colwidth="200"><p>Part</p></th><th><p>Use</p></th></tr><tr><td colwidth="200"><p>API</p></td><td><p>Content</p></td></tr></tbody></table>
<table><tbody><tr><th colspan="2"><p>Merged</p></th></tr><tr><td><p>One</p></td><td><ul><li><p>List in a cell</p></li></ul></td></tr></tbody></table>
<div data-youtube-video><iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ?rel=1&amp;start=42" width="640" height="360"></iframe></div>
<p>Last paragraph</p>`.replace(/>\n</g, '><');

const savedHtml = async (content: string): Promise<string> => {
  const { container } = render(<TipTapEditor defaultValue={content} />);
  const dom = await waitFor(() => {
    const element = container.querySelector<HTMLElement & { editor: { getHTML: () => string } }>('.tiptap');
    if (!element) throw new Error('editor is not mounted yet');
    return element;
  });
  return dom.editor.getHTML();
};

// Proves that the fixture is real editor output. Goes away together with TipTap.
describe('tiptap article fixture', () => {
  it('is what the editor saves, and stays the same when it is opened again', async () => {
    expect(await savedHtml(authored)).toBe(tiptapArticleHtml);
    expect(await savedHtml(tiptapArticleHtml)).toBe(tiptapArticleHtml);
  });

  it('is rendered unchanged inside the article wrapper', () => {
    expect(renderToStaticMarkup(<ArticleProse content={tiptapArticleHtml} format="html" />))
      .toBe(`<div class="article-prose">${tiptapArticleHtml}</div>`);
  });
});
