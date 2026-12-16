# Test report: Update all project libraries/dependencies to latest; update CI/CD pipeline dependencies and fix the coverage report

Tested the uncommitted working tree on branch `doitsu2014/chore-update-deps-ci` (HEAD `9cd6b00`) on macOS, Rust 1.97.1 (from `apps/api/rust-toolchain.toml`), Node 24.22.1, pnpm 12.29.0, Docker 29.10.1. Nothing outside this file was changed. Generated coverage files, the Supabase test stack, its network and volumes, its `.env` symlink and the media-bucket SQL stub, `apps/api/target/llvm-cov-target` and the test images were all removed afterwards (`git status --short` is still 93 entries, the same as at the start).

## Commands run

Rust, from `apps/api`:

- `cargo build --all-features` — exit 0 (build artefacts were cached, so it finished in 1.4 s; 19 warning lines replayed)
- `cargo clippy` — exit 0 (30 warnings, 0 errors; mostly "type does not implement Debug" x13, `to_string` in `format!` x3, redundant closure x2, and others)
- `cargo update --dry-run --verbose` — exit 0
- Supabase stack started with the CI recipe from `.github/workflows/ci-my-cms.yml`, run by a local script: throwaway env file with random secrets, `scripts/generate-jwt.sh`, `docker network create supabase_network`, compose files plus the `storage-port.yaml` override, `up -d --wait db storage` — exit 0, db, storage, rest and imgproxy healthy.
- Guard step by hand: all three `BACKUP_IT_*` set, `pg_dump 15.20` (Homebrew `postgresql@15` first on `PATH`), `pg_isready` "accepting connections", storage `/status` answers.
- `cargo test --all-features --no-fail-fast -- --include-ignored --test-threads=4`, run 1 — exit 101. Two `domain_backup` lib tests failed with Docker errors (see Results).
- Same command, run 2 — exit 0
- `cargo test -p domain_backup --all-features --lib -- --include-ignored --nocapture --test-threads=1 real_capture real_restore a_real_backup` — exit 0 (9 passed; 0 lines containing "skipped")
- `cargo llvm-cov --workspace --all-features --no-fail-fast --lcov --output-path lcov.info -- --include-ignored --test-threads=4` — exit 0
- `docker compose ... down -v` and `docker network rm supabase_network` — exit 0

JavaScript, run by one script per package in the order editor-prose, apps/web, apps/ducth-dev-website. Every step below exited 0:

- `pnpm install --frozen-lockfile`
- `pnpm lint`
- `pnpm typecheck`
- `pnpm run --if-present build` (apps only; editor-prose has no build script)
- `pnpm test:coverage`

Further JS runs:

- `pnpm test` in all three packages — editor-prose exit 0. apps/web exit 1 once, then exit 0 on five re-runs. apps/ducth-dev-website exit 1 in 4 of 9 runs, exit 0 in the other 5 (details under Gaps).
- `pnpm exec vitest run src/test/production-server.test.ts` in apps/ducth-dev-website, 8 times — exit 0 each time.
- `pnpm outdated` in each package — exit 1 in all three (it lists only the held-back packages).

Static and Docker checks:

- All AC1 to AC4, AC7 to AC9, AC11 to AC15, AC19 (static part), AC20, AC22 (static part) and AC23 greps were run exactly as written in the spec. Results are under each AC.
- `gh api repos/<action>/releases/latest --jq .tag_name` for the 10 actions — exit 0
- `docker run --rm -v "$PWD:/repo" -w /repo rhysd/actionlint:latest .github/workflows/*.yml` — exit 0, no output
- `docker build apps/api` — exit 0
- `docker build --build-context editor-prose=packages/editor-prose apps/web` — exit 0
- `docker build --build-context editor-prose=packages/editor-prose apps/ducth-dev-website` — exit 0
- `docker run --entrypoint nginx tester-web:t -t` — exit 0 ("syntax is ok"). The site image reports `node v24.24.0`.
- `gh run view 49701514650 --log` — exit 0 (baseline totals)
- Baseline JS: `git archive main apps/web apps/ducth-dev-website packages/editor-prose` into a scratch directory, then `pnpm install --frozen-lockfile` and `pnpm exec vitest run` — install exit 0, vitest exit 1 in all three (scratch-copy artefacts, see AC7).

