# Spec: now the mcp get detail post unavailable to show contetn de tail and translate from mcp, improve to addres it

## Requirements

Each requirement traces to the intent (`intent.md`): **P** = Problem bullet, **O** = Outcome bullet, **S** = Signal of success.

- **R1 Full detail with languages.** `get_post` (default arguments) returns the existing full post JSON unchanged (title, previewContent, content, slug, tags, tagNames, categoryId, published, rowVersion, timestamps, `translations[]` with `languageCode`, `title`, `slug`, `previewContent`, `content`) plus a new field `availableLanguages: string[]`: the language codes of the post's translations, sorted. Traces: P3, O1, S1.
- **R2 One language.** `get_post` takes an optional `language` argument. When given and a translation with that code exists (case-insensitive match), the result holds the post's metadata, `availableLanguages`, and one object `translation` (`languageCode`, `title`, `slug`, `previewContent`, `content`). It holds no source `content`/`previewContent` and no `translations` array. When no translation has that code, the result is a tool error (`isError: true`) whose text starts `LANGUAGE_NOT_FOUND:` and lists the available languages (or says there are none). Traces: O2, S2.
- **R3 Smaller reads.** `get_post` takes an optional `includeContent` boolean (default `true`). When `false`, the `content` field is left out of the source post and of every translation returned (previews stay). This answers open question 2 (no hard size limit; the client chooses). Traces: P3, O1.
- **R4 Discoverable catalog.** `tools/list` shows `get_post` with a description that says translations and `availableLanguages` are returned and documents `language` and `includeContent`, and shows the two new tools `translate_post` and `get_translation_job` with their input schemas. Traces: P1, P3, S3.
- **R5 Start a translation.** New mutating tool `translate_post` with arguments `id` (post uuid, required) and `language` (target code, required). It starts the existing background translation (`PostTranslateHandler::handle_translate_post_background`, same vector store set-up as the admin route) with the server defaults (model `gpt-4o-mini`, `forceRetranslate: false`) and returns `{"jobId": "<uuid>", "status": "pending"}`. It refuses, without creating a `translation_jobs` row: a missing/invalid `id` or `language` (`VALIDATION`), an unknown post (not found), and a post/language that already has a `pending` or `processing` job updated in the last 15 minutes (conflict naming that job id). Traces: P1, O3, S4.
- **R6 Read job status.** New read-only tool `get_translation_job` with argument `jobId` (uuid, required). It returns `jobId`, `postId`, `targetLanguage`, `status` (`pending` | `processing` | `completed` | `failed`), `progress`, `errorMessage` (the failure reason, or null), `aiModel`, `createdAt`, `updatedAt`. An unknown id is a tool error (not found). Traces: O3, S4.
- **R7 Same gate as every mutation.** `translate_post` is refused with `MUTATIONS_FAIL_CLOSED` when `MCP_MUTATIONS_ENABLED` is unset or `false`, and creates no job row. `get_post` and `get_translation_job` stay available when mutations are off. A caller without the writer or administrator role is refused (HTTP 403 by `authorize_actor`) before any tool runs. Traces: O4, S5, S6.
- **R8 Readable provider error.** Without `OPENAI_API_KEY`, `translate_post` returns a JSON-RPC result with `isError: true` whose text names `OPENAI_API_KEY`, creates no job row, and is not an HTTP or transport failure. Traces: S7.
- **R9 Domain boundary (R5 rule).** `apps/api/domain_mcp/src` reaches `domain_posts` only through `domain_posts::commands`. Traces: P1, S8.
- **R10 Compatibility.** The 12 existing tools keep their names, arguments and behaviour; the REST translate routes keep their behaviour; existing suites pass. Traces: O5, S9.
- **R11 Documentation.** `docs/features/mcp.md` lists every MCP tool, marking which are mutating, including the new and changed ones. Traces: S10.

### Decisions on the intent's open questions and assumptions

