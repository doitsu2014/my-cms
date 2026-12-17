# Spec: Migrate AI translation from domain_posts to domain_mcp; drop OpenAI key — the user's AI platform translates via MCP tools and pushes results back

Source intent: [intent.md](intent.md).

**Decisions from the human.** The project owner answered the nine open questions in intent.md before this Design stage. This spec treats them as decided and in scope. They are cited as D1-D9:

| # | Question (intent.md) | Decision |
|---|---|---|
| D1 | Admin "AI Translate" / "Re-translate" buttons | Removed. |
| D2 | `POST /posts/{id}/translate`, `/translate/background`, `GET /posts/{id}/translate/jobs[/{job_id}]` | Removed outright. |
| D3 | `GET /ai/models` and `apps/web/src/domains/ai-model.ts` | Removed. |
| D4 | pgvector embeddings reuse | Code removed, and the `embeddings` table dropped by a new migration. |
| D5 | `translation_jobs`, `translate_post`, `get_translation_job` | Table dropped by migration. Both MCP tools removed. New MCP tools let the client read the source and save a translation. |
| D6 | May an MCP client replace an existing translation? | Yes. |
| D7 | Server validation of a pushed translation | Yes: paragraph coverage and HTML structure are checked before saving. |
| D8 | Update `docs/features/mcp-security-review.md` | In scope. |
| D9 | `OPENAI_API_KEY` in `.env.example` files and deployment configs | Removed in this intent. The human removes the deployed secret and revokes the key. |

**Choices recorded at the previous Design gate** (cited as C1-C5):

| # | Choice |
|---|---|
| C1 | The save use case takes an `actor_email` argument, used only for the log line. The MCP tool fills it from the authenticated actor (`actor.email`), the same way every other MCP mutation does (`tools.rs` `mutate_*`). It is **not** a field the MCP client sends. |
| C2 | The public-site check (AC7) runs against the post domain's real GraphQL schema (`domain_posts::domain::graphql::contribute_post_schema`), not the placeholder `schema()` helper in `protocol.rs`. |
| C3 | The strict tag rule stays: a translation may not use an HTML element name the source does not use. |
| C4 | When a post holds several translations whose language codes differ only by case, the save updates the first matching row (lowest `id`) and leaves the others. |
| C5 | No audit column is added for replaced translations; the log line is the only record. |

**Reuse note (D5).** `get_post {id}` (commit bdef380) already returns the source `title`, `previewContent`, `content` and `availableLanguages`; `get_post {id, language}` already returns one stored translation. The read side therefore needs no new tool. The only new tool is the write tool `save_post_translation`.

## Requirements

- **R1. No server-side AI in the post domain.** `domain_posts` no longer contains or links an OpenAI client: remove the `async-openai` dependency, the chat translation pipeline, the model catalogue, the pgvector embedding store and `AppError::OpenAIError`. Traces to: Problem (the server holds an OpenAI key and pays for a second AI; post content leaves for a third party); Outcome 3; Signal 6.
- **R2. The API starts without `OPENAI_API_KEY`.** `DomainPostService::required_env()` is exactly `DATABASE_URL`, `SUPABASE_URL`, `SUPABASE_JWT_SECRET`. Traces to: Outcome 2; Signal 1.
- **R3. No `OPENAI_API_KEY` in env examples or deployment configs** (D9): both `.env.example` files, the docker-swarm compose (`migrate` and `my-cms-api` services), the k8s chart secret template and values, and the gateway test fixture. Traces to: Outcome 2; Signal 2.
- **R4. The server-AI HTTP routes are removed:** `POST /posts/{post_id}/translate`, `POST /posts/{post_id}/translate/background`, `GET /posts/{post_id}/translate/jobs`, `GET /posts/{post_id}/translate/jobs/{job_id}` (D2) and `GET /ai/models` (D3). After removal they behave like any path that never existed. Traces to: Problem (size of the server-side AI surface); Outcome 3.
- **R5. The MCP tools `translate_post` and `get_translation_job` are removed** from the catalogue and from dispatch (D5). Traces to: Problem (the MCP tool only remote-controls the server-side OpenAI call).
- **R6. New MCP tool `save_post_translation` saves a client-produced translation.** Input: `id`, `language`, `title`, `content`, optional `previewContent`. On success the stored translation for that post and language holds exactly the submitted title, preview and content. The source is read with the existing `get_post`. The server makes no outbound AI call. Traces to: Problem (an MCP client cannot hand a translation to the CMS); Outcome 1; Signals 3, 6.
- **R7. Replace is allowed (D6, C4).** If a translation for that post and language exists (language matched case-insensitively), it is updated in place: row `id` and stored `language_code` are kept. If several rows match, the one with the lowest `id` is updated and the others are left untouched. Otherwise a row is inserted. The result reports `replaced: true|false`.
- **R8. The server validates a pushed translation before saving (D7).** A translation that fails any check is refused with a readable error and nothing is written:
  - (a) title and content are non-empty after trimming;
  - (b) paragraph coverage: the existing `validate_paragraph_coverage` rule (at least `max(1, source_p / 2)` `<p>` tags when the source has any);
  - (c) HTML structure (C3): if the source content contains at least one HTML element, the translation must contain at least one; every element name in the translation must also appear in the source;
  - (d) **active-content exception rule:** `on*=` event-handler attributes and `javascript:` URLs are allowed in a translation **only where the source already has them**. Concretely: for every event-handler attribute name (lower-cased, e.g. `onclick`), the translation's count must not exceed the source's count; and the translation's count of `javascript:` (case-insensitive) must not exceed the source's count. A translation may carry over what the source has; it may never add one the source lacks. A source with none therefore allows none.

  Traces to: Outcome 4 (translations reach the public site as today, which renders the HTML unsanitized); Problem (the quality safeguards were in the server pipeline).
