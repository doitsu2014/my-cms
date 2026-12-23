import { renderArticleHtml } from 'editor-prose';
import { alignmentOf } from './clean-html';
import { htmlToMarkdown, parseHtml } from './html-to-markdown';
import { parseYoutubeUrl } from './youtube';

export interface ArticleConversion {
  markdown: string;
  /** One sentence for each kind of markup that Markdown does not keep. Empty when nothing is lost. */
  losses: string[];
}

const KNOWN_LOSSES = {
  textColour: 'Text colour. The text stays.',
  highlightColour: 'Highlight colour. Highlighted text gets the one colour of the theme.',
  tableWidths: 'Table and column widths.',
  linkTarget: 'Links that open in a new tab or are marked "nofollow". They open in the same tab.',
  blankParagraphs: 'Extra blank paragraphs.',
  videoOptions: 'Video size and player options, except the start time.',
  taskCheckboxes: 'Task checkboxes that readers can click. They are shown read-only.',
  customHtml: 'Custom HTML: styles, classes, ids, forms, other embeds and scripts. Text stays, except in scripts and styles.',
} as const;

type KnownLoss = keyof typeof KNOWN_LOSSES;
type ReportLoss = (loss: KnownLoss) => void;

const KEPT_TAGS = new Set([
  'a', 'b', 'blockquote', 'br', 'code', 'dd', 'del', 'details', 'div', 'dl', 'dt', 'em', 'figcaption', 'figure', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6',
  'hr', 'i', 'img', 'ins', 'kbd', 'li', 'mark', 'ol', 'p', 'pre', 'q', 's', 'samp', 'span', 'strike', 'strong', 'sub', 'summary', 'sup',
  'table', 'tbody', 'td', 'tfoot', 'th', 'thead', 'tr', 'u', 'ul', 'var',
  // Column widths are reported from their attributes.
  'col', 'colgroup',
]);
const CUSTOM_HTML_TAGS = new Set([
  'audio', 'button', 'canvas', 'embed', 'form', 'iframe', 'input', 'link', 'meta', 'noscript', 'object', 'option', 'script', 'select', 'source',
  'style', 'svg', 'template', 'textarea', 'video',
]);
/** Classes and attributes that the old editor wrote and that have no effect of their own. */
const EDITOR_CLASS = /^(?:rounded|max-w-full|h-auto|text-primary|underline|code-block|tiptap-table|language-.+|hljs.*)$/;
const EDITOR_ATTRIBUTES = new Set(['data-type', 'data-checked', 'data-youtube-video', 'containerstyle', 'wrapperstyle']);
const KEPT_ATTRIBUTES: Record<string, string[]> = {
  a: ['href', 'title'],
  details: ['open'],
  img: ['src', 'alt', 'title', 'width', 'height'],
  ol: ['start'],
  td: ['colspan', 'rowspan'],
  th: ['colspan', 'rowspan', 'scope'],
};
const SAFE_ADDRESS = /^(?:https?:|mailto:|(?![a-z][a-z\d+.-]*:))/i;

const isTableTag = (tag: string) => /^(?:table|col|colgroup|t[dhr])$/.test(tag);

const reportStyles = (element: HTMLElement, tag: string, report: ReportLoss) => {
  for (const name of Array.from(element.style)) {
    const value = element.style.getPropertyValue(name);
    if (name === 'color') {
      if (value !== 'inherit') report('textColour');
    } else if (name === 'background-color') report('highlightColour');
    else if (isTableTag(tag) && name === 'width') report('tableWidths');
    // The old editor gives every table and column a `min-width`.
    else if (isTableTag(tag) && name === 'min-width') continue;
    else if (tag === 'img' && (name === 'width' || name === 'height')) continue;
    else if (name.startsWith('text-align')) {
      if (!alignmentOf(element) || element.matches('p, div, td, th, h1, h2, h3, h4, h5, h6')) continue;
      report('customHtml');
    } else report('customHtml');
  }
};