## Results

Rust, `cargo test --all-features -- --include-ignored` with the Supabase stack and `BACKUP_IT_*` set:

- Run 2: 27 `test result:` lines, **887 passed, 0 failed, 0 ignored**, exit 0. This is the gating result.
- Run 1: 885 passed, 2 failed, exit 101. Both failures were in `domain_backup --lib` and were Docker/testcontainers start-up errors, not logic errors:
  - `infra::tests::sweeper::the_sweep_discovers_an_unowned_file_without_deleting_it` failed with `postgres port: PortNotExposed { ... port: Tcp(5432) }`.
  - `migrations::tests::allocation_job_fk_and_column_defaults` failed with `postgres never became ready: ... Connection reset by peer`.
  - Run 2 passed both. `docs/development/dependencies.md` already documents this flake.
- The `cargo llvm-cov` run also passed 887 / 0 failed / 0 ignored, exit 0. It finished in 6 min 43 s locally with `--test-threads=4`.
- Baseline (CI run 49701514650): 637 passed, 234 ignored, 27 `test result:` lines. Now 887 passed + 0 ignored, so the 234 ignored tests all run and pass. Net +16 tests against the 871 total. `git diff HEAD -- apps/api` adds exactly 16 `#[test]`/`#[tokio::test]` attributes and removes none. No test binary has fewer tests than in the baseline.
- Real-stack tests (`infra::tests::real_capture::*`, `real_restore::*`, `a_real_backup_ends_succeeded_with_its_package`): all `ok`. With `--nocapture` there were 0 "skipped" lines, so they ran against the stack and did not pass vacuously.
- Build: `cargo build --all-features` is green. `cargo clippy` is green with 30 warnings, none from `-D` gates. I did not compare the count with `main`.

JavaScript (`pnpm test:coverage`, first run):

| Package | Test files | Tests | Lint | Typecheck | Build | Coverage (lines) |
|---|---|---|---|---|---|---|
| packages/editor-prose | 3 passed | 10 passed | 0 errors, 1 warning (`react-hooks/exhaustive-deps`, `labels`) | ok | none (by design) | 76.37% (97/127) |
| apps/web | 41 passed | 272 passed | clean | ok | ok | 44.46% (1293/2908) |
| apps/ducth-dev-website | 23 passed | 123 passed | clean | ok | ok | 68.87% (427/620) |

Local combined coverage (Rust lcov plus the three JS lcov files):

| Source | Lines hit / found | Percent |
|---|---|---|
| apps/api (`lcov.info`) | 22175 / 25953 | 85.44% |
| apps/web | 1293 / 2908 | 44.46% |
| apps/ducth-dev-website | 427 / 620 | 68.87% |
| packages/editor-prose | 97 / 127 | 76.38% |
| Combined (sum LH / sum LF) | 23992 / 29608 | **81.03%** |

Observations that do not change a verdict:

- The Rust lcov `SF:` paths are absolute local paths (`/Users/.../apps/api/...`). On the CI runner they will be `/home/runner/work/...`. I could not test how Codecov maps them.
- In `apps/ducth-dev-website`, `vitest --coverage` logs `Failed to parse .../src/config/README.md. Excluding it from coverage.` because `coverage.include: ['src/**']` also matches a markdown file. It is harmless noise and the run passes.

## Acceptance criteria check

Exceptions: spec R4/D8 allow owner-decided exceptions recorded in `docs/development/dependencies.md`. AC2 and AC4 name majors without an exceptions clause, so each is reported literally first and then judged against the owner exception. The spec text was not changed.