- **R9. `save_post_translation` is a mutating tool.** It is refused with `MUTATIONS_FAIL_CLOSED` unless `MCP_MUTATIONS_ENABLED=true`, and, like every MCP call, needs a caller with the writer or administrator role. A refused call leaves the stored translation unchanged. Traces to: Signal 5.
- **R10. Schema clean-up (D4, D5).** A new post-domain migration drops the `embeddings` and `translation_jobs` tables (`IF EXISTS`) and leaves `post_translations` and every other table untouched. The `translation_jobs` entity is removed. Traces to: Problem (server-side AI surface); Outcome 3.
- **R11. Admin UI (D1, D3).** Remove from `apps/web/src/app/admin/blogs/blog-form.tsx` the "AI Translate" button, the per-translation "Re-translate" button, both model-selection dialogs, the `/ai/models` fetch and the `/translate/background` calls. Delete `apps/web/src/domains/ai-model.ts`. Manual translation editing in the **Translations** tab (add, edit, remove, save) keeps working. Traces to: Problem (the admin UI depends on the server AI surface).
- **R12. Saved translations reach the public site unchanged.** A translation saved through `save_post_translation` is a normal `post_translations` row, returned by the post domain's GraphQL `post_translations` query. Traces to: Outcome 4; Signal 4.
- **R13. Documentation matches the new behaviour.** Update `docs/features/ai-translation.md`, `docs/features/mcp.md`, `docs/features/mcp-security-review.md` (D8), `docs/architecture/software-architecture.md`, `docs/README.md`, `README.md` and `CHANGELOG.md`. None may still say that the server calls OpenAI or needs `OPENAI_API_KEY`. Traces to: Outcome 5; Signal 7.
- **R14. The workspaces stay green.** API: `cargo fmt --check`, `cargo clippy`, `cargo test`. `apps/web`: `pnpm lint`, `pnpm typecheck`, `pnpm test`. Traces to: Signal 8.

## Design

### Shape of the change

Most of the change is deletion. The one new behaviour is a small upsert use case in `domain_posts`, exposed only through `domain_posts::commands` and called by one new MCP tool in `domain_mcp`. This follows the existing rule that `domain_mcp` `src/` calls `domain_posts` only through `commands` (clean-architecture skill; `docs/architecture/software-architecture.md`). No new cross-domain dependency, trait or crate is added.

### `apps/api/domain_posts` — deletions (R1, R2, R4, R10)

| Remove | Why |
|---|---|
| `Cargo.toml`: `async-openai`; `html5ever` and `markup5ever_rcdom` (used only by `translate_handler.rs`) | R1. The builder confirms no other users with `cargo build` and drops any other dependency that becomes unused. `slugify` and `regex` stay (`domain/extensions_impl.rs`, the validator). |
| `src/handlers/post/translate/translate_handler.rs`, `translate_request.rs`, `translate_response.rs`, `jobs.rs` | OpenAI pipeline and jobs (R1, R5). |
| `src/handlers/ai/` and `src/api/ai/` (whole folders) | Model catalogue, OpenAI client factory, `GET /ai/models` (R1, R4). |
| `src/handlers/vector_store/`, `src/domain/vector_store.rs` (and its `pub mod` in `src/domain/mod.rs`) | pgvector embeddings (R1, D4). |
| `src/handlers/translation_jobs/`, `src/entities/translation_jobs.rs`, its `prelude.rs` export and `entities/mod.rs` entry | R10. |
| `src/api/post/translate/` (including `job_handler.rs`); in `src/api/mod.rs` the four `translate` routes, `ai_router` and its `/ai` registration (around line 169), and the doc comment lines 39-40 | R4. |
| `"OPENAI_API_KEY"` in `src/service.rs` `required_env` and in `src/domain/env.rs` `POST_REQUIRED_ENV` | R2. |
| `AppError::OpenAIError` in `src/domain/error.rs` and its arm in `src/domain/response.rs` | R1. |
| `commands.rs`: the `TranslationJob`, `get_translation_job` and `start_translation_job` re-exports | R5. |
| `translation_validator.rs` `prompt_tests` module (reads the deleted prompt constant) | R1. |
| Doc comments that name the removed parts: `src/handlers/mod.rs` lines 6-7, `src/domain/graphql.rs` line 67 | R1; keeps the AC4 search clean. |

Kept: `src/handlers/post/translate/mod.rs` (now exports only the validator and the save use case) and `translation_validator.rs` (`count_paragraph_tags`, `validate_paragraph_coverage` and their tests).

Outside `domain_posts`: `domain_interface/src/lib.rs:112` names OpenAI only as an example in a doc comment; drop the word. `domain_media` and `domain_user` own their own `AppError::OpenAIError` variants; they belong to other domains, do not read `OPENAI_API_KEY`, and are out of scope.

