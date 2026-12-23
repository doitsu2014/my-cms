import { useEffect, useMemo, useRef } from 'react';
import {
  defaultMermaidPresentationLabels,
  enhanceMermaidBlocks,
  type MermaidPresentationLabels,
} from './mermaid-enhancement';
import { renderArticleHtml } from './render-article';

export interface ArticleProseProps {
  /** The stored article body. */
  content: string;
  /** The stored format of `content`. Only `html` is trusted; anything else is Markdown. */
  format: string | null | undefined;
  mermaidLabels?: Partial<MermaidPresentationLabels>;
}

export const ArticleProse = ({ content, format, mermaidLabels }: ArticleProseProps) => {
  const root = useRef<HTMLDivElement>(null);
  const labels = { ...defaultMermaidPresentationLabels, ...mermaidLabels };
  const html = useMemo(() => renderArticleHtml(content, format), [content, format]);

  useEffect(() => {
    if (!root.current || !root.current.querySelector('pre > code.language-mermaid')) return;
    return enhanceMermaidBlocks(root.current, labels);
  }, [html, labels.failure, labels.image, labels.loading, labels.source]);

  return (
    <div
      ref={root}
      className="article-prose"
      data-format={format === 'html' ? undefined : 'markdown'}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
};
