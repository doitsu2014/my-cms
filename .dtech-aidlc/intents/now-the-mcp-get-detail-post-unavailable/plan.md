# Plan: now the mcp get detail post unavailable to show contetn de tail and translate from mcp, improve to addres it

From: intent.md, spec.md (revision fnv1a64:f850061a7e47d152:25055), 2026-12-16. Rewritten 2026-12-16 (repair 1): steps 1-6 are implemented in the working tree (uncommitted, all tests pass); step 7 is replaced because AC14's clippy command fails on 14 errors that pre-exist on HEAD 9f96bf6 (local clippy 0.1.100; CI does not run clippy).

All commands run from `apps/api` with Docker running (testcontainers Postgres; `test_helpers::get_database_connection` runs the `domain_posts` Migrator, so `posts`, `post_translations` and `translation_jobs` exist in the test DB). Commit after each step with the intent id `now-the-mcp-get-detail-post-unavailable` and the step number in the message.

## Steps

Status: steps 1-6 DONE (in the working tree, not yet committed). Step 7 TODO. Before step 7, commit the step 1-6 changes as one commit `now-the-mcp-get-detail-post-unavailable: steps 1-6 (get_post translations, translate_post, get_translation_job, docs)` (they are interleaved in shared files, so per-step commits cannot be reconstructed without risk).

1. **(DONE) Move `initialize_vector_store` into a new `jobs` module (no behaviour change).** (R10)
   - Create `domain_posts/src/handlers/post/translate/jobs.rs`. Move `initialize_vector_store` verbatim from `domain_posts/src/api/post/translate/translate_handler.rs` (lines 44-64) and make it `pub(crate) async fn initialize_vector_store(db: Arc<DatabaseConnection>, openai_api_key: &str) -> Option<Arc<crate::handlers::vector_store::VectorStore>>`.
   - `domain_posts/src/handlers/post/translate/mod.rs`: add `pub mod jobs;`.
   - `domain_posts/src/api/post/translate/translate_handler.rs`: delete the local function, add `use crate::handlers::post::translate::jobs::initialize_vector_store;`. The two REST handlers are otherwise untouched (the REST background route keeps returning `"processing"`).
   - Proof: `cargo build -p domain_posts` and `cargo test -p domain_posts` pass.

2. **(DONE) Add `start_translation_job` and `get_translation_job` and export them through `commands`.** (R5, R6, R8, R9)
   - In `jobs.rs` add, with `use crate::handlers::post::translate::{PostTranslateHandler, PostTranslateHandlerTrait, TranslatePostRequest};` (the trait import is required to call `handle_translate_post_background`):
     - `pub async fn start_translation_job(db: Arc<DatabaseConnection>, post_id: Uuid, language: String) -> Result<Uuid, AppError>`, in this order:
       1. `std::env::var("OPENAI_API_KEY")` else `Err(AppError::OpenAIError("OPENAI_API_KEY environment variable not set".into()))`. Nothing written.
       2. `posts::Entity::find_by_id(post_id).one(db.as_ref())`; `None` gives `Err(AppError::NotFound)`.
       3. `translation_jobs::Entity::find()` filtered on `PostId == post_id`, `TargetLanguage == language`, `Status IS IN ("pending","processing")`, `UpdatedAt > Utc::now() - Duration::minutes(15)`; if a row exists, `Err(AppError::Conflict(format!("translation job {} is already {} for {}", job.id, job.status, language)))`. Add the `// ponytail:` comment from the spec (check-then-insert not atomic; unique index on `post_translations` makes a racing second job end `failed`; add a partial unique index if it matters).
       4. `PostTranslateHandler { db: db.clone(), vector_store: initialize_vector_store(db.clone(), &key).await }.handle_translate_post_background(TranslatePostRequest::new(post_id, language), key).await` returns the job id (model default `gpt-4o-mini`, `force_retranslate` false: the request defaults).
     - `pub async fn get_translation_job(db: &DatabaseConnection, job_id: Uuid) -> Result<translation_jobs::Model, AppError>`: `find_by_id`, `None` maps to `AppError::NotFound`, DB error to `AppError::Db`.
   - `domain_posts/src/commands.rs`: add
     `pub use crate::handlers::post::translate::jobs::{get_translation_job, start_translation_job};`
     `pub use crate::entities::translation_jobs::Model as TranslationJob;`
   - Proof: `cargo build -p domain_posts`; behaviour is proven through MCP in steps 4-5 (AC6-AC12).