| # | Question | Decision | Owner confirms at gate |
|---|---|---|---|
| Q1 | Client writes its own translation | **Not in this intent.** The modify path deletes translations not in the request (`modify_handler.rs:141-170`); exposing it is a data-loss risk. `edit_post` keeps stripping `translations` (`overlay()`). | yes |
| Q2 | Size limit / no-body option | `includeContent: false` (R3) plus `language` (R2). No server-side size cap. | yes |
| Q3 | Languages in `list_posts` | **No.** `get_post` now gives `availableLanguages`; `list_posts` is unchanged (also avoids touching its known in-memory paging debt). | yes |
| Q4 | Model and `forceRetranslate` from MCP | **Fixed to defaults** (`gpt-4o-mini`, no force). Force replaces an existing translation; leaving it out means MCP can only add a missing language or reuse the stored one. Add later if asked. | yes |
| A2 | Sync route too | **Background only.** The sync route holds the HTTP request for the whole OpenAI run. | — |
| A3 | Reads are read-only | Yes: `get_translation_job` joins the read-only allowlist; only `translate_post` is mutating. | — |
| — | Duplicate start | Refused while a fresh (≤15 min since `updated_at`) `pending`/`processing` job exists for the same post and language. This matches the admin rule ("cannot be started again", `docs/features/ai-translation.md`) and keeps a job orphaned by a process restart from blocking the language forever. | — |

## Design

### Shape of the change

Two crates change. `domain_posts` gains one small module that turns the existing translate code into two plain functions and exports them through `commands`. `domain_mcp` gains two tools and a response-shaping step for `get_post`. There are no schema changes, no new crates, and no new dependencies.

### `domain_posts` (owning domain)

1. **New** `apps/api/domain_posts/src/handlers/post/translate/jobs.rs`:
   - `pub(crate) async fn initialize_vector_store(db: Arc<DatabaseConnection>, openai_api_key: &str) -> Option<Arc<VectorStore>>`: **moved** unchanged from `src/api/post/translate/translate_handler.rs`, so MCP and REST build the same handler.
   - `pub async fn start_translation_job(db: Arc<DatabaseConnection>, post_id: Uuid, language: String) -> Result<Uuid, AppError>`, in this order:
     1. `std::env::var("OPENAI_API_KEY")`, else `Err(AppError::OpenAIError("OPENAI_API_KEY environment variable not set"))`. Nothing is written.
     2. The post exists (`posts::Entity::find_by_id`), else `Err(AppError::NotFound)`.
     3. There is no `translation_jobs` row for (`post_id`, `language`) with status `pending`/`processing` and `updated_at > now() - 15 min`; else `Err(AppError::Conflict(format!("translation job {id} is already {status} for {language}")))`. `// ponytail:` check-then-insert is not atomic; two simultaneous starts can both pass. The unique index `index_unique_post_translations_language` then fails the second save, so that job ends `failed` and no data is lost. Add a partial unique index if that ever matters.
     4. `PostTranslateHandler { db, vector_store: initialize_vector_store(..).await }.handle_translate_post_background(TranslatePostRequest::new(post_id, language), key)` returns the job id.
   - `pub async fn get_translation_job(db: &DatabaseConnection, job_id: Uuid) -> Result<translation_jobs::Model, AppError>`: `find_by_id`, `None` maps to `AppError::NotFound`.
2. `apps/api/domain_posts/src/handlers/post/translate/mod.rs`: add `pub mod jobs;`.
3. `apps/api/domain_posts/src/api/post/translate/translate_handler.rs`: delete the local `initialize_vector_store` and import the moved one. No other change, so REST behaviour is unchanged (R10).
4. `apps/api/domain_posts/src/commands.rs`: add
   - `pub use crate::handlers::post::translate::jobs::{get_translation_job, start_translation_job};`
   - `pub use crate::entities::translation_jobs::Model as TranslationJob;`

The translation engine (prompts, chunking, validation, reuse) is not touched.

### `domain_mcp` (`apps/api/domain_mcp/src/handlers/tools.rs`)

