import '../article-prose.css';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { ArticleProse } from '../ArticleProse';

const fence = (source: string) => `\`\`\`mermaid\n${source}\n\`\`\``;

// The part of Tailwind's reset that both applications load and that hides headings and lists.
beforeAll(() => {
  const reset = document.createElement('style');
  reset.textContent = '@layer base { h1, h2, h3, h4, h5, h6 { font-size: inherit; font-weight: inherit; } ol, ul { list-style: none; } }';
  document.head.append(reset);
});

afterEach(cleanup);

const style = (container: HTMLElement, selector: string) => {
  const element = container.querySelector(selector);
  if (!element) throw new Error(`no ${selector}`);
  return getComputedStyle(element);
};

describe('Mermaid in a Markdown article', () => {
  it('draws a valid diagram as an image', async () => {
    render(<ArticleProse content={fence('flowchart LR\n  A[Start] --> B[End]')} format="markdown" />);
    const image = await screen.findByRole<HTMLImageElement>('img', { name: /Mermaid diagram/ }, { timeout: 20_000 });
    await waitFor(() => expect(image.naturalWidth).toBeGreaterThan(50));
    await waitFor(() => expect(screen.queryByRole('status')).toBeNull());
  }, 30_000);

  it('shows the source and the failure text of an invalid one', async () => {
    const { container } = render(<ArticleProse content={fence('flowchart LR\n  A --> --> B[')} format="markdown" />);
    await screen.findByText('Diagram could not be rendered. Source remains available.', undefined, { timeout: 20_000 });
    expect(container.querySelector('img')).toBeNull();
    const source = container.querySelector('details[open] code.language-mermaid');
    expect(source?.textContent).toContain('A --> --> B[');
    expect((source as HTMLElement).offsetHeight).toBeGreaterThan(0);
  }, 30_000);
});

describe('Markdown styles', () => {
  const markdown = '# 1\n\n## 2\n\n### 3\n\n#### 4\n\n##### 5\n\n###### 6\n\ntext\n\n- a\n  - b\n\n1. c\n\n- [x] d\n\n| a | b |\n| - | -: |\n| 1 | 2 |';

  it('gives every heading level its own size, largest first', () => {
    const { container } = render(<ArticleProse content={markdown} format="markdown" />);
    const sizes = [1, 2, 3, 4, 5, 6].map((level) => parseFloat(style(container, `h${level}`).fontSize));
    expect(sizes).toEqual([...new Set(sizes)].sort((a, b) => b - a));
  });

  it('shows list markers, but none next to a checkbox', () => {
    const { container } = render(<ArticleProse content={markdown} format="markdown" />);
    expect(style(container, 'ul').listStyleType).toBe('disc');
    expect(style(container, 'ul ul').listStyleType).toBe('circle');
    expect(style(container, 'ol').listStyleType).toBe('decimal');
    expect(style(container, '.contains-task-list').listStyleType).toBe('none');
  });

  it('keeps the alignment of table columns', () => {
    const { container } = render(<ArticleProse content={markdown} format="markdown" />);
    expect(style(container, 'th').textAlign).toBe('left');
    expect(style(container, 'td[align]').textAlign).toMatch(/right/);
  });

  it('does not reach old HTML articles', () => {
    const { container } = render(<ArticleProse content="<ul><li>a</li></ul><h1>b</h1>" format="html" />);
    expect(style(container, 'ul').listStyleType).toBe('none');
    expect(style(container, 'h1').fontSize).toBe('16px');
  });
});