3. **(DONE) `get_post` response shaping (`post_view`) and new catalog entries.** (R1, R2, R3, R4) Test first: write AC1-AC5 and AC15 tests in `domain_mcp/tests/protocol.rs`, see them fail, then change `domain_mcp/src/handlers/tools.rs`:
   - `catalog()`: replace the `get_post` entry with the spec description ("Read one post by id: full content, tags, category, publish state, every translation and availableLanguages. Pass language to get only that translation (no source body); pass includeContent=false to omit content bodies.") and schema `id` (required), `language` (`{"type":"string"}`), `includeContent` (`{"type":"boolean","default":true}`). Add `translate_post` (`id` uuid, `language` string with `pattern` `^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$`, both required) and `get_translation_job` (`jobId` uuid, required) with the spec descriptions. Total tools: 14.
   - New pure `fn post_view(mut post: Value, args: &Value) -> Result<Value, Value>`:
     - `availableLanguages` = sorted `post["translations"][*]["languageCode"]` strings; insert into the root.
     - If `args["language"]` is a string: find the translation with `languageCode.eq_ignore_ascii_case(lang)`. None: `Err(err("LANGUAGE_NOT_FOUND", &format!("no '{lang}' translation; available: {list}")))` where `list` is the joined codes or `none`. Found: remove root `content`, `previewContent`, `translations`; insert `translation` = `{languageCode, title, slug, previewContent, content}` copied from that entry.
     - If `args["includeContent"] == false`: remove `content` from the root, from every `translations[i]`, and from `translation`.
   - `call()` dispatch: `"get_post" => match current_post(ctx, &args).await.and_then(|p| post_view(p, &args)) { Ok(v) => ok(&v.to_string()), Err(e) => e }`. `current_post` and `overlay()` are unchanged, so `edit_post`/`publish_post` never see `availableLanguages`.
   - Proof: AC1-AC5, AC15 tests pass (`cargo test -p domain_mcp get_post` / `tools_catalog` / `edit_post_keeps_translations`).

4. **(DONE) `translate_post` and `get_translation_job` tools plus the gate.** (R5, R6, R7, R8, R9) Test first: write AC8-AC12 tests (no OpenAI traffic needed), see them fail, then in `tools.rs`:
   - Extend the existing `use domain_posts::commands::{...}` with `get_translation_job, start_translation_job` (only `commands`, R9).
   - Gate: `let mutating = !matches!(name, "list_posts" | "get_post" | "list_categories" | "get_translation_job");` `translate_post` stays behind `allow_mutations`.
   - `fn valid_language(s: &str) -> bool`: hand-written check equal to the schema pattern (split on `-`; first part 2-3 ASCII letters; each further part 2-8 ASCII alphanumerics). No `regex` dependency.
   - `async fn translate_post(ctx, args) -> Value`: `arg_id(&args)?`-style early return; `language` string passing `valid_language` else `err("VALIDATION", "language (e.g. de, vi, pt-BR) required")`; then `start_translation_job(ctx.conn.clone(), id, language.to_string()).await` mapped to `ok(&json!({"jobId": job_id, "status": "pending"}).to_string())` or `app_err(e)`.
   - `async fn get_translation_job_tool(ctx, args) -> Value`: parse `args["jobId"]` as uuid else `err("VALIDATION", "jobId (uuid) required")`; `get_translation_job(ctx.conn.as_ref(), id).await`; serialize the model (camelCase serde), move `id` to `jobId`, return `ok(&v.to_string())`; `Err(e)` gives `app_err(e)`.
   - Dispatch arms `"translate_post"` and `"get_translation_job"` in `call()`.
   - Proof: AC8-AC12 tests pass; AC13 grep prints nothing.