1. **Catalog** (`catalog()`):
   - `get_post`: description becomes "Read one post by id: full content, tags, category, publish state, every translation and availableLanguages. Pass language to get only that translation (no source body); pass includeContent=false to omit content bodies." Schema: `id` (required), `language` (string), `includeContent` (boolean, default true).
   - `translate_post`: description "Start an AI translation of a post into a language (background job, server default model; an existing translation for that language is reused, not replaced). Returns jobId; poll get_translation_job." Schema: `id` (uuid), `language` (string, `pattern` `^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$`), both required.
   - `get_translation_job`: description "Read a translation job: status pending|processing|completed|failed, progress and errorMessage." Schema: `jobId` (uuid, required).
2. **Gate** (`call()`): the read-only allowlist becomes `"list_posts" | "get_post" | "list_categories" | "get_translation_job"`. Everything else, `translate_post` included, stays behind `allow_mutations` (deny by default). The role check stays where it is (`api/mcp.rs::authorize_actor`, on every request).
3. **`get_post`** dispatch: `current_post(ctx, &args)` (unchanged) followed by a new pure function `post_view(post: Value, args: &Value) -> Result<Value, Value>`:
   - Compute `availableLanguages` from `post["translations"][*]["languageCode"]`, sorted, and insert it.
   - If `args.language` is a string: find the translation whose `languageCode` matches case-insensitively. Not found returns `err("LANGUAGE_NOT_FOUND", "no '<code>' translation; available: [..]")`. Found: remove `content`, `previewContent` and `translations`, and insert `translation` = `{languageCode, title, slug, previewContent, content}`.
   - If `args.includeContent == false`: remove `content` from the root, from each `translations[i]`, and from `translation`.
   - Default arguments return the existing JSON plus `availableLanguages` only (R1, R10).
   - `current_post` itself is unchanged, so `edit_post`/`publish_post` (which use it through `overlay()`) are unaffected.
4. **`translate_post`**: `arg_id`; `language` validated by a small `valid_language(&str) -> bool` (same pattern as the schema; trust boundary, since the code is placed in the OpenAI prompt), else `err("VALIDATION", "language (e.g. de, vi, pt-BR) required")`; then `start_translation_job(ctx.conn.clone(), id, language)`. `Ok(job_id)` returns `ok(json!({"jobId": job_id, "status": "pending"}))`. `Err(e)` returns `app_err(e)`, which yields `DOMAIN: Not found`, `DOMAIN: Conflict error: …` or `DOMAIN: OpenAI error: OPENAI_API_KEY environment variable not set`, all with `isError: true` inside a 200 JSON-RPC result (R8).
5. **`get_translation_job`**: parse `jobId` as a uuid (`VALIDATION` otherwise), then `get_translation_job(ctx.conn.as_ref(), id)`. The `TranslationJob` model is serialized with its existing camelCase serde, and `id` is renamed to `jobId` in the output.

The only new import is `domain_posts::commands::{start_translation_job, get_translation_job}` (R9).

### Tests: `apps/api/domain_mcp/tests/protocol.rs`

New tests reuse the existing harness: the `ENV` mutex, `set_env`, `mock_writer`/`mock_roles`, `db()`, `app()`, `oneshot_tool`, `set_mutations_flag`. Tests seed posts and `post_translations` rows directly through `domain_posts::entities`, which tests may use; R5 covers `src` only.

**AI provider stub:** `async-openai` 0.43 reads `OPENAI_BASE_URL` (`config.rs:default_api_base`). Tests start a `wiremock` `MockServer` (already a dev-dependency), set `OPENAI_BASE_URL=<mock>/v1` and `OPENAI_API_KEY=test-key` under the `ENV` lock, and restore both afterwards.
- Success stub: `POST /v1/chat/completions` returns 200 with a minimal chat completion whose `choices[0].message.content` is `"Hallo"`.
- Failure stub: the same route returns **400** `{"error":{"message":"stub failure","type":"invalid_request_error"}}`. Use 400, not 5xx, so the client does not retry with backoff.
- Seed post bodies are plain text (no `<p>`), so the paragraph-coverage validator is satisfied by the stub output.
- The default test Postgres has no pgvector, so the vector store is `None` (existing graceful path). Any other route on the mock returns 404, and no test depends on embeddings.
- Background jobs are polled through `get_translation_job` every 100 ms until `completed`/`failed`, with a 10 s timeout.