- AC1 — pass (with owner exceptions). `cargo update --dry-run --verbose` exit 0. It prints 7 "Unchanged ... (available ...)" lines: `sea-orm`, `sea-orm-macros` and `sea-orm-migration` 1.1.20 (2.0.4 available), `testcontainers` 0.27.3 (0.29.2), `testcontainers-modules` 0.15.0 (0.16.0), plus `generic-array` and `matchit`. The last two are not in any `Cargo.toml`, so they are transitive only. The five direct ones are all in the Exceptions table (owner decisions 1 and 3). `seaography` 1.1.4 has only a pre-release newer version (2.0.0-rc.9) and is also recorded.
- AC2 — fail (literal) / covered by owner exception 1 for sea-orm. The grep shows `sea-orm` and `sea-orm-migration` at `1.1.20` in every crate, not `2`. The other versions meet the spec: `jsonwebtoken 12.0.0` (rust_crypto), `reqwest 0.13.5`, `async-openai 0.43.0`, `opentelemetry 0.33.1`, `tower-http 0.7.1`, `sha2 0.11`, `hmac 0.13`, `html5ever 0.40.1`. `cargo build --all-features` exit 0, so the build half passes. Owner decision 1 is recorded: seaography 2 is only a release candidate and the stable seaography 1.1.4 needs sea-orm ~1.1. Whether this is acceptable is for the gate reviewer and owner to decide.
- AC3 — pass. `pnpm outdated` exits 1 (not 0) because it lists packages. It lists only Exceptions-table entries. editor-prose and apps/ducth-dev-website show `typescript` 6.0.3 vs 7.0.2 (decision 4). apps/web shows `typescript`, `eslint` 9.39.5 vs 10.17.0, `@eslint/js` 9.39.5 vs 10.0.1 and `eslint-plugin-react-hooks` 7.0.1 vs 7.1.1 (decisions 4 and 5). `grep -c "set this to true or false" apps/*/pnpm-workspace.yaml` prints 0 for both files.
- AC4 — fail (literal) / covered by owner exceptions 4 and 5. `jq` on apps/web gives typescript `~6.0.3` (spec says major 7) and vitest `^5.1.2` (ok). For `eslint`, `@rsbuild/core` and `@apollo/client`: apps/web gives `^9.39.5` (spec says 10), `^2.3.10` and `^4.3.11`; apps/ducth-dev-website gives `^10.17.0`, `^2.3.10` and `^4.3.11`. So the literal misses are TypeScript 6 instead of 7 (all three packages) and ESLint 9 instead of 10 (apps/web only). Everything else is at the named major. Decision 4 is recorded as: `typescript-eslint` 8.76 supports only TS below 6.1 and refuses 7.0. Decision 5 is recorded as: `eslint-plugin-react-hooks` 7.0.1 is held, and its peer range caps ESLint at 9. For the gate reviewer and owner to decide.
- AC5 — pass. Run 2 exit 0 with the stack and `BACKUP_IT_*` set: 887 passed, 0 ignored, 0 failed. Baseline 637 + 234 = 871, so 887 is at least that. Run 1 failed on 2 Docker flakes before this clean run (see Gaps). Note that I ran with `--test-threads=4`, as CI does, and `cargo test --all-features` rather than `--all` (the same set of crates, since the workspace is virtual).
- AC6 — pass (flaky tests, see Gaps). apps/web and apps/ducth-dev-website: `pnpm build`, `lint`, `typecheck` exit 0. `pnpm test:coverage` exit 0 on the first run. editor-prose: `lint`, `typecheck`, `test` exit 0 (1 lint warning, 0 errors). Plain `pnpm test` is exit 0 for most runs but intermittently exit 1 (apps/web 1 of 6 runs, apps/ducth-dev-website 4 of 9). Lint warnings are reported, not waived; there are no lint errors.
- AC7 — pass. `git diff main --name-only --diff-filter=A -- apps/api | grep -i migration` prints nothing (exit 1). `git diff HEAD --name-only -- apps/api | grep -i migration` also prints nothing, so no migration file was even modified. The migration tests `gateway/src/migration_tests.rs` and `domain_backup/src/migrations/tests.rs` pass under `--include-ignored` (`migrations::tests::*` ok in run 2; run 1 had one flake, see Gaps). Rust counts are not lower in any test binary (887 vs 871; +16 from added tests). JS counts are equal to `main`: 10, 272 and 123 tests in editor-prose, apps/web and apps/ducth-dev-website on a `git archive main` copy against 10, 272 and 123 now. That baseline copy had 1, 1 and 9 failing tests. These come from the scratch copy (no built `dist`, mermaid timeout under load), so I used it for counts only.
- AC8 — pass. `docs/development/dependencies.md` has a table `Package | Kept | Latest | Reason | Owner decision` with 10 rows. Every row carries an owner decision reference (decisions 1, 3, 4 and 5; decision 2 is listed under "Behaviour changes").
- AC9 — pass. The command prints exactly `nginx:1.30-alpine`, `node:24-alpine`, `rust:1.97`, `rust:1.97-slim`.
- AC10 — pass. All three `docker build` commands exit 0. The nginx config in the web image passes `nginx -t`. The site image has Node 24.
- AC11 — pass. `git diff main -- 'deployments/**/docker-compose*.yaml'` is empty (0 lines).
- AC12 — not checked (CI log part). Static part passes: `channel = "1.97"`; the Dockerfile `FROM rust` lines give exactly `rust:1.97` and `rust:1.97-slim`; `grep -rn nightly .github/workflows/*.yml` prints nothing. Locally, `rustc --version` in `apps/api` printed `rustc 1.97.1`. The `<PR run>` log check needs CI.
- AC13 — pass. The grep prints nothing.
- AC14 — pass. The 10 references (`actions/checkout@v7`, `actions/setup-node@v7`, `codecov/codecov-action@v7`, `docker/build-push-action@v7`, `docker/login-action@v4`, `docker/metadata-action@v6`, `docker/setup-buildx-action@v4`, `docker/setup-qemu-action@v4`, `pnpm/action-setup@v6`, `taiki-e/install-action@v2`) are unique; the `uniq -d` list is empty.
- AC15 — pass. Latest tags: checkout v7.0.1, setup-node v7.2.0, codecov-action v7.1.1, build-push-action v7.4.0, login-action v4.8.0, metadata-action v6.2.0, setup-buildx-action v4.4.1, setup-qemu-action v4.4.0, pnpm/action-setup v6.1.1, taiki-e/install-action v2.91.2. Each major matches. actionlint exit 0 with no output.
- AC16 — not checked (CI-only: needs the `<PR run>`; nothing is committed or pushed). Partial: AC13's grep for `actions-rs/`, `setup-grcov` and branch-pinned actions is empty, and all actions are on current majors (AC15). I did not grep for `set-output` itself.
- AC17 — not checked (CI-only). Local partial: I ran the same stack recipe and guard locally. All `test result:` lines report `0 ignored` (27 lines), `grep -c 'skipped: BACKUP_IT_'` is 0 in the captured run, `--nocapture` shows 0 skipped lines, and `capture_writes_a_verifying_encrypted_package_and_flags_a_changed_object` is `ok`. The CI log itself was not seen. Local mac differs from `ubuntu-latest` (Homebrew pg15 client, Docker Desktop).
- AC18 — not checked (CI-only). Local partial: all three packages ran install, lint, typecheck, `build` (apps only) and `test:coverage` green with the CI script's commands; the workflow's `js` matrix has these three entries and these steps (read from `ci-my-cms.yml`).
- AC19 — not checked (CI-only for the dynamic parts). Static part passes: `grep -c 'fail_ci_if_error: true'` is 2 and `grep -c codecov/codecov-action` is 2. The upload success lines and the Codecov API check need the `<PR run>`.
- AC20 — pass. `grep -ci coveralls` prints 0 for `README.md` and all five workflows.
- AC21 — not checked (CI-only). Local partial: the combined lcov figure is 81.03% (23992/29608 lines; breakdown in Results). The Codecov `totals.coverage` for the PR head is not available, so the within-1-point comparison cannot be made.
- AC22 — not checked (post-merge). Static part passes: `grep -c badge README.md` is 2 (CI and Codecov badges). The HTTP 200 and `image/svg+xml` check and the SVG percentage match need a merged `main`.
- AC23 — pass. `grep -cE 'grcov|nightly|RUSTC_BOOTSTRAP' apps/api/take-coverage.sh` prints 0 and the script has `cargo llvm-cov --workspace --all-features --no-fail-fast --lcov --output-path lcov.info -- --include-ignored`. `test -e .github/action-rs/grcov.yml` fails (the file is gone). `docs/README.md` line 18 links `development/dependencies.md`. `CHANGELOG.md` `[Unreleased]` / `### Changed` has the "Dependencies, CI and coverage" entry.

