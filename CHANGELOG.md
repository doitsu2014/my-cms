# Changelog

All notable changes to My-CMS are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Admin: articles and translations are written as Markdown, with Vim keys (can be switched off), a toolbar, Mermaid diagrams, and images pasted or dropped into the text. An old HTML article opens as a Markdown draft with a list of what the conversion loses. It stays HTML until the author edits it and confirms, and the API then keeps the old HTML as a backup. See `docs/features/editor-prose-contract.md`.
- API: posts and post translations have a `contentFormat`, `html` (all existing rows) or `markdown`. REST, GraphQL and MCP return it.
- `editor-prose` renders Markdown for the public site and the admin preview, reduced to a fixed list of allowed HTML.
- MCP: `get_post` declares an `outputSchema` and returns the post as `structuredContent`, next to the unchanged JSON text. Errors and other tools keep their form. `MCP_MAX_RESULT_BYTES` still measures the text only, so the response body of `get_post` is about twice as large for the same limit. See `docs/features/mcp.md`.
- MCP: `get_post` takes `includeTranslations` (boolean, default `true`); `false` leaves out the `translations` array and keeps the source `content`, so a large post can be read in parts (`includeTranslations: false`, then `language`).
- MCP: `MCP_MAX_RESULT_BYTES` (default 8 MiB, positive integer) caps a tool result; a larger result is refused with `RESULT_TOO_LARGE` (never truncated) and tells the caller how to read in parts.
- MCP: each tool call logs `tool`, `outcome`, `result_bytes`, `duration_ms` and `user_agent`, and `initialize` logs `client_name` and `client_version` (no arguments, content or tokens).
- MCP: `get_post` now returns `availableLanguages` and takes `language` (one translation) and `includeContent` (drop bodies). See the Tools table in `docs/features/mcp.md`.
- MCP: new mutating tool `save_post_translation` (`id`, `language`, `title`, `content`, optional `previewContent`) saves a translation produced by the client's own AI. It creates the language or replaces the existing one (matched case-insensitively) after checking paragraph coverage and HTML structure against the source (element names limited to the source's; `on*=` handlers and `javascript:` URLs only where the source has them, by count). See `docs/features/ai-translation.md`.
- MCP: every tool in `tools/list` now carries `annotations` (`readOnlyHint`; write tools also `destructiveHint`, `idempotentHint`), and the `get_post` / `edit_post` descriptions explain the read, revise, save flow with `rowVersion`. See "Read, revise, save with an AI harness" in `docs/features/mcp.md`.

### Changed

- **Breaking (MCP):** `create_post` and `save_post_translation` require `contentFormat: "markdown"`, and `edit_post` requires it with `content`. HTML is no longer accepted. A client with an older tool list is refused with `New or changed content must be Markdown. Send contentFormat "markdown".` and must refresh its tools. `get_post` returns `contentFormat` for the post and each translation, also in its `outputSchema`.
- **Breaking (REST):** `POST /posts` and `PUT /posts` refuse new or changed content without `contentFormat: "markdown"`. Unchanged text is accepted as before. `PUT /posts` also refuses a translation `id` of another post, and a translation without `id` now updates the stored one of the same language.
- **Breaking (GraphQL):** `/posts/graphql/mutable` has no create, update or delete mutations for posts and post translations any more. Use REST or MCP.
- Checks on pushed translations work for Markdown and HTML sources: they count list items and table cells too, and refuse every event handler and `javascript:`, `vbscript:` or `data:` address. Markdown that would take quadratic time or too much memory to parse (quotes and lists nested more than 100 deep, a link title over more than 20 lines, tables of more than 500,000 cells) is refused. See `docs/features/ai-translation.md`.
- **Release order:** deploy the API, then the site, then the admin, each pinned to its own image. The images built on merge are tagged `sha-` plus the first 7 characters of the merge commit; only images built for a GitHub release carry the full SHA. Tell authors before the release: between the API and the admin deploy, saving a changed article in the old admin fails, and it shows only "Failed to save post", without the reason. Never go back to an older site or API once Markdown has been saved.
- MCP: `initialize` negotiates the protocol version: it echoes `2025-03-26` or `2025-06-18`, and answers `2025-06-18` to anything else (it always answered `2025-03-26` before). The `mcp client` log line gains `protocol_version`, the version the client asked for.
- MCP: every `get_post` error text now ends with ` Next step: <action>` (the code and message before it are unchanged). The last-resort empty-result guard now reads `INTERNAL: empty tool result` (the old text named only `get_post`) and applies to every tool.
- MCP: `get_post` for an unknown post id now returns `NOT_FOUND: post <id> not found` (was `DOMAIN: Not found`).
- MCP: `get_post` rejects a non-string `language` and a non-boolean `includeContent` with `VALIDATION` (they were ignored before).
- MCP: `get_post` with `includeContent: false` adds `contentOmitted: true`.
- MCP: `initialize` reports `serverInfo.version` as `<version>+<short commit sha>` (`+unknown` without a build sha). The image build takes `MY_CMS_BUILD_SHA`.
- MCP: `edit_post` (and `publish_post`, `assign_tags_to_post`) now ignores fields it does not advertise and refuses a `translations` argument with `VALIDATION`; use `save_post_translation` to change translations.

