# Review: Migrate AI translation from domain_posts to domain_mcp; drop OpenAI key — the user's AI platform translates via MCP tools and pushes results back

## PR
https://github.com/doitsu2014/my-cms/pull/80 (branch `feat/migrate-ai-translation-from-domain-posts` into `main`, 9 commits; not merged).

Human review required: yes. The change adds an MCP write path for publicly rendered HTML (security), runs a destructive data migration (drops `translation_jobs` and `embeddings`), and edits deployment configs (docker-swarm, Helm).

Gate waiver (human decision): AC19 (`cargo fmt --check` and `cargo clippy -D warnings` exit 0) is WAIVED. Those failures already exist on `main` in crates this change does not touch, and this change adds no new findings. Cleanup is tracked in follow-up intent `clean-up-pre-existing-cargo-fmt-and-clip`.

Commit added during deploy: `43bc61a` "docs: drop translate_post/get_translation_job from CHANGELOG Added" (CHANGELOG `[Unreleased]` "Added" still listed the removed tools next to the new "Removed" section).

## Findings
- major — `apps/api/domain_posts/src/handlers/post/translate/translation_validator.rs:56-57` — HTML validation is regex-based and has gaps. The handler pattern `\s(on[a-z]+)\s*=` misses handlers not preceded by whitespace (`<p/onclick=...>`, `class="x"onclick=`), and `javascript\s*:` misses entity-encoded `javascript:`. The public site renders stored HTML unsanitized, and `create_post` / `edit_post` already store unsanitized HTML, so this is not a new class of exposure, but it is a new remote write path fed by a third-party AI. Keep `MCP_MUTATIONS_ENABLED=false` until a named human signs `docs/features/mcp-security-review.md`; open a follow-up intent for a real sanitizer at write or render time.
- major — `apps/api/domain_posts/src/migrations/m20261217_000001_drop_ai_translation.rs:17-20` — destructive: permanently deletes translation job history and embeddings (`down` recreates empty tables only). Backups taken before this migration will not restore on an upgraded instance (restore preflight needs a matching migration head). Take a backup before upgrading and a fresh one right after. Documented in spec Risks and CHANGELOG.
- major (human release step) — `deployments/docker-swarm/apps`, `deployments/k8s/charts/my-cms-api` — the deployed `OPENAI_API_KEY` (swarm env, Helm `secretData`) is not revoked by removing it from files. A human must remove and revoke it.
- minor — `apps/api/domain_mcp/src/handlers/tools.rs:438` — missing actor email is logged as an empty string (`unwrap_or_default`); the audit log line then has no actor.
- minor — `apps/api/domain_posts/src/handlers/post/translate/save.rs:52-92` — two concurrent first-time saves for the same language race on the unique `(post_id, language_code)` index; the loser gets a DB error instead of a replace. A retry succeeds.
- minor — `apps/api/domain_mcp/src/handlers/tools.rs` (`app_err`) — returns `AppError::to_string()` to the MCP client, including DB error text. Pre-existing pattern, now also reachable from `save_post_translation`.
- minor — test/verification gaps: AC16 manual round-trip (save via MCP, see it in the running admin) was not executed (needs live Supabase); run it as a pre-release check. `domain_backup` `fs_namespace_lock` tests are flaky and a one-off Docker `PortNotExposed` was seen; both are in a crate this change does not touch.

No blockers. No leftover references to `OPENAI_API_KEY`, `/ai/models`, `translate/background` or `async-openai` outside the removal tests and CHANGELOG. `actor_email` is taken from the authenticated actor, not client input (AC20).

## CI status
pass — https://github.com/doitsu2014/my-cms/pull/80/checks (rust (apps/api) 10m25s, js (apps/web), js (apps/ducth-dev-website), js (packages/editor-prose), CodeQL, GitGuardian all pass; rust job: https://github.com/doitsu2014/my-cms/actions/runs/49991707787/job/154096679827)

## Release decision
ready-with-risks — code, tests and CI are green and AC19 is waived by the human, but release needs the human steps: backup around the destructive migration, revoke `OPENAI_API_KEY`, run the AC16 manual check, and keep `MCP_MUTATIONS_ENABLED=false` until the HTML-validation gap is reviewed.
