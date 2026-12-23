import TurndownService from 'turndown';
import { alignmentOf, imageWidth, languageOf, toCleanHtml } from './clean-html';
import { escapeMarkdownAddress, escapeMarkdownText, imageMarkdown, titleMarkdown } from './markdown-text';
import { parseYoutubeUrl, youtubeEmbedHtml } from './youtube';

const HEADINGS = 'h1, h2, h3, h4, h5, h6';
const BLOCKS = `ul, ol, pre, blockquote, table, div, hr, dl, details, figure, iframe, ${HEADINGS}`;
/** Allowed inline HTML that has no Markdown form. */
const INLINE_HTML: (keyof HTMLElementTagNameMap)[] = ['u', 'ins', 'kbd', 'mark', 'q', 'samp', 'var', 'sub', 'sup'];

export const parseHtml = (html: string): HTMLElement =>
  // Without the tag, a script at the start would land in the head.
  new DOMParser().parseFromString(`<body>${html}`, 'text/html').body;

const isList = (element: Element | null | undefined): element is HTMLElement =>
  element?.tagName === 'UL' || element?.tagName === 'OL';

/** `<label><input></label><div>…</div>`, as the old editor saved a task, becomes only its text. */
const simplifyTaskItem = (item: HTMLElement) => {
  item.querySelector(':scope > label')?.remove();
  const text = item.querySelector(':scope > div');
  text?.replaceWith(...text.childNodes);
};

/** The old editor wraps the text of every list item in a paragraph, which would add blank lines. */
const unwrapItemParagraph = (item: HTMLElement) => {
  const [first, ...rest] = item.children;
  if (first?.tagName === 'P' && first instanceof HTMLElement && !alignmentOf(first) && rest.every(isList)) {
    first.replaceWith(...first.childNodes);
  }
};

const prepare = (body: HTMLElement) => {
  body.querySelectorAll('script, style, template, noscript').forEach((element) => element.remove());
  body.querySelectorAll('pre br').forEach((element) => element.replaceWith('\n'));
  body.querySelectorAll<HTMLElement>('li[data-type="taskItem"]').forEach(simplifyTaskItem);
  body.querySelectorAll<HTMLElement>('li').forEach(unwrapItemParagraph);
};

const longestRun = (text: string, character: RegExp): number =>
  Math.max(0, ...Array.from(text.matchAll(character), ([run]) => run.length));