/** Reports the attributes of an element, and returns the ones it does not know. */
const reportAttributes = (element: HTMLElement, tag: string, report: ReportLoss): string[] => {
  const unknown: string[] = [];
  for (const { name, value } of Array.from(element.attributes)) {
    if (name === 'style') reportStyles(element, tag, report);
    else if (name === 'class') {
      if (Array.from(element.classList).some((className) => !EDITOR_CLASS.test(className))) report('customHtml');
    } else if (name === 'id' || name.startsWith('on')) report('customHtml');
    else if (name === 'data-color') report('highlightColour');
    else if (name === 'colwidth' || (isTableTag(tag) && name === 'width')) report('tableWidths');
    else if (tag === 'a' && (name === 'target' || name === 'rel')) {
      if (value === '_blank' || /\bnofollow\b/.test(value)) report('linkTarget');
    } else if (name === 'align' && tag !== 'img') continue;
    else if ((name === 'href' || name === 'src') && !SAFE_ADDRESS.test(value.trim())) unknown.push(`${name}="${value.trim().split(':')[0]}:…"`);
    else if (!EDITOR_ATTRIBUTES.has(name) && !KEPT_ATTRIBUTES[tag]?.includes(name)) unknown.push(name);
  }
  return unknown;
};

const hasVideoOptions = (frame: HTMLElement): boolean => {
  const query = new URL(frame.getAttribute('src') ?? '', 'https://invalid.invalid').searchParams;
  return Array.from(query.keys()).some((name) => name !== 'start' && name !== 'v')
    || (frame.getAttribute('width') ?? '640') !== '640'
    || (frame.getAttribute('height') ?? '360') !== '360';
};

const isBlankParagraph = (element: HTMLElement): boolean =>
  element.matches('p, h1, h2, h3, h4, h5, h6')
  && !element.textContent?.trim()
  && !element.querySelector('img, iframe')
  // A blank paragraph in a cell or an item is how the old editor saves an empty one.
  && !(element.matches('td > :only-child, th > :only-child, li > :only-child, li > div > :only-child'));

/** Lists what the conversion drops. Anything it does not know is reported by name. */
export const findLosses = (html: string): string[] => {
  const known = new Set<KnownLoss>();
  const other = new Set<string>();
  const report: ReportLoss = (loss) => known.add(loss);

  for (const element of Array.from(parseHtml(html).querySelectorAll('*'))) {
    const tag = element.tagName.toLowerCase();
    if (element.closest('svg, li[data-type="taskItem"] > label')) {
      report(element.closest('svg') ? 'customHtml' : 'taskCheckboxes');
    } else if (tag === 'iframe' && parseYoutubeUrl(element.getAttribute('src') ?? '')) {
      if (element instanceof HTMLElement && hasVideoOptions(element)) report('videoOptions');
    } else if (CUSTOM_HTML_TAGS.has(tag)) {
      report('customHtml');
    } else if (!KEPT_TAGS.has(tag) || !(element instanceof HTMLElement)) {
      other.add(`<${tag}>`);
    } else {
      if (isBlankParagraph(element)) report('blankParagraphs');
      if (element.closest('pre, code') !== element && element.closest('code') && tag !== 'br') other.add(`<${tag}> in code`);
      reportAttributes(element, tag, report).forEach((name) => other.add(name));
    }
  }

  const losses: string[] = (Object.keys(KNOWN_LOSSES) as KnownLoss[])
    .filter((loss) => known.has(loss))
    .map((loss) => KNOWN_LOSSES[loss]);
  if (other.size > 0) losses.push(`Other markup: ${Array.from(other).join(', ')}. The text stays.`);
  return losses;
};

const visibleText = (html: string): string => {
  const body = parseHtml(html);
  body.querySelectorAll('script, style, template, noscript').forEach((element) => element.remove());
  return (body.textContent ?? '').replace(/\s+/g, '');
};

/** Converts the stored HTML of an article, and says what that loses. */
export const convertArticle = (html: string): ArticleConversion => {
  const losses = findLosses(html);
  let markdown: string;
  try {
    markdown = htmlToMarkdown(html);
  } catch {
    // Very deep nesting overflows the stack. HTML is also valid Markdown source.
    return { markdown: html, losses: [...losses, 'This article is too deeply nested to convert. The editor shows its HTML.'] };
  }
  if (visibleText(renderArticleHtml(markdown, 'markdown')) !== visibleText(html)) {
    losses.push('Some text looks different after the conversion. Compare both versions before you save.');
  }
  return { markdown, losses };
};