`src/service.rs` gets one unit test, `validate_config_required_env_list` (AC1). It asserts `required_env()` equals exactly `["DATABASE_URL", "SUPABASE_URL", "SUPABASE_JWT_SECRET"]` and that `validate_config()` returns `Ok(())` with those three set. It names no OpenAI token, so it cannot trip the AC2 or AC4 searches; the exact-list assertion is what proves the key is no longer required.

### `apps/api/domain_posts` — new save use case (R6, R7, R8, R12)

New file `src/handlers/post/translate/save.rs`:

```rust
pub struct SavePostTranslationRequest {
    pub post_id: Uuid,
    pub language_code: String,   // already shape-checked by the MCP adapter
    pub title: String,
    pub preview_content: Option<String>,
    pub content: String,
}

pub struct SavedPostTranslation {
    pub translation_id: Uuid,
    pub language_code: String,   // the stored code (existing row's code when replaced)
    pub replaced: bool,
}

pub async fn save_post_translation(
    db: &DatabaseConnection,
    req: SavePostTranslationRequest,
    actor_email: String,         // C1: for the log line only
) -> Result<SavedPostTranslation, AppError>
```

Steps:
1. Load the post (`posts::Entity::find_by_id`). Missing: `AppError::NotFound`.
2. Validate (R8): `title` and `content` non-empty after trim (`AppError::Validation("title"|"content", …)`); `validate_paragraph_coverage(&post.content, &req.content)`; `validate_html_structure(&post.content, &req.content)`. Errors from the last two use field `"translation"`.
3. In one DB transaction, select `post_translations` rows for `post_id` with `lower(language_code) = lower(req.language_code)`, ordered by `id`, first row (C4). This is the same case-insensitive match `get_post {language}` uses.
   - Found: update `title`, `slug`, `preview_content` (`""` when `None`, as `ModifyPostTranslationRequest` does) and `content`; keep `id` and `language_code`; `replaced = true`.
   - None: insert with `Uuid::new_v4()`; `replaced = false`.
   - `slug` = `StringExtension::to_slug` of the title, as the modify path does (`handlers/post/modify/modify_request.rs`).
4. Commit. Emit one `tracing::info!` with post id, language, `replaced` and `actor_email`. Never log title or content. No audit column (C5).

A concurrent insert of the same language makes the unique index `index_unique_post_translations_language` fail; that surfaces as a `DOMAIN` error with no partial write, so no extra lock is needed.

New function in `translation_validator.rs`:

```rust
pub fn validate_html_structure(source: &str, translated: &str) -> Result<(), AppError>
```

Using the `regex` crate already present (no HTML parser added):
- Element names: `(?i)<\s*([a-z][a-z0-9-]*)`, lower-cased into a set per side. If the source set is non-empty, the translation set must be non-empty. Translation set must be a subset of the source set; the error lists the extra names (C3).
- Event handlers: `(?i)\s(on[a-z]+)\s*=`, lower-cased, counted per name per side. For each name, `count_translated <= count_source`; the error lists the names that exceed (R8d).
- `javascript:`: `(?i)javascript\s*:` counted per side; `count_translated <= count_source` (R8d).

Unit tests sit next to it in the existing `tests` module (cases listed in AC10).

`commands.rs` re-exports `save_post_translation`, `SavePostTranslationRequest` and `SavedPostTranslation`.

### `apps/api/domain_posts` — migration (R10)

New file `src/migrations/m20261217_000001_drop_ai_translation.rs`, registered in `Migrator::migrations()` and `POST_MIGRATION_IDS` (`src/migrations/mod.rs`) after `m20261210_000001_tags_normalized_unique`.

- `up`: `DROP TABLE IF EXISTS embeddings; DROP TABLE IF EXISTS translation_jobs;`. `IF EXISTS` is needed because `m20260531_000001_pgvector` skips `embeddings` when pgvector is absent. Indexes and foreign keys go with the tables. The `vector` extension is **not** dropped (shared Supabase object).
- `down`: re-run `m20260126_040610_release_300::Migration.up` (creates only `translation_jobs`) and `m20260531_000001_pgvector::Migration.up` (conditionally creates `embeddings`). This restores empty tables, not data.
- Earlier migrations are unchanged, so their `seaql_migrations` identities are preserved.

### `apps/api/domain_mcp` — tools (R5, R6, R7, R9)

`src/handlers/tools.rs`:
- Remove the `translate_post` and `get_translation_job` catalogue entries, their dispatch arms, `get_translation_job` from the read-only `matches!` list (line 97), the functions `translate_post` and `get_translation_job_tool`, and the imports `get_translation_job` / `start_translation_job`.
- Add catalogue entry `save_post_translation`:
  - description: "Save a translation of a post that you produced (read the source with get_post {id}). Creates the language or replaces the existing one. The server checks paragraph coverage and HTML structure against the source."
  - schema: `obj({id, language (same pattern as before), title, previewContent, content}, ["id","language","title","content"])`. No `actor_email` property (C1).
