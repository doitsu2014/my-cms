# Test report: Migrate AI translation from domain_posts to domain_mcp; drop OpenAI key — the user's AI platform translates via MCP tools and pushes results back

HEAD a28f69a on feat/migrate-ai-translation-from-domain-posts (implementation ed1ed60..a28f69a). Working tree unchanged by testing (only `.dtech-aidlc/intents/` untracked). Scratch copy of base ed1ed60 extracted with `git archive` outside the repo for the fmt/clippy comparison.

## Commands run

API (`cd apps/api`):
- `cargo fmt --check` — exit 1 (18 files, 90 hunks; identical to base ed1ed60, see AC19)
- `cargo clippy --workspace --all-targets -- -D warnings` — exit 101 (13 findings in `domain_media` / `domain_user`; identical to base ed1ed60, see AC19)
- `cargo clippy --workspace --all-targets -- -D warnings --cap-lints warn` — exit 0 at HEAD; same command in the base scratch copy (with `deployments/`, `README.md`, `docs/` extracted for `include_str!`) — exit 0; warning locations and summaries identical
- `cargo test --workspace` — exit 101 on first run (flaky `domain_backup` lock test, see Results)
- `cargo test --workspace --no-fail-fast` — exit 101 (a different flaky `domain_backup` lock test failed), then exit 0, exit 0 on two consecutive reruns
- `cargo test -p domain_backup --lib` x5 — 4 ok, 1 failed (flake); `... --lib fs_namespace_lock` x3 — 3 ok
- `cargo test -p gateway migration_tests -- --ignored` (Docker available, `docker info` exit 0) — exit 0, 4 passed
- `cargo test -p domain_posts validate_config_required_env_list` — exit 0
- `cargo test -p gateway required_env_is_declared_in_deployment_files` — exit 0
- `cargo test -p domain_posts removed_ai_routes_are_not_routed` — exit 0
- `cargo test -p gateway removed_ai_routes_answer_like_unknown_paths` — exit 0
- `cargo test -p domain_posts validate_html_structure` — exit 0 (12 tests)
- `cargo test -p domain_mcp --test protocol` — exit 0 (28 tests)
- `cargo tree -p domain_posts -e normal | grep -c async-openai` — prints 0
- `helm template deployments/k8s/charts/my-cms-api | grep -c OPENAI` — prints 0

Web (`cd apps/web`):
- `pnpm lint` — exit 0 (0 errors, 4 warnings, all in generated `coverage/lcov-report/*.js`)
- `pnpm typecheck` — exit 0
- `pnpm test` — exit 0
- `pnpm exec vitest run src/app/admin/blogs/blog-form.test.tsx --reporter=verbose` — exit 0

Greps (repo root):
- `grep -rni OPENAI_API_KEY apps/ deployments/ --exclude-dir=target --exclude-dir=node_modules --exclude-dir=coverage` — exit 1, no output
- `grep -rliE "openai|vector_store|translation_jobs" apps/api/domain_posts/src apps/api/domain_mcp/src` — exit 0, lists only the two migration files
- `test ! -e apps/api/domain_posts/src/api/post/translate && test ! -e apps/api/domain_posts/src/api/ai` — exit 0; `grep -rnE "api_translate_post|api_get_openai_models|job_handler" apps/api/domain_posts/src` — exit 1, no output
- `grep -rn --exclude='*.test.tsx' --exclude='*.test.ts' "AI Translate\|Re-translate\|/ai/models\|translate/background\|ai-model" apps/web/src` — exit 1, no output; `test -e apps/web/src/domains/ai-model.ts` — exit 1
- `grep -rni "openai\|translate_post\|get_translation_job\|/translate/background\|/ai/models" docs/features/ai-translation.md docs/features/mcp.md docs/architecture/software-architecture.md docs/README.md README.md` — exit 1, no output
- `grep -c '"actor_email"' apps/api/domain_mcp/src/handlers/tools.rs` — prints 0; `grep -nE "info!.*(content|title)" .../translate/save.rs` — exit 1, no output

