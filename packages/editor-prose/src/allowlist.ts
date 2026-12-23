import type { Options as SanitizeSchema } from 'rehype-sanitize';

/**
 * The only HTML a Markdown article may contain. It is the barrier between an article and its
 * readers, so any change here needs a security review.
 *
 * It is written out in full, and does not extend the default schema of `rehype-sanitize`, so
 * that upgrading that package cannot allow more. Everything not listed is removed: an unlisted
 * element loses its tag but keeps its text.
 *
 * `iframe` and `input` are allowed here only to reach `restrictEmbeds` in `render-article.ts`,
 * which rebuilds or removes them.
 */
export const allowlist: SanitizeSchema = {
  tagNames: [
    // Text
    'a', 'b', 'br', 'code', 'del', 'em', 'i', 'ins', 'kbd', 'mark', 'q', 's', 'samp', 'span', 'strong', 'sub', 'sup', 'u', 'var',
    // Blocks
    'blockquote', 'dd', 'details', 'div', 'dl', 'dt', 'figcaption', 'figure', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'hr', 'li', 'ol', 'p', 'pre', 'section', 'summary', 'ul',
    // Tables
    'table', 'thead', 'tbody', 'tfoot', 'tr', 'th', 'td',
    // Media
    'img', 'input', 'iframe',
  ],
  attributes: {
    '*': ['title', 'lang', 'dir'],
    // The id, data and aria values are the ones that footnotes generate.
    a: ['href', ['id', /^user-content-/], 'dataFootnoteRef', 'dataFootnoteBackref', 'ariaLabel', ['ariaDescribedBy', 'footnote-label']],
    code: [['className', /^language-./]],
    details: ['open'],
    div: ['align'],
    h1: ['align'],
    h2: ['align', ['id', 'footnote-label']],
    h3: ['align'],
    h4: ['align'],
    h5: ['align'],
    h6: ['align'],
    iframe: ['src'],
    img: ['src', 'alt', 'width', 'height', 'align'],
    input: ['type', 'checked', 'disabled'],
    li: [['className', 'task-list-item'], ['id', /^user-content-/]],
    ol: ['start', ['className', 'contains-task-list']],
    p: ['align'],
    section: ['dataFootnotes', ['className', 'footnotes']],
    td: ['align', 'colSpan', 'rowSpan'],
    th: ['align', 'colSpan', 'rowSpan', 'scope'],
    ul: [['className', 'contains-task-list']],
  },
  protocols: {
    href: ['http', 'https', 'mailto'],
    src: ['http', 'https'],
  },
  // These lose their content too.
  strip: ['script', 'style'],
  // `remark-rehype` already prefixes the ids it generates. A second prefix would break the
  // links between a footnote and its reference.
  clobberPrefix: '',
  clobber: [],
  allowComments: false,
  allowDoctypes: false,
};
