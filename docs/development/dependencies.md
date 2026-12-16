# Dependencies, toolchains and coverage

How the project pins its toolchains, how CI measures coverage, and which
dependencies are deliberately held below their latest release.

## Toolchains

| Toolchain | Version | Where it is pinned (keep these in step) |
|---|---|---|
| Rust | 1.97 (stable) | `apps/api/rust-toolchain.toml` (`channel = "1.97"`), `apps/api/Dockerfile` (`rust:1.97`, `rust:1.97-slim`), `deployments/docker-swarm/apps/Dockerfile.fast` (`rust:1.97-slim`) |
| Node.js | 24 (LTS) | `apps/web/Dockerfile`, `apps/ducth-dev-website/Dockerfile` (`node:24-alpine`), CI `actions/setup-node` (`node-version: 24`) |
| pnpm | 12.29.0 | `packageManager` in `apps/web/package.json` and `apps/ducth-dev-website/package.json`; CI reads it from `apps/web/package.json` for all three JS packages |
| nginx (admin image) | 1.30 (stable line) | `apps/web/Dockerfile` (`nginx:1.30-alpine`) |

A crate whose minimum Rust version is above the pinned toolchain fails to build;
raising Rust means changing the three places above together.

Images in `deployments/**/docker-compose*.yaml` (Supabase, Traefik, ...) are
third-party and are not part of this pinning.

## How CI measures coverage

`.github/workflows/ci-my-cms.yml` runs on pull requests to `main`, on pushes to
`main` (so the README badge has a `main` figure) and on demand.

