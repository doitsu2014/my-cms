# editor-prose

Shared renderer, React wrapper and CSS contract for articles, in Markdown or in the HTML of the
former TipTap editor. See `docs/features/editor-prose-contract.md` for the rendering and safety rules.

## What is in scope

`article-prose.css` styles the article wrapper, headings, paragraphs, links,
blockquotes, ordered and unordered lists, inline and block code, separators,
pull quotes, figures and images, tables, task lists, inline marks,
subscript/superscript, and YouTube embeds. It deliberately does not use
Tailwind Typography.

Mermaid diagrams are an optional browser-only enhancement of code blocks in the
language `mermaid`:

````markdown
```mermaid
flowchart LR
  A[Start] --> B[End]
```
````

An old HTML article has the same block as `<pre><code class="language-mermaid">`.
Authors insert one with the **Mermaid diagram** button of the admin editor and use
the preview to see it drawn. Source stays authoritative: it is available during
loading and failures, and is never replaced by generated SVG. The renderer dynamically
loads Mermaid only when an article contains the exact `language-mermaid` class.
It rejects Mermaid directives and YAML frontmatter, uses strict rendering with
fixed application configuration, limits source to 50,000 characters and graph
edges to 500, and presents generated SVG through an inert local Blob image.

## Usage

```tsx
import { ArticleProse } from 'editor-prose';
import 'editor-prose/styles.css';

<ArticleProse content={post.content} format={post.contentFormat} />;
```

## Update flow

Edit `src/article-prose.css` for the styles, or `src/render-article.ts` and `src/allowlist.ts` for the
HTML. A change to the allowlist needs a security review. Then run `pnpm test` and `pnpm test:browser`
(once before: `pnpm exec playwright install chromium`), and reinstall the local
`file:` dependency in both downstream apps (`apps/ducth-dev-website` and
`apps/web`). Run each app's tests and build before committing so both consumers
continue to render the same contract.

## Non-goals

This package does not use Tailwind Typography and does not inject CSS through
JavaScript. Consumers import the stylesheet once in their application entry
chain and supply the design tokens used by the contract.
