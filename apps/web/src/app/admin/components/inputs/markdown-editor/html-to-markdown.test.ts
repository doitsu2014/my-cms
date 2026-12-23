import { renderArticleHtml } from 'editor-prose';
import TurndownService from 'turndown';
import { describe, expect, it, vi } from 'vitest';
import { tiptapArticleHtml } from '../../../../../../../../packages/editor-prose/src/__fixtures__/tiptap-article';
import { convertArticle, findLosses } from './conversion-loss';
import { htmlToMarkdown, parseHtml } from './html-to-markdown';

const render = (html: string) => {
  const body = document.createElement('div');
  body.innerHTML = renderArticleHtml(htmlToMarkdown(html), 'markdown');
  return body;
};
const text = (element: HTMLElement) => element.textContent?.replace(/\s+/g, '');

const TEXT_DIFFERS = /looks different/;

describe('converted Markdown', () => {
  it.each([
    ['headings', '<h1>One</h1><h6>Six</h6>', '# One\n\n###### Six'],
    ['a heading that ends in #', '<h2>About C #</h2>', '## About C \\#'],
    ['inline marks', '<p>a <strong>b</strong> <em>c</em> <s>d</s> <code>e</code></p>', 'a **b** *c* ~~d~~ `e`'],
    ['marks that Markdown would not read', '<p>a<strong>(b)</strong>c<em>d</em><s>e</s></p>', 'a<strong>(b)</strong>c<em>d</em><del>e</del>'],
    ['kept inline HTML', '<p><u>a</u><mark>b</mark><sub>c</sub><sup>d</sup></p>', '<u>a</u><mark>b</mark><sub>c</sub><sup>d</sup>'],
    ['line breaks', '<p>a<br>1. b<br></p><h2>c<br>d</h2>', 'a\\\n1\\. b\n\n## c<br>d'],
    ['nested lists', '<ul><li><p>a</p><ul><li><p>b</p></li></ul></li><li><p>c</p></li></ul>', '- a\n  - b\n- c'],
    ['numbered lists', '<ol start="9"><li><p>a</p></li><li><p>b</p><p>c</p></li></ol>', '9. a\n10. b\n\n    c'],
    ['an empty list item', '<ul><li><p>a</p></li><li><p></p></li><li><p>c</p></li></ul>', '- a\n-\n- c'],
    ['lists next to each other', '<ol><li>a</li></ol><ol><li>b</li></ol>', '1. a\n\n1) b'],
    ['tasks', '<ul data-type="taskList"><li data-type="taskItem" data-checked="true"><label><input type="checkbox" checked><span></span></label><div><p>a</p></div></li><li data-type="taskItem" data-checked="false"><label><input type="checkbox"><span></span></label><div><p>b</p></div></li></ul>', '- [x] a\n- [ ] b'],
    ['quotes', '<blockquote><p>a</p><p>b</p></blockquote>', '> a\n>\n> b'],
    ['links', '<p><a href="https://e.test/a_(b)?c=1&amp;d=2" title="T">x</a></p>', '[x](https://e.test/a_\\(b\\)?c=1&d=2 "T")'],
    ['images', '<img src="https://e.test/a b.png" alt="A [1]">', '![A \\[1\\]](https://e.test/a%20b.png)'],
    ['image width', '<img src="https://e.test/a.png" alt="A" width="320">', '<img src="https://e.test/a.png" alt="A" width="320">'],
    ['image width of older versions', '<img src="https://e.test/a.png" containerstyle="width: 320px; height: auto; margin: 0 auto;" wrapperstyle="display: flex">', '<img src="https://e.test/a.png" width="320">'],
    ['images next to blocks', '<img src="a.png"><img src="b.png"><p>c</p>', '![](a.png)\n\n![](b.png)\n\nc'],
    ['alignment', '<h2 style="text-align: center">a</h2><p style="text-align: left">b</p>', '<div align="center">\n\n## a\n\n</div>\n\nb'],
    ['code', '<pre class="code-block"><code class="language-js">a\n\n```\n&lt;b&gt;</code></pre>', '````js\na\n\n```\n<b>\n````'],
    ['Mermaid', '<pre><code class="language-mermaid">flowchart LR\n  A --&gt; B</code></pre>', '```mermaid\nflowchart LR\n  A --> B\n```'],
    ['inline code with backticks', '<p><code>`a` b</code></p>', '`` `a` b ``'],
    ['a plain table', '<table><tbody><tr><th><p>A</p></th><th><p>B|C</p></th></tr><tr><td><p>1<br>2</p></td><td><p><code>x|y</code></p></td></tr></tbody></table>', '| A | B\\|C |\n| --- | --- |\n| 1<br>2 | `x\\|y` |'],
    ['a row of empty cells', '<table><tbody><tr><th>A</th><th>B</th></tr><tr><td><p></p></td><td></td></tr></tbody></table>', '| A | B |\n| --- | --- |\n|  |  |'],
    ['a table without a header', '<table><tbody><tr><td><p>1</p></td><td style="text-align: right"><p>2</p></td></tr></tbody></table>', '<table><tbody><tr><td><p>1</p></td><td align="right"><p>2</p></td></tr></tbody></table>'],
    ['merged cells and lists in cells', '<table><tbody><tr><th colspan="2" colwidth="9">A</th></tr><tr><td><ul><li>*1*</li></ul></td><td><pre><code>a\n\nb</code></pre></td></tr></tbody></table>', '<table><tbody><tr><th colspan="2">A</th></tr><tr><td><ul><li>*1*</li></ul></td><td><pre><code>a&#10;&#10;b</code></pre></td></tr></tbody></table>'],
    ['YouTube', '<div data-youtube-video=""><iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ?start=42&amp;controls=0"></iframe></div>', '<iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ?start=42" width="640" height="360" allowfullscreen></iframe>'],
    ['details', '<details open><summary>a</summary><p onclick="x()">b</p></details>', '<details open=""><summary>a</summary><p>b</p></details>'],
    ['scripts and styles', '<p>a</p><script>b()</script><style>c{}</style>', 'a'],
  ])('writes %s', (_name, html, markdown) => {
    expect(htmlToMarkdown(html)).toBe(markdown);
    expect(convertArticle(html).losses.filter((loss) => TEXT_DIFFERS.test(loss))).toEqual([]);
  });

  it.each([
    '1. a', '1) a', '- a', '+ a', '* a', '# a', '#', '> a', '=', '---', '***', '___', '```', '~~~', '    a', '| a | b |', '[x] a', '[ ] a', '[a](b)', '![a](b)', '[^1]', '[a]: b',
    'snake_case_word', '*a*', '_a_', '~~a~~', '~a~', '`a`', 'a \\ b', '\\*', '<b>a</b>', '<!-- a -->', '1 < 2 > 1', '&copy; &amp; &#65;', 'https://e.test/a_b_c', 'a_b@e.test', 'www.e.test/a*b', 'https://e.test/?a=1&copy;=*2', 'Tiếng Việt “ngoặc”',
  ])('keeps the text %j', (source) => {
    const paragraph = document.createElement('p');
    paragraph.textContent = source;
    const inItem = `<ul><li>${paragraph.outerHTML}</li></ul>`;
    const inTable = `<table><tbody><tr><th>${paragraph.outerHTML}</th></tr></tbody></table>`;
    for (const html of [paragraph.outerHTML, inItem, inTable, `<p>a<br>${paragraph.innerHTML}</p>`, `<h2>${paragraph.innerHTML}</h2>`, `<table><tr><td>${paragraph.outerHTML}</td></tr></table>`]) {
      const rendered = render(html);
      expect(text(rendered), html).toBe(text(parseHtml(html)));
      expect(rendered.querySelector('em, strong, del, code, img, pre, hr, input, b'), html).toBeNull();
    }
  });
});

