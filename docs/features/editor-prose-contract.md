# Editor prose contract

## What this solves

Articles are written as Markdown in the admin and shown to readers on Ducth.dev.
Articles from before the Markdown editor are still stored as HTML.
`packages/editor-prose` is the shared **read-only rendering contract** between
the two applications: one renderer, one React wrapper and one stylesheet, so the
admin preview and the public article give the same HTML.

```mermaid
flowchart LR
  Editor["Admin Markdown editor"] --> Content["Post content + contentFormat in CMS"]
  Mcp["AI client over MCP"] --> Content
  Content --> Preview["Admin preview\nArticleProse"]
  Content --> Site["Ducth.dev article\nArticleProse"]
  Package["packages/editor-prose\nrenderArticleHtml + ArticleProse + styles.css"] --> Preview
  Package --> Site
```

## Package API

```tsx
import { ArticleProse } from 'editor-prose';
import 'editor-prose/styles.css';

<ArticleProse content={post.content} format={post.contentFormat} />
```

`renderArticleHtml(content, format)` is the same renderer without React. It needs
no DOM, so the server and the browser give the same output.

| `format` | Result |
| --- | --- |
| exactly `html` | The stored HTML, unchanged and **not sanitized**, in `<div class="article-prose">` |
| anything else, also missing | Rendered as GitHub-style Markdown and reduced to the allowlist, in `<div class="article-prose" data-format="markdown">` |

Both applications use the local `file:../../packages/editor-prose` dependency.
The public app imports the stylesheet once in `apps/ducth-dev-website/src/App.tsx`.
The admin imports it in
`apps/web/src/app/admin/components/inputs/markdown-editor/article-preview-dialog.tsx`.

## Markdown safety

The API stores Markdown exactly as it was sent. The renderer is the only barrier
between an article and its readers:

- `packages/editor-prose/src/allowlist.ts` lists every element, attribute and
  address that may remain. It does not extend the default schema of
  `rehype-sanitize`, so an upgrade cannot allow more. **Any change to it needs a
  security review.**
- `script` and `style` lose their content. Other elements that are not listed
  lose the tag and keep their text.
- An `iframe` stays only for a YouTube embed, and is rebuilt from the video id and
  the start time on `youtube-nocookie.com`. An `input` stays only as a disabled
  checkbox.
- Markdown that cannot be rendered, for example because it is nested too deeply,
  is shown as escaped source.

Any other consumer of the public GraphQL `content` must sanitize Markdown itself.

## Stylesheet coverage

The stylesheet uses `.article-prose` as its only root. Rules for rendered Markdown
are scoped to `.article-prose[data-format='markdown']`, so old articles look as
they did before.

| Content | Selector |
| --- | --- |
| Headings, paragraphs, links, quotations, lists | Semantic HTML. `h1`, `h4` to `h6` and list markers only for Markdown |
| Inline and block code | `code`, `pre`, and syntax-highlighted child markup |
| Images and figures | `img`, `figure`, `figcaption` |
| Tables | Plain `table` for Markdown, `table.tiptap-table` for old HTML |
| Task lists | `.contains-task-list` and `.task-list-item` for Markdown, `[data-type="taskList"]` for old HTML |
| Underline, strike, highlight | `u`, `del`, `s`, `mark` |
| Subscript and superscript | `sub`, `sup` |
| Mermaid diagrams | `pre > code.language-mermaid`, see the package README |
| Video embeds | `iframe` and `.iframe-wrapper` |

The contract deliberately does not use Tailwind Typography classes such as
`prose`. That avoids each application getting a different reader experience from
its Tailwind setup.

## Theme-token boundary

`article-prose.css` consumes CSS custom properties, including `--space-*`,
`--fg`, `--ink-deep`, `--accent`, `--surface`, `--border`, `--muted`,
`--bg`, and display/mono font variables. The **consumer** owns the visual
theme and must provide compatible values; the package owns typographic rhythm,
semantic element behavior, and extension selectors.

This lets Ducth.dev present its editorial brand and the admin retain a
DaisyUI-oriented shell without duplicating document-element rules. A missing
token is a consumer-integration defect, not a reason to fork shared styles.

### Current parity status

Ducth.dev defines the tokens in `apps/ducth-dev-website/src/App.css`. The admin
maps them to daisyUI variables in `apps/web/src/app/admin/admin.css`: the spacing
is the same, while colours and fonts follow the admin theme. The preview therefore
has the structure and rhythm of the public page, not its brand.

## Working in the admin

`apps/web/src/app/admin/components/inputs/markdown-editor/` holds the editor:

- `markdown-editor.tsx` is CodeMirror 6 on the Markdown source. Vim keys are on
  until the author switches them off; the choice is kept in the browser. `Tab` is
  not bound, so keyboard users can leave the editor.
- `markdown-commands.ts` has the toolbar commands. Underline, highlight,
  subscript, superscript and alignment insert HTML that the allowlist permits.
- `image-upload.ts` uploads pasted, dropped and chosen images. Save is off
  meanwhile.
- `html-to-markdown.ts` and `conversion-loss.ts` turn an old article into Markdown
  and list what that loses.

An old article opens as a Markdown draft, but the form keeps the stored HTML until
the author edits the draft or chooses **Convert without editing**. Saving then
lists the losses and asks. The API copies the old HTML once to the column
`original_html`, which no API returns.

## Change and verification workflow

1. Change the renderer, the allowlist or the stylesheet in `packages/editor-prose/`.
2. Extend its tests. `pnpm test` covers the HTML; `pnpm test:browser` covers in
   Chromium what jsdom cannot show: that no script ran, that a diagram was drawn,
   and what the styles look like.
3. Reinstall the local dependency in both applications (`pnpm install`), and run
   their tests. The tests named `(AC12)` check that the public page and the admin
   preview give the same article HTML.
4. Build both applications before merging.
