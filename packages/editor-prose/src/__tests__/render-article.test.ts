import { describe, expect, it } from 'vitest';
import { attackSamples } from '../__fixtures__/attack-samples';
import { tiptapArticleHtml } from '../__fixtures__/tiptap-article';
import { allowlist } from '../allowlist';
import { markdownArticle, markdownArticleHtml } from '../__fixtures__/markdown-article';
import { renderArticleHtml } from '../render-article';

const render = (markdown: string) => renderArticleHtml(markdown, 'markdown').trim();
const lines = (...parts: string[]) => parts.join('\n');

describe('renderArticleHtml with format html', () => {
  it('returns old articles unchanged', () => {
    expect(renderArticleHtml(tiptapArticleHtml, 'html')).toBe(tiptapArticleHtml);
  });
});

describe('renderArticleHtml with Markdown', () => {
  it.each([
    ['headings', '# One\n\n###### Six', '<h1>One</h1>\n<h6>Six</h6>'],
    ['inline marks', '**b** *i* ~~s~~ `c<d`', '<p><strong>b</strong> <em>i</em> <del>s</del> <code>c&#x3C;d</code></p>'],
    ['a nested list', '- a\n  - b\n\n1. c', lines('<ul>', '<li>a', '<ul>', '<li>b</li>', '</ul>', '</li>', '</ul>', '<ol>', '<li>c</li>', '</ol>')],
    ['a list that starts at 3', '3. c', '<ol start="3">\n<li>c</li>\n</ol>'],
    ['a task list', '- [x] a\n- [ ] b', lines(
      '<ul class="contains-task-list">',
      '<li class="task-list-item"><input type="checkbox" checked disabled> a</li>',
      '<li class="task-list-item"><input type="checkbox" disabled> b</li>',
      '</ul>',
    )],
    ['a table', '| a | b |\n| - | :-: |\n| 1 | 2 |', lines(
      '<table>', '<thead>', '<tr>', '<th>a</th>', '<th align="center">b</th>', '</tr>', '</thead>',
      '<tbody>', '<tr>', '<td>1</td>', '<td align="center">2</td>', '</tr>', '</tbody>', '</table>',
    )],
    ['links', '[a](/x "t") <https://b.example> <me@b.example>', '<p><a href="/x" title="t">a</a> <a href="https://b.example">https://b.example</a> <a href="mailto:me@b.example">me@b.example</a></p>'],
    ['an image', '![a](https://m.example/a.png)', '<p><img src="https://m.example/a.png" alt="a"></p>'],
    ['a code block', '```js\na < b\n```', '<pre><code class="language-js">a &#x3C; b\n</code></pre>'],
    ['a mermaid block', '```mermaid\nA --> B\n```', '<pre><code class="language-mermaid">A --> B\n</code></pre>'],
    ['html shown as code', '```html\n<script>x</script>\n```', '<pre><code class="language-html">&#x3C;script>x&#x3C;/script>\n</code></pre>'],
    ['a quote and a rule', '> a\n\n---', '<blockquote>\n<p>a</p>\n</blockquote>\n<hr>'],
    ['Vietnamese text', 'Tiếng Việt', '<p>Tiếng Việt</p>'],
  ])('renders %s', (_name, markdown, html) => {
    expect(render(markdown)).toBe(html);
  });

  it('links a footnote and its reference both ways', () => {
    const html = render('Text[^n].\n\n[^n]: Note.');
    expect(html).toContain('<sup><a href="#user-content-fn-n" id="user-content-fnref-n" data-footnote-ref="" aria-describedby="footnote-label">1</a></sup>');
    expect(html).toContain('<section data-footnotes="" class="footnotes"><h2 id="footnote-label">Footnotes</h2>');
    expect(html).toContain('<li id="user-content-fn-n">');
    expect(html).toContain('<a href="#user-content-fnref-n" data-footnote-backref="" aria-label="Back to reference 1">');
  });
});