5. **(DONE) Background-job tests against a stubbed OpenAI.** (R5, R6) Add AC6 and AC7 tests in `protocol.rs` (the code from steps 2 and 4 should already satisfy them; fix code if not, within the spec):
   - Under the `ENV` lock, start a `wiremock::MockServer`, save previous `OPENAI_BASE_URL`/`OPENAI_API_KEY`, set `OPENAI_BASE_URL=<mock.uri()>/v1`, `OPENAI_API_KEY=test-key`, restore both (and the mutations flag) at the end.
   - Success stub: `POST /v1/chat/completions` returns 200 with a minimal chat completion (`id`, `object: "chat.completion"`, `created`, `model`, `choices[0] = {index:0, message:{role:"assistant", content:"Hallo"}, finish_reason:"stop"}`, `usage`). Failure stub: same path, 400 `{"error":{"message":"stub failure","type":"invalid_request_error"}}`.
   - Seed a post with plain-text title/preview/content (no `<p>`) via `create_post` or `domain_posts::entities`. Helper `poll_job(app, token, job_id)` calls `get_translation_job` every 100 ms up to 10 s, asserting each status is in the four-value set.
   - Proof: AC6, AC7 pass.

6. **(DONE) Docs.** (R11)
   - `docs/features/mcp.md`: new `## Tools` section: table of all 14 tools (name, read-only or mutating, purpose), the `get_post` arguments (`language`, `includeContent`, `availableLanguages`), and the translate flow (`translate_post` start, poll `get_translation_job`, re-read `get_post` with `language`). Note that `translate_post` is outside the current security review scope (see that file; not edited).
   - `docs/features/ai-translation.md`: one paragraph under "Author workflow": MCP clients can start a background translation (`translate_post`, default model, no re-translate) and poll it (`get_translation_job`).
   - `CHANGELOG.md` `[Unreleased]`: one line under an `### Added` heading.
   - Not edited: `docs/features/mcp-security-review.md`, `MCP_MUTATIONS_ENABLED` defaults/config.
   - Proof: AC16 command prints nothing.

