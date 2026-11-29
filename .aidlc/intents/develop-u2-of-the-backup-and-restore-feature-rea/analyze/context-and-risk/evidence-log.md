# Evidence log

**Status:** Draft — U2 Analyze / context-and-risk.

**Repository revision inspected:** `00c6696f9bda1729dea55776371719aaaf60e035` on `feature/develop-u2-of-the-backup-and-restore-feature-rea`.

**Handling boundary:** No `.env` secret value was read or recorded. No database connection or export API call was made; no production/deployed environment was inspected; no external research was performed. Commands run were read-only inspection and public, non-destructive build/test checks. Test fixtures use the repository suite; no real data was exported.

## Registered sources consulted

| Source id | Path | Material used | Provenance |
|---|---|---|---|
| request | `.aidlc/intents/develop-u2-of-the-backup-and-restore-feature-rea/intent.md` | U2 real-data backup request, building on U1 | User-provided |
| feature-backup-restore | `docs/features/backup-restore.md` §§1–8, 9–14 | Target: PostgreSQL, GoTrue/Auth, Storage objects/metadata and package-integrity metadata; completeness/fail-closed rule; ZIP safety; no point-in-time claim without proven consistency; open BA questions, release conditions, U1 boundary/open questions | Observed requirement; exact content read |
| problem-framing | `.aidlc/intents/develop-u2-of-the-backup-and-restore-feature-rea/analyze/problem-framing/` (five artifacts) | Backup-only U2; self-hosted Supabase only; all three components mandatory; restore execution excluded; acceptance criteria and unresolved feasibility/policy items | User-provided decisions plus prior analysis draft |
| U1 knowledge | `.aidlc/knowledge/use-dtech-aidlc-to-develop-the-backup-and-restor.md` | U1 delivered boundary, commits, actual U1 verification and explicit residuals/follow-ups | Observed U1 record |
| codebase map | `.aidlc/knowledge/_codebase-map.md` | System structure, data ownership, existing test/build notes, gaps | Observed map; stale Tests entry corrected for current tooling/U1 baseline only (see correction below) |
| project | `PROJECT.md` | Rust/API/web architecture, source-of-truth and local commands, Compose environment and known CI limitations | Observed; current tree |
| architecture | `docs/architecture/software-architecture.md` | Modular-monolith ownership, gateway composition, database/Auth/Storage boundaries, backup mount and lifecycle from U1 | Observed |
| delivery-conventions | `docs/development/agent-team.md` | Test-after and one-writer conventions; stale harness/path wording compared with PROJECT.md | Observed; applicable delivery rules retained |
| README | `README.md` | U1 `BACKUP_*` configuration, off-by-default and loopback behavior, owner-approved fixed bounds, unconditional backup migrations and CLI rollback limit | Observed |
| local-stack-runbook | `deployments/docker-swarm/README.md` | Three local Compose stacks, shared network, reset/rebuild and local endpoint topology | Observed |
| source: backup domain | `apps/api/domain_backup/src/` (capture ports, fixture adapter, lifecycle, migrations and service) | Existing U1 `CaptureAdapter` writes a synthetic fixture; its ports name database/Auth/Storage components; no real export adapter or bulk capture path exists in the inspected relevant files | Observed at the inspected file scope; targeted search for `pg_dump`, `PGPASSWORD`, GoTrue admin path and Storage object path found no real capture path in `domain_backup` |
| source: GoTrue adapter | `apps/api/domain_user/src/handlers/supabase_admin_client.rs` and related user handlers | GoTrue admin API accessed per user using server-side service-role credential; existing adapter reads/modifies app metadata; no bulk export, password-hash, identity, factor/MFA or session export found in inspected crate | Observed from inspected source/search; not a claim about every GoTrue API |
| source: Storage adapter | `apps/api/domain_media/src/handlers/supabase_storage.rs`, routes/bucket handlers | Existing per-object list/download and per-bucket operations; not evidence of bulk backup completeness, scale or consistent capture | Observed |
| source: PostgreSQL ownership | `apps/api/domain_posts/src/migrations/` including pgvector migration | My-CMS migrations own application schema; `public` pgvector extension is created; Supabase owns `auth.*` and `storage.*` schema lifecycle per architecture/runbook | Observed |
| source: self-hosted service versions | `deployments/docker-swarm/supabase/docker-compose.yaml` and related config templates | Pinned local images: PostgreSQL 15.14.1.132, GoTrue v2.179.0, Storage v1.60.2; file Storage backend `/var/lib/storage`; `FILE_SIZE_LIMIT` 52428800 bytes per object | Observed in checked-in templates only; not an approved support matrix or live service inspection |
| source: database bootstrap | `deployments/docker-swarm/supabase/volumes/db/roles.sql`, `99-my-cms-grants.sql`, directory listing | Platform roles initialized from deployment secret; My-CMS extension/grant bootstrap; other SQL files initialize Supabase-owned schemas/services | Observed; secret values not read |
| source: app env template | `deployments/docker-swarm/apps/.env.example` | Names of required DB/Supabase URL and role-key variables only | Observed template; local `.env` not opened |
| source: container build | `apps/api/Dockerfile` | API image currently contains gateway binary, not an observed external `pg_dump` client | Observed |
| source: CI | `.github/workflows/ci-my-cms.yml` | `cargo test` omits `--ignored`; web tests/lint/build are absent from this workflow | Observed |
| source: U1 verification | `.aidlc/intents/use-dtech-aidlc-to-develop-the-backup-and-restor/develop/build-and-verify/WU-15/green-verification-report.md` and cited logs | U1 final sweep: Rust 440 normal / 219 ignored passed, web 183 passed, bundle canary scan clean with positive controls; named test-harness and platform limitations | Observed U1 baseline, not a U2 test run |
| source: toolchain | Current local toolchain/prerequisite checks | cargo/rustc 1.100.0, node v24.14.1, pnpm 10.33.0, Docker 29.9.3; `dtech-aidlc config prerequisite check` reports docker ok | Observed 2026-11-29 |
| source: U2 baseline checks | `analyze/context-and-risk/evidence/baseline-*` | Current U2 Analyze pre-change tests/build/lint/typecheck results (see exact outcomes below) | Observed 2026-11-29; no application implementation change in this stage |

