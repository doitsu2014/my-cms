# Intent: Update all project libraries/dependencies to latest; update CI/CD pipeline dependencies and fix the coverage report

## Problem

Requester's words: "1. Up to date all libraries / dependencies this project has been using 2. Update dependencies of CI/CD pipelines and fix coverage report too."

Evidence gathered on 2026-12-16 from branch `doitsu2014/chore-update-deps-ci` (commands were read-only or dry runs).

**1. Application dependencies are behind.**

| Where | Check | Result |
|---|---|---|
| `apps/api` (Rust workspace, 10 crates, one `Cargo.lock`) | `cargo update --dry-run --verbose` | 227 lockfile packages have a compatible update; 25 more are held back by manifest version requirements |
| `apps/web` | `pnpm outdated` | 67 outdated, 15 a major version behind |
| `apps/ducth-dev-website` | `pnpm outdated` | 42 outdated, 17 a major version behind |
| `packages/editor-prose` | `pnpm outdated` | 10 outdated, 5 a major version behind |

- Rust packages held back include `sea-orm` 1.1.20 -> 2.0.4, `jsonwebtoken` 9.3.1 -> 12.0.0, `reqwest` 0.12.28 -> 0.13.5, `async-openai` 0.27.2 -> 0.43.0, `opentelemetry` 0.30.0 -> 0.33.1, `tower-http` 0.6.11 -> 0.7.1, `sha2` 0.10.9 -> 0.11.3, `hmac` 0.12.1 -> 0.13.0, `html5ever` 0.27.0 -> 0.40.1.
- JavaScript majors pending include `typescript` 5.9 -> 7.0, `vitest` 4 -> 5, `eslint` 9 -> 10, `@rsbuild/core` 1 -> 2, `@apollo/client` 3 -> 4, `graphql` 16 -> 17, `jsdom` 29 -> 31, `lucide-react` 0.476 -> 1.92, `i18next` 25 -> 27, `mermaid` 11 -> 12.
- Container base images: `node:20-alpine` in `apps/web/Dockerfile` and `apps/ducth-dev-website/Dockerfile`; `nginx:alpine` (no version pin) in `apps/web/Dockerfile`; `rust:1.97` in `apps/api/Dockerfile` and `deployments/docker-swarm/apps/Dockerfile.fast`.

**2. CI/CD pipeline dependencies are behind and partly unmaintained.**