describe('text that needs escapes in a title or in code', () => {
  it.each([
    'say "a"', 'a\\', 'a\\"b', 'a|b', 'a\\|b', '&copy; &amp;', '`a` *b* [c](d) <e>', '(a) \'b\'',
  ])('keeps the title %j, also in a table', (title) => {
    const link = document.createElement('a');
    link.href = 'https://e.test';
    link.title = title;
    link.textContent = 'x';
    const image = document.createElement('img');
    image.src = 'a.png';
    image.title = title;
    const both = `<p>${link.outerHTML}${image.outerHTML}</p>`;
    for (const html of [both, `<table><tbody><tr><th>${both}</th><th>y</th></tr></tbody></table>`]) {
      const rendered = render(html);
      expect(rendered.querySelector('a')?.getAttribute('title'), html).toBe(title);
      expect(rendered.querySelector('img')?.getAttribute('title'), html).toBe(title);
    }
  });

  it.each([
    'a|b', 'a\\|b', 'a\\\\|b', '\\|', '|\\', 'a\\', 'a\\b', '*a*\\|`b`', '<i>\\|&amp;',
    // GitHub-style autolinks must not turn an address in code into a link.
    '\\| www.e.test', '\\| http://e.test/a.b https://e.test', '\\| a_b@e.test mailto:a@e.test xmpp:a@e.test', '\\|WWW.E.TEST',
  ])('keeps the code %j in a table and in a paragraph', (source) => {
    const code = document.createElement('code');
    code.textContent = source;
    const cell = `<table><tbody><tr><th>${code.outerHTML}</th><th>y</th></tr><tr><td>${code.outerHTML}</td><td>z</td></tr></tbody></table>`;
    for (const html of [`<p>${code.outerHTML}</p>`, cell]) {
      const rendered = render(html);
      const texts = Array.from(rendered.querySelectorAll('code'), (element) => element.textContent);
      expect(texts, html).toEqual(html === cell ? [source, source] : [source]);
      expect(rendered.querySelector('a'), html).toBeNull();
      expect(text(rendered), html).toBe(text(parseHtml(html)));
    }
  });
});