## Results

- API workspace `cargo test --workspace --no-fail-fast`: green on two consecutive full runs, 669 passed, 0 failed, 236 ignored (ignored = opt-in Docker/real-restore suites; the Docker migration suite was run separately, see below). `domain_mcp` protocol 28/28, `domain_posts` lib 56 passed (+2 ignored), gateway bin 43 passed (+6 ignored), `mcp_mutations_fail_closed` 5/5.
- Docker migration suite: 4 passed, 0 failed (`drop_ai_translation_keeps_post_translations`, `drop_ai_translation_succeeds_without_pgvector`, `posts_and_seo_migrations_apply_on_fresh_database_and_second_boot`, `database_with_only_posts_applied_upgrades_cleanly`).
- FLAKY (pre-existing, unrelated crate): `domain_backup` `infra::tests::fs_namespace_lock::*` (child-process lock probes). Observed failing once as `lock_held_by_parent_refuses_a_second_process` ("child must acquire a released lock"), once as `second_holder_is_refused_and_drop_releases_the_lock`, once in 5 isolated `--lib` runs; passes in the other runs and 3/3 when the module is run alone. `apps/api/domain_backup` has no diff in ed1ed60..HEAD. No Docker `PortNotExposed` was observed in this run.
- Web: 47 test files, 333 tests passed; typecheck clean; eslint 0 errors (4 warnings only in generated, untracked `coverage/lcov-report`).
- Build: no separate build command in the spec. `cargo clippy ... --cap-lints warn` and `cargo test` compile every workspace crate and target at HEAD; `tsc --noEmit` passes.

## Acceptance criteria check