## Registered sources not consulted

| Source id | Path | Reason |
|---|---|---|
| apps-ducth-dev-website-design-new-design-assets-architecture-jpg | `apps/ducth-dev-website/design/new-design/assets/architecture.jpg` | Textual software architecture document was sufficient for this task-focused analysis |
| apps-ducth-dev-website-public-images-architecture-jpg | `apps/ducth-dev-website/public/images/architecture.jpg` | Duplicate/visual architecture source; textual counterpart suffices |
| feature-ai-translation | `docs/features/ai-translation.md` | Unrelated feature; pgvector relevance checked in architecture and posts migration source instead |
| postman-collection | `docs/postman_collection` | No backup/real-data-export API specification; U1 API surface is in U1 record and feature document |
| docs (directory) | `docs` | Consulted through directly relevant registered feature, architecture and conventions documents; unrelated docs not opened |

## U1 codebase map correction

The existing map was read first. Its Tests section said cargo was unavailable. That observation was stale on this host, so only section 7 was corrected: current tool versions, Docker prerequisite status and U1 baseline counts with evidence paths are recorded. The map clearly says no U2 tests were run. Other map sections were left intact.

## Current U2 baseline checks

Commands were run as listed in `PROJECT.md`; Docker ignored tests use the established `--test-threads=4` due the recorded local container-start flake.

| Check | Result | Evidence |
|---|---|---|
| `cargo test --workspace --no-fail-fast` (`apps/api`) | 440 passed, 0 failed, 219 ignored | `evidence/baseline-rust-normal.log` |
| `cargo test --workspace --no-fail-fast -- --ignored --test-threads=4` (`apps/api`) | 219 passed, 0 failed | `evidence/baseline-rust-ignored.log` |
| `cargo fmt --all -- --check` | exit 0 | `evidence/baseline-fmt.log` |
| `cargo clippy -p domain_backup -p gateway --all-targets` | exit 0 | `evidence/baseline-clippy.log` |
| `cargo check --workspace` | exit 0 | `evidence/baseline-cargo-check.log` |
| `pnpm test` (`apps/web`) | 33 files, 183 passed, 0 failed | `evidence/baseline-web-test.log` |
| `pnpm build` (`apps/web`) | exit 0 | `evidence/baseline-web-build.log` |
| `pnpm lint` (`apps/web`) | exit 2 at existing ESLint flat-config/plugin load | `evidence/baseline-web-lint.log` |
| `pnpm exec tsc --noEmit` (`apps/web`) | exit 2, 23 errors; pre-existing set in untouched files | `evidence/baseline-web-tsc.log` |

These checks establish the current local baseline only. CI coverage gaps remain; no production/restore/export capability is inferred.

## Contradictions, unresolved feasibility and gaps

1. **Version support:** user selects self-hosted Supabase only, but the exact supported distribution/version matrix is still open (Q-13). Local compose image versions are observed, not approved as the supported matrix.
2. **Required components vs feasibility:** user requires all three, but no bulk GoTrue/Auth export or complete Storage enumeration/export is implemented in this codebase. This is a technical feasibility gap, not a reason to silently change the confirmed scope.
3. **Cross-service consistency:** specification disallows a point-in-time claim without proof; no PostgreSQL/Auth/Storage coordination mechanism was observed. Consistency tolerance and write quiescence remain undecided (Q-10).
4. **Restore instructions:** feature spec §2.1 item 5 includes a restore-compatible tool/instructions in a complete package, while user excludes restore execution from U2. Package metadata/content compatibility for a future restore needs explicit decision (Q-19).
5. **Resource bounds:** U1’s synthetic limits and Storage’s 50 MiB single-object cap are different bounds; no real dataset size or total object volume was measured (Q-18, P-01..P-05).
6. **Policy:** encryption, key custody, package destination, retention, deletion, audit retention, production eligibility and second-person approval are not decided (Q-07, Q-11, audit-retention question).
7. **CI / browser:** Docker-backed/web tests are not in CI (RK-09); browser E2E remains unresolved (E2E-ENV-01). Current local tests are not production evidence.
8. **Toolchain drift:** PROJECT.md says node 24.18.0/pnpm 10.30.3; current host reports 24.14.1/10.33.0. Rust matches.
9. **Harness documentation drift:** `docs/development/agent-team.md` names a stale harness/path; PROJECT.md records current dtech-aidlc paths. Delivery rules still apply.
10. **No real-data checks:** no database connection, secret inspection, export attempt, data/object counts, deployed environment check or U2 test run occurred in this Analyze stage. No export-feasibility conclusion is asserted.
