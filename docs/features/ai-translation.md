# Post translation

## Purpose and scope

A post translation is a localized version of an existing post: title, preview
and HTML article content, stored in `post_translations` and served to the
public site. The server calls no AI provider. Translations are produced by the
author's own AI platform through MCP, or typed in by hand in the admin form.
Category translations are authored through normal category editing.

The implementation spans:

- MCP tool: `apps/api/domain_mcp/src/handlers/tools.rs` (`save_post_translation`)
- Save use case: `apps/api/domain_posts/src/handlers/post/translate/save.rs`
- Validation: `apps/api/domain_posts/src/handlers/post/translate/translation_validator.rs`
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
  Posts-->>Client: title, previewContent, content, availableLanguages
  Note over Client: the client's AI translates
  Client->>MCP: save_post_translation {id, language, title, previewContent, content}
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
- Paragraph coverage: when the source has `<p>` paragraphs, the translation
  needs at least `max(1, source / 2)` of them.
- HTML structure: if the source contains an HTML element, the translation must
  contain one too, and it may use only element names the source uses (adding
  `<em>`, `<strong>` or `<br>` the source lacks is refused).
- Active content: `on*=` event-handler attributes and `javascript:` URLs are
  allowed only where the source already has them, by count. For each handler
  name (case-insensitive) and for `javascript:`, the translation may not have
  more than the source. A source with none allows none.

These are regex checks, not an HTML sanitizer; see the Translation write row
in [mcp-security-review.md](mcp-security-review.md).

## Create or replace

The language is matched case-insensitively. If the post already has a
translation for it, that row is updated in place (its `id` and stored
`language_code` are kept) and the result says `replaced: true`. If several rows
differ only by case (for example `de` and `DE`), the one with the lowest `id`
is updated and the others are left as they are. Otherwise a row is inserted
(`replaced: false`). The slug is derived from the title; a missing
`previewContent` is stored as empty.

Each save writes one log line with the post id, language, `replaced` and the
authenticated actor's email; title and content are never logged.

## Manual editing

In the admin post form, the **Translations** tab adds, edits and removes
localized versions by hand. Saving the post saves its translations. Editors
should review terminology, links and the rendered article before publishing.

## Public-site resolution and safety

Ducth.dev queries a post and translations over immutable GraphQL. For the
selected language, it uses the translated title and preview when present, and
uses translated content only when its HTML has a paragraph tag; otherwise it
falls back to source content. This prevents a known incomplete headings-only
translation from being published.

The result is rendered by `ArticleProse` with `dangerouslySetInnerHTML`.
Translation and editor output must therefore be trusted, sanitized CMS content.
Do not introduce untrusted HTML sources without server-side sanitization and a
documented allowlist.
Translations pushed through `save_post_translation` come from an external AI and
are checked only by the validation rules above; their exposure is tracked in
[mcp-security-review.md](mcp-security-review.md).