Count: 23 criteria. Pass: AC1, AC3, AC5, AC6, AC7, AC8, AC9, AC10, AC11, AC13, AC14, AC15, AC20, AC23 (14). Fail (literal) with an owner exception recorded: AC2 (sea-orm) and AC4 (TypeScript, ESLint in apps/web) (2). Not checked: AC12 (CI log part), AC16, AC17, AC18, AC19 (dynamic parts), AC21, AC22 (7). The static parts of AC12, AC19 and AC22 pass.

## Gaps

- **Literal failures that depend on owner exceptions:** AC2 (sea-orm and sea-orm-migration at 1.1.20, not 2) and AC4 (TypeScript 6.0.3, not 7; apps/web ESLint 9.39.5, not 10). Both are covered by recorded owner decisions 1, 4 and 5. I did not change the spec. Six other packages are also held and recorded: `testcontainers`, `testcontainers-modules` (decision 3), `seaography`, `sea-orm-macros` (decision 1), `eslint-plugin-react-hooks` and `@eslint/js` (decision 5).
- **CI-only checks not run:** AC12 (CI log), AC16, AC17 (CI log), AC18, AC19 (upload success and Codecov API), AC21 (Codecov total), AC22 (badge after merge). There is no `<PR run>` yet. The local runs mirror the CI commands but are not CI evidence. Differences: macOS with Homebrew `postgresql@15` rather than the PGDG apt install, local Docker Desktop, and `--test-threads=4` on a machine with other containers running.
- **Flaky Rust tests:** run 1 of the Docker-backed suite failed 2 of 887 tests with `PortNotExposed` and a connection reset during container start-up (see Results). Run 2 and the `llvm-cov` run passed everything. This is the known testcontainers port-mapping flake that `docs/development/dependencies.md` documents. CI on 4 vCPUs may hit it too, and the workflow has no retry, so a PR run can fail on it. The doc's fallback is `--test-threads=2`.
- **Flaky JS tests (new risk for the `js` job):**
  - `apps/ducth-dev-website/src/test/production-server.test.ts` failed in 4 of 9 `pnpm test` runs: `/healthz` or `propagates a traceparent` hit `fetch failed ... ECONNREFUSED 127.0.0.1:<port>`, even though the builder raised the wait loop to 200 attempts (about 10 s). It passed in all 8 runs of that file alone and in the `test:coverage` run, so it appears to fail only under the load of the full parallel suite. I did not find the cause (a spawned server that does not start, or a port taken between probe and bind, are untested guesses). I did not check whether `main` is affected: the baseline copy was not usable.
  - `apps/web` failed 1 of 6 `pnpm test` runs with one test (name not captured); 5 re-runs passed 272/272.
  - Neither is a logic regression I can prove, but with `fail_ci_if_error` and no retry they can make the `js` jobs red intermittently. The product code was not changed by me; the test-file diff touches only the wait loop and a 30 s timeout.
