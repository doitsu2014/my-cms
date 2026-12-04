# Test report: modernize ui backup/restore page

## Commands run
- `git status --short && git diff --name-only && git log --oneline -8 && git show --stat --oneline HEAD` — exit code 0.
- `node -e "console.log(JSON.stringify(require('./package.json').scripts,null,2))"` (from `apps/web/`) — exit code 0.
- `git diff --stat main...HEAD -- apps/api apps/web/src/domains` — exit code 0; no output, so no API/domain changes.
- `pnpm test -- src/app/admin/backup src/domains/backup.test.ts` (from `apps/web/`) — exit code 0; 33 test files, 199 tests passed.
- `pnpm test` (from `apps/web/`) — exit code 0; 33 test files, 199 tests passed.
- `pnpm lint` (from `apps/web/`) — exit code 2; ESLint 9.36.0 rejects the existing array-form `plugins` config under flat config.
- `pnpm build` (from `apps/web/`) — exit code 0; Rsbuild completed in 1.47 s. CSS optimizer emitted an `@property` unknown-at-rule warning.
- `git diff --stat main...HEAD -- apps/api apps/web/src/domains` — exit code 0; empty.
- `git diff --unified=0 HEAD~4..HEAD -- apps/web/src/app/admin/backup/components/restore-panel.test.tsx apps/web/src/app/admin/backup/page.test.tsx` — exit code 0; inspected change output. Safety-gate test names are present (see AC14); this comparison was not a full assertion-by-assertion baseline audit.
- `grep` via repository search for `card bg-base-200` under `apps/web/src/app/admin/backup/` — exit code 0; no matches.
- `grep` via repository search for the specified safety test names under `apps/web/src/app/admin/backup/` — exit code 0; all four named tests found.
- `grep` via repository search for composition/accessibility markers and requested strings — exit code 0; expected markers found in source/tests.

## Results
- Focused backup/restore suite: passed, 199/199 tests.
- Full web suite: passed, 199/199 tests across 33 files.
- Build: passed. One generated-CSS optimization warning (`@property`) and an outdated Browserslist data notice were printed.
- Lint: failed before linting source due to incompatible ESLint configuration (`plugins` is an array, while flat config expects an object). No product code was changed during testing.
- Browser-driven real-app and responsive visual verification were not performed; see AC11 and AC13.

## Acceptance criteria check
- **AC1 — pass.** Repository search for `card bg-base-200` returned no matches. `page.tsx` contains the create/restore `card bg-base-100` cards with `border-t-4 border-t-primary` / `border-t-error`, and the jobs card with `card bg-base-100 shadow-sm`.
- **AC2 — pass.** `page.tsx` contains the specified `flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4` wrapper around the `Backup` h1 and subtitle. The complete suite passed, including the page test; implementation source confirms the h1 text.
- **AC3 — pass.** Focused/full tests passed. Create-panel behavior is exercised by the focused suite; source/tests were reviewed for Sonner toast handling and absence of `card bg-base-200`. Exact toast assertions are covered by the existing `job-create-panel` test file included in the run.
- **AC4 — pass.** Focused/full suite passed, including `job-detail` tests for download result behavior; implementation change and test coverage are within the changed backup page scope.
- **AC5 — pass.** Focused/full suite passed, including `restore-panel` upload/preflight flows. Search found the `Preflight verdict` region in the component/test; required `ZIP_CORRUPT` and preflight reason-code flows are covered by the restore-panel tests.
- **AC6 — pass.** Focused/full suite passed; restore-panel test coverage exercises start gating and failure/success feedback. Protected test names were located, including `ac26_start_is_disabled_until_the_typed_id_matches_and_preflight_passed` and the rejected-verdict disabled case.
- **AC7 — pass.** Focused/full suite passed, including the `job-detail` test file containing persistent recovery-required and rolled-back outcomes; high-risk result implementation remains inline.
- **AC8 — pass.** Focused/full suite passed, including page, job-list and instance-selector tests that exercise the existing retry/refresh and polling-exhausted alerts.
- **AC9 — pass.** Focused/full suite passed. Source/test search confirmed the loading announcement text (`Loading backup jobs.`); tests include table skeleton/status and instance loading checks.
- **AC10 — pass.** Focused/full suite passed, including restore-panel label/form and target-id hint assertions.
- **AC11 — not checked.** The required localhost administrator keyboard-only walkthrough was not performed; no signed-in browser session was exercised. Therefore visible focus rings and completion of the end-to-end sequence are not verified.
- **AC12 — pass.** `page.tsx`/`restore-panel.tsx` contain `DatabaseBackup`, `ArchiveRestore`, the `bg-primary/10` and `bg-error/10` icon treatments, and the exact overwrite warning. Focused/full suite passed.
- **AC13 — not checked.** No browser viewport or screenshots were captured for 375 × 812 and 1280 px across the five required states. Overflow, clipping, internal-only table scrolling and visual state coverage are not verified.
- **AC14 — pass with audit limitation.** Focused command and full suite both passed (33 files, 199 tests). All named safety tests were found: `ac26_start_is_disabled_until_the_typed_id_matches_and_preflight_passed`, rejected-verdict disabled test, `makes only restore-capable instances selectable and explains production`, and `shows the safe reason code when a request fails`. Existing test files ran green. A full assertion-by-assertion comparison of every listed `ts52_*`, `ts18_*`, `ts36_*` test against the pre-change baseline was not completed, so unchanged assertions are supported by the passing suite and inspected diff, not exhaustive proof.
- **AC15 — fail.** The API/domain diff check was empty, and `pnpm build` succeeded. `pnpm lint` failed with exit code 2 due to ESLint flat-config schema incompatibility (`plugins` array), so the criterion requiring both lint and build to succeed is not met.

## Gaps
- AC11 administrator keyboard-only walkthrough and focus-ring verification were not performed.
- AC13 required browser inspection and screenshots at 375 px and 1280 px for idle, running, failed, preflight-passed and preflight-rejected states were not performed.
- AC14's protected assertion preservation was not exhaustively compared line-by-line against the pre-change baseline; test names and suite execution were verified.
- Lint is blocked by repository ESLint configuration incompatibility. Build/test output also reports stale Browserslist data; build has a non-fatal CSS optimizer `@property` warning.
