import type { Element, Root, RootContent } from 'hast';
import rehypeRaw from 'rehype-raw';
import rehypeSanitize from 'rehype-sanitize';
import rehypeStringify from 'rehype-stringify';
import remarkGfm from 'remark-gfm';
import remarkParse from 'remark-parse';
import remarkRehype from 'remark-rehype';
import { unified } from 'unified';
import { allowlist } from './allowlist';

const YOUTUBE_EMBED = /^https:\/\/www\.youtube(?:-nocookie)?\.com\/embed\/([\w-]{11})(?:\?([^#]*))?$/;

const youtubeFrame = (src: unknown): Element | undefined => {
  const [, videoId, query] = (typeof src === 'string' && YOUTUBE_EMBED.exec(src)) || [];
  if (!videoId) return undefined;
  const start = Number(new URLSearchParams(query).get('start'));
  const startQuery = Number.isSafeInteger(start) && start > 0 ? `?start=${start}` : '';
  return {
    type: 'element',
    tagName: 'iframe',
    properties: {
      src: `https://www.youtube-nocookie.com/embed/${videoId}${startQuery}`,
      width: 640,
      height: 360,
      title: 'YouTube video',
      allowFullScreen: true,
    },
    children: [],
  };
};

const restrictEmbed = (node: RootContent): RootContent | undefined => {
  if (node.type !== 'element') return node;
  if (node.tagName === 'iframe') return youtubeFrame(node.properties.src);
  if (node.tagName === 'input') {
    const { type, checked } = node.properties;
    return type === 'checkbox'
      ? { ...node, properties: { type, checked, disabled: true } }
      : undefined;
  }
  return node;
};

/**
 * Runs after the sanitiser. Rebuilds a YouTube frame from its video id and start time, and a
 * checkbox as a disabled one; removes every other `iframe` and `input`.
 */
const restrictEmbeds = () => (tree: Root) => {
  const restrictChildren = (parent: Root | Element) => {
    // The filter keeps node types that `parent` already had.
    parent.children = parent.children
      .map(restrictEmbed)
      .filter((node) => node !== undefined) as Element['children'];
    for (const child of parent.children) {
      if (child.type === 'element') restrictChildren(child);
    }
  };
  restrictChildren(tree);
};

const markdownRenderer = unified()
  .use(remarkParse)
  .use(remarkGfm)
  .use(remarkRehype, { allowDangerousHtml: true })
  .use(rehypeRaw)
  .use(rehypeSanitize, allowlist)
  .use(restrictEmbeds)
  .use(rehypeStringify)
  .freeze();

const escapeHtml = (text: string): string =>
  text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

/**
 * The HTML of a stored article body. Needs no DOM, so the server and the browser produce the
 * same output.
 *
 * Only the exact format `html` is trusted: those are articles from before Markdown, and they
 * are returned unchanged. Any other format, also a missing one, is rendered as Markdown and
 * reduced to the allowlist.
 */
export const renderArticleHtml = (content: string, format: string | null | undefined): string => {
  if (format === 'html') return content;
  try {
    return String(markdownRenderer.processSync(content));
  } catch {
    // Very deep nesting overflows the stack. The reader still gets the text.
    return `<pre>${escapeHtml(content)}</pre>`;
  }
};