describe('losses', () => {
  const youtube = 'https://www.youtube.com/embed/dQw4w9WgXcQ';
  it.each([
    ['text colour', '<p><span style="color: red">a</span></p>', /^Text colour/],
    ['highlight colour', '<p><mark data-color="#ff0" style="background-color: #ff0; color: inherit">a</mark></p>', /^Highlight colour/],
    ['column widths', '<table><colgroup><col style="width: 200px"></colgroup><tr><th colwidth="200">a</th></tr></table>', /column widths/],
    ['links in a new tab', '<p><a href="https://e.test" target="_blank">a</a></p>', /new tab/],
    ['nofollow links', '<p><a href="https://e.test" rel="nofollow">a</a></p>', /nofollow/],
    ['blank paragraphs', '<p>a</p><p></p><p>b</p>', /blank paragraphs/],
    ['video options', `<iframe src="${youtube}?controls=0"></iframe>`, /player options/],
    ['video size', `<iframe src="${youtube}" width="300"></iframe>`, /player options/],
    ['task checkboxes', '<ul data-type="taskList"><li data-type="taskItem" data-checked="true"><label><input type="checkbox"></label><div><p>a</p></div></li></ul>', /read-only/],
    ['a style', '<p style="font-size: 30px">a</p>', /^Custom HTML/],
    ['a class', '<p class="mine">a</p>', /^Custom HTML/],
    ['an id', '<p id="mine">a</p>', /^Custom HTML/],
    ['a form', '<form><button>a</button></form>', /^Custom HTML/],
    ['another embed', '<iframe src="https://maps.e.test"></iframe>', /^Custom HTML/],
    ['a script', '<script>a()</script>', /^Custom HTML/],
    ['a handler', '<p onclick="a()">a</p>', /^Custom HTML/],
    ['an SVG', '<svg><text>a</text></svg>', /^Custom HTML/],
    ['an unknown tag', '<blink>a</blink>', /^Other markup: <blink>/],
    ['an unknown attribute', '<p data-mine="1">a</p>', /^Other markup: data-mine/],
    ['an image inside the article itself', '<img src="data:image/png;base64,AAAA">', /^Other markup: src="data:…"/],
  ])('reports %s, and nothing else', (_name, html, message) => {
    const { losses } = convertArticle(html);
    expect(losses).toHaveLength(1);
    expect(losses[0]).toMatch(message);
  });

  it.each([
    ['image width', '<img src="a.png" alt="a" width="320" class="rounded max-w-full h-auto">', 'img[width="320"]'],
    ['alignment', '<p style="text-align: center">a</p>', 'div[align="center"] > p'],
    ['underline', '<p><u>a</u></p>', 'u'],
    ['plain highlight', '<p><mark>a</mark></p>', 'mark'],
    ['subscript', '<p>a<sub>2</sub></p>', 'sub'],
    ['superscript', '<p>a<sup>2</sup></p>', 'sup'],
    ['merged cells', '<table class="tiptap-table" style="min-width: 50px"><tr><td colspan="2">a</td></tr><tr><td>b</td><td>c</td></tr></table>', 'td[colspan="2"]'],
    ['a table without a header', '<table><tr><td>a</td></tr></table>', 'td'],
    ['a list in a cell', '<table><tr><th>a</th></tr><tr><td><ul><li>b</li></ul></td></tr></table>', 'td li'],
    ['a video with a start time', `<div data-youtube-video><iframe src="${youtube}?start=42" width="640" height="360"></iframe></div>`, 'iframe[src$="?start=42"]'],
    ['an empty cell or item', '<table><tr><th><p></p></th></tr></table><ul><li><p></p></li></ul>', 'th'],
  ])('keeps %s, and reports nothing', (_name, html, selector) => {
    expect(convertArticle(html).losses).toEqual([]);
    expect(render(html).querySelector(selector)).not.toBeNull();
  });
});

