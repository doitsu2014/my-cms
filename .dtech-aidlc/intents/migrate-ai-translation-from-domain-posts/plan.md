# Plan: Migrate AI translation from domain_posts to domain_mcp; drop OpenAI key — the user's AI platform translates via MCP tools and pushes results back

From: intent.md, spec.md fnv1a64:ed2d595a28ce9332:42694 (plan written 2026-12-17 against base commit ed1ed60 on branch `feat/migrate-ai-translation-from-domain-posts`). Rewritten from scratch; supersedes every earlier plan.md.

Conventions for every step:
- Rust commands run from `apps/api`; web commands from `apps/web`; greps from the repository root.
- Each step is one commit: `<type>(<scope>): <summary> [migrate-ai-translation-from-domain-posts step N]`, ending with the attribution line required by the session.
- Each step leaves `cargo build --workspace --all-targets` (API steps) or `pnpm typecheck` (web step) green, so it can be committed and reverted on its own.
- Database tests (`domain_mcp/tests/protocol.rs`, `gateway/src/main.rs` `cms_db` tests, `migration_tests.rs`) need Docker; Docker is available on this machine.
- Skills applied (project extension `.dtech-aidlc/agents/dtech-aidlc-builder.md`): `clean-architecture` and `clean-code` on every step; `rust-programming` on steps 1-6 and 9; `react-typescript` on step 7 (`tailwind-daisyui` only to keep the remaining Translations-tab markup and classes as they are; no new markup). Per-step notes below name the principle that shapes each step.
- No implementation file lives under `.dtech-aidlc/intents/`.

## Steps

Ordering and parallelism: steps 1 → 2 → 3 → 4 → 6 are a chain (each removes something the previous one stopped using). Step 5 (migration) depends on nothing and may run in parallel with 1-4 in its own worktree. Step 7 (web) touches only `apps/web` and may run in parallel with all API steps in its own worktree. Step 8 (docs) runs after 2-7 so it describes what was built. Step 9 is the final whole-workspace check.

1. **Validator: `validate_html_structure` (R8c, R8d) — test-first.** (AC10 unit part, AC4 doc fix part)
   - In `apps/api/domain_posts/src/handlers/post/translate/translation_validator.rs`, first add the failing unit tests to the existing `tests` module, every name starting with `validate_html_structure_` so `cargo test -p domain_posts validate_html_structure` selects them:
     - source `<p>a</p><h2>b</h2>`: translation adding `<script>` refused and error text contains `script`; translation with no tags refused; translation using only `p` and `h2` passes;
     - source without handlers: `<p onclick="x">` refused; `<a href="javascript:x">` refused when the source has `<a>` (source `<p>a</p><a href="/x">b</a>`);
     - exception: source `<p onclick="a">x</p><a href="javascript:void(0)">y</a>`: same one `onclick` and one `javascript:` passes; two `onclick` refused; two `javascript:` refused; adding `onmouseover` refused;
     - case: `ONCLICK=` counts as `onclick`, `JavaScript:` counts as `javascript:` (a source with one `onclick` and a translation with `ONCLICK=` passes; a translation with `onclick` + `ONCLICK` is refused);
     - source with no HTML elements (plain text): plain-text translation passes.
   - Then implement `pub fn validate_html_structure(source: &str, translated: &str) -> Result<(), AppError>` with the `regex` crate (already a dependency), following the file's existing pattern (`Regex::new(CONST).expect(...)` per call):
     - element names `(?i)<\s*([a-z][a-z0-9-]*)` lower-cased into a `BTreeSet` per side; source non-empty and translation empty → error; translation names not in source → error listing them (sorted, comma-joined);
     - handlers `(?i)\s(on[a-z]+)\s*=` lower-cased, counted per name in a `BTreeMap`; every name whose translated count exceeds the source count → error listing them;
     - `(?i)javascript\s*:` count per side; translated > source → error with both counts.
     - Every error is `AppError::Validation("translation".into(), <readable reason>)`.
     - Extract one small private `count_by_name(regex, html) -> BTreeMap<String, usize>` / `element_names(html) -> BTreeSet<String>` helper each; no other abstraction (clean-code: small functions; ponytail: no parser crate).
   - Rewrite the module doc comment (lines 1-10) so it no longer names `translate_from_openai` or the OpenAI pipeline: say the validator checks a pushed translation against its source before `save_post_translation` writes it (AC4 depends on this; reviewer note).
   - Export it from `apps/api/domain_posts/src/handlers/post/translate/mod.rs` next to `validate_paragraph_coverage`.
   - Leave `prompt_tests` alone here; it is deleted in step 4 together with the prompt constant it reads.
   - Principles: clean-architecture (validation stays in the owning domain, no framework types), clean-code (tests state intent), rust-programming (`Result`, no `unwrap` outside tests).