7. **(TODO) Clippy clean under `-D warnings`, then full regression.** (R10, AC14) Behaviour-preserving, mechanical fixes only: no logic change, no blanket `#[allow]`. If a lint fix would change behaviour, use a targeted `#[allow(clippy::<lint>)]` on that item with a one-line `// reason:` comment instead (none expected; every fix below is behaviour-identical). Full list, found with `cargo clippy -p domain_mcp -p domain_posts --all-targets` (without `-D`, so both crates are linted in one run):
   - 7a `domain_posts` (14, all pre-existing on HEAD):
     - `src/migrations_cli.rs:19`: drop unused imports `ActiveModelTrait`, `ConnectionTrait` from the `use` list.
     - `src/domain/response.rs:21` (`ApiResponseWith<TData>`) and `:61` (`ApiResponseError`): add `Debug` to the existing `#[derive(Serialize)]` (derive adds `TData: Debug` only on the Debug impl; `ErrorCode` already derives `Debug`).
     - `src/migrations/mod.rs:20` (`pub struct Migrator;`): add `#[derive(Debug)]`.
     - `src/handlers/category/modify/modify_handler.rs:143` and `src/handlers/post/modify/modify_handler.rs:133`: `match modified_result.rows_affected == 0 { true => return Err(..), false => () }` becomes `if modified_result.rows_affected == 0 { return Err(AppError::Logical("Row version is not matched".to_string())); }`.
     - `src/handlers/post/modify/modify_handler.rs:144`: `.filter(|t| t.id.is_some()).map(|t| t.id.unwrap())` becomes `.filter_map(|t| t.id)` (`Uuid` is `Copy`).
     - `src/handlers/category/read/category_read_handler.rs:186`: `if category_type.is_some() { ... category_type.unwrap().as_enum() ... }` becomes `if let Some(category_type) = category_type { ... category_type.as_enum() ... }`.
     - `src/handlers/post/translate/translate_handler.rs:767,774`: `.map_err(|e| AppError::Db(e))` becomes `.map_err(AppError::Db)`.
     - `src/handlers/vector_store/vector_store_pg.rs:180,181,183`: drop `.to_string()` on `id`, `post_id`, `translation_id` inside the `format!` args (`Uuid`'s `Display` is the same hyphenated text).
   - 7b `domain_mcp` (2, surface once `domain_posts` compiles under `-D`):
     - `src/handlers/tools.rs:128` (`list_posts`, pre-existing on HEAD line 124): `posts.sort_by(|a, b| b.created_at.cmp(&a.created_at))` becomes `posts.sort_by_key(|p| std::cmp::Reverse(p.created_at))` (`DateTimeWithTimeZone` is `Copy`; both sorts are stable, newest first, so order is identical).
     - `tests/credentials.rs:38`: `assert!(hours >= CREDENTIAL_TTL_HOURS - 1 && hours <= CREDENTIAL_TTL_HOURS)` becomes `assert!((CREDENTIAL_TTL_HOURS - 1..=CREDENTIAL_TTL_HOURS).contains(&hours))` (same predicate; test assertion semantics unchanged).
   - 7c Re-run `cargo clippy -p domain_mcp -p domain_posts --all-targets -- -D warnings`. If any warning not listed above appears, fix it the same mechanical way (or targeted `#[allow]` with reason) and add it to this step and to Files touched in the same commit.
   - Proof: clippy command exits 0 with no warnings; `cargo test -p domain_mcp -p domain_posts` passes (Docker running), existing assertions unmodified. Commit 7a and 7b as one commit `now-the-mcp-get-detail-post-unavailable: step 7 clippy -D warnings clean (mechanical)`.

Parallelism (historical for 1-6): steps 1-2 (`domain_posts`) and step 3 (`domain_mcp` `get_post`/catalog, uses no new command) are independent and can run in separate worktrees; step 4 needs step 2; step 5 needs step 4; step 6 can run any time after the tool names are fixed (now). Serial execution is fine; the change is small, and steps 3 and 4 both edit `tools.rs`, so merge cost would exceed the gain. Step 7 is one serial pass (7a must compile before 7b's lints are reported under `-D`); the edits are a few lines each, so no worktrees.

## Files touched

- `apps/api/domain_posts/src/handlers/post/translate/jobs.rs` (new): moved `initialize_vector_store`, `start_translation_job`, `get_translation_job`.
- `apps/api/domain_posts/src/handlers/post/translate/mod.rs`: `pub mod jobs;`.
- `apps/api/domain_posts/src/api/post/translate/translate_handler.rs`: drop local `initialize_vector_store`, import the moved one.
- `apps/api/domain_posts/src/commands.rs`: export the two functions and `TranslationJob`.
- `apps/api/domain_mcp/src/handlers/tools.rs`: catalog entries, gate allowlist, `post_view`, `valid_language`, two new tool functions and dispatch arms.
- `apps/api/domain_mcp/tests/protocol.rs`: tests for AC1-AC12, AC15 and helpers (seed translations, count jobs, OpenAI env save/restore, job polling).
- `docs/features/mcp.md`: `## Tools` table.
- `docs/features/ai-translation.md`: MCP paragraph.
- `CHANGELOG.md`: one `[Unreleased]` line.
- Step 7 (clippy, mechanical, behaviour-preserving):
  - `apps/api/domain_posts/src/migrations_cli.rs`: unused imports.
  - `apps/api/domain_posts/src/domain/response.rs`: derive `Debug` on two structs.
  - `apps/api/domain_posts/src/migrations/mod.rs`: derive `Debug` on `Migrator`.
  - `apps/api/domain_posts/src/handlers/category/modify/modify_handler.rs`: `match` on bool to `if`.
  - `apps/api/domain_posts/src/handlers/post/modify/modify_handler.rs`: `match` on bool to `if`; `filter_map`.
  - `apps/api/domain_posts/src/handlers/category/read/category_read_handler.rs`: `if let Some`.
  - `apps/api/domain_posts/src/handlers/post/translate/translate_handler.rs`: `map_err(AppError::Db)`.
  - `apps/api/domain_posts/src/handlers/vector_store/vector_store_pg.rs`: drop `to_string` in `format!` args.
  - `apps/api/domain_mcp/src/handlers/tools.rs`: `sort_by_key` with `Reverse` in `list_posts`.
  - `apps/api/domain_mcp/tests/credentials.rs`: `RangeInclusive::contains` in one assertion.

## Risks

- **What could break.**
  - REST translate routes, if the move in step 1 changes behaviour. Mitigation: verbatim move, compile plus `domain_posts` suite.
  - `edit_post`/`publish_post`, if `availableLanguages` or the reshaped view reached `overlay()`. Mitigation: `post_view` runs only in the `get_post` arm; `current_post` is untouched; AC15 and the existing `mutating_tools_succeed_when_flag_true_for_writer` guard this.
  - Other tests in the `protocol.rs` binary, if `OPENAI_*` or `MCP_MUTATIONS_ENABLED` leak. Mitigation: every new test holds `ENV` and restores previous values.
  - The security posture: a new mutating capability that sends post content to OpenAI (spec Risk, critical). Kept behind the deny-by-default flag and the writer/admin role check. The human reviewer must add `translate_post` to the security review scope before the flag is enabled in a shared environment. Build does not edit the review pack or the flag.
  - Step 7 touches code outside the feature (category/post modify, category read, REST translate job status update, vector store, migrations, `list_posts`, a credentials test). Every edit is a lint-suggested rewrite with identical semantics; the full `domain_posts` and `domain_mcp` suites (which cover modify row-version conflicts, translation, migrations and `list_posts` ordering) must pass unchanged. The `response.rs`/`Migrator` `Debug` derives add an impl only; nothing prints them. The `credentials.rs` change rewrites an assertion expression but not its predicate (AC14 forbids changing pre-existing assertions' meaning, not their form; flag to the reviewer).
  - Spec scope: AC14 itself requires the clippy command to pass, so fixing pre-existing lints is inside the spec, not widening it. No behaviour, API or schema change.
- **Riskiest step: 5 (stubbed background job), now done and passing.** Of the remaining work, step 7's riskiest edits are the two `modify_handler.rs` row-version checks (an early `return Err` inside a transaction closure; the `if` form must keep the same `return`) and `sort_by_key` (must stay descending: `Reverse`). It depends on `async-openai` 0.43 honouring `OPENAI_BASE_URL` through `OpenAIConfig::new()`, on the minimal chat-completion JSON deserializing, on the validator accepting `"Hallo"` for plain-text input, and on a spawned task finishing inside a `oneshot` test runtime. If the base-URL assumption is false, stop and report (the spec's test design would be wrong), rather than adding a config hook to the translation engine. Secondary: the 15-minute staleness filter on `DateTimeWithTimeZone` (compare with `Utc::now() - chrono::Duration::minutes(15)` converted with `.into()`), covered by AC8c.
- **Status wording.** MCP returns `"pending"` (the row's real initial status); the REST background route returns `"processing"`. Left as is; REST is out of scope.
- **Rejected options.**
  - Calling `PostTranslateHandler` directly from `domain_mcp`: breaks the R5 rule (only `commands`) and duplicates the env/vector-store set-up.
  - Adding the duplicate-job check inside `handle_translate_post_background`: would change REST behaviour (R10).
  - A `regex` dependency for language validation: a few lines of `char` checks suffice; no new dependency.
  - Changing `current_post` to add `availableLanguages`: would leak the field into `overlay()` and the modify request.
  - A DB partial unique index for duplicate jobs: needs a migration; the spec accepts the non-atomic check (`ponytail:` comment).
  - Exposing model choice or `forceRetranslate`, the sync route, or client-written translations: out of scope per spec decisions Q1, Q4, A2.
  - Step 7: a crate-level `#![allow(clippy::...)]` or `-A` flags to make AC14 pass: hides real lints and is not what AC14 asks. Pinning an older clippy toolchain: CI does not run clippy, so pinning only to dodge lints adds config for no gain. Fixing only lints "introduced by this change" (the old step 7): leaves AC14 failing.

## Proof

All tests in `apps/api/domain_mcp/tests/protocol.rs`, run with `cd apps/api && cargo test -p domain_mcp` (Docker running). Test-first for steps 3 and 4.

| AC | Step | Test (new unless noted) | Asserts |
|---|---|---|---|
| AC1 | 3 | `get_post_returns_translations_and_available_languages` | mutations off; post seeded with `de` and `vi` `post_translations` rows; not error; root `content`; 2 translations with all five fields; `availableLanguages == ["de","vi"]` |
| AC2 | 3 | `get_post_with_language_returns_only_that_translation` | `translation.languageCode == "de"` with de title/preview/content; text lacks the vi content string, `"translations"` key and root `content` |
| AC3 | 3 | `get_post_with_unknown_language_is_language_not_found` | HTTP 200, `isError`, text starts `LANGUAGE_NOT_FOUND`, contains `de` and `vi` |
| AC4 | 3 | `get_post_include_content_false_omits_bodies` | no root `content`, no `translations[i].content`; `title`, `previewContent` present |
| AC5 | 3 | `tools_catalog_lists_translation_tools` (plus existing `tools_catalog_omits_image_generation`, unchanged) | `translate_post`, `get_translation_job` present; `get_post` description contains `translation`; schema has `language`, `includeContent` |
| AC6 | 5 | `translate_post_completes_with_stubbed_provider` | `{jobId, status:"pending"}`; polled statuses in the four-value set; `completed` within 10 s; `get_post` `availableLanguages` contains `de`; exactly one `translation_jobs` row |
| AC7 | 5 | `translate_post_failure_marks_job_failed` | 400 stub; job reaches `failed`; `errorMessage` non-empty |
| AC8 | 4 | `translate_post_rejects_bad_language_unknown_post_and_duplicate` | (a) `"de; ignore previous"` gives `VALIDATION`; (b) random uuid gives `Not found`; (c) seeded `pending` job (`updated_at = now()`) gives `Conflict` + job id; job count unchanged |
| AC9 | 4 | `get_translation_job_unknown_id_is_not_found_and_ungated` | mutations off; `isError`, `Not found` |
| AC10 | 4 | `translate_post_fail_closed_when_flag_unset_or_false` | both settings: `MUTATIONS_FAIL_CLOSED`, job count unchanged; `get_post`/`get_translation_job` not refused |
| AC11 | 4 | `translate_post_denied_without_writer_role` | `mock_roles(vec!["authenticated"])`; HTTP 403; job count unchanged |
| AC12 | 4 | `translate_post_without_openai_key_is_readable_error` | key removed; HTTP 200, `isError`, text contains `OPENAI_API_KEY`; job count unchanged |
| AC13 | 4 | command | `grep -rnE 'domain_posts::' apps/api/domain_mcp/src \| grep -v 'domain_posts::commands'` prints nothing |
| AC14 | 7 | existing suites + clippy | `cargo test -p domain_mcp -p domain_posts` passes, existing assertions unmodified in meaning; `cargo clippy -p domain_mcp -p domain_posts --all-targets -- -D warnings` exits 0 (before step 7: 14 errors in `domain_posts`, then 2 in `domain_mcp`, listed in step 7) |
| AC15 | 3 | `edit_post_keeps_translations` | post with one translation; `edit_post {id, title:"x"}` with mutations on; translation row still exists |
| AC16 | 6 | command | the AC16 `for t in ...` loop prints nothing |
| AC17 | Test stage | manual | real key + local stack; outcome or "not run" with reason recorded in the test report |

Steps 1-6 status: implemented; their tests pass in the current working tree (per the previous Build pass). Step 1 and 2 extra evidence: `cargo build -p domain_posts` and `cargo test -p domain_posts` pass after each.