- Latest CI run ([49701514650](https://github.com/doitsu2014/my-cms/actions/runs/49701514650)) warns: "Node.js 20 is deprecated. The following actions target Node.js 20 but are being forced to run on Node.js 24: actions-rs/cargo@v1, actions-rs/toolchain@v1, actions/checkout@v3, codecov/codecov-action@v4.0.1, coverallsapp/github-action@master."
- The same run prints four warnings: "The `set-output` command is deprecated and will be disabled soon."
- `.github/workflows/ci-my-cms.yml` uses `coverallsapp/github-action@master` (a moving branch) and an unpinned `nightly` Rust toolchain (the run installed `rustc 1.102.0-nightly`), while the Docker images build with `rust:1.97`.
- Across the five workflows, action versions are mixed: `actions/checkout@v3` once and `@v4` seven times; `docker/build-push-action@v5.3.0` once and `@v6` five times; `docker/login-action`, `setup-buildx-action` and `setup-qemu-action` each appear both as a major tag and as an exact patch pin.
- `ci-my-cms.yml` still carries the comment "TEMPORARY DISABLED, PLEASE CHECK BACK LATER", yet it runs on every pull request to `main`.

**3. The coverage report: what was observed.** The requester did not say what is wrong with it. In run 49701514650 every step succeeded and Codecov accepted a 343,083-byte `lcov.info`. Observations that may be the defect:

- 234 Rust tests are skipped in CI (210 "requires Docker for PostgreSQL testcontainer", 14 "needs Docker (PostgreSQL 15 testcontainer)", 8 "needs a local Supabase stack", 2 "requires live PostgreSQL testcontainer"), so code exercised only by those tests is reported as uncovered.
- Coverage is collected for the Rust API only. No workflow runs the tests of `apps/web`, `apps/ducth-dev-website` or `packages/editor-prose`, and none of their `vitest.config.ts` files configures coverage.
- The Coveralls step prints only "Using lcov file: lcov.info"; the log does not show whether the upload was accepted.
- The Codecov step logs "Could not pull latest version information: SyntaxError: Unexpected token '<'" and "No config file could be found."
- `README.md` shows Codecov and Coveralls badges. Whether their numbers are current or correct was not checked.
- `docs/features/backup-restore.md` refers to an earlier "coverage-report-failure" intent about the `grcov` binary path and says CI/coverage was disabled at that time. That intent is not in `.dtech-aidlc/intents/`.

## Who

- **Asked and decides:** the repository owner (the requester).
- **Affected:** contributors and coding agents who open pull requests against `main` and rely on CI and the coverage figure; whoever builds and runs the release images produced by the four release workflows.
- **Indirectly affected:** users of the admin app, the public reader site and the API, through security and bug fixes that newer dependency versions carry.

## Outcome

- Every direct dependency of the Rust workspace and the three JavaScript packages is at its latest stable release, or is listed as an exception with the reason it was held back.
- Container base images and GitHub Actions used by the workflows are on current, supported versions, each referenced the same way in every workflow.
- The CI run on a pull request is free of deprecation warnings caused by this repository's workflow files.
- The coverage report published from CI is one the owner accepts as correct, and the README badges reflect it.
- The applications build, lint and test as they did before the update, with no behavior change for users.

## Signals of success

1. In `apps/api`, `cargo update --dry-run --verbose` reports no pending updates and no "Unchanged ... (available: ...)" line for a direct dependency, except those in the documented exception list.
2. In `apps/web`, `apps/ducth-dev-website` and `packages/editor-prose`, `pnpm outdated` reports nothing, or only the documented exceptions.
3. A written exception list exists; each entry names the package, the version kept, the latest version and the reason.
4. `cargo build` and `cargo test --all --all-features` pass in `apps/api`, with at least as many tests passing as in run 49701514650 and none newly ignored.
5. `pnpm build`, `pnpm lint` and `pnpm test` pass in `apps/web` and `apps/ducth-dev-website`; `pnpm test` passes in `packages/editor-prose`. A lint failure is recorded as a failure, not waived (see `.dtech-aidlc/lessons.md`, 2026-12-04).
6. The three Docker images (`apps/api`, `apps/web`, `apps/ducth-dev-website`) build from their Dockerfiles, and each base image is a currently supported release with an explicit version tag.
7. No `uses:` line in `.github/workflows/*.yml` (outside `archived/`) points to a branch such as `@master`, to an archived action, or to a major version older than that action's current major; the same action has the same reference in every workflow.
8. The CI run for this change's pull request finishes green and its log contains neither "Node.js 20 is deprecated" nor "`set-output` command is deprecated".
9. That same run produces a coverage report that meets the owner's definition of fixed (open question 1), and the Codecov and Coveralls pages for the commit show the same figure as the report generated in CI, within 1 percentage point.
10. The README coverage badges resolve and show the figure for the latest `main` commit after merge.

## Out of scope

- New features, refactors or behavior changes beyond what an upgrade forces.
- Raising the coverage percentage by writing new tests.
- Database schema changes, unless an upgraded library requires one (then it is raised for a decision first).
- Workflows under `.github/workflows/archived/`.
- Adding automated update tooling (for example Dependabot or Renovate); none exists in the repository today, and the request did not ask for one.

**Open questions (owner to decide):**

1. What exactly is wrong with the coverage report today? Candidates seen: the 234 Docker-dependent tests skipped in CI, no coverage for the three JavaScript packages, an unverified Coveralls upload, or wrong figures on the badges.
2. Should major upgrades with breaking changes (`sea-orm` 2, `jsonwebtoken` 12, `typescript` 7, `@apollo/client` 4, `@rsbuild/core` 2, `eslint` 10, `vitest` 5 and others) all land in this intent, or may some be deferred as documented exceptions or follow-up intents?
3. Does "all dependencies" include the service images in `deployments/**/docker-compose.yaml` (Supabase stack, Traefik), or only application libraries, Dockerfile base images and workflows?
4. Should both Codecov and Coveralls be kept, or only one?
5. Should CI start running the JavaScript packages' build, lint and tests, or does the request cover only the existing Rust CI job?
6. Should CI keep using a nightly Rust toolchain, given the images build on stable `rust:1.97`?
7. Which Node.js release should the images target: the newest LTS, or a specific version?