- Dependencies, CI and coverage: Rust and JavaScript dependencies raised to their latest releases (held-back packages and the reasons are in `docs/development/dependencies.md`); Rust pinned to 1.97 via `apps/api/rust-toolchain.toml`; Node 24 images; CI now runs all Rust tests (including the Docker and Supabase real-stack tests) with `cargo-llvm-cov`, adds lint/typecheck/build/test jobs for the three JS packages, and uploads coverage to Codecov only (Coveralls removed).

- Admin: Connected apps, app approval and fallback MCP credentials moved from **MCP connect** to the new **Authorization** page (`/admin/authorization`).

- MCP mutations may be enabled with `MCP_MUTATIONS_ENABLED=true` after a named human signs off in `docs/features/mcp-security-review.md`. The default remains off; malformed values still fail gateway startup. Do not set `true` in checked-in deployment files until that Decision exists.

- **Breaking (MCP):** `POST /mcp` `initialize` now requires `Authorization: Bearer`, like every other MCP call; without it the answer is 401 with `WWW-Authenticate` pointing at `/.well-known/oauth-protected-resource/mcp`. MCP clients must complete the OAuth flow against the CMS (discovery, registration, browser sign-in, consent, token) or use a fallback `mcp_` credential from **Authorization** (`/admin/authorization`), then reconnect. There is no transition period.
- **Breaking (config):** `MCP_RESOURCE_URL` is now required by `domain_auth` and `domain_mcp`; the `http://127.0.0.1:8989` fallbacks are gone and the gateway exits at startup without it. When `HOST` is not a loopback IP, `OAUTH_ISSUER` and `MCP_RESOURCE_URL` must be `https`. OAuth / MCP settings are read once when the routers are built. New variables are declared in `apps/api/.env.example`, the docker-swarm `.env.example` and compose file, and the `my-cms-api` Helm chart (`appConfig` / `appSecrets`, loaded with `envFrom`); optional `OAUTH_LOGIN_URL`, `OAUTH_RATE_LIMIT_PER_MINUTE` and web `PUBLIC_OAUTH_ISSUER_URL`.
- OAuth and MCP routes (`/oauth/*`, `/.well-known/oauth-authorization-server`, `/.well-known/oauth-protected-resource/mcp`, `/mcp`) now apply the backup routes' Host / TLS policy: loopback `Host` only on a loopback bind; on a proxied bind only the issuer / resource hosts with exactly one `X-Forwarded-Proto: https`, else 403 `HOST_NOT_ALLOWED` / `TLS_REQUIRED`. Traefik gets an explicit `api-oauth` router (above `admin`) and an explicit `/admin` router; TLS must be terminated in front.
- Browser sign-in for MCP OAuth: new `POST /oauth/session` sets the short-lived HttpOnly `oauth_session` cookie (`Path=/oauth`, ≤10 minutes, `Secure` on https, cleared after a code is issued) from the admin login page; signing in from an `/oauth/authorize` redirect now reaches the consent page. The `sb-access-token` / `access_token` cookie names are no longer read.
- `/oauth/authorize` no longer redirects to an unverified `redirect_uri`: unknown clients and unregistered redirect URIs get a 400 page. Error and code redirects keep any query string the registered redirect URI already has.
- Dynamic client registration rejects unsafe redirect URIs (relative, fragment, `javascript:` / `data:` / `file:` / `vbscript:`, `http` on non-loopback hosts) and caps 10 URIs, 2048 characters per URI and 100 characters of `client_name`. The consent page labels the client name as self-declared and shows the redirect host; a consent `POST` with a foreign `Origin` is refused with 403.
- An unauthenticated consent `POST` now redirects to the login page with the full rebuilt `/oauth/authorize?` request instead of an empty one.
- OAuth refresh tokens are bound to the client they were issued to and are refused once the user no longer holds the writer or administrator role. Tokens issued before this release cannot be refreshed (re-authorize). New migration adds `client_id` to the token tables and `expires_at` indexes.
- Authorization codes and refresh tokens are consumed atomically (a concurrent replay fails); revoking a refresh token also revokes its access token; the consent CSRF cookie carries `Secure` on an https issuer; expired codes and tokens are purged hourly 24 hours after expiry.
- OAuth rate limiting is a per-router limiter keyed on the TCP peer, or on the rightmost `X-Forwarded-For` entry only behind the proxied bind; idle keys are evicted and at most 10 000 keys are tracked. Limits are per gateway instance.
- Restore now revokes every OAuth authorization code, access token and refresh token in the restored database (same transaction as the data load); all MCP clients must reconnect after a restore. Fallback `mcp_` credentials are not revoked: re-revoke any that were revoked after the backup point.
- Admin **MCP connect** page shows the MCP server URL with a copy button and the `initialize` upgrade note; the **Authorization** page (`/admin/authorization`) shows errors for failed list and revoke requests.