- **Coverage measurement caveats:** the Rust lcov uses absolute `SF:` paths, so the CI/Codecov path mapping is untested. Rust coverage also counts test files, so the 85.44% includes test code (I did not check how much). `vitest` coverage in apps/ducth-dev-website logs a harmless parse notice for `src/config/README.md`.
- **Lint and warnings:** `packages/editor-prose` has 1 lint warning (`react-hooks/exhaustive-deps`, missing dependency `labels`, at 20:6; exit 0). `cargo clippy` shows 30 warnings; I did not compare these with `main`, so I cannot tell how many are new.
- **Baseline for AC7:** the Rust baseline is CI run 49701514650 (its head commit is not an ancestor of HEAD), and the +16 test difference matches the 16 test attributes added in the working tree, which suggests the baseline test set equals HEAD's (inference, not verified against `main`). The JS baseline copy from `git archive main` could be used for test counts only.
- **Not covered by any criterion or test I ran:** the `deployments/` compose stacks beyond the Supabase `db` and `storage` services, a running API gateway or admin app against a real browser, Docker image runtime behaviour beyond `nginx -t` and `node --version`, and the release workflows (`publish-github-release-images.yml` etc.) beyond actionlint.
- **Defects:** I found no genuine product defect. The failures seen are the flakes above.