- **Job `rust`** (`apps/api`): Rust from `rust-toolchain.toml` plus
  `llvm-tools-preview`; `cargo-llvm-cov` (stable, no nightly). It starts a
  throwaway Supabase PostgreSQL 15 + Storage API stack from
  `deployments/docker-swarm/supabase/docker-compose.yaml` (unchanged) with random,
  CI-only secrets, installs the PostgreSQL 15 client tools, exports
  `BACKUP_IT_DB_URL`, `BACKUP_IT_STORAGE_URL`, `BACKUP_IT_SERVICE_KEY`, and a guard
  step fails the job if the stack or the variables are missing (otherwise the
  real-stack backup tests would pass without running). Then:

  ```sh
  cargo llvm-cov --workspace --all-features --no-fail-fast --lcov --output-path lcov.info -- --include-ignored --test-threads=4
  ```

  `--include-ignored` runs the testcontainers and real-stack tests too.
  `--no-fail-fast` only makes every test binary run so the log lists every
  failure; any failed test still fails the step and the job, and the Codecov
  upload is skipped. There are no retries, `continue-on-error` or `|| true`.

  `--test-threads=4`: each testcontainers test starts its own PostgreSQL
  container. Locally, heavy parallel container start-up occasionally fails with a
  Docker port-mapping error (`PortNotExposed`, or "unexpected response from
  SSLRequest"); a re-run passes. Start at 4 on the 4-vCPU `ubuntu-latest`
  runner; if those errors (or memory pressure) appear in CI, lower it to 2 in
  the workflow and here. Current value: **4**.

  Two CI-only adjustments, written to `$RUNNER_TEMP` and the git-ignored
  `volumes/` directory, keep the repository compose files untouched: a compose
  override publishes the Storage API on port 55000 and probes
  `http://127.0.0.1:5000/status` (the stock probe uses `localhost`, which busybox
  `wget` resolves to `::1`, where storage-api does not listen), and a no-op
  `volumes/db/0-my-cms-media-bucket.sql` is created when the operator-local file
  is absent (otherwise Docker mounts a directory and storage-api fails with
  `EISDIR`).

- **Job `js`** (matrix `apps/web`, `apps/ducth-dev-website`,
  `packages/editor-prose`): Node 24, `pnpm install --frozen-lockfile`,
  `pnpm lint`, `pnpm typecheck`, `pnpm run --if-present build`,
  `pnpm test:coverage` (Vitest + `@vitest/coverage-v8`, lcov with repo-relative
  paths). A lint failure fails the job.

- **Upload:** Codecov only (`codecov/codecov-action`, `fail_ci_if_error: true`),
  one flag per package: `rust`, `web`, `website`, `editor-prose`. Uploads use the
  `CODECOV_TOKEN` secret, so pull requests from forks cannot upload.

## Reproducing locally

Rust (Docker running), from `apps/api` (or run `apps/api/take-coverage.sh`):

```sh
cargo install cargo-llvm-cov
rustup component add llvm-tools-preview
cargo llvm-cov --workspace --all-features --no-fail-fast --lcov --output-path lcov.info -- --include-ignored
```

For the real-stack backup tests, start the Supabase stack the way the CI
`rust` job does (env file from `.env.example` with your own secrets, keys from
`scripts/generate-jwt.sh`, `docker compose ... up -d --wait db storage`), put the
PostgreSQL 15 client tools first on `PATH`, and export the three `BACKUP_IT_*`
variables. Without them those tests print `skipped: BACKUP_IT_...` and pass.

JavaScript, in each package directory:

```sh
pnpm install --frozen-lockfile
pnpm lint && pnpm typecheck && pnpm run --if-present build && pnpm test:coverage
```

Coverage output (`coverage/`, `lcov.info`) is git-ignored.

## Exceptions

Dependencies held below their latest release. Each row needs an owner decision.

| Package | Kept | Latest | Reason | Owner decision |
|---|---|---|---|---|
| `sea-orm` (all `apps/api` crates) | 1.1.20 | 2.0.4 | `seaography` 2 exists only as 2.0.0-rc.9, which needs `async-graphql ~7.0.17` (workspace uses 7.2.1); the latest stable `seaography` 1.1.4 requires `sea-orm ~1.1`. | Owner decision 1, 2026-12-16; revisit when `seaography` 2 is stable |
| `sea-orm-migration` | 1.1.20 | 2.0.4 | Same as `sea-orm`. | Owner decision 1, 2026-12-16 |
| `sea-orm-macros` (`domain_posts`, `test_helpers`) | 1.1.20 | 2.0.4 | Same as `sea-orm`. | Owner decision 1, 2026-12-16 |
| `seaography` (`domain_posts`) | 1.1.4 | 2.0.0-rc.9 (pre-release only) | Latest stable needs `sea-orm ~1.1`. | Owner decision 1, 2026-12-16 |
| `testcontainers` (dev, `test_helpers`, `domain_backup`, `domain_seo`) | 0.27.3 | 0.29.2 | `supabase-testcontainers-modules` 1.1.0 (latest) requires `testcontainers ^0.27.3`. | Owner decision 3, 2026-12-16; revisit when it allows a newer `testcontainers` |
| `testcontainers-modules` (dev) | 0.15.0 | 0.16.0 | `supabase-testcontainers-modules` 1.1.0 requires `testcontainers-modules ^0.15.0`. | Owner decision 3, 2026-12-16 |
| `typescript` (`apps/web`, `apps/ducth-dev-website`, `packages/editor-prose`) | 6.0.3 | 7.0.2 | `typescript-eslint` 8.76 supports only TypeScript < 6.1 and refuses 7.0 ("typescript-eslint does not support TS 7.0", issue #10940). | Owner decision 4, 2026-12-16; revisit when `typescript-eslint` supports TS 7 |
| `eslint-plugin-react-hooks` (`apps/web`) | 7.0.1 | 7.1.1 | 7.1.1 reports 28 new errors in existing admin components (`set-state-in-effect` 14, `static-components` 12, `refs` 1, `immutability` 1); fixing them means refactoring those components, which is out of scope. | Owner decision 5, 2026-12-16 |
| `eslint` (`apps/web`) | 9.39.5 | 10.17.0 | `eslint-plugin-react-hooks` 7.0.1 (held above) declares peer `eslint` up to 9. | Owner decision 5, 2026-12-16 |
| `@eslint/js` (`apps/web`) | 9.39.5 | 10.0.1 | Matches the held `eslint` 9. | Owner decision 5, 2026-12-16 |

`apps/ducth-dev-website` and `packages/editor-prose` use ESLint 10 and
`eslint-plugin-react-hooks` 7.1.1.

## Behaviour changes from the 2026-12 update

- **jsonwebtoken 12 rejects empty HMAC keys.** With an empty
  `SUPABASE_JWT_SECRET`, tokens signed with an empty key are now rejected, and
  the `domain_media` admin-JWT check is disabled. Owner decision 2, 2026-12-16.
  Tokens signed with a real secret, the HS256 output and JWKS (RS256, ES256)
  validation are unchanged; known-answer tests pin them.
- **`fake` 5** was taken together with `rand` 0.10, because `fake` 5 is the only
  release built on `rand` 0.10.
- Stored hashes and digests (OAuth secret HMACs, MCP credential HMACs, backup
  SHA-256 digests, PKCE S256) are byte-identical; known-answer tests pin them.
