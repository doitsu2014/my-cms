# Test report: now the mcp get detail post unavailable to show contetn de tail and translate from mcp, improve to addres it

## Commands run
All from `/Users/ductranhuu/workspaces/doitsu-technology/my-cms` (uncommitted changes on main), Docker running.

- `cd apps/api && cargo test -p domain_mcp -p domain_posts --no-fail-fast` — exit 0 (single run; no testcontainers `PortNotExposed` flake, no rerun needed)
- `cd apps/api && cargo clippy -p domain_mcp -p domain_posts --all-targets -- -D warnings` — exit 0
- `grep -rnE 'domain_posts::' apps/api/domain_mcp/src | grep -v 'domain_posts::commands'` — grep exit 1, no output (AC13)
- `for t in $(cd apps/api && grep -oE 'tool\("[a-z_]+"' domain_mcp/src/handlers/tools.rs | cut -d'"' -f2); do grep -q "$t" docs/features/mcp.md || echo "missing $t"; done` — exit 0, no output (AC16); the loop saw 14 tool names
- `cd apps/api && cargo build --workspace` — exit 0 (`Finished dev profile`)
- `git diff -U0 apps/api/domain_mcp/tests/protocol.rs | grep '^-[^-]'` — no removed lines (existing assertions untouched)

## Results
- Test totals: 94 passed, 0 failed, 2 ignored.
  - `domain_mcp` unit: 8 passed
  - `domain_mcp` `tests/credentials.rs`: 4 passed
  - `domain_mcp` `tests/protocol.rs`: 27 passed
  - `domain_posts` unit: 55 passed, 2 ignored (`api::post::graphql::tests::*`, marked "requires live PostgreSQL testcontainer", pre-existing)
  - doc-tests: 0
- Clippy: clean under `-D warnings`. The only warning is cargo's future-incompat notice for `proc-macro-error2 v2.0.1` (dependency, not our code).
- Workspace build: passes, so the api binary that wires `domain_mcp`/`domain_posts` still compiles.
- Pre-existing `protocol.rs` tests, including `mutating_tools_succeed_when_flag_true_for_writer` and `tools_catalog_omits_image_generation`, pass with no assertion removed. The only edit to an existing test file is the mechanical clippy rewrite in `tests/credentials.rs:38`, with the same predicate.

## Acceptance criteria check
- AC1 — pass — `get_post_returns_translations_and_available_languages` ok.
- AC2 — pass — `get_post_with_language_returns_only_that_translation` ok.
- AC3 — pass — `get_post_with_unknown_language_is_language_not_found` ok.
- AC4 — pass — `get_post_include_content_false_omits_bodies` ok.
- AC5 — pass — `tools_catalog_lists_translation_tools` ok; `tools_catalog_omits_image_generation` ok (unchanged).
- AC6 — pass — `translate_post_completes_with_stubbed_provider` ok (wiremock stub, job reaches `completed`).
- AC7 — pass — `translate_post_failure_marks_job_failed` ok.
- AC8 — pass — `translate_post_rejects_bad_language_unknown_post_and_duplicate` ok.
- AC9 — pass — `get_translation_job_unknown_id_is_not_found_and_ungated` ok.
- AC10 — pass — `translate_post_fail_closed_when_flag_unset_or_false` ok.
- AC11 — pass — `translate_post_denied_without_writer_role` ok.
- AC12 — pass — `translate_post_without_openai_key_is_readable_error` ok.
- AC13 — pass — the grep prints nothing and exits 1.
- AC14 — pass — the combined test run exits 0 (94 passed, 0 failed) and the clippy command exits 0. `mutating_tools_succeed_when_flag_true_for_writer` ok.
- AC15 — pass — `edit_post_keeps_translations` ok. It seeds a `de` translation, calls `edit_post` with mutations on, and asserts exactly 1 translation row remains (`protocol.rs:1095-1107`).
- AC16 — pass — the loop prints nothing. `docs/features/mcp.md` has `## Tools` (line 22) with a table of 14 tools, each marked `read-only` or `mutating`, and a translate-flow paragraph.
- AC17 — not checked — `OPENAI_API_KEY` is not set in this environment, and no local stack with a real provider was started. Not faked. This does not replace AC6, which passed against the stub.

## Gaps
- AC17 (manual, real OpenAI key, local stack, `MCP_MUTATIONS_ENABLED=true`) not run. A human with a key should call `translate_post`, poll `get_translation_job` to `completed`, then read `get_post {id, language}`.
- The default test Postgres has no pgvector, so the vector-store path (embeddings) in `start_translation_job` is untested. Per spec, tests run with the vector store `None`.
- Check-then-insert race in the duplicate-start guard (the spec's `ponytail:` note) has no concurrency test. It is a known and accepted limitation.
- The 15-minute staleness window of the duplicate guard has no test for a stale (older than 15 min) job not blocking a new start. AC8c covers only the fresh case.
- The security-review human action remains open: the reviewer must add `translate_post` to the reviewed scope in `docs/features/mcp-security-review.md` before `MCP_MUTATIONS_ENABLED=true` in any shared environment. This is outside the Test stage.
- Clippy ran with a warm build cache (1.3 s); it replayed cached lints and reported no diagnostics for the two crates.
- Flaky tests: none seen in one run.