const codeFence = (text: string, language = ''): string => {
  const fence = '`'.repeat(Math.max(3, longestRun(text, /`+/g) + 1));
  return `\n\n${fence}${language}\n${text.replace(/\n$/, '')}\n${fence}\n\n`;
};

/** Every punctuation mark as a character reference, so that Markdown reads none of them. */
const asReferences = (text: string): string =>
  text.replace(/[!-/:-@[-`{-~]/g, (character) => `&#${character.charCodeAt(0)};`);

/**
 * Where an empty comment keeps GitHub-style autolinks from linking an address in raw HTML. They
 * read the decoded text, so references do not help: the `.`, `:` or `@` has to be set apart.
 */
const AUTOLINK_BREAK = /(?=&#(?:46|58|64);)/g;

const inlineCode = (element: Element): string => {
  const text = (element.textContent ?? '').replace(/\r?\n/g, ' ');
  if (!text) return '';
  const isInCell = element.closest('td, th') !== null;
  // In a table, a backslash before `|` cannot be written in a code span: the tag can.
  if (isInCell && text.includes('\\|')) return `<code>${asReferences(text).replace(AUTOLINK_BREAK, '<!---->')}</code>`;
  const fence = '`'.repeat(longestRun(text, /`+/g) + 1);
  const padding = /^`|`$|^ .*[^ ].* $/.test(text) ? ' ' : '';
  const code = `${fence}${padding}${text}${padding}${fence}`;
  // A table reads `\|` as `|`, also in code.
  return isInCell ? code.split('|').join('\\|') : code;
};

const WORD = /[^\s\p{P}\p{S}]/u;
const PUNCTUATION = /[\p{P}\p{S}]/u;

/**
 * Whether Markdown would read `**text**` here. It does not when punctuation just inside the
 * marks meets a letter just outside, or when two marked pieces touch.
 */
const canUseMarks = (element: Element): boolean => {
  const { previousSibling: before, nextSibling: after } = element;
  const isMarked = (node: Node | null) => node instanceof Element && node.matches('strong, b, em, i, s, del, strike');
  if (isMarked(before) || isMarked(after)) return false;
  const inside = (element.textContent ?? '').trim();
  const previous = before?.textContent?.slice(-1) ?? '';
  const next = after?.textContent?.slice(0, 1) ?? '';
  return !(PUNCTUATION.test(inside.slice(0, 1)) && WORD.test(previous))
    && !(PUNCTUATION.test(inside.slice(-1)) && WORD.test(next));
};

const markRule = (mark: string, tag: string): TurndownService.Rule['replacement'] => (content, node) => {
  if (!content.trim()) return content;
  return node instanceof Element && canUseMarks(node) ? `${mark}${content}${mark}` : `<${tag}>${content}</${tag}>`;
};

/** The start of a list item. A list right after another one gets other marks, or they would join. */
const itemPrefix = (item: HTMLElement): string => {
  const list = item.parentElement;
  let isOther = false;
  for (let before = list?.previousElementSibling; before && before.tagName === list?.tagName; before = before.previousElementSibling) {
    isOther = !isOther;
  }
  const { checked } = item.dataset;
  const checkbox = checked === undefined ? '' : `[${checked === 'true' ? 'x' : ' '}] `;
  if (list?.tagName !== 'OL') return `${isOther ? '*' : '-'} ${checkbox}`;
  const number = Number(list.getAttribute('start') ?? 1) + Array.from(list.children).indexOf(item);
  return `${number}${isOther ? ')' : '.'} ${checkbox}`;
};

const listItem = (content: string, item: HTMLElement): string => {
  const prefix = itemPrefix(item);
  const indent = ' '.repeat(prefix.indexOf(' ') + 1);
  const text = content.replace(/^\n+|\n+$/g, '').replace(/\n(?=[^\n])/g, `\n${indent}`);
  return `${(prefix + text).trimEnd()}${item.nextElementSibling ? '\n' : ''}`;
};

const list = (content: string, element: HTMLElement): string => {
  // Markdown lets only some lists follow the text of an item without a blank line.
  const followsText = element.parentElement?.tagName === 'LI'
    && (element.getAttribute('start') ?? '1') === '1'
    && Boolean(element.firstElementChild?.textContent?.trim());
  return `${followsText ? '\n' : '\n\n'}${content}\n\n`;
};

const cellsOf = (row: Element) => Array.from(row.children).filter((cell) => cell instanceof HTMLElement);

/** A Markdown table has one header row, no merged cells and one line of text in each cell. */
const isMarkdownTable = (table: HTMLElement): boolean => {
  const [header, ...rows] = table.querySelectorAll('tr');
  if (!header || table.querySelector('caption')) return false;
  const headerCells = cellsOf(header);
  if (headerCells.length === 0 || headerCells.some((cell) => cell.tagName !== 'TH')) return false;
  if (rows.some((row) => cellsOf(row).length !== headerCells.length)) return false;
  return [header, ...rows].flatMap(cellsOf).every((cell) =>
    !cell.matches('[colspan]:not([colspan="1"]), [rowspan]:not([rowspan="1"])')
    && !cell.querySelector(BLOCKS)
    && cell.querySelectorAll('p').length <= 1
    && !alignmentOf(cell)
    && !Array.from(cell.querySelectorAll('p')).some(alignmentOf))
    // A header cell in a later row would lose its meaning.
    && !rows.some((row) => row.querySelector('th'));
};

const createConverter = (): TurndownService => {
  const service = new TurndownService({
    headingStyle: 'atx',
    hr: '---',
    emDelimiter: '*',
    blankReplacement: (_content, node) => {
      if (node instanceof HTMLElement && node.tagName === 'LI') return listItem('', node);
      return 'isBlock' in node && node.isBlock ? '\n\n' : '';
    },
  });
  service.escape = escapeMarkdownText;

  const rule = (
    name: string,
    filter: TurndownService.Filter,
    replacement: (content: string, element: HTMLElement) => string,
  ) => service.addRule(name, {
    filter,
    replacement: (content, node) => (node instanceof HTMLElement ? replacement(content, node) : content),
  });
  const align = (markdown: string, element: HTMLElement): string => {
    const alignment = alignmentOf(element);
    return alignment ? `\n\n<div align="${alignment}">\n\n${markdown}\n\n</div>\n\n` : `\n\n${markdown}\n\n`;
  };

  rule('paragraph', ['p'], (content, element) => (element.closest('td, th') ? content : align(content, element)));
  rule('division', ['div'], (content, element) => align(content.replace(/^\n+|\n+$/g, ''), element));
  rule('heading', ['h1', 'h2', 'h3', 'h4', 'h5', 'h6'], (content, element) => {
    // Closing `#` characters are not shown.
    const text = content.replace(/(^|\s)(#+)$/, '$1\\$2');
    return align(`${'#'.repeat(Number(element.tagName[1]))} ${text}`, element);
  });
  rule('lineBreak', 'br', (_content, element) => {
    if (element.closest(`td, th, ${HEADINGS}`)) return '<br>';
    return element.nextSibling ? '\\\n' : '';
  });
  rule('quote', 'blockquote', (content) =>
    `\n\n${content.replace(/^\n+|\n+$/g, '').replace(/^/gm, '> ').replace(/^> $/gm, '>')}\n\n`);
  rule('list', ['ul', 'ol'], list);
  rule('listItem', 'li', listItem);
  rule('codeBlock', 'pre', (_content, element) => {
    const code = element.querySelector('code');
    return codeFence(element.textContent ?? '', code ? languageOf(code) : undefined);
  });
  rule('code', (node) => node.nodeName === 'CODE' && !node.closest('pre'), (_content, element) => inlineCode(element));
  service.addRule('bold', { filter: ['strong', 'b'], replacement: markRule('**', 'strong') });
  service.addRule('italic', { filter: ['em', 'i'], replacement: markRule('*', 'em') });
  service.addRule('struck', { filter: ['s', 'del'], replacement: markRule('~~', 'del') });
  service.addRule('oldStruck', { filter: (node) => node.nodeName === 'STRIKE', replacement: markRule('~~', 'del') });
  rule('inlineHtml', INLINE_HTML, (content, element) => {
    const tag = element.tagName.toLowerCase();
    return content.trim() ? `<${tag}>${content}</${tag}>` : content;
  });
  rule('link', (node) => node.nodeName === 'A' && node.hasAttribute('href'), (content, element) => {
    const caption = titleMarkdown(element.getAttribute('title') ?? '');
    return content.trim() ? `[${content}](${escapeMarkdownAddress(element.getAttribute('href') ?? '')}${caption})` : content;
  });
  rule('image', 'img', (_content, element) => {
    const attribute = (name: string) => element.getAttribute(name) ?? '';
    const image = imageWidth(element) || element.hasAttribute('height')
      ? toCleanHtml(element)
      : imageMarkdown(attribute('src'), attribute('alt'), attribute('title'));
    const isBlock = Array.from(element.parentElement?.children ?? []).some((sibling) => sibling.matches(`p, ${BLOCKS}`));
    return isBlock ? `\n\n${image}\n\n` : image;
  });
  rule('embed', 'iframe', (_content, element) => {
    const video = parseYoutubeUrl(element.getAttribute('src') ?? '');
    return video ? `\n\n${youtubeEmbedHtml(video)}\n\n` : '';
  });
  rule('table', 'table', (_content, table) => {
    if (!isMarkdownTable(table)) return `\n\n${toCleanHtml(table)}\n\n`;
    const [header, ...rows] = Array.from(table.querySelectorAll('tr'), (row) =>
      `| ${cellsOf(row).map((cell) => service.turndown(cell).replace(/\n+/g, ' ')).join(' | ')} |`);
    const divider = `|${' --- |'.repeat(cellsOf(table.querySelectorAll('tr')[0]).length)}`;
    return `\n\n${[header, divider, ...rows].join('\n')}\n\n`;
  });
  rule('keptBlock', ['dl', 'details', 'figure'], (_content, element) => `\n\n${toCleanHtml(element)}\n\n`);
  return service;
};

/**
 * Converts an article of the old rich-text editor. What Markdown cannot say stays as the inline
 * HTML that the article renderer allows. See `conversion-loss.ts` for what is lost.
 */
export const htmlToMarkdown = (html: string): string => {
  const body = parseHtml(html);
  prepare(body);
  return createConverter().turndown(body);
};