// Elements that cannot stand alone or are not kept as written.
const PLACED: Record<string, string> = {
  br: 'a<br>b',
  hr: '<hr>',
  img: '<img src="https://m.example/a.png">',
  input: '<input type="checkbox" disabled>',
  iframe: '<iframe src="https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ" width="640" height="360" title="YouTube video" allowfullscreen></iframe>',
  table: '<table><tbody><tr><td>x</td></tr></tbody></table>',
  thead: '<table><thead><tr><th>x</th></tr></thead></table>',
  tbody: '<table><tbody><tr><td>x</td></tr></tbody></table>',
  tfoot: '<table><tfoot><tr><td>x</td></tr></tfoot></table>',
  tr: '<table><tbody><tr><td>x</td></tr></tbody></table>',
  th: '<table><tbody><tr><th>x</th></tr></tbody></table>',
  td: '<table><tbody><tr><td>x</td></tr></tbody></table>',
};

describe('the allowlist', () => {
  it('names exactly the reviewed elements', () => {
    expect([...(allowlist.tagNames ?? [])].sort().join(' ')).toBe(
      'a b blockquote br code dd del details div dl dt em figcaption figure h1 h2 h3 h4 h5 h6 hr i iframe img input ins kbd li mark ol p pre q s samp section span strong sub summary sup table tbody td tfoot th thead tr u ul var',
    );
  });

  it.each(allowlist.tagNames ?? [])('keeps <%s>', (tag) => {
    const html = PLACED[tag] ?? `<${tag}>x</${tag}>`;
    expect(render(`<div>${html}</div>`)).toBe(`<div>${html}</div>`);
  });

  it.each([
    '<p title="t" lang="vi" dir="rtl">x</p>',
    '<a href="mailto:a@b.example">x</a>',
    '<a href="../relative#part">x</a>',
    '<img src="/a.png" alt="a" width="320" height="200" align="right">',
    ...['div', 'p', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6'].map((tag) => `<${tag} align="center">x</${tag}>`),
    '<table><tbody><tr><th scope="col" align="left">x</th><td colspan="2" rowspan="3" align="right">x</td></tr></tbody></table>',
    '<ol start="4"><li>x</li></ol>',
    '<details open><summary>x</summary></details>',
    '<input type="checkbox" checked disabled>',
    '<code class="language-js">x</code>',
  ])('keeps the attributes of %s', (html) => {
    expect(render(`<div>${html}</div>`)).toBe(`<div>${html}</div>`);
  });

  it.each([
    ['<p style="color:red" class="x" id="y" data-x="1" hidden tabindex="0">x</p>', '<p>x</p>'],
    ['<a href="/x" target="_blank" rel="opener" download ping="/p" name="n">x</a>', '<a href="/x">x</a>'],
    ['<img src="/a.png" srcset="/b.png 2x" loading="lazy" usemap="#m">', '<img src="/a.png">'],
    ['<code class="language-js btn">x</code>', '<code class="language-js">x</code>'],
    ['<ol type="a" reversed><li value="3" class="btn">x</li></ol>', '<ol><li class="">x</li></ol>'],
    ['<h2 id="other" class="footnotes">x</h2>', '<h2>x</h2>'],
    ['<table border="1" width="9"><tbody><tr><td scope="row" bgcolor="red" abbr="a">x</td></tr></tbody></table>', '<table><tbody><tr><td>x</td></tr></tbody></table>'],
    ['<font color="red">x</font><center>y</center><video src="/v">z</video>', 'xyz'],
    ['<button>x</button><label>y</label><input type="text" value="z">', 'xy'],
    ['<style>p{}</style><script>x</script>y', 'y'],
    ['<!-- comment -->y', 'y'],
    ['<a href="ftp://x.example">x</a><img src="ftp://x.example/a.png">', '<a>x</a><img>'],
  ])('reduces %s', (html, expected) => {
    expect(render(`<div>${html}</div>`)).toBe(`<div>${expected}</div>`);
  });
});

describe('YouTube frames', () => {
  const frame = (query = '') =>
    `<div><iframe src="https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ${query}" width="640" height="360" title="YouTube video" allowfullscreen></iframe></div>`;

  it.each([
    ['https://www.youtube.com/embed/dQw4w9WgXcQ', ''],
    ['https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ', ''],
    ['https://www.youtube.com/embed/dQw4w9WgXcQ?rel=1&amp;start=42&amp;autoplay=1', '?start=42'],
    ['https://www.youtube.com/embed/dQw4w9WgXcQ?start=-1', ''],
    ['https://www.youtube.com/embed/dQw4w9WgXcQ?start=1%22onload=x', ''],
  ])('rebuilds %s', (src, query) => {
    expect(render(`<div><iframe src="${src}" width="9" class="x" allow="camera" name="n">fallback</iframe></div>`)).toBe(frame(query));
  });

  it.each([
    'http://www.youtube.com/embed/dQw4w9WgXcQ',
    'https://youtube.com/embed/dQw4w9WgXcQ',
    'https://www.youtube.com.evil.example/embed/dQw4w9WgXcQ',
    'https://www-youtube.com/embed/dQw4w9WgXcQ',
    'https://evil.example/https://www.youtube.com/embed/dQw4w9WgXcQ',
    'https://www.youtube.com@evil.example/embed/dQw4w9WgXcQ',
    'https://www.youtube.com/embed/../redirect?q=x',
    'https://www.youtube.com/embed/dQw4w9WgXcQ/../../x',
    'https://www.youtube.com/embed/short',
    'https://www.youtube.com/embed/dQw4w9WgXcQx',
    'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
    '//www.youtube.com/embed/dQw4w9WgXcQ',
    'https://www.youtube.com/embed/dQw4w9WgXcQ\nx',
  ])('removes the look-alike %s', (src) => {
    expect(render(`<div><iframe src="${src}"></iframe></div>`)).toBe('<div></div>');
  });
});

const ACTIVE_CONTENT = 'script, style, svg, math, form, button, textarea, select, object, embed, meta, base, link, noscript, body, input:not([type="checkbox"][disabled]), iframe:not([src^="https://www.youtube-nocookie.com/embed/"])';

/** Every attribute left in `html`, as `name=value`. */
const attributesOf = (html: string): string[] => {
  const container = document.createElement('div');
  container.innerHTML = html;
  return Array.from(container.querySelectorAll('*')).flatMap((element) =>
    Array.from(element.attributes, ({ name, value }) => `${name}=${value}`));
};

describe('attack samples', () => {
  // `undefined`, `null` and unknown names must never be treated as trusted HTML.
  describe.each(['markdown', undefined, null, '', 'HTML', 'html ', 'rtf'])('with format %j', (format) => {
    it.each(Object.entries(attackSamples))('makes harmless: %s', (_name, sample) => {
      const html = renderArticleHtml(sample, format);
      const container = document.createElement('div');
      container.innerHTML = html;
      expect(container.querySelector(ACTIVE_CONTENT)).toBeNull();
      for (const attribute of attributesOf(html)) {
        expect(attribute).not.toMatch(/^(on|style=|srcdoc=|class=|id=|name=|action=|formaction=)/i);
        expect(attribute).not.toMatch(/^(href|src)=[\s\p{Cc}]*(javascript|vbscript|data)/iu);
      }
    });
  });
});

describe('very deep nesting', () => {
  it('returns the escaped source instead of throwing', () => {
    const source = `${'>'.repeat(20_000)} <b>&deep`;
    expect(renderArticleHtml(source, 'markdown')).toBe(
      `<pre>${'&gt;'.repeat(20_000)} &lt;b&gt;&amp;deep</pre>`,
    );
  }, 60_000);
});

it('renders the sample that the public page and the admin preview share', () => {
  expect(renderArticleHtml(markdownArticle, 'markdown')).toBe(markdownArticleHtml);
});