- Not in the read-only list, so the existing gate in `call` treats it as mutating (R9).
- Dispatch arm `"save_post_translation" => mutate_save_translation(ctx, actor, args).await`, matching the `mutate_*` naming.
- `async fn mutate_save_translation(ctx, actor, args)`: check `arg_id`; check `language` with the existing `valid_language` (update its doc comment: the code is stored and used in public URLs, it no longer goes into a prompt); read required strings (`VALIDATION` error when missing); call `save_post_translation(ctx.conn.as_ref(), req, actor.email.clone())`; on success `ok({"translationId","language","replaced"})`, on error `app_err`.
- `tools/list` then returns 13 tools (14 today, minus 2, plus 1).

`get_post` is unchanged; it is the read side of R6.

### `apps/api/gateway` (R3, R4)

- `tests/mcp_mutations_fail_closed.rs`: drop the `("OPENAI_API_KEY", …)` fixture line.
- `src/main.rs` `required_env_is_declared_in_deployment_files` needs no change; it iterates `required_env()`.
- `src/main.rs` tests: add `removed_ai_routes_answer_like_unknown_paths` (AC5), built with the existing `compose_for_test`, `stub_domain_context_with_conn`, `cms_db` and `cms_token(…, WRITER_SUB)` helpers and the real `DomainPostService`.
- `src/migration_tests.rs`: add the AC13 migration test next to the existing RK-15 tests (opt-in, Docker, `TestSpaceWithPgVector`).

### Deployment and env files (R3, D9)

Remove the `# ---------- OpenAI (optional) ----------` block and `OPENAI_API_KEY=` from:
- `apps/api/.env.example` (lines 85-86);
- `deployments/docker-swarm/apps/.env.example` (lines 112-113);
- `deployments/docker-swarm/apps/docker-compose.yaml` (line 72 in `migrate`, line 123 in `my-cms-api`);
- `deployments/k8s/charts/my-cms-api/templates/secret.yaml` (lines 25-27, the `with .OPENAI_API_KEY` block);
- `deployments/k8s/charts/my-cms-api/values.yaml` (line 132).

Removing the live secret and revoking the key is the human's release step (D9), not code.

### `apps/web` (R11)

`src/app/admin/blogs/blog-form.tsx` — remove:
- the `OpenAIModel` import;
- the states `isTranslating`, `showTranslateModal`, `selectedTranslateLanguage`, `retranslatingIndex`, `showRetranslateDialog`, `retranslateLanguage`, `aiModels`, `selectedModel`;
- `fetchAIModels`, `handleTranslatePost`, `handleRetranslateTranslation`, `confirmRetranslate`, `isRetranslateDisabled`, `getAvailableTranslationLanguages` (only used by the AI button and dialog), and the model-loading `useEffect`;
- the "AI Translate" button (around lines 808-817), the "Re-translate" button (around 885-905), the translate dialog (around 1075-1210) and the re-translate dialog (around 1213-1305).

Keep `addTranslationTab`, `removeTranslationTab`, `isAddTranslationDisabled` and the translation field array. Delete `src/domains/ai-model.ts` (no other importer). New test `src/app/admin/blogs/blog-form.test.tsx` (AC16), following the existing `*.test.tsx` convention (e.g. `src/app/admin/mcp/page.test.tsx`).

### Documentation (R13)

- `docs/features/ai-translation.md`: rewrite as "Post translation": MCP flow (`get_post {id}` → client AI translates → `save_post_translation` → `get_post {id, language}`), validation rules including the R8d exception, replace behaviour (R7, C4), manual editing in the admin Translations tab, and the kept public-site resolution section. Remove the HTTP contract, processing flow, decision order and semantic-reuse sections. Do not use the word "OpenAI" (AC17), e.g. say "the server calls no AI provider".
- `docs/features/mcp.md`: tools table and count to 13; replace the `translate_post` / `get_translation_job` rows with `save_post_translation` in the tools and arguments tables; "Edits never change translations (use `save_post_translation`)"; replace the translate-flow line; replace the "outside the scope of the current security review" paragraph with a link to the new review row.
- `docs/features/mcp-security-review.md` (D8):
  - **Scope**: add `save_post_translation` (`domain_mcp/src/handlers/tools.rs`) and `domain_posts/src/handlers/post/translate/save.rs` with `translation_validator.rs`.
  - New threat row **Translation write**: mutation gate and role; case-insensitive upsert that replaces the first matching row; validation (paragraph coverage, element-name subset, and the R8d rule that `on*=` handlers and `javascript:` URLs are allowed only where the source already has them, by count); stored-XSS exposure because the public site renders unsanitized HTML (`packages/editor-prose/src/ArticleProse.tsx`); `actor_email` from the authenticated actor and no content in logs; tests from AC7-AC12.
  - Keep status **not reviewed**. **Do not touch the Sign-off block.**
- `docs/architecture/software-architecture.md`: lines 18, 32, 46, 78, 219-220 (remove the OpenAI node and edge, "AI model catalogue, jobs", "AI model list"); lines 237-245 become "`domain_posts` calls no AI provider; translations arrive through `domain_mcp` `save_post_translation` and are validated in `domain_posts`".
- `docs/README.md` line 9: match the new description.
- `README.md`: lines 18, 38, 57 (drop the OpenAI node), 71, 86, 209.
- `CHANGELOG.md`: entry for removed endpoints, tools, tables and env var, new `save_post_translation`, removed admin buttons, and the backup-compatibility note (Risks). `CHANGELOG.md` may name `OPENAI_API_KEY`; it is outside the AC2 and AC17 searches.

### Tests (R14)