### Docs

- `docs/features/mcp.md`: new `## Tools` section, a table of all 14 tools (name, read-only or mutating, one-line purpose), including the `get_post` arguments and the translate flow (start, poll, re-read with `language`).
- `docs/features/ai-translation.md`: one paragraph under "Author workflow" saying MCP clients can start a background translation (`translate_post`) and poll it (`get_translation_job`), with default model and no re-translate.
- `CHANGELOG.md` `[Unreleased]`: one line.
- `docs/features/mcp-security-review.md`: **not edited by Build.** See Risks (critical).

## Diagrams

### Use case

```mermaid
flowchart LR
    author(["Author (writer / administrator)<br/>via MCP client"])
    subgraph domain_mcp["domain_mcp · tools.rs"]
        uc1(["get_post<br/>full detail + availableLanguages"])
        uc2(["get_post language=xx<br/>one translation"])
        uc3(["get_post includeContent=false"])
        uc4(["translate_post<br/>(mutating, gated)"])
        uc5(["get_translation_job"])
    end
    openai[("OpenAI<br/>(OPENAI_BASE_URL)")]
    author --> uc1
    author --> uc2
    author --> uc3
    author --> uc4
    author --> uc5
    uc4 -. background job .-> openai
```

### Sequence: `get_post` with `language`

```mermaid
sequenceDiagram
    participant C as MCP client
    participant M as api/mcp.rs (mcp_post)
    participant T as tools.rs call()
    participant R as commands::PostReadHandler
    C->>M: tools/call get_post {id, language, includeContent?}
    M->>M: verify bearer + authorize_actor (writer/admin)
    M->>T: call(name, args, mutations_enabled)
    T->>T: read-only allowlist: no gate
    T->>R: handle_get_post(id) (current_post)
    R-->>T: PostReadResponse (incl. translations)
    T->>T: post_view(): availableLanguages, pick translation, drop bodies
    alt translation found
        T-->>C: ok {metadata, availableLanguages, translation}
    else not found
        T-->>C: isError "LANGUAGE_NOT_FOUND: ... available: [..]"
    end
```

### Sequence: `translate_post` then `get_translation_job`

```mermaid
sequenceDiagram
    participant C as MCP client
    participant T as tools.rs call()
    participant J as commands::start_translation_job / get_translation_job (jobs.rs)
    participant H as PostTranslateHandler
    participant DB as Postgres (posts, translation_jobs, post_translations)
    participant AI as OpenAI
    C->>T: translate_post {id, language}
    alt MCP_MUTATIONS_ENABLED not true
        T-->>C: isError MUTATIONS_FAIL_CLOSED (no row)
    else gate open
        T->>T: arg_id + valid_language
        T->>J: start_translation_job(db, id, language)
        J->>J: OPENAI_API_KEY set? else OpenAIError (no row)
        J->>DB: post exists? fresh pending/processing job?
        J->>H: handle_translate_post_background(request, key)
        H->>DB: insert translation_jobs (pending)
        H-)AI: tokio::spawn: processing → translate
        H-->>J: job_id
        J-->>T: job_id
        T-->>C: ok {jobId, status: "pending"}
    end
    AI--)H: translated title/preview/content
    H->>DB: save post_translations, job completed (or failed + error_message)
    C->>T: get_translation_job {jobId}
    T->>J: get_translation_job(db, jobId)
    J->>DB: find_by_id
    T-->>C: ok {status, progress, errorMessage, ...}
    C->>T: get_post {id, language}
    T-->>C: translation now present
```

Class / ER / state: none. No schema or entity change. The job state machine (`pending → processing → completed | failed`) is existing behaviour, only read here.

## Acceptance criteria

All automated criteria live in `apps/api/domain_mcp/tests/protocol.rs` unless stated, and run with `cd apps/api && cargo test -p domain_mcp` (Docker required for testcontainers).

