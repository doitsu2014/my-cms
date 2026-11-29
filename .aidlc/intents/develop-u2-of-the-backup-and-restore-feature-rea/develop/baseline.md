# U2 Current Verification Baseline

**Status:** Observed on 2026-11-29 before WU-01 changes. Run on the current project tree with Docker available. This is the U2 baseline, not the historical U1 baseline in `.aidlc/knowledge/` or `PROJECT.md`.

## Environment

- `dtech-aidlc config prerequisite check`: passed; declared `docker` prerequisite passed (`docker info`, exit 0).
- Docker: running, Docker Desktop 29.9.3, Linux VM, 8 CPUs, 7.748 GiB memory.
- Rust/Cargo: `rustc 1.100.0`, `cargo 1.100.0`.
- Node/pnpm: Node `v24.14.1`, pnpm `10.33.0` (PROJECT.md records earlier versions; commands were available).

## Results

| Suite / command | Observed result | Baseline disposition |
|---|---|---|
| Rust normal: from `apps/api`, `cargo test --no-fail-fast` | 440 passed, 0 failed, 219 ignored; 18 suites | Passed |
| Rust ignored: from `apps/api`, `cargo test --no-fail-fast -- --ignored --test-threads=4` | 219 passed, 0 failed, 440 filtered out; 18 suites | Passed |
| Admin tests: from `apps/web`, `pnpm test` | 183 passed; 33 test files | Passed |
| Admin build: from `apps/web`, `pnpm build` | Build succeeded; existing CSS `@property` warning and stale Browserslist data warning | Passed with warnings |
| Admin lint: from `apps/web`, `pnpm lint` | Failed before file-level linting: ESLint flat-config incompatibility (`plugins` supplied as a string array for `react-hooks`), exit 2 | Pre-existing baseline failure; documented in PROJECT.md |
| Admin typecheck: from `apps/web`, `pnpm exec tsc --noEmit` | Failed with 23 diagnostics in rich-text editor, SEO head-asset form, user form, and `src/infrastructure/utilities.ts`; exit 2 | Pre-existing baseline failure; documented in PROJECT.md |

No application files had been changed for U2 when these suites ran. The only prior uncommitted changes at baseline time were `.aidlc` workflow/request/knowledge files visible in the initial worktree snapshot. Reader tests/build, clippy, and migration commands were not run for this baseline.