`apps/api/domain_mcp/tests/protocol.rs`:
- Delete tests for removed behaviour: `translate_post_*`, `get_translation_job_unknown_id_is_not_found_and_ungated`, and the helpers `set_openai`, `restore_openai`, `openai_stub`, `chat_ok`, `poll_job`, `count_jobs`. After this the file names no `OPENAI_API_KEY`: the "no key on the server" condition in AC7 holds because nothing sets it, and AC2 checks that.
- Update `tools_catalog_lists_translation_tools` (AC6).
- Add the AC7-AC12 tests, reusing `tool_setup`, `seed_post`, `seed_translation`, `set_mutations_flag` and `call_json`. AC7 builds the public schema with `domain_posts::domain::graphql::contribute_post_schema(conn, None, None, false)` (C2); `tests/` is outside the `commands`-only rule, which governs `domain_mcp/src`.

### Consistency of the checks

Every search-based AC was checked against every file another AC requires:

| Search | Files other ACs require, and why they pass |
|---|---|
| AC2 `OPENAI_API_KEY` over `apps/`, `deployments/` | AC1 test asserts an exact list with no OpenAI token; `protocol.rs` loses its OpenAI helpers; gateway fixture line dropped; `CHANGELOG.md` and docs are outside the paths. |
| AC4 `openai\|vector_store\|translation_jobs` over `domain_posts/src`, `domain_mcp/src` | AC1 test (no token); AC5 router test uses paths like `/posts/{id}/translate/background` and `/ai/models` (no token); validator tests (no token); the new migration is an allowed match; AC13 test lives in `gateway/src`, outside the path. |
| AC5 handler-symbol search over `domain_posts/src` | Searches handler symbols (`api_translate_post`, `api_get_openai_models`, `job_handler`), not path strings, so the AC5 router test's path literals do not match. |
| AC15 strings over `apps/web/src` | Excludes `*.test.tsx`, because the AC16 test must name "AI Translate" / "Re-translate" to assert their absence. |
| AC17 over five docs | `mcp-security-review.md` and `CHANGELOG.md` are not in the list; rewritten `ai-translation.md` avoids the word "OpenAI". |

## Diagrams

Use case: who does what after the change.

```mermaid
flowchart LR
    Author([Author: writer or administrator])
    AIPlat([Author's AI platform - MCP client])
    Operator([Operator])
    Reader([Public-site reader])

    subgraph CMS[my-cms]
        UC1[Read source post: get_post id]
        UC2[Save translation: save_post_translation]
        UC3[Edit translation manually: admin Translations tab]
        UC4[Deploy API without OPENAI_API_KEY]
        UC5[Read localized post: public GraphQL]
    end

    Author --> AIPlat
    AIPlat --> UC1
    AIPlat --> UC2
    Author --> UC3
    Operator --> UC4
    Reader --> UC5
```

Sequence: translate through MCP (new flow, R6-R9, R12).

```mermaid
sequenceDiagram
    autonumber
    participant AI as AI platform (MCP client)
    participant MCP as domain_mcp tools.rs
    participant CMD as domain_posts::commands
    participant SAVE as save.rs save_post_translation
    participant VAL as translation_validator.rs
    participant DB as PostgreSQL post_translations
    participant GQL as Post-domain GraphQL

    AI->>MCP: tools/call get_post {id}
    MCP->>CMD: PostReadHandler.handle_get_post(id)
    CMD-->>MCP: title, previewContent, content, availableLanguages
    MCP-->>AI: source post JSON
    Note over AI: The client's own AI translates. The server calls no AI provider.
    AI->>MCP: tools/call save_post_translation {id, language, title, previewContent, content}
    MCP->>MCP: role check (writer/admin) and MCP_MUTATIONS_ENABLED gate
    alt gate closed or role missing
        MCP-->>AI: isError MUTATIONS_FAIL_CLOSED / denied (no write)
    else allowed
        MCP->>MCP: arg_id, valid_language, required fields
        MCP->>CMD: save_post_translation(db, request, actor.email)
        CMD->>SAVE: load post
        SAVE->>VAL: validate_paragraph_coverage, validate_html_structure
        Note over VAL: tags subset of source; on* and javascript: counts not above source
        alt invalid
            VAL-->>SAVE: AppError::Validation("translation")
            SAVE-->>MCP: error (no write)
            MCP-->>AI: isError DOMAIN: ...
        else valid
            SAVE->>DB: BEGIN, first row by id where post_id and lower(language_code) match
            alt row exists
                SAVE->>DB: UPDATE title, slug, preview_content, content
            else none
                SAVE->>DB: INSERT new row
            end
            SAVE->>DB: COMMIT
            SAVE->>SAVE: tracing::info (post id, language, replaced, actor_email)
            SAVE-->>MCP: translationId, language, replaced
            MCP-->>AI: ok JSON
        end
    end
    AI->>MCP: get_post {id, language}
    MCP-->>AI: translation as saved
    GQL->>DB: post_translations query (public site)
    DB-->>GQL: saved row
```

Sequence: API start-up (changed flow, R2, R10).

```mermaid
sequenceDiagram
    participant GW as gateway
    participant PS as DomainPostService
    GW->>PS: validate_config()
    PS->>PS: check DATABASE_URL, SUPABASE_URL, SUPABASE_JWT_SECRET
    PS-->>GW: Ok (OPENAI_API_KEY no longer checked)
    GW->>PS: run_migrations: m20261217_000001_drop_ai_translation
```