2. **Save use case + `save_post_translation` MCP tool (R6, R7, R8a/b/c/d, R9, R12, C1, C4, C5) — test-first.** (AC7-AC12, AC20)
   - Tests first, in `apps/api/domain_mcp/tests/protocol.rs` (they fail with `UNKNOWN_TOOL` until the tool exists). New small helpers next to `seed_post` / `seed_translation`:
     - `seed_html_post(conn, content: &str) -> Uuid`: calls `seed_post` then updates `content` via `posts::ActiveModel` (seed_post's `"Hello world"` has no HTML, so validation tests need controlled source HTML);
     - `translation_rows(conn, post_id) -> Vec<post_translations::Model>` ordered by `id` (byte-for-byte snapshot for "unchanged" assertions);
     - `count_translations(conn) -> u64`.
     - `seed_translation` keeps returning `()`; AC8 looks up the seeded row id with a `post_translations` query filtered by post id and `language_code = "vi"` (reviewer note).
   - New tests (all hold `ENV` lock, use `tool_setup`, `set_mutations_flag`/`restore_mutations_flag`, `call_json`, `result_text`, `result_json`):
     - `save_post_translation_creates_and_is_public` (AC7): source `<p>One</p><p>Two</p><h2>H</h2>`; `get_post {id}` first; save `de` with same tags; result JSON is `{translationId, language:"de", replaced:false}`; `get_post {id, language:"de"}` returns exact title, previewContent, content; build `domain_posts::domain::graphql::contribute_post_schema(conn.clone(), None, None, false)` and execute `{ postTranslations(filters: { postId: { eq: "<id>" }, languageCode: { eq: "de" } }) { nodes { title content } } }`; assert the one node equals the submitted title and content (C2). The test sets no OpenAI variable.
     - `save_post_translation_replaces_existing_language` (AC8a): `seed_translation(conn, id, "vi")`, look up its row id; save with `language:"VI"`; `replaced:true`, `translationId` == seeded id, stored `language_code` still `vi`, exactly one row with `lower(language_code)='vi'`, content is the new text.
     - `save_post_translation_case_duplicates_updates_first_by_id` (AC8b): insert `de` and `DE` rows directly with ids chosen so their order is known (e.g. `Uuid::from_u128(1)` / `from_u128(2)`); save `language:"de"`; only the lower-id row changes; the other equals its snapshot.
     - `save_post_translation_rejects_low_paragraph_coverage` (AC9): source with 6 `<p>`, existing `de` row; save 2 `<p>`; `isError`, text contains `translated content has 2`; rows equal snapshot.
     - `save_post_translation_rejects_new_tags_and_handlers` (AC10 protocol part): source using `p` and `h2`; three saves adding `<script>`, `onclick=`, `javascript:` (inside an allowed `<p>` text/attribute); each `isError` and text contains `translation`; count and rows unchanged.
     - `save_post_translation_invalid_args_write_nothing` (AC11): table of cases: empty title, whitespace content, missing `title`, missing `content`, `language:"x"`, `language:"de_DE"`, `id:"not-a-uuid"`, unknown post id. Shape errors start with `VALIDATION`; empty field and unknown post start with `DOMAIN`; count unchanged after each.
     - `save_post_translation_fail_closed_when_flag_unset_or_false` (AC12a): loop `[None, Some("false")]` as the existing `translate_post_fail_closed_*` test does; stored `de` row unchanged; `get_post` still answers.
     - `save_post_translation_denied_without_writer_role` (AC12b): roles `["authenticated"]`, flag `true`; response is `403 FORBIDDEN` (as the current role test asserts); `de` row unchanged.
   - Update `tools_catalog_lists_translation_tools` for this interim state: assert `save_post_translation` is present with required `["id","language","title","content"]`, `previewContent` optional, no `actor_email` property, and `tools.len() == 15`. (Step 3 brings it to the final 13.)
   - Implementation:
     - New `apps/api/domain_posts/src/handlers/post/translate/save.rs` with `SavePostTranslationRequest`, `SavedPostTranslation` and `pub async fn save_post_translation(db: &DatabaseConnection, req: SavePostTranslationRequest, actor_email: String) -> Result<SavedPostTranslation, AppError>` exactly as the spec's Design section states: load post (`NotFound`); trim checks (`Validation("title"|"content", …)`); `validate_paragraph_coverage` then `validate_html_structure`; in `db.transaction`: select `post_translations` where `post_id = ?` and `Func::lower(language_code) = lower(req.language_code)` (`Expr::expr(Func::lower(Expr::col(post_translations::Column::LanguageCode))).eq(req.language_code.to_lowercase())`), `order_by_asc(Id)`, `.one()`; update (keep `id`, `language_code`) or insert (`Uuid::new_v4()`); `slug` = `title.to_slug()` (`StringExtension`, as `modify_request.rs`); `preview_content` = `req.preview_content.unwrap_or_default()`; after commit one single-line `tracing::info!(post_id = %…, language = %…, replaced, actor_email = %…, "post translation saved")` — no title/content fields, and no line of the `info!` call contains the words `title` or `content` (AC20 grep).
     - `translate/mod.rs`: `pub mod save;` and re-export.
     - `apps/api/domain_posts/src/commands.rs`: re-export `save_post_translation`, `SavePostTranslationRequest`, `SavedPostTranslation`.
     - `apps/api/domain_mcp/src/handlers/tools.rs`: catalog entry (spec description text; schema `obj({id, language (same pattern string the current translate_post entry uses), title, previewContent, content}, ["id","language","title","content"])`); dispatch arm `"save_post_translation" => mutate_save_translation(ctx, actor, args).await`; `async fn mutate_save_translation` (`arg_id`; `valid_language`; required `title`/`content` strings else `VALIDATION`; optional `previewContent`; call with `actor.email.clone()`; `ok(json!({"translationId","language","replaced"}))` or `app_err`). Not added to the read-only `matches!` list, so the existing gate makes it mutating (R9). Rewrite the `valid_language` doc comment: the code is stored and appears in public URLs (drops "OpenAI prompt" — AC4).
   - Principles: clean-architecture (use case in `domain_posts/handlers`, exposed only via `commands`, MCP adapter does argument shape only), rust-programming (one transaction, `?` propagation, no content in logs), clean-code (one `mutate_*` function matching the existing naming).

3. **Remove MCP tools `translate_post` and `get_translation_job` (R5).** (AC6)
   - `apps/api/domain_mcp/src/handlers/tools.rs`: delete both catalog entries, both dispatch arms, `get_translation_job` from the read-only `matches!` list, the functions `translate_post` and `get_translation_job_tool`, and the `get_translation_job` / `start_translation_job` imports.
   - `apps/api/domain_mcp/tests/protocol.rs`: delete `translate_post_*` tests, `get_translation_job_unknown_id_is_not_found_and_ungated`, and helpers `count_jobs`, `set_openai`, `restore_openai`, `openai_stub`, `chat_ok`, `poll_job` (plus any `wiremock`/import that becomes unused). Rename the section comment (`// ---- get_post detail, save_post_translation ----`). After this the file contains no `OPENAI_API_KEY` and no `translation_jobs`.
   - Rewrite `tools_catalog_lists_translation_tools` as an async session test (AC6): `tool_setup(vec![WRITER])` with `set_mutations_flag(Some("true"))` (the mutating gate runs before the unknown-tool arm, so without the flag `translate_post` would answer `MUTATIONS_FAIL_CLOSED`); send JSON-RPC `tools/list`; assert 13 tools, `save_post_translation` present, `translate_post` and `get_translation_job` absent, `get_post` still has `language` and `includeContent`; then `tools/call translate_post` → `isError` and text starts with `UNKNOWN_TOOL`. Restore the flag.
   - `domain_posts` still compiles: its jobs code is now unused from outside but still `pub` (no dead-code warning for `pub` items).
   - Principles: clean-code (delete dead code and its tests together).

4. **Remove the server-side AI from `domain_posts` (R1, R2, R4, R10 entity part) — route tests first.** (AC1, AC4, AC5)
   - Tests first:
     - `apps/api/domain_posts/src/service.rs`: `#[cfg(test)] mod tests` with `validate_config_required_env_list` (AC1): assert `DomainPostService::new().required_env() == ["DATABASE_URL", "SUPABASE_URL", "SUPABASE_JWT_SECRET"]`; set those three with `std::env::set_var` and assert `validate_config()` is `Ok(())`. No OpenAI token in the test. (Fails before the change: list has four entries.)
     - `apps/api/domain_posts/src/api/mod.rs`: `#[cfg(test)] mod tests` with `removed_ai_routes_are_not_routed` (AC5b): stub `DomainContext { conn: Arc::new(DatabaseConnection::Disconnected), graphql_immutable/mutable: one-field stub schema }` (same construction as `domain_seo/src/service.rs` test, reviewer note); merge every `routes(&ctx)` router, `.with_state(ctx)`; `oneshot` `POST /posts/{uuid}/translate`, `POST /posts/{uuid}/translate/background`, `GET /posts/{uuid}/translate/jobs`, `GET /posts/{uuid}/translate/jobs/{uuid}`, `GET /ai/models`; each `404`. (Fails before: the routes exist.) Uses `tower::ServiceExt` (tower is already a dependency).
     - `apps/api/gateway/src/main.rs` tests: `removed_ai_routes_answer_like_unknown_paths` (AC5c): `cms_db()`, `stub_domain_context_with_conn(conn)`, services `vec![Box::new(DomainPostService::new())]`, `compose_for_test(&services, &ctx, IngressLimits::OWNER_APPROVED)`, `cms_token(&conn, WRITER_SUB)`; send each removed path with its method plus `GET /posts/{uuid}/no-such-route`; assert every removed path's status equals the unknown path's status (no literal). `status_of` only sends GET, so add a tiny local `status_with(app, method, uri, token)` next to it, or build the requests inline with `oneshot`.
   - Deletions (spec Design table "deletions"):
     - files: `handlers/post/translate/{translate_handler,translate_request,translate_response,jobs}.rs`; folders `handlers/ai/`, `api/ai/`, `handlers/vector_store/`, `handlers/translation_jobs/`, `api/post/translate/`; `domain/vector_store.rs`; `entities/translation_jobs.rs`.
     - module wiring: `handlers/mod.rs` (`ai`, `translation_jobs`, `vector_store` mods and doc lines 6-7), `domain/mod.rs` (`pub mod vector_store`), `entities/mod.rs` (`pub mod translation_jobs` and the doc comment line 7 entity list — AC4, reviewer note), `entities/prelude.rs` (`TranslationJobs` export), `api/mod.rs` (`pub mod ai`, `api/post/mod.rs` `translate` module, the four `translate` routes, `ai_router` and its `/ai` registration, doc comment lines 39-40), `handlers/post/translate/mod.rs` (only `save` and `translation_validator` remain; doc comment rewritten, no OpenAI wording), `translation_validator.rs` `prompt_tests` module.
     - `commands.rs`: remove `TranslationJob`, `get_translation_job`, `start_translation_job` re-exports.
     - env: `"OPENAI_API_KEY"` out of `service.rs` `required_env` and `domain/env.rs` `POST_REQUIRED_ENV` (also update that const's doc "translation pipeline").
     - `domain/error.rs` `AppError::OpenAIError` (variant, `Display`, `source` arms) and `domain/response.rs` arm.
     - `domain/graphql.rs` line 67 doc comment: drop `translation_jobs`.
     - `Cargo.toml`: remove `async-openai`, `html5ever`, `markup5ever_rcdom`; then `cargo build -p domain_posts` and remove any other dependency the build or `cargo clippy` shows unused only because of the deletion (e.g. check `futures`, `moka`, `reqwest`, `lazy_static` with grep before removing; keep `regex`, `slugify`). Update `Cargo.lock` via the build.
     - `apps/api/domain_interface/src/lib.rs:112`: drop "OpenAI" from the example list in the doc comment.
   - Verify AC4/AC5a greps (commands in Proof).
   - Principles: clean-architecture (domain keeps only what it owns; no other domain touched — `domain_media`/`domain_user` `OpenAIError` stay, out of scope), clean-code (delete dead code and stale comments), rust-programming (crate compiles warning-free under clippy).

5. **Migration `m20261217_000001_drop_ai_translation` (R10) — test-first. Parallelizable with steps 1-4.** (AC13, AC14)
   - Tests first in `apps/api/gateway/src/migration_tests.rs` (opt-in `#[ignore = "requires Docker for PostgreSQL testcontainer"]`, as the file's existing tests):
     - `drop_ai_translation_keeps_post_translations` (AC13): `setup_test_space_with_pgvector`, `connect_untouched`; `domain_posts::migrations::Migrator::up(&conn, Some(5))` (stops at `m20261210_000001_tags_normalized_unique`); insert with raw SQL a category, a post, two `post_translations` rows, one `translation_jobs` row and one `embeddings` row (`array_fill(0, ARRAY[1536])::vector`); snapshot `SELECT * FROM post_translations ORDER BY id` as text; `run_orchestrator(&posts_and_seo(), &conn)`; assert `to_regclass('public.translation_jobs')` and `to_regclass('public.embeddings')` both NULL, snapshot unchanged, `recorded_versions(conn, "seaql_migrations")` contains `m20261217_000001_drop_ai_translation`; second `run_orchestrator` is `Ok` and snapshot still unchanged. Extra cheap proof of `down`: `Migrator::down(&conn, Some(1))` makes both tables exist again (empty), then `Migrator::up(&conn, None)` drops them again.
     - `drop_ai_translation_succeeds_without_pgvector` (AC14): `setup_test_space()` (plain `postgres` image, no pgvector) and `get_database_connection()` (runs the full posts migrator via `Migrator::refresh`); assert `seaql_migrations` contains the new id and both `to_regclass` are NULL.
   - Implementation: new `apps/api/domain_posts/src/migrations/m20261217_000001_drop_ai_translation.rs`: `up` executes `DROP TABLE IF EXISTS embeddings; DROP TABLE IF EXISTS translation_jobs;` (`execute_unprepared`); does **not** drop the `vector` extension; `down` calls `super::m20260126_040610_release_300::Migration.up(manager)` then `super::m20260531_000001_pgvector::Migration.up(manager)`. Register `pub(crate) mod`, `Migrator::migrations()` entry and `POST_MIGRATION_IDS` entry after `m20261210_000001_tags_normalized_unique` in `migrations/mod.rs`.
   - The existing RK-15 tests (`assert_each_domain_owns_its_records` compares with `POST_MIGRATION_IDS`) pick the new id up automatically and must still pass.
   - Principles: clean-architecture (the post domain owns its migration), rust-programming (`?` on `DbErr`), clean-code (earlier migrations untouched).

6. **Env examples, deployment configs, gateway fixture (R3, D9).** (AC2, AC3)
   - Remove the `# ---------- OpenAI (optional) ----------` block and `OPENAI_API_KEY=` from `apps/api/.env.example` and `deployments/docker-swarm/apps/.env.example`.
   - Remove `OPENAI_API_KEY: ${OPENAI_API_KEY}` from the `migrate` and `my-cms-api` services in `deployments/docker-swarm/apps/docker-compose.yaml`.
   - Remove the `{{- with .OPENAI_API_KEY }} … {{- end }}` block from `deployments/k8s/charts/my-cms-api/templates/secret.yaml` and `OPENAI_API_KEY: ""` from `deployments/k8s/charts/my-cms-api/values.yaml`.
   - Remove the `("OPENAI_API_KEY", …)` line from `apps/api/gateway/tests/mcp_mutations_fail_closed.rs`.
   - Must follow steps 3 and 4 (they remove the last code occurrences), otherwise the AC2 grep still matches.
   - Principles: clean-code (no stale configuration).

7. **Admin UI: remove AI translate controls (R11, D1, D3) — parallelizable with all API steps.** (AC15, AC16)
   - Test first: new `apps/web/src/app/admin/blogs/blog-form.test.tsx` (Vitest + Testing Library, modelled on `src/app/admin/mcp/page.test.tsx`): mock `@/auth/AuthContext` (`useAuth` with a token), `@/config/api.config` (`getApiUrl: p => p`, `authenticatedFetch` answering `/posts/{id}` with a post that has one translation and `/categories` with one category), `sonner`, and the heavy `../components/inputs/rich-text-editor/rich-text-editor` (a plain `textarea` stand-in) if jsdom cannot render it. Render `<BlogForm id="…"/>` in a `MemoryRouter`; wait for the loaded title; click the **Translations** tab (by role/name); assert `queryByRole('button', { name: /AI Translate/i })` and `/Re-translate/i` are null and the add-translation button is present; assert `authenticatedFetch` was never called with `/ai/models` or a `/translate/background` URL. (Fails before: both buttons exist and `/ai/models` is fetched.)
   - `apps/web/src/app/admin/blogs/blog-form.tsx`: remove the `OpenAIModel` import; states `isTranslating`, `showTranslateModal`, `selectedTranslateLanguage`, `retranslatingIndex`, `showRetranslateDialog`, `retranslateLanguage`, `aiModels`, `selectedModel`, and `loadingModels` (only used by the two dialogs; the spec's list omits it, but it becomes dead with them); `fetchAIModels`, `handleTranslatePost`, `handleRetranslateTranslation`, `confirmRetranslate`, `isRetranslateDisabled`, `getAvailableTranslationLanguages`, the model-loading `useEffect` (with its eslint-disable comment); the "AI Translate" button, the "Re-translate" button, the translate dialog and the re-translate dialog. Remove `lucide-react` icons that become unused (`RotateCw` and others only if `pnpm lint` / `typecheck` report them; `Sparkles` is still used at line 632). Keep `addTranslationTab`, `removeTranslationTab`, `isAddTranslationDisabled` and the field array untouched.
   - Delete `apps/web/src/domains/ai-model.ts` (only importer is `blog-form.tsx`).
   - Principles: react-typescript (hooks rules intact, tests by role and accessible name, mock the network boundary), clean-code (delete dead state with its UI), tailwind-daisyui (remaining markup and classes unchanged).

8. **Documentation and changelog (R13, D8).** (AC17, AC18)
   - `docs/features/ai-translation.md`: rewrite as "Post translation" per spec (MCP flow, validation rules incl. R8d exception, replace behaviour R7/C4, manual admin editing, keep the public-site resolution section; drop HTTP contract, processing flow, decision order, semantic reuse). Never use the word "OpenAI".
   - `docs/features/mcp.md`: tool count 13; `save_post_translation` row in the tools table and arguments table (required `id`, `language`, `title`, `content`; optional `previewContent`); remove `translate_post` / `get_translation_job`; "Edits never change translations (use `save_post_translation`)"; replace the translate-flow line; replace the "outside the scope of the current security review" paragraph with a link to the new review row.
   - `docs/features/mcp-security-review.md`: Scope gains `save_post_translation` (`domain_mcp/src/handlers/tools.rs`) and `domain_posts/src/handlers/post/translate/save.rs` + `translation_validator.rs`; new **Translation write** threat row (gate and role; case-insensitive upsert replacing the first matching row; paragraph coverage, element-name subset, R8d by-count rule; stored-XSS exposure through `packages/editor-prose/src/ArticleProse.tsx`; `actor_email` from the authenticated actor, no content logged; tests named in AC7-AC12). Status stays **not reviewed**. The **Sign-off** block (from `## Sign-off`, line 41 today) is not edited.
   - `docs/architecture/software-architecture.md` (lines ~18, 32, 46, 78, 219-220, 237-245), `docs/README.md` line 9, `README.md` (lines ~18, 38, 57, 71, 86, 209): remove OpenAI node/edge, "AI model catalogue, jobs", "AI model list"; describe that `domain_posts` calls no AI provider and translations arrive through `save_post_translation`.
   - `CHANGELOG.md`: entry listing removed endpoints, MCP tools, tables, env var `OPENAI_API_KEY`, admin buttons; new `save_post_translation`; backup note: take a fresh backup right after upgrading (restore preflight requires matching migration heads); operators remove the deployed secret and revoke the key.
   - Principles: clean-code (comments and docs stay true).

9. **Whole-workspace verification.** (AC19, AC20, re-run of AC2-AC5 greps)
   - Run every command in Proof for AC19 and the greps for AC2, AC4, AC5a, AC15, AC17, AC20. Commit only if a fix was needed (fmt or clippy); the commit names step 9. If a fix would leave the spec, stop and report instead.

## Files touched

API, `domain_posts`:
- `apps/api/domain_posts/Cargo.toml`, `apps/api/Cargo.lock` — drop `async-openai`, `html5ever`, `markup5ever_rcdom` (+ any dependency the deletion leaves unused) (step 4).
- `apps/api/domain_posts/src/handlers/post/translate/translation_validator.rs` — `validate_html_structure` + tests, doc comment (step 1); drop `prompt_tests` (step 4).
- `apps/api/domain_posts/src/handlers/post/translate/mod.rs` — exports (steps 1, 2), module list and doc (step 4).
- `apps/api/domain_posts/src/handlers/post/translate/save.rs` — new save use case (step 2).
- `apps/api/domain_posts/src/commands.rs` — add save re-exports (step 2), remove job re-exports (step 4).
- `apps/api/domain_posts/src/handlers/post/translate/{translate_handler,translate_request,translate_response,jobs}.rs` — deleted (step 4).
- `apps/api/domain_posts/src/handlers/{ai,vector_store,translation_jobs}/`, `apps/api/domain_posts/src/api/ai/`, `apps/api/domain_posts/src/api/post/translate/` — deleted (step 4).
- `apps/api/domain_posts/src/domain/vector_store.rs`, `apps/api/domain_posts/src/entities/translation_jobs.rs` — deleted (step 4).
- `apps/api/domain_posts/src/handlers/mod.rs`, `src/domain/mod.rs`, `src/entities/mod.rs`, `src/entities/prelude.rs`, `src/api/mod.rs` (+ AC5b test), `src/api/post/mod.rs`, `src/domain/graphql.rs` (doc), `src/domain/error.rs`, `src/domain/response.rs`, `src/domain/env.rs`, `src/service.rs` (+ AC1 test) — wiring, env and error removal (step 4).
- `apps/api/domain_posts/src/migrations/m20261217_000001_drop_ai_translation.rs` (new), `apps/api/domain_posts/src/migrations/mod.rs` — migration (step 5).

API, other crates:
- `apps/api/domain_mcp/src/handlers/tools.rs` — add tool (step 2), remove two tools (step 3).
- `apps/api/domain_mcp/tests/protocol.rs` — AC7-AC12 tests and helpers (step 2), remove old tests/helpers and rewrite AC6 test (step 3).
- `apps/api/domain_interface/src/lib.rs` — doc comment word (step 4).
- `apps/api/gateway/src/main.rs` — AC5c test (step 4).
- `apps/api/gateway/src/migration_tests.rs` — AC13, AC14 tests (step 5).
- `apps/api/gateway/tests/mcp_mutations_fail_closed.rs` — drop fixture line (step 6).

Deployment and env (step 6):
- `apps/api/.env.example`, `deployments/docker-swarm/apps/.env.example`, `deployments/docker-swarm/apps/docker-compose.yaml`, `deployments/k8s/charts/my-cms-api/templates/secret.yaml`, `deployments/k8s/charts/my-cms-api/values.yaml`.

Web (step 7):
- `apps/web/src/app/admin/blogs/blog-form.tsx` — remove AI controls and state.
- `apps/web/src/app/admin/blogs/blog-form.test.tsx` — new test.
- `apps/web/src/domains/ai-model.ts` — deleted.

Docs (step 8):
- `docs/features/ai-translation.md`, `docs/features/mcp.md`, `docs/features/mcp-security-review.md`, `docs/architecture/software-architecture.md`, `docs/README.md`, `README.md`, `CHANGELOG.md`.

## Risks

What this change could break:
- **Data loss (critical).** Step 5's migration permanently drops `translation_jobs` history and every embedding; `down` restores empty tables only. Deploy only after a backup; `post_translations` is proven untouched by AC13.
- **Backup/restore compatibility (critical).** Restore preflight requires equal migration heads, so packages taken before this migration fail with `INCOMPATIBLE_TARGET` on an upgraded instance and vice versa. Mitigation is operational (CHANGELOG note: back up right after upgrading). No code in `domain_backup` hard-codes the head (checked by grep).
- **New public-HTML write path (security).** `save_post_translation` writes HTML the public site renders unsanitized. Mitigated by the mutation flag + writer/admin role (R9), element subset (C3) and by-count `on*=`/`javascript:` rule (R8d). Residual: regex checks are not a sanitizer (hostile `https:` links, `style` attributes pass); the handler regex `\s(on[a-z]+)\s*=` also matches plain text such as ` online =`, but because counts are compared with the source's, a false positive only refuses a translation that adds such text — low risk, accepted (reviewer note). `MCP_MUTATIONS_ENABLED` stays `false` in production until the review is signed.
- **Breaking API change.** Five HTTP routes and two MCP tools disappear without deprecation; cached MCP clients get `UNKNOWN_TOOL`; admin loses the AI buttons. Accepted by D1-D3, D5.
- **Live secret (human-owned).** Removing `OPENAI_API_KEY` from files does not remove the deployed swarm/k8s secret nor revoke the key (D9 release step).
- **Hidden users of removed code.** Other crates could reference `domain_posts::handlers::ai`, `vector_store`, `translation_jobs` or `AppError::OpenAIError`. Grep found only `domain_mcp` (tools.rs, protocol.rs — handled in steps 2-3); `domain_media`/`domain_user` define their own `OpenAIError` (out of scope, untouched). The workspace build in step 4 is the final check.
- **Test flakiness from shared env.** The AC1 test sets `DATABASE_URL`/`SUPABASE_*` in-process; no other `domain_posts` unit test removes them, so no race. Protocol tests keep holding the `ENV` mutex.
- **`Migrator::refresh` in `test_helpers`.** `get_database_connection` runs `refresh`; on a fresh DB nothing is rolled back, so the new `down` is only exercised by the explicit AC13 down/up check.

Riskiest step: **step 2** (new write path: validation order, case-insensitive upsert choosing the lowest id, transaction, no partial write on error). It is test-first with eight protocol tests covering create, replace, case duplicates, coverage, tags/handlers, bad arguments, gate and role. Step 5 is the second riskiest (irreversible data drop) and is also test-first against a real pgvector database.

Options considered and rejected:
- **HTML parser (`html5ever`/`scraper`) for R8c/R8d.** Rejected: the spec mandates the `regex` crate, and step 4 removes `html5ever`; keeping it for the validator would keep a dependency the intent drops.
- **Keep `translate_post` as a deprecated stub.** Rejected by D5 (removed outright).
- **Remove server AI before adding the save tool.** Rejected for ordering: adding first (step 2) means the MCP surface is never without a translation path between commits, and the save tests are written against a working tree that still builds.
- **Separate handler-level tests for `save.rs` with a mock DB.** Rejected: the protocol tests exercise the real use case end to end against PostgreSQL through the public tool, which is the behaviour the ACs specify; a second suite would duplicate them.
- **Make `seed_translation` return the id.** Rejected: AC8 looks the id up by query (reviewer note); changing a shared helper's signature is unnecessary churn.
- **Drop the `vector` extension in the migration.** Rejected by spec: shared Supabase object.
- **Add an audit column or clean up `de`/`DE` duplicates.** Rejected by C4/C5 (out of scope).

Known spec gaps handled inside the spec's intent (no spec change needed):
- `loadingModels` state in `blog-form.tsx` is not in the spec's removal list but is dead once the dialogs go; removed in step 7 (lint would otherwise flag it).
- AC6's "MCP session" test must enable mutations for `tools/call translate_post` to reach `UNKNOWN_TOOL`, because the gate checks the read-only list before dispatch. This is a test-setup detail, not a behaviour change.
- AC5c needs a non-GET request helper in `gateway/src/main.rs` tests (`status_of` is GET-only); a local test helper is added.

## Proof

In the table, `\|` inside a command is Markdown table escaping; type a plain `|` (the exact commands are the spec's AC text).

| AC | Step | Proof (command, from the stated directory) |
|---|---|---|
| AC1 | 4 | `cd apps/api && cargo test -p domain_posts validate_config_required_env_list` passes (written first, failed before the env change). |
| AC2 | 6 (after 3, 4) | `grep -rni OPENAI_API_KEY apps/ deployments/ --exclude-dir=target --exclude-dir=node_modules --exclude-dir=coverage` prints nothing, exit 1. |
| AC3 | 6 | `cd apps/api && cargo test -p gateway required_env_is_declared_in_deployment_files` passes; `helm template deployments/k8s/charts/my-cms-api \| grep -c OPENAI` prints `0`. |
| AC4 | 4 (doc fixes in 1, 2, 4) | `cd apps/api && cargo tree -p domain_posts -e normal \| grep -c async-openai` prints `0`; `grep -rliE "openai\|vector_store\|translation_jobs" apps/api/domain_posts/src apps/api/domain_mcp/src` lists only `m20260126_040610_release_300.rs` and `m20261217_000001_drop_ai_translation.rs` (after step 5). |
| AC5a | 4 | `test ! -e apps/api/domain_posts/src/api/post/translate && test ! -e apps/api/domain_posts/src/api/ai` exits 0; `grep -rnE "api_translate_post\|api_get_openai_models\|job_handler" apps/api/domain_posts/src` prints nothing. |
| AC5b | 4 | `cd apps/api && cargo test -p domain_posts removed_ai_routes_are_not_routed` passes (written first, failed while routes existed). |
| AC5c | 4 | `cd apps/api && cargo test -p gateway removed_ai_routes_answer_like_unknown_paths` passes (Docker). |
| AC6 | 3 | `cd apps/api && cargo test -p domain_mcp --test protocol tools_catalog_lists_translation_tools` passes. |
| AC7 | 2 | `cargo test -p domain_mcp --test protocol save_post_translation_creates_and_is_public` passes (written first). |
| AC8 | 2 | `cargo test -p domain_mcp --test protocol save_post_translation_replaces_existing_language` and `save_post_translation_case_duplicates_updates_first_by_id` pass. |
| AC9 | 2 | `cargo test -p domain_mcp --test protocol save_post_translation_rejects_low_paragraph_coverage` passes. |
| AC10 | 1, 2 | `cargo test -p domain_posts validate_html_structure` passes (unit cases written first); `cargo test -p domain_mcp --test protocol save_post_translation_rejects_new_tags_and_handlers` passes. |
| AC11 | 2 | `cargo test -p domain_mcp --test protocol save_post_translation_invalid_args_write_nothing` passes. |
| AC12 | 2 | `cargo test -p domain_mcp --test protocol save_post_translation_fail_closed_when_flag_unset_or_false` and `save_post_translation_denied_without_writer_role` pass. |
| AC13 | 5 | `cd apps/api && cargo test -p gateway drop_ai_translation_keeps_post_translations -- --ignored` passes (Docker, pgvector image; written first). Fallback if Docker is unavailable: scripted `cargo run -p gateway -- migrate up` / `migrate status` recorded by the Test stage. |
| AC14 | 5 | `cargo test -p gateway drop_ai_translation_succeeds_without_pgvector -- --ignored` passes (plain Postgres image). Also implied by every `domain_mcp` protocol test, which migrates a plain Postgres. |
| AC15 | 7 | `grep -rn --exclude='*.test.tsx' --exclude='*.test.ts' "AI Translate\|Re-translate\|/ai/models\|translate/background\|ai-model" apps/web/src` prints nothing; `test -e apps/web/src/domains/ai-model.ts` exits 1. |
| AC16 | 7 | `cd apps/web && pnpm vitest run src/app/admin/blogs/blog-form.test.tsx` passes (written first, failed before removal). Manual save round-trip in the running admin is recorded by the Test stage. |
| AC17 | 8 | `grep -rni "openai\|translate_post\|get_translation_job\|/translate/background\|/ai/models" docs/features/ai-translation.md docs/features/mcp.md docs/architecture/software-architecture.md docs/README.md README.md` prints nothing; `docs/features/mcp.md` shows `save_post_translation` with required and optional arguments. |
| AC18 | 8 | `docs/features/mcp-security-review.md` has `save_post_translation` in Scope and a Translation write row naming the R8d rule and the AC7-AC12 tests; `git diff ed1ed60 -- docs/features/mcp-security-review.md` shows no changed line inside the `## Sign-off` block. |
| AC19 | 9 (each step runs its narrow subset) | `cd apps/api && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`; `cd apps/web && pnpm lint && pnpm typecheck && pnpm test`; all exit 0. |
| AC20 | 2, re-checked in 9 | `grep -c '"actor_email"' apps/api/domain_mcp/src/handlers/tools.rs` prints `0`; `grep -nE "info!.*(content\|title)" apps/api/domain_posts/src/handlers/post/translate/save.rs` prints nothing; diff review shows `mutate_save_translation` passes `actor.email.clone()`. |

Per-step narrow checks (run before each commit, in addition to the AC rows): steps 1-6 run `cargo fmt --check` and `cargo clippy -p <touched crates> --all-targets -- -D warnings`; step 3 and 4 also run `cargo test -p domain_mcp --test protocol` in full (catches removed-helper fallout); step 5 also runs the two existing RK-15 tests with `-- --ignored`; step 7 runs `pnpm lint && pnpm typecheck`.

No screenshot or mockup proof applies: the spec has no mockup (removal-only screen change); AC16's Testing Library test is the UI evidence.
