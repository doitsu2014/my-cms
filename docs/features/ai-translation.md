# Post translation

## Purpose and scope

A post translation is a localized version of an existing post: title, preview
and article content, stored in `post_translations` and served to the
public site. The server calls no AI provider. Translations are produced by the
author's own AI platform through MCP, or typed in by hand in the admin form.
Category translations are authored through normal category editing.

New and changed translations are always GitHub-style Markdown
(`contentFormat: "markdown"`). A source or an existing translation from before
the Markdown editor may still be `html`.

The implementation spans:

- MCP tool: `apps/api/domain_mcp/src/handlers/tools.rs` (`save_post_translation`)
- Save use case: `apps/api/domain_posts/src/handlers/post/translate/save.rs`
- Validation: `apps/api/domain_posts/src/handlers/post/translate/translation_validator.rs`
- Format rule: `apps/api/domain_posts/src/domain/content_format.rs`
- Admin editing: `apps/web/src/app/admin/blogs/blog-form.tsx` (**Translations** tab)
- Public fallback: `apps/ducth-dev-website/src/lib/i18n/getLocalizedPost.ts`

## MCP flow

```mermaid
sequenceDiagram
  participant Client as "MCP client (author's AI platform)"
  participant MCP as "domain_mcp"
  participant Posts as "domain_posts"
  participant DB as "PostgreSQL"
  Client->>MCP: get_post {id}
  MCP->>Posts: read post
  Posts-->>Client: title, previewContent, content, contentFormat, availableLanguages
  Note over Client: the client's AI translates
  Client->>MCP: save_post_translation {id, language, title, previewContent, content, contentFormat: markdown}
  MCP->>Posts: validate, then upsert in one transaction
  Posts->>DB: insert or update post_translations
  MCP-->>Client: {translationId, language, replaced}
  Client->>MCP: get_post {id, language}
```

`save_post_translation` is a mutating tool: it needs `MCP_MUTATIONS_ENABLED=true`
and a caller with the writer or administrator role. Arguments are listed in
[mcp.md](mcp.md).

## Validation

Before anything is written, the server checks the pushed translation against
the source post. A failing translation is refused with a readable error and
nothing is stored.

- Title and content are non-empty after trimming.
- Format: `contentFormat` must be `markdown`. The one exception is text that is
  byte-identical to the stored translation and not declared in another format: it
  is kept as it is, and the checks below do not run.
- Coverage: paragraphs outside lists and tables, list items and table cells are
  counted the same way in HTML and in Markdown. When the source has any, the
  translation needs at least `max(1, source / 2)` of them.
- Structure: raw HTML elements in the translation must also be in the source. For
  a Markdown source that means its raw HTML. Markdown itself needs none.
- Active content: `on…=` attributes and `javascript:`, `vbscript:` or `data:`
  addresses are refused, even if the source has them.
- Readability: a source or translation whose unclosed HTML tags cannot all be read
  in linear time is refused. Ordinary HTML never comes near this limit.
- Parsing cost: a Markdown source or translation is refused before it is parsed
  when one line nests more than 100 quotes and lists (half the columns of its
  indentation count too), a link title is open for more than 20 lines, or the
  tables could have more than 500,000 cells. These would take the parser
  quadratic time or gigabytes of memory. The checks also look inside code blocks.

Code blocks and inline code are not read as HTML, so an article about HTML can be
translated. These checks give the client an early answer. They are not a
sanitizer: readers are protected by the allowlist of the renderer, see
[editor-prose-contract.md](editor-prose-contract.md).

## Create or replace

The language is matched case-insensitively. If the post already has a
translation for it, that row is updated in place (its `id` and stored
`language_code` are kept) and the result says `replaced: true`. If several rows
differ only by case (for example `de` and `DE`), the one with the lowest `id`
is updated and the others are left as they are. Otherwise a row is inserted
(`replaced: false`). The slug is derived from the title; a missing
`previewContent` is stored as empty.

Replacing an `html` translation converts it: the server first copies the old HTML
to the column `original_html`. That happens once; later saves never change the
copy, and no API returns it.

Each save writes one log line with the post id, language, `replaced` and the
authenticated actor's email; title and content are never logged.

## Manual editing

In the admin post form, the **Translations** tab adds, edits and removes
localized versions by hand, with the same Markdown editor as the article. Saving
the post saves its translations. A translation that is sent without its `id`
updates the stored one of the same language, ignoring letter case, and a language
that is missing from a sent `translations` list is deleted. Editors
should review terminology, links and the rendered article before publishing.

## Public-site resolution and safety

Ducth.dev queries a post and translations over immutable GraphQL, with the
`contentFormat` of each body. For the selected language, it uses the translated
title and preview when present. It uses translated content when it is

- Markdown that is not blank, or
- HTML with a paragraph or a Mermaid diagram. This prevents a known incomplete
  headings-only translation from being published.

Otherwise it falls back to the content **and format** of the source.

`ArticleProse` reduces Markdown to an allowlist. Content whose format is exactly
`html` is written before that and is still rendered unsanitized; the API accepts
no new text in that format. The exposure of translations pushed through
`save_post_translation` is tracked in
[mcp-security-review.md](mcp-security-review.md).