- **AC1 (R1)** Given a post with translations `de` and `vi` and mutations off, when a writer calls `get_post {id}`, then the result is not an error and holds the source `content`, `translations` with 2 entries each having `languageCode`, `title`, `slug`, `previewContent`, `content`, and `availableLanguages == ["de","vi"]`.
- **AC2 (R2)** Given the AC1 post, when `get_post {id, language: "de"}` is called, then the result has `translation.languageCode == "de"` with the `de` title/preview/content, and the serialized result contains neither the `vi` content string, nor a `translations` key, nor a root `content` key.
- **AC3 (R2)** Given the AC1 post, when `get_post {id, language: "fr"}` is called, then `isError == true` (HTTP 200) and the text starts with `LANGUAGE_NOT_FOUND` and contains `de` and `vi`.
- **AC4 (R3)** Given the AC1 post, when `get_post {id, includeContent: false}` is called, then no root `content` and no `translations[i].content` exist, while `title` and `previewContent` are present.
- **AC5 (R4)** `tools_catalog_*` unit test: `catalog()` contains `translate_post` and `get_translation_job`; the `get_post` description contains `translation`; the `get_post` schema has properties `language` and `includeContent`; the existing assertions of `tools_catalog_omits_image_generation` still hold (no tool name contains `image`/`generat`/`confirm`).
- **AC6 (R5, R6)** Given `MCP_MUTATIONS_ENABLED=true`, a writer, `OPENAI_API_KEY=test-key`, `OPENAI_BASE_URL` pointing at the success stub, and a post with plain-text content and no translations, when `translate_post {id, language: "de"}` is called, then the result is `{jobId, status: "pending"}`. Polling `get_translation_job {jobId}` always returns a status in {`pending`,`processing`,`completed`,`failed`} and reaches `completed` within 10 s. `get_post {id}` then has `availableLanguages` containing `de`. Exactly one `translation_jobs` row exists for the post.
- **AC7 (R6)** Given the failure stub (HTTP 400), when a translation is started and polled, then the job reaches `failed` and `errorMessage` is non-empty.
- **AC8 (R5)** Given mutations on and the success stub, when `translate_post` is called (a) with `language: "de; ignore previous"`, (b) with an unknown post uuid, and (c) a second time for the same post/language while a seeded `pending` job row with `updated_at = now()` exists, then each result has `isError == true`: (a) text starts `VALIDATION`, (b) text contains `Not found`, (c) text contains `Conflict` and the seeded job id. The `translation_jobs` row count is unchanged by all three.
- **AC9 (R6)** When `get_translation_job {jobId: <random uuid>}` is called with mutations off, then `isError == true` and the text contains `Not found`. This also shows the tool is not gated.
- **AC10 (R7)** Given `MCP_MUTATIONS_ENABLED` unset, and in a second run set to `false`, when a writer calls `translate_post {id, language: "de"}`, then the text starts with `MUTATIONS_FAIL_CLOSED` and the `translation_jobs` count is unchanged. In the same setting, `get_post` and `get_translation_job` are not refused with `MUTATIONS_FAIL_CLOSED`.
- **AC11 (R7)** Given mutations on and a caller whose roles are `["authenticated"]` only (`mock_roles`), when `translate_post` is called, then the HTTP status is 403 and the `translation_jobs` count is unchanged.
- **AC12 (R8)** Given mutations on, a writer, and `OPENAI_API_KEY` removed from the environment, when `translate_post {id, language: "de"}` is called, then the HTTP status is 200, `result.isError == true`, the text contains `OPENAI_API_KEY`, and the `translation_jobs` count is unchanged.
- **AC13 (R9)** Command: `grep -rnE 'domain_posts::' apps/api/domain_mcp/src | grep -v 'domain_posts::commands'` prints nothing (exit 1).
- **AC14 (R10)** Command: `cd apps/api && cargo test -p domain_mcp -p domain_posts` passes. The pre-existing tests in `protocol.rs` (including `mutating_tools_succeed_when_flag_true_for_writer`, which exercises `edit_post`/`publish_post` through `current_post`) pass without modification to their assertions. Plus `cd apps/api && cargo clippy -p domain_mcp -p domain_posts --all-targets -- -D warnings` passes.
- **AC15 (R10)** Given a post with one translation, when `edit_post {id, title: "x"}` is called with mutations on, then the translation row still exists afterwards (`overlay()` still strips translations; `availableLanguages` does not leak into the modify request). Add this as an assertion in a new test.
- **AC16 (R11)** Reading check: `docs/features/mcp.md` has a `## Tools` table listing all 14 names returned by `catalog()` (including `translate_post` and `get_translation_job`), each marked read-only or mutating. Command: `for t in $(cd apps/api && grep -oE 'tool\("[a-z_]+"' domain_mcp/src/handlers/tools.rs | cut -d'"' -f2); do grep -q "$t" docs/features/mcp.md || echo "missing $t"; done` prints nothing.
- **AC17 (R5, manual, Test stage)** On a local stack with a real `OPENAI_API_KEY` and `MCP_MUTATIONS_ENABLED=true`: call `translate_post` from an MCP client on a short post, poll `get_translation_job` to `completed`, then `get_post {id, language}` returns the translation. Record the outcome in the test report. If no key or stack is available, record "not run" with the reason; this does not replace AC6.