- `merge-graphql-into-posts-domain`: GraphQL endpoint moved from `/graphql/{immutable,mutable}` to `/posts/graphql/{immutable,mutable}`. The post domain (`domain_posts`) is now the sole owner of the GraphQL HTTP surface — the playground handlers and `Arc<Schema>` wiring live under `apps/api/domain_posts/src/api/post/graphql/`. The mutable mount now accepts the Supabase app roles `my-headless-cms-writer` and `my-headless-cms-administrator` (the gateway's pre-change administrator-only gate was widened to writer + administrator so all three deployment modes expose identical authorization behaviour). Operators upgrading during a deploy window should set `PUBLIC_GRAPHQL_API_URL=http://localhost:8989/posts/graphql` (or rely on the new default) and remove any reverse-proxy rewrite from the old path.

### Removed

- **Breaking:** server-side AI translation. The API no longer calls OpenAI and no longer needs `OPENAI_API_KEY`; the variable is removed from `.env.example` files, the docker-swarm compose file and the `my-cms-api` Helm chart. Operators: remove the deployed secret (swarm env, Helm `secretData`) and revoke the key.
- **Breaking (HTTP):** `POST /posts/{post_id}/translate`, `POST /posts/{post_id}/translate/background`, `GET /posts/{post_id}/translate/jobs`, `GET /posts/{post_id}/translate/jobs/{job_id}` and `GET /ai/models` are removed; they now answer like any unknown path.
- **Breaking (MCP):** the `translate_post` and `get_translation_job` tools are removed (`UNKNOWN_TOOL`); use `get_post` and `save_post_translation`.
- Admin: the **AI Translate** and **Re-translate** buttons and their model dialogs are removed from the post form; translations are still edited by hand in the **Translations** tab.
- Database: new post-domain migration `m20261217_000001_drop_ai_translation` drops the `translation_jobs` and `embeddings` tables (job history and embeddings are deleted; `post_translations` is untouched; the `vector` extension is kept). Take a backup before upgrading. Restore requires matching migration heads, so backups taken before this migration cannot be restored on an upgraded instance: take a fresh backup right after upgrading.
