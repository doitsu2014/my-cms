/** Characters that end a link or image address early, or that Markdown would read. */
const ADDRESS_ESCAPES: Record<string, string> = {
  ' ': '%20', '\n': '', '\t': '', '<': '%3C', '>': '%3E', '\\': '%5C', '(': '\\(', ')': '\\)',
};

export const escapeMarkdownAddress = (address: string): string =>
  address.trim().replace(/[ \n\t<>\\()]/g, (character) => ADDRESS_ESCAPES[character]);

const escapeWords = (text: string): string =>
  text
    .replace(/[\\`*_[\]~|]/g, '\\$&')
    .replace(/<(?=[a-z/!?])/gi, '\\<')
    .replace(/&(?=#?\w+;)/g, '\\&');

const BARE_ADDRESS = /((?:https?:\/\/|www\.)[^\s<]+)/i;

/**
 * Markdown makes a link of a bare address and reads it as it is, also its backslashes. An
 * address that needs escapes gets one at its start, so that it is read as text first.
 */
const escapeAddress = (address: string): string => {
  if (!/[\\`*[\]~|&]/.test(address)) return address;
  return escapeWords(address).replace(/^(https?|www)/i, '$1\\');
};

/** Escapes text so that Markdown shows it as it is, wherever it stands on a line. */
export const escapeMarkdownText = (text: string): string =>
  text
    .split(BARE_ADDRESS)
    .map((part, index) => (index % 2 === 1 ? escapeAddress(part) : escapeWords(part)))
    .join('')
    // Before a link, `!` would turn it into an image.
    .replace(/!$/, '\\!')
    // Headings, quotes, lists and rules, which only count at the start of a line.
    .replace(/^(\s*)([-+=#>])/, '$1\\$2')
    .replace(/^(\s*\d+)([.)])(?=\s|$)/, '$1\\$2');

/**
 * The title of a link or image, after its address. Markdown reads only escapes and character
 * references in it; a `|` would also end a table cell, and a blank line the whole link.
 */
export const titleMarkdown = (title: string): string =>
  title ? ` "${title.replace(/[\\"&|]/g, '\\$&').replace(/[\r\n]+/g, ' ')}"` : '';

export const imageMarkdown = (address: string, alt = '', title = ''): string => {
  const caption = titleMarkdown(title);
  return `![${escapeMarkdownText(alt)}](${escapeMarkdownAddress(address)}${caption})`;
};