describe('an article that uses every feature of the old editor', () => {
  it('keeps the visible text and reports the losses', () => {
    const { losses } = convertArticle(tiptapArticleHtml);
    expect(losses.map((loss) => loss.split(/[.:]/)[0])).toEqual([
      'Text colour', 'Highlight colour', 'Table and column widths', 'Links that open in a new tab or are marked "nofollow"',
      'Extra blank paragraphs', 'Video size and player options, except the start time', 'Task checkboxes that readers can click',
    ]);
    expect(text(render(tiptapArticleHtml))).toBe(text(parseHtml(tiptapArticleHtml)));
  });

  it.each([
    ...[1, 2, 3, 4, 5, 6].map((level) => `h${level}`),
    'strong', 'em', 'del', 'u', 'sub', 'sup', 'mark', 'p > br', 'a[href="https://example.com/a?b=1&c=2"]',
    'div[align="right"]', 'div[align="justify"]', 'blockquote p + p', 'ul ul li', 'ol[start="3"]', 'input[type="checkbox"][checked]',
    'code.language-javascript', 'code.language-mermaid', 'hr', 'img[title="A title"]', 'img[width="320"]', 'thead th', 'th[colspan="2"]', 'td li',
    'iframe[src="https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?start=42"]',
  ])('still renders %s', (selector) => {
    expect(render(tiptapArticleHtml).querySelector(selector)).not.toBeNull();
  });
});

it('gives the HTML back when it cannot be converted', () => {
  vi.spyOn(TurndownService.prototype, 'turndown').mockImplementationOnce(() => {
    throw new RangeError('Maximum call stack size exceeded');
  });
  const html = '<div><div>a</div></div>';
  const { markdown, losses } = convertArticle(html);
  expect(markdown).toBe(html);
  expect(losses).toEqual([expect.stringContaining('too deeply nested')]);
});

it('reports nothing for plain text', () => expect(findLosses('<p>a</p>')).toEqual([]));