ER: post-domain translation tables after `m20261217_000001_drop_ai_translation` (R10). `embeddings` and `translation_jobs` are gone; `post_translations` is unchanged.

```mermaid
erDiagram
    posts ||--o{ post_translations : "has"
    posts {
        uuid id PK
        string title
        text preview_content
        text content
        int row_version
    }
    post_translations {
        uuid id PK
        uuid post_id FK
        string language_code "unique with post_id"
        string title
        string slug
        text preview_content
        text content
    }
```

## Acceptance criteria

Commands run from the repository root unless they start with `cd`.

API configuration and removal:

- **AC1 (R2).** `cd apps/api && cargo test -p domain_posts validate_config_required_env_list` passes. The test in `apps/api/domain_posts/src/service.rs` asserts `DomainPostService::new().required_env()` equals exactly `["DATABASE_URL", "SUPABASE_URL", "SUPABASE_JWT_SECRET"]` and, with those three set, `validate_config()` returns `Ok(())`. The test contains no `openai` / `OPENAI_API_KEY` token.
- **AC2 (R3).** `grep -rni OPENAI_API_KEY apps/ deployments/ --exclude-dir=target --exclude-dir=node_modules --exclude-dir=coverage` prints nothing (exit code 1). This covers `apps/api/.env.example`, `deployments/docker-swarm/apps/.env.example`, `apps/api/domain_mcp/tests/protocol.rs` and `apps/api/gateway/tests/mcp_mutations_fail_closed.rs`.
- **AC3 (R3).** `cd apps/api && cargo test -p gateway required_env_is_declared_in_deployment_files` passes. `helm template deployments/k8s/charts/my-cms-api | grep -c OPENAI` prints `0`.
- **AC4 (R1).** `cd apps/api && cargo tree -p domain_posts -e normal | grep -c async-openai` prints `0`. `grep -rliE "openai|vector_store|translation_jobs" apps/api/domain_posts/src apps/api/domain_mcp/src` lists only `m20260126_040610_release_300.rs` and `m20261217_000001_drop_ai_translation.rs`.
- **AC5 (R4).**
  - (a) `test ! -e apps/api/domain_posts/src/api/post/translate && test ! -e apps/api/domain_posts/src/api/ai` exits 0, and `grep -rnE "api_translate_post|api_get_openai_models|job_handler" apps/api/domain_posts/src` prints nothing.
  - (b) Post router alone: given the routers from `domain_posts::api::routes(ctx)` merged with a stub `DomainContext` (no gateway auth layers), when `POST /posts/{uuid}/translate`, `POST /posts/{uuid}/translate/background`, `GET /posts/{uuid}/translate/jobs`, `GET /posts/{uuid}/translate/jobs/{uuid}` and `GET /ai/models` are sent, then each answers `404`. Test: `removed_ai_routes_are_not_routed` in a `#[cfg(test)]` module of `apps/api/domain_posts/src/api/mod.rs`.
  - (c) Full gateway: given `compose_for_test` with the real `DomainPostService` and a writer token, when each removed path above and a never-existing path (`GET /posts/{uuid}/no-such-route`) are sent, then every removed path answers the **same status** as the never-existing path (today `403` for a writer; the test asserts equality, not a literal). Test: `removed_ai_routes_answer_like_unknown_paths` in `apps/api/gateway/src/main.rs`.
- **AC6 (R5).** Given an MCP session, when `tools/list` is called, then it returns 13 tools, includes `save_post_translation`, and contains neither `translate_post` nor `get_translation_job`; `tools/call translate_post` returns `isError` with `UNKNOWN_TOOL`. Test: updated `tools_catalog_lists_translation_tools` in `apps/api/domain_mcp/tests/protocol.rs`.

MCP translation write:

- **AC7 (R6, R12).** Given `MCP_MUTATIONS_ENABLED=true`, a writer token, no OpenAI key set by the test (none exists, per AC2), and a seeded post with no `de` translation, when the test calls `get_post {id}` then `save_post_translation {id, language:"de", title, previewContent, content}` (content keeps the source's `<p>` count and tags), then the result is `{translationId, language:"de", replaced:false}`; `get_post {id, language:"de"}` returns exactly the submitted title, previewContent and content; and a query of `post_translations` filtered by that post id and `languageCode: "de"` against the schema from `domain_posts::domain::graphql::contribute_post_schema(conn, None, None, false)` returns the same title and content (C2). Test: `save_post_translation_creates_and_is_public`.
- **AC8 (R7).** Given a post with an existing `vi` translation (`seed_translation`), when `save_post_translation {language:"VI", …}` is called with new text, then `replaced:true`, `translationId` equals the seeded row id, the stored `language_code` is still `vi`, exactly one row exists with `lower(language_code)='vi'`, and its content is the new text. Given a post that holds both `de` and `DE` rows (inserted directly), when `save_post_translation {language:"de", …}` is called, then only the row with the lower `id` changes and the other is byte-for-byte unchanged (C4). Tests: `save_post_translation_replaces_existing_language`, `save_post_translation_case_duplicates_updates_first_by_id`.
- **AC9 (R8b).** Given a source with 6 `<p>` paragraphs, when a translation with 2 `<p>` is saved, then the result is `isError` with text containing `translated content has 2`, and the stored translation (if any) is byte-for-byte unchanged. Test: `save_post_translation_rejects_low_paragraph_coverage`.
- **AC10 (R8c, R8d).** Unit tests for `validate_html_structure` in `apps/api/domain_posts/src/handlers/post/translate/translation_validator.rs` (`cargo test -p domain_posts validate_html_structure`) cover:
  - source `<p>…</p><h2>…</h2>`: a translation adding `<script>` is refused (error names `script`); a translation with no tags is refused; a translation with only `p` and `h2` passes;
  - source with no `on*=` / `javascript:`: a translation with `<p onclick="x">` is refused; one with `<a href="javascript:x">` is refused (when `a` is in the source);
  - **exception:** source `<p onclick="a">x</p><a href="javascript:void(0)">y</a>`: a translation with the same `onclick` and one `javascript:` passes; a translation with two `onclick` or two `javascript:` is refused; a translation adding `onmouseover` is refused;
  - case: `ONCLICK=` and `JavaScript:` are counted the same as lower case.

  Protocol test `save_post_translation_rejects_new_tags_and_handlers` in `protocol.rs`: given a source using only `p` and `h2`, saving a translation that adds `<script>`, `onclick`, or `javascript:` returns `isError` mentioning `translation` each time, and the `post_translations` row count and existing rows are unchanged.
- **AC11 (R8a, R6).** When `save_post_translation` is called with an empty or whitespace `title` or `content`, a missing required field, a bad `language` (`"x"`, `"de_DE"`), a non-uuid `id`, or an unknown post id, then the result is `isError` (`VALIDATION` for argument shape, `DOMAIN` for not found or empty field) and the `post_translations` row count is unchanged. Test: `save_post_translation_invalid_args_write_nothing`.
- **AC12 (R9).** Given a post with a stored `de` translation: with `MCP_MUTATIONS_ENABLED` unset or `false`, `save_post_translation` returns `isError` with `MUTATIONS_FAIL_CLOSED`; with the flag `true` but a caller without writer or administrator role, the call is denied. In both cases the stored `de` row is unchanged. Tests: `save_post_translation_fail_closed_when_flag_unset_or_false`, `save_post_translation_denied_without_writer_role`.

Schema:

- **AC13 (R10).** Given a database at `m20261210_000001_tags_normalized_unique` with rows in `translation_jobs`, `embeddings` (pgvector present) and `post_translations`, when migrations run up, then `SELECT to_regclass('public.translation_jobs'), to_regclass('public.embeddings')` returns two NULLs, `post_translations` row count and contents are unchanged, `seaql_migrations` lists `m20261217_000001_drop_ai_translation`, and a second run is a no-op. Test: `drop_ai_translation_keeps_post_translations` in `apps/api/gateway/src/migration_tests.rs` (opt-in Docker suite, `TestSpaceWithPgVector`); if Docker is unavailable, a scripted check with `cargo run -p gateway -- migrate up` / `migrate status` recorded in the test report.
- **AC14 (R10).** Given a database where pgvector is not installed (so `embeddings` never existed), when the migration runs, then it succeeds. Test or scripted check recorded in the test report.

Admin UI:

- **AC15 (R11).** `grep -rn --exclude='*.test.tsx' --exclude='*.test.ts' "AI Translate\|Re-translate\|/ai/models\|translate/background\|ai-model" apps/web/src` prints nothing. `test -e apps/web/src/domains/ai-model.ts` exits 1.
- **AC16 (R11).** Given the admin edit page of an existing post, when the author opens the **Translations** tab, then no "AI Translate" or "Re-translate" control is shown and the add-translation control is present. Test: `apps/web/src/app/admin/blogs/blog-form.test.tsx` (Vitest + Testing Library, queries by role and accessible name). The save round-trip (add tab, pick language, fill title and content, save, reload, translation shown) is checked manually in the running admin and recorded in the test report.

Documentation:

- **AC17 (R13).** `grep -rni "openai\|translate_post\|get_translation_job\|/translate/background\|/ai/models" docs/features/ai-translation.md docs/features/mcp.md docs/architecture/software-architecture.md docs/README.md README.md` prints nothing. `docs/features/mcp.md` lists `save_post_translation` with its required and optional arguments.
- **AC18 (R13, D8).** `docs/features/mcp-security-review.md` has `save_post_translation` in **Scope** and a **Translation write** threat row that states the R8d rule (`on*=` handlers and `javascript:` URLs allowed only where the source has them, by count) and names the tests from AC7-AC12. `git diff` shows the **Sign-off** block lines unchanged.

Build:

- **AC19 (R14).** These exit 0:
  - `cd apps/api && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`;
  - `cd apps/web && pnpm lint && pnpm typecheck && pnpm test`.

Logging:

- **AC20 (R6, C1).** `grep -c '"actor_email"' apps/api/domain_mcp/src/handlers/tools.rs` prints `0` (no client-supplied `actor_email` property in the tool schema), and `mutate_save_translation` passes `actor.email.clone()` to `save_post_translation` (checked in review of the diff). `grep -nE "info!.*(content|title)" apps/api/domain_posts/src/handlers/post/translate/save.rs` prints nothing.

## Risks

- **Data loss on migration — critical.** `m20261217_000001_drop_ai_translation` permanently deletes `translation_jobs` history and all embeddings (D4, D5). `down` recreates only empty tables. Take a backup before deploying. `post_translations` is not touched (AC13).
- **Backup and restore compatibility — critical.** Restore preflight requires the app migration head of package and target to match (`domain_backup/src/infra/supabase/pg_restore.rs`, `docs/features/backup-restore.md` "Preflight"). Packages captured before this migration fail with `INCOMPATIBLE_TARGET` on an upgraded instance, and the other way round. Operators should take a fresh backup right after upgrading; the CHANGELOG entry says so.
- **New remote write path for public HTML — regulated (security review).** `save_post_translation` lets an MCP client write HTML that the public site renders unsanitized (`packages/editor-prose/src/ArticleProse.tsx` `dangerouslySetInnerHTML`). The text comes from a third-party AI that could be steered by prompt injection.
  - Mitigations: mutating gate plus writer/administrator role (R9); element-name subset (R8c); `on*=` / `javascript:` never exceeding the source's counts (R8d); D8 review row.
  - **Accepted exception (R8d):** a translation may carry over `on*=` handlers and `javascript:` URLs that the source already has. This keeps translations of such sources saveable, but it means active content an author put in the source is reproduced in the translation, and a translation could move a permitted handler to a different element or change its script body. The exposure is bounded by what the source (writable through `edit_post` with no such checks) already contains.
  - Residual: the checks are regex-based, not an HTML sanitizer; e.g. an `<a href>` to a hostile `https:` URL or a `style` attribute passes.
  - `MCP_MUTATIONS_ENABLED` must stay `false` in production until a named human signs `mcp-security-review.md`.
- **Strict tag rule (C3).** A legitimate translation that adds `<em>`, `<strong>` or `<br>` the source lacks is refused; the client AI must keep the source's element set. Accepted by the human.
- **Breaking API change — compatibility.** `translate_post`, `get_translation_job` (MCP) and the five HTTP routes are removed without deprecation (D2, D3, D5). MCP clients with a cached tool list get `UNKNOWN_TOOL`. No Postman requests use them.
- **Lost capability.** Authors without an MCP-connected AI translate only by manual entry in the admin Translations tab (D1). The 0.95-similarity reuse is gone (D4).
- **Live secret — critical, human-owned (D9).** Removing `OPENAI_API_KEY` from files does not remove it from running swarm secrets or k8s `secretData`, nor revoke it. Revocation is a human release step, recorded in the deploy review.
- **Case-differing duplicates (C4).** If a post holds `de` and `DE` rows (possible today; the unique index is case-sensitive), only the first by `id` is updated; the other remains and may still be served for its exact code. Accepted; no clean-up in this intent.
- **Audit trail (C5).** `post_translations` has no `modified_by` or timestamp columns; a replacement is recorded only in the `tracing` log line (actor email from the authenticated actor, post id, language). Accepted.
- **Doc drift — low.** `mcp-security-review.md` Scope names files that do not exist under those names (`domain_mcp/src/protocol.rs`, `auth.rs`). Predates this intent; flagged for the reviewer, not fixed here.

## Skills applied

- `clean-architecture` (project skill, `.claude/skills/clean-architecture`): the use case lives in `domain_posts/handlers`, is exposed only through `domain_posts::commands`, and the MCP adapter calls it; validation stays in the owning domain; the migration is owned by `domain_posts`.
- `rust-programming` (project skill): `Result` on the input and database path, one transaction for the upsert, no new traits or crates, no content in logs, and the `cargo fmt` / `clippy` / `test` checks in AC19.
- `react-typescript` (project skill): removal keeps hooks rules intact (the model-loading `useEffect` goes with its eslint-disable); the new test queries by role and accessible name; `pnpm lint`, `typecheck`, `test` in AC19.
- `ui-ux-design` (project skill, applied via the project extension `.dtech-aidlc/agents/dtech-aidlc-designer.md`): considered; no mockup produced, for the reason in Screen designs.

## Screen designs

This intent touches one existing screen and only removes controls from it. No screen or interaction is added.

| Screen | Change | Requirements | System paths |
|---|---|---|---|
| Admin post editor, create and edit (`/admin/blogs/create`, `/admin/blogs/edit/{id}`) | Remove the "AI Translate" button in the Translations tab header, the per-translation "Re-translate" button, the "Translate" dialog (language and model pickers) and the "Re-translate Confirmation" dialog. The Translations tab keeps its add, edit, remove and save controls, layout and styling. | R11, R4 (no calls to removed routes) | `apps/web/src/app/admin/blogs/blog-form.tsx`, `apps/web/src/domains/ai-model.ts` (deleted) |

States: the in-flight "Translating..." and "Re-translating" states disappear with their buttons. Loading, error and empty states of manual translation editing are unchanged.

No HTML mockup was created. The change only removes controls from an existing screen whose design system and layout are unchanged, so a mockup would show the current screen minus two buttons. This is not a conflict with the mockup guidance and nothing is blocked; a before/after mockup can be added at a new path under this intent directory if the human wants one. No screenshot of the current screen was captured, so evidence of the current visual layout is unavailable here; line references come from reading `blog-form.tsx`.

The MCP flow (R6-R9) has no screen in this CMS. It runs inside the author's own AI platform, outside this system, so no evidence of that UI is available.
