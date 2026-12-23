import { parseYoutubeUrl, youtubeEmbedHtml } from './youtube';

export const escapeHtml = (text: string): string =>
  text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

const VOID_TAGS = ['br', 'hr', 'img'];
const INLINE_TAGS = ['a', 'b', 'br', 'code', 'del', 'em', 'i', 'ins', 'kbd', 'mark', 'q', 's', 'samp', 'strong', 'sub', 'sup', 'u', 'var'];
const BLOCK_TAGS = [
  'blockquote', 'dd', 'details', 'div', 'dl', 'dt', 'figcaption', 'figure', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'hr', 'img', 'li', 'ol', 'p', 'pre', 'summary', 'ul',
  'table', 'thead', 'tbody', 'tfoot', 'tr', 'th', 'td',
];
const CLEAN_TAGS = new Set([...INLINE_TAGS, ...BLOCK_TAGS]);

const CLEAN_ATTRIBUTES: Record<string, string[]> = {
  a: ['href', 'title'],
  details: ['open'],
  img: ['src', 'alt', 'title', 'height'],
  ol: ['start'],
  td: ['colspan', 'rowspan'],
  th: ['colspan', 'rowspan', 'scope'],
};

const ALIGNMENTS = ['center', 'right', 'justify'];

/** The alignment of a block, unless it is the normal one. */
export const alignmentOf = (element: HTMLElement): string | undefined => {
  const value = (element.style.textAlign || element.getAttribute('align') || '').toLowerCase();
  return ALIGNMENTS.includes(value) ? value : undefined;
};

/**
 * The width of an image. The resize extension of the old editor kept it in `width`, and older
 * versions of it in the style of a wrapper.
 */
export const imageWidth = (image: Element): string | undefined => {
  const attribute = image.getAttribute('width');
  if (attribute) return attribute;
  for (const name of ['style', 'containerstyle', 'wrapperstyle']) {
    const [, width, unit] = /(?:^|;)\s*width:\s*(\d+)(?:\.\d+)?(px|%)/.exec(image.getAttribute(name) ?? '') ?? [];
    if (width) return unit === '%' ? `${width}%` : width;
  }
  return undefined;
};

export const languageOf = (code: Element): string | undefined =>
  /(?:^|\s)language-(\S+)/.exec(code.className)?.[1];

const cleanAttributes = (element: HTMLElement, tag: string): [string, string][] => {
  const kept = (CLEAN_ATTRIBUTES[tag] ?? []).flatMap((name): [string, string][] => {
    const value = element.getAttribute(name);
    return value === null ? [] : [[name, value]];
  });
  const width = tag === 'img' && imageWidth(element);
  if (width) kept.push(['width', width]);
  const language = tag === 'code' && languageOf(element);
  if (language) kept.push(['class', `language-${language}`]);
  const alignment = /^(?:div|p|h[1-6]|td|th)$/.test(tag) && alignmentOf(element);
  if (alignment) kept.push(['align', alignment]);
  return kept;
};

const cleanNode = (node: Node, inPre: boolean): string => {
  if (node.nodeType === Node.TEXT_NODE) {
    // A blank line would end the HTML block in the Markdown source.
    return escapeHtml(node.textContent ?? '').replace(/\n/g, inPre ? '&#10;' : ' ');
  }
  if (!(node instanceof HTMLElement)) return node.textContent ? escapeHtml(node.textContent) : '';
  const tag = node.tagName.toLowerCase() === 'strike' ? 's' : node.tagName.toLowerCase();
  if (tag === 'iframe') {
    const video = parseYoutubeUrl(node.getAttribute('src') ?? '');
    return video ? youtubeEmbedHtml(video) : '';
  }
  const children = cleanChildren(node, inPre || tag === 'pre');
  if (!CLEAN_TAGS.has(tag)) return children;
  const attributes = cleanAttributes(node, tag).map(([name, value]) => ` ${name}="${escapeHtml(value).replace(/\n/g, ' ')}"`).join('');
  if (VOID_TAGS.includes(tag)) return `<${tag}${attributes}>`;
  const checkbox = tag === 'li' && node.dataset.checked !== undefined
    ? `<input type="checkbox"${node.dataset.checked === 'true' ? ' checked' : ''} disabled> `
    : '';
  return `<${tag}${attributes}>${checkbox}${children}</${tag}>`;
};

const cleanChildren = (node: Node, inPre: boolean): string =>
  Array.from(node.childNodes, (child) => cleanNode(child, inPre)).join('');

/**
 * Writes an element as HTML on one line, with only the markup that the article renderer keeps.
 * For what Markdown cannot say, such as merged table cells.
 */
export const toCleanHtml = (element: HTMLElement): string => cleanNode(element, false);