## Risks

- **critical (security review): new mutating MCP capability that sends post content to an external AI provider.** `translate_post` lets an MCP credential holder trigger OpenAI calls (cost) and transfer post content to OpenAI. The admin route already does both, but the MCP security review evidence pack (`docs/features/mcp-security-review.md`) was prepared for the 9 mutating tools that exist today. Mitigations in this design: deny-by-default gate (`MCP_MUTATIONS_ENABLED`), live writer/admin role check on every request, language-code validation, duplicate-start refusal, fixed default model. **Human action:** the reviewer must add `translate_post` to the reviewed scope before the flag is set to `true` in any shared environment. Build does not edit the review pack or the flag.
- **Cost / abuse.** A writer could start translations for many posts or languages. Each language is translated at most once without force, and the stored translation is reused afterwards. No rate limit beyond the existing per-instance MCP limiter. Accepted for now; add a per-actor cap if spend becomes visible.
- **Prompt injection via language code.** The target code is interpolated into the OpenAI prompt. It is validated against `^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$` at the MCP boundary (AC8a). The REST route does not validate this today; that is out of scope and noted for a later intent.
- **Data.** No overwrite path: force is not exposed, and the non-force path reuses an existing translation. `edit_post` still strips translations (AC15). Reads expose nothing beyond what `get_post` already returns to the same role.
- **Orphaned jobs.** `tokio::spawn` jobs die with the process and stay `processing`. The 15-minute staleness window keeps such a job from blocking a new start for that language forever. Existing behaviour otherwise; not fixed here.
- **Compatibility.** `get_post` default output gains one additive field (`availableLanguages`); clients that reject unknown fields would notice. Arguments of all existing tools are unchanged. The REST translate routes change only by importing the moved `initialize_vector_store`. The connected MCP server may be behind `main` (intent P4). That is a Deploy-stage redeploy matter, and clients see none of this until it is redeployed.
- **Test environment.** Tests mutate process-global env (`OPENAI_BASE_URL`, `OPENAI_API_KEY`, `MCP_MUTATIONS_ENABLED`). They must hold the existing `ENV` mutex and restore previous values, or other tests in the binary could reach a stub or a real provider.

## Skills applied

- none. No organization brand, security, compliance, UX or architecture skill is installed for this repo. `ui-ux-design` does not apply because this is a non-UI intent. The project architecture rule R5 (`docs/architecture/software-architecture.md`, "`domain_mcp` calls `domain_posts` only through `domain_posts::commands`") was applied as a constraint (R9, AC13). The project agent extension (`.dtech-aidlc/agents/dtech-aidlc-designer.md`) only covers UI-facing intents, so it did not apply. It does not conflict with gates or permissions.

## Screen designs

Not applicable. This intent changes only the MCP tool surface (`apps/api/domain_mcp/src/handlers/tools.rs`) and a `domain_posts` command module. There is no admin UI or public-site change (both are out of scope in the intent), so no screen or mockup was produced and there is no mockup conflict to record.
