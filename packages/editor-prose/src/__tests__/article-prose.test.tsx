import '@testing-library/jest-dom/vitest';
import { render, screen } from '@testing-library/react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { tiptapArticleHtml } from '../__fixtures__/tiptap-article';
import { ArticleProse } from '../ArticleProse';

const fixture = `<h2>Heading</h2><p>Paragraph with <u>underline</u>, <s>strikethrough</s>, and <mark>highlight</mark>.</p><ul><li>List item</li></ul><blockquote>Quote</blockquote><pre><code>const value = 1;</code></pre><ul data-type="taskList"><li data-type="taskItem"><label><input type="checkbox" /></label><div>Task item</div></li></ul><table class="tiptap-table"><tbody><tr><td>Cell</td></tr></tbody></table>`;

describe('ArticleProse', () => {
  it('renders the TipTap fixture inside the article prose contract', () => {
    const { container } = render(<ArticleProse content={fixture} format="html" />);
    const prose = container.querySelector('.article-prose');

    expect(prose).toBeInTheDocument();
    expect(prose?.querySelector('h2')).toBeInTheDocument();
    expect(prose?.querySelector('p')).toBeInTheDocument();
    expect(prose?.querySelector('ul:not([data-type])')).toBeInTheDocument();
    expect(prose?.querySelector('blockquote')).toBeInTheDocument();
    expect(prose?.querySelector('pre')).toBeInTheDocument();
    expect(prose?.querySelector('li[data-type="taskItem"]')).toBeInTheDocument();
    expect(prose?.querySelector('u')).toBeInTheDocument();
    expect(prose?.querySelector('s')).toBeInTheDocument();
    expect(prose?.querySelector('mark')).toBeInTheDocument();
    expect(prose?.querySelector('table.tiptap-table')).toBeInTheDocument();
    expect(screen.getByText('Task item')).toBeInTheDocument();
  });

  it('leaves an old article exactly as the editor saved it', () => {
    expect(renderToStaticMarkup(<ArticleProse content={tiptapArticleHtml} format="html" />))
      .toBe(`<div class="article-prose">${tiptapArticleHtml}</div>`);
  });

  it.each(['markdown', undefined, 'unknown'])('renders and marks format %j as Markdown', (format) => {
    expect(renderToStaticMarkup(<ArticleProse content={'# Title <script>x</script>'} format={format} />))
      .toBe('<div class="article-prose" data-format="markdown"><h1>Title </h1></div>');
  });

  it('renders again when the text or the format changes', () => {
    const { container, rerender } = render(<ArticleProse content="*a*" format="markdown" />);
    expect(container.querySelector('em')).toHaveTextContent('a');
    rerender(<ArticleProse content="**b**" format="markdown" />);
    expect(container.querySelector('strong')).toHaveTextContent('b');
    rerender(<ArticleProse content="**b**" format="html" />);
    expect(container.querySelector('.article-prose')).toHaveTextContent('**b**');
  });
});
