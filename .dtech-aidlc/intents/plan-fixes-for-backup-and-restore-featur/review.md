# Review: Plan fixes for backup and restore feature problems

## PR
No PR exists; per instruction, none was created or updated. Human review required: yes — the intent concerns Docker Swarm/local infrastructure and the spec requires human verification before any destructive restore. No push or deployment was performed.

## Findings
- major — `apps/web/eslint.config.mjs:15` — The ESLint compatibility adjustment does not satisfy the required lint gate: `pnpm lint` still exits 1 with 41 errors and 6 warnings. Resolve the remaining lint errors or record the specific blocker and decision before release.
- major — `test-report.md:25` — End-to-end backup/download/upload/preflight and restore acceptance remains unverified because there is no positively identified disposable target, isolation proof, or human approval. Do not perform restore until the spec's safety prerequisites are documented and reviewed.
- major — `test-report.md:29` — Keyboard-only workflow and all ten required viewport/state combinations remain unverified; the report explicitly records no authenticated enabled workflow or screenshots.
- minor — `apps/api/domain_backup/src/package/zip_safety.rs:302` — The Windows ZIP fixture correction is a targeted test-only change and the focused test plus full `domain_backup` suite passed, but 226 suite tests are ignored, including Docker/PostgreSQL-dependent coverage; retain that verification limitation.

## CI status
pending — unavailable: no PR exists, so there is no PR CI result or CI link. Local results are recorded in `.dtech-aidlc/intents/plan-fixes-for-backup-and-restore-featur/test-report.md` (web tests/build pass, lint fails; `domain_backup` rerun passes with 226 ignored).

## Release decision
not-ready — web lint fails and required safe end-to-end, keyboard, and responsive verification is incomplete; no PR/CI exists and no deployment was performed.