- AC1 — pass — `cargo test -p domain_posts validate_config_required_env_list` exit 0 (`service::tests::validate_config_required_env_list ... ok`); test body asserts the exact 3-entry list and `validate_config().is_ok()`; no `openai` token in the test body (grep -ci = 0).
- AC2 — pass — OPENAI_API_KEY grep over apps/ and deployments/ exit 1, no output.
- AC3 — pass — `required_env_is_declared_in_deployment_files` ok; `helm template ... | grep -c OPENAI` prints 0.
- AC4 — pass — `cargo tree ... | grep -c async-openai` prints 0; grep lists only `m20260126_040610_release_300.rs` and `m20261217_000001_drop_ai_translation.rs`.
- AC5 — pass — (a) both paths absent (exit 0), handler-name grep empty; (b) `api::tests::removed_ai_routes_are_not_routed` ok; (c) `tests::removed_ai_routes_answer_like_unknown_paths` ok.
- AC6 — pass — `tools_catalog_lists_translation_tools` ok; source asserts `tools.len() == 13`, `translate_post` / `get_translation_job` absent, `save_post_translation` present. (UNKNOWN_TOOL for `translate_post` asserted per the spec test name; not re-read line by line.)
- AC7 — pass — `save_post_translation_creates_and_is_public` ok (protocol 28/28).
- AC8 — pass — `save_post_translation_replaces_existing_language` and `save_post_translation_case_duplicates_updates_first_by_id` ok.
- AC9 — pass — `save_post_translation_rejects_low_paragraph_coverage` ok.
- AC10 — pass — 12 `validate_html_structure_*` unit tests ok (script, no tags, onclick, javascript:, carried-over handlers, over-count, new handler name, case-insensitivity for `ONCLICK=` and `JavaScript:`); `save_post_translation_rejects_new_tags_and_handlers` ok.
- AC11 — pass — `save_post_translation_invalid_args_write_nothing` ok.
- AC12 — pass — `save_post_translation_fail_closed_when_flag_unset_or_false` and `save_post_translation_denied_without_writer_role` ok.
- AC13 — pass — Docker suite: `migration_tests::drop_ai_translation_keeps_post_translations ... ok` (4/4 passed, exit 0).
- AC14 — pass — Docker suite: `migration_tests::drop_ai_translation_succeeds_without_pgvector ... ok`.
- AC15 — pass — web grep exit 1 with no output; `test -e apps/web/src/domains/ai-model.ts` exit 1.
- AC16 — pass (automated part); not checked (manual save round-trip) — `blog-form.test.tsx` "offers manual translation editing without AI translate controls" passes: asserts the `Add Language` button present, `AI Translate` and `Re-translate` buttons absent, no request to `/ai/models` or `/translate/background`. The manual round-trip (add tab, pick language, fill, save, reload) in the running admin was NOT run: the admin needs a live Supabase auth session, JWT secret and Postgres/Storage, which could not be set up safely and locally here.
- AC17 — pass — doc grep exit 1 with no output; `docs/features/mcp.md` lines 40 and 59 list `save_post_translation` with required `id, language, title, content` and optional `previewContent`.
- AC18 — pass — `git diff ed1ed60..HEAD -- docs/features/mcp-security-review.md` is +2 lines only (hunks at line 9 in Scope and line 41, the Translation write threat row naming the on*=/javascript: by-count rule and the AC7-AC12 tests); the Sign-off block (line 43 on) has no diff.
- AC19 — fail (literal), no new findings — `cargo fmt --check` exit 1, `cargo clippy --workspace --all-targets -- -D warnings` exit 101. Both fail identically at base ed1ed60 (scratch `git archive` copy): fmt reports the same 18 files / 90 hunks (diff of the outputs, line numbers normalised, differs only by one removed context line `("OPENAI_API_KEY", "sk-test-not-used".into()),` in `gateway/tests/mcp_mutations_fail_closed.rs`, which this change deleted); clippy fails on the same 13 findings in `domain_media` (11: `missing_debug_implementations`, `double_ended_iterator_last`, `result_large_err`) and `domain_user` (2), so it never reaches `domain_posts`, `domain_mcp` or `gateway`. To lint the changed crates anyway, `--cap-lints warn` was used at base and HEAD: both exit 0 with identical finding locations and summaries, so no clippy finding was introduced. Correction to the brief: two fmt-flagged files are touched by this change (`gateway/src/main.rs`, `gateway/tests/mcp_mutations_fail_closed.rs`), but their flagged hunks are the same as at base, i.e. none is in new code. `cargo test --workspace` passes (flaky, see Results); `pnpm lint`, `pnpm typecheck`, `pnpm test` all exit 0.
- AC20 — pass — `"actor_email"` count in `tools.rs` is 0 (and `actor_email` appears nowhere in `domain_mcp/src`); `mutate_save_translation` passes `actor.email.clone().unwrap_or_default()` to `save_post_translation` (server-side actor, matches the intent of the criterion; `unwrap_or_default` because the actor email is optional); `info!.*(content|title)` grep on `save.rs` prints nothing.

## Gaps

- AC16 manual save round-trip in the running admin: not checked (no safe local Supabase/auth/DB stack set up). The backend half is covered by protocol tests (AC7, AC8) and the UI half by the blog-form test; the existing translation save path in the web form was otherwise not exercised end to end.
- AC19 literal fail: `cargo fmt --check` and `cargo clippy ... -D warnings` fail at base too, in `domain_backup`, `domain_auth`, `gateway` formatting and `domain_media` / `domain_user` lints; fixing them is out of scope for this change but blocks a literal AC19 pass. Because clippy stops at `domain_media`, `domain_posts` / `domain_mcp` / `gateway` are only checked via `--cap-lints warn` (one pre-existing `gateway/src/migrate_cli.rs:163` finding at both base and HEAD).
- Flaky: `domain_backup` `fs_namespace_lock` tests (child-process probes) intermittently fail in `cargo test --workspace`; the crate is untouched by this change. The Docker `PortNotExposed` flake seen previously did not recur.
- AC6: UNKNOWN_TOOL assertion for `tools/call translate_post` was verified by the test passing, not by reading every assertion line.
- AC16/AC20 reviews are against the diff and test source only; no screenshots or logs from a running app.
