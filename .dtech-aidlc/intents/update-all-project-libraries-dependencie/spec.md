# Spec: Update all project libraries/dependencies to latest; update CI/CD pipeline dependencies and fix the coverage report

## Requirements

### User decisions (authoritative, recorded verbatim from the owner on 2026-12-16)

- **D1.** Coverage problems to fix: ALL of these: (a) numbers too low/wrong because 234 Docker/Supabase Rust tests are skipped in CI, so run them in CI (e.g. service containers); (b) the JS packages are not measured; (c) the README badge is stale or broken; (d) the upload is unreliable (no success signal, Node 20 deprecation).
- **D2.** Take ALL major upgrades and fix the code (sea-orm 2, jsonwebtoken 12, reqwest 0.13, typescript 7, vitest 5, eslint 10, @rsbuild/core 2, @apollo/client 4, and every other major).
- **D3.** Codecov only; remove Coveralls.
- **D4.** Add full JS CI (build, lint, test, coverage upload) for apps/web, apps/ducth-dev-website and packages/editor-prose.
- **D5.** Bump only the project's own Dockerfiles; leave the third-party images in deployments/**/docker-compose.yaml (Supabase, Traefik) unchanged.
- **D6.** CI Rust: pinned stable matching the rust:1.97 images (via rust-toolchain.toml). Use nightly only if the coverage tooling truly requires it.
- **D7.** Node 24 LTS for the images and CI.
- **D8.** If a single major upgrade proves infeasible during Build, Build must stop and report it rather than silently deferring it.

These answer the intent's open questions 1 to 7 (D1 = Q1, D2 = Q2, D5 = Q3, D3 = Q4, D4 = Q5, D6 = Q6, D7 = Q7). D3 replaces "Codecov and Coveralls" in intent signal 9 with "Codecov".

### Requirements

| ID | Requirement | Traces to |
|---|---|---|
| R1 | Every direct dependency in the 10 crates of `apps/api` (each crate's `Cargo.toml`; no `[workspace.dependencies]` exists) is raised to its latest stable release, majors included, and `apps/api/Cargo.lock` is regenerated. | Problem 1; Outcome 1; D2 |
| R2 | Every dependency and devDependency in `apps/web`, `apps/ducth-dev-website` and `packages/editor-prose` is raised to its latest stable release, majors included; each `pnpm-lock.yaml` is regenerated; `packageManager` is the latest stable pnpm in both apps; the `allowBuilds: core-js: set this to true or false` placeholder in both `pnpm-workspace.yaml` files is replaced by an explicit boolean. | Problem 1; Outcome 1; D2 |
| R3 | Build code changes forced by the upgrades keep behavior unchanged: the Rust API, the admin app and the reader site build, lint, typecheck and test green, with no fewer passing tests than before. No new features, no schema change. If an upgrade would need a schema change, Build stops and raises it. | Outcome 5; Out of scope |
| R4 | Constraint (D8): no major upgrade is silently deferred. If one is infeasible, Build stops and reports it to the owner. A held-back package is recorded in an exception list only after the owner decides, and each entry names the package, version kept, latest version, reason and the decision reference. | Outcome 1; signal 3; D2, D8 |
| R5 | The project's own Dockerfiles use current, explicitly tagged base images: `node:24-alpine` (D7) in `apps/web/Dockerfile` and `apps/ducth-dev-website/Dockerfile`; a pinned nginx stable tag (`nginx:<major.minor>-alpine`) instead of `nginx:alpine` in `apps/web/Dockerfile`; the Rust images stay at `rust:1.97` / `rust:1.97-slim` (D6) in `apps/api/Dockerfile` and `deployments/docker-swarm/apps/Dockerfile.fast`. Images in `deployments/**/docker-compose*.yaml` are not changed (D5). | Problem 1; Outcome 2; signal 6; D5, D6, D7 |
| R6 | CI uses the pinned stable Rust toolchain 1.97, defined once in `apps/api/rust-toolchain.toml` (`channel = "1.97"`), matching the `rust:1.97` images (D6). No workflow installs nightly. If an upgraded crate needs a newer Rust (MSRV above 1.97), Build stops and reports to the owner (D8). | Problem 2; D6, D8 |
| R7 | Every archived, deprecated, branch-pinned or outdated GitHub Action in `.github/workflows/*.yml` (outside `archived/`) is removed or replaced (see Design table); each remaining action is at its current major, and the same action has the same reference in every workflow. | Problem 2; Outcome 2; signal 7 |
| R8 | The CI run for this change's pull request contains neither "Node.js 20 is deprecated" nor "`set-output` command is deprecated". | Problem 2; Outcome 3; signal 8; D1(d) |
| R9 | The CI Rust coverage job runs all 234 currently `#[ignore]`d tests (210 + 14 + 2 testcontainer tests, 8 Supabase-stack tests) against Docker and a throwaway Supabase PostgreSQL 15 + Storage API stack, with the `BACKUP_IT_*` variables set so the real-stack tests do not pass vacuously. | Problem 3; Outcome 4; D1(a) |
| R10 | A CI job runs install, lint, typecheck, build (where the package has one), and tests with coverage for `apps/web`, `apps/ducth-dev-website` and `packages/editor-prose` on Node 24 (D7). `packages/editor-prose` gains a `lint` script (it has none today). | Problem 3; Outcome 4; D1(b), D4, D7 |
| R11 | Coverage is uploaded to Codecov only, with a reliable success signal: the upload fails the job on error, one upload per flag (`rust`, `web`, `website`, `editor-prose`). Coveralls is removed from the workflow and README. | Problem 3; Outcome 4; signal 9; D1(d), D3 |
| R12 | The coverage figure Codecov shows for the PR head commit matches the figure computed from the lcov files the CI run produced, within 1 percentage point. | Outcome 4; signal 9; D1(a)(b) |
| R13 | `README.md` shows one coverage badge, Codecov, which resolves and reflects the latest `main` commit after merge. | Outcome 4; signal 10; D1(c), D3 |
| R14 | Local and written artefacts follow the new tooling: `apps/api/take-coverage.sh` uses the same coverage command as CI; the dead grcov config `.github/action-rs/grcov.yml` is deleted; `docs/development/dependencies.md` records the toolchain/coverage setup and the exception list (R4); `docs/README.md` links it; `CHANGELOG.md` gets an Unreleased entry. | Outcome 1, 4; signal 3 |

## Design

### 1. Rust workspace (`apps/api`) — R1, R3

Upgrade per crate `Cargo.toml`, then `cargo update`. Majors held back today (from intent evidence) and where they bite:

| Crate(s) | From -> To | Affected code | Migration notes |
|---|---|---|---|
| `sea-orm`, `sea-orm-migration` (all 10 crates; migrations in `domain_auth`, `domain_backup`, `domain_mcp`, `domain_posts`, `domain_seo`) | 1.1.20 -> 2.0.x | entities, repositories, `*/migrations`, `test_helpers` | SeaORM 2.0 migration guide: `ExprTrait` import needed for `.eq()/.like()` on `Expr`; panicking APIs removed (e.g. `Insert::add`); `last_insert_id` is `Option`; pulls sqlx 0.9 and SeaQuery 1.x. Keep the existing (expanded/compact) entity format; do not convert to the new dense `#[sea_orm::model]` format (refactor = out of scope). Feature names (`sqlx-postgres`, `runtime-tokio-rustls`, `debug-print`) re-checked against 2.0. |
| `jsonwebtoken` (`domain_auth`, `domain_mcp`, `domain_media`, `domain_posts`, `gateway`; 7 source files) | 9.3.1 -> 12.x | JWT encode/decode, JWKS validation | Since 10.x a crypto backend must be chosen: enable exactly one of `aws_lc_rs` / `rust_crypto` in every crate that depends on it (use `rust_crypto` to avoid a C/CMake build dependency in `rust:1.97-slim`; Build may pick `aws_lc_rs` if `rust_crypto` lacks an algorithm in use). Check 11/12 changelog for `Validation` / `DecodingKey` API changes. |
| `reqwest` (`domain_auth`, `domain_backup`, `domain_media`, `domain_posts`, `domain_user`) | 0.12.28 -> 0.13.x | HTTP clients; `.query()/.form()` in `domain_user/src/handlers/supabase_admin_client.rs` | 0.13 makes rustls the default TLS and `query` / `form` opt-in features: add `query`/`form` where used; keep `json`, `multipart`. |
| `async-openai` (`domain_posts`) | 0.27 -> 0.43 | `handlers/ai/openai_client_from_env.rs`, `handlers/ai/models/models_handler.rs`, `handlers/post/translate/translate_handler.rs`, `handlers/vector_store/vector_store_pg.rs` | Request/response types were reorganised across 0.28–0.43; adapt imports and builders, keep request payloads identical. |
| `opentelemetry`, `opentelemetry-otlp`, `opentelemetry_sdk`, `tracing-opentelemetry` (`domain_posts`, used by `gateway`) | 0.30 -> 0.33 (and matching `tracing-opentelemetry`) | `domain_posts/src/observability.rs`, `domain_posts/src/domain/layers.rs`, `gateway/src/main.rs` | Upgrade the family in lockstep; adapt exporter/provider builder calls. |
| `tower-http` (`domain_auth`, `domain_posts`, `gateway`) | 0.6.11 -> 0.7.x | `tower_http::cors` and `fs`/`tracing` layers | Adapt `CorsLayer` / service builder signatures if changed; CORS policy values unchanged. |
| `sha2`, `hmac` (`domain_auth`, `domain_backup`, `domain_mcp`, `gateway`) | 0.10 -> 0.11, 0.12 -> 0.13 | `domain_auth/src/domain/secrets.rs`, `domain_mcp/src/infra/credential_store.rs`, `domain_mcp/src/domain/credential.rs`, digest users in `domain_backup`, `gateway` | digest 0.11: `KeyInit` import for `new_from_slice`; outputs are `hybrid-array` arrays (use `hex::encode` / `.as_slice()` where `{:x}` or `GenericArray` was used). Hash/HMAC values must be byte-identical (existing tests prove it). Upgrade both in one step. |
| `html5ever` + `markup5ever_rcdom` (`domain_posts`, `domain_seo`) | 0.27 -> 0.40.x, rcdom 0.3 -> matching release | `domain_posts/.../translate_handler.rs`, `domain_seo/src/handlers/head_assets/head_asset_validation.rs` | rcdom must be the release built for the chosen html5ever; adapt `parse_document` / `TreeSink` call sites. |
| `rand` (`domain_auth`, `domain_mcp`, `domain_posts`; 0.8 and 0.9.4 today) | -> latest | token/secret generation | Unify on one version; `thread_rng` -> `rng`, `gen` -> `random` renames. |
| every other direct dependency (`axum`, `async-graphql*`, `tokio`, `testcontainers`, `testcontainers-modules`, `base64`, `hex`, ...) | -> latest | as found | Build enumerates with `cargo update --dry-run --verbose` ("Unchanged ... (available: ...)") until none remain. |

Toolchain (R6): new file `apps/api/rust-toolchain.toml` with `[toolchain] channel = "1.97"`, `profile = "minimal"` and no `components` (CI adds `llvm-tools-preview` itself, so Docker builds never download it). 1.97 matches the `rust:1.97` images (D6); the Rust Dockerfiles keep that version. **D8 stop point:** if an upgraded crate's MSRV is above 1.97, Build stops and reports it to the owner, who decides whether to raise the toolchain (images and toolchain file together) or keep the crate back as a documented exception. Rustup on `ubuntu-latest` reads the file when cargo runs from `apps/api`, so no toolchain action is needed. The Docker images already ship 1.97, so the file costs no download there.

`domain_backup/src/infra/tests/fs_namespace_lock.rs` keeps its `cfg!(panic = "abort")` branch; on stable without `-Cpanic=abort` it is simply not taken.

### 2. JavaScript packages — R2, R3, R10

Each package stays standalone (own `pnpm-lock.yaml`, apps depend on `editor-prose` via `file:../../packages/editor-prose`). Upgrade with `pnpm up --latest` per package, editor-prose first. Majors and affected areas:

| Package(s) | From -> To | Affected code | Migration notes |
|---|---|---|---|
| `typescript` (all three) | 5.9 -> 7.0 | `tsconfig.json` x3 | 6.0 deprecations are errors in 7.0: remove `baseUrl` from `apps/web/tsconfig.json` (keep `paths` as `"@/*": ["./src/*"]`). `moduleResolution: bundler` stays valid. Add `"typecheck": "tsc --noEmit"` to `apps/web` (website and editor-prose already have it). |
| `eslint`, `@eslint/js` (web, website; new in editor-prose) | 9 -> 10 | `eslint.config.mjs` x2 (+1 new) | Already flat config; eslintrc removal does not affect us. `typescript-eslint`, `eslint-plugin-react-hooks` (exact pin `7.0.1` stays exact, bumped to latest), `eslint-plugin-react-refresh`, `globals` raised to versions supporting ESLint 10 and TypeScript 7. |
| `vitest`, `@vitest/ui` (all) | 4 -> 5 | `vitest.config.ts` x3, `src/test/setup.ts` | Add `@vitest/coverage-v8` (same version as vitest) to all three and a `coverage` block (see 4). |
| `@rsbuild/core`, `@rsbuild/plugin-react` (web, website) | 1 -> 2 | `rsbuild.config.ts` x2 | Follow the Rsbuild 2 migration guide (ESM-first, renamed options); output must keep the same `dist/` layout the Dockerfiles copy. |
| `@apollo/client` (web, website; 15 files) | 3.x -> 4.x | 12 root imports, `@apollo/client/link/context`, `@apollo/client/react/ssr`, `@apollo/client/testing` x2 | React hooks/`ApolloProvider` import from `@apollo/client/react`; `setContext` -> `SetContextLink`; SSR helper in `react/ssr` replaced per v4 guide; `MockedProvider` from `@apollo/client/testing/react`; add `rxjs` peer dependency; `ApolloError` checks -> v4 error classes; `new ApolloClient` needs an explicit `link`. |
| `graphql` (web, website) | 16 -> 17 | queries via `graphql-tag` | Only if `@apollo/client` 4 peer range accepts 17; otherwise D8 stop. |
| `jsdom` (all) | 29 -> 31 | test environment | none expected. |
| `lucide-react` (web, 30 files) | 0.476 -> 1.x | icon imports | 1.0 removed brand icons and renamed some; replace any removed import with the documented equivalent. |
| `i18next`, `react-i18next` (website) | 25 -> 27, 16 -> latest | i18n setup | follow release notes. |
| `mermaid` (editor-prose, exact pin `11.17.2`) | -> 12.x exact | mermaid renderer in `packages/editor-prose/src` | keep the exact pin style. |
| `@types/node` (website), `@opentelemetry/*` (website), `express`, `marked`, `zod`, `globals`, `@tiptap/*`, every other | -> latest | as found | `pnpm outdated` empty is the exit condition. |

`packages/editor-prose` lint (D4): add devDependencies `eslint`, `@eslint/js`, `typescript-eslint`, `globals`, and `eslint.config.mjs` modelled on `apps/ducth-dev-website/eslint.config.mjs` minus the React Refresh plugin; script `"lint": "eslint ."`. editor-prose has no bundle step; its "build" in CI is `typecheck` (it is consumed as TypeScript source).

Uniform scripts in all three `package.json`: `lint`, `typecheck`, `test`, `test:coverage` (`vitest run --coverage`); `build` in the two apps only.

### 3. Dockerfiles — R5

- `apps/web/Dockerfile`: `FROM node:24-alpine` (deps, builder), `FROM nginx:<stable major.minor>-alpine` (runner). `corepack enable pnpm` still works on Node 24 (corepack is bundled through Node 24).
- `apps/ducth-dev-website/Dockerfile`: `FROM node:24-alpine` (deps, builder, runner).
- `apps/api/Dockerfile`: stays `FROM rust:1.97 AS build` (only `as` -> `AS` casing normalised) and `FROM rust:1.97-slim` (D6).
- `deployments/docker-swarm/apps/Dockerfile.fast`: stays `FROM rust:1.97-slim` (D6).
- Unchanged: every `image:` in `deployments/**/docker-compose*.yaml` (D5).

### 4. CI workflow `.github/workflows/ci-my-cms.yml` — R6 to R13

File name kept (README CI badge links to it). Remove the "TEMPORARY DISABLED" comment, rename `name:` to `CI my-cms`, add top-level `permissions: contents: read`. Triggers unchanged (`pull_request` to `main`, `workflow_dispatch`), plus `push` to `main` so the Codecov badge (R13) has a `main` figure.

**Job `rust`** (`runs-on: ubuntu-latest`, `defaults.run.working-directory: apps/api`):

1. `actions/checkout@<current major>`.
2. `rustup component add llvm-tools-preview` (toolchain from `rust-toolchain.toml`).
3. `taiki-e/install-action@<current major>` with `tool: cargo-llvm-cov` (replaces `SierraSoftworks/setup-grcov` + grcov; works on stable, so no nightly per D6).
4. Supabase test stack (R9), reusing the owner's compose files unchanged:
   - `docker network create supabase_network`;
   - write a throwaway env file in `$RUNNER_TEMP` from `deployments/docker-swarm/supabase/.env.example`, with random `POSTGRES_PASSWORD`/`JWT_SECRET` and `ANON_KEY`/`SERVICE_ROLE_KEY` minted from that secret by `scripts/generate-jwt.sh`, and `EXPOSE_DB_PORT`/storage port set;
   - `docker compose -f deployments/docker-swarm/supabase/docker-compose.yaml -f deployments/docker-swarm/supabase/docker-compose.expose.yaml --env-file "$RUNNER_TEMP/supabase.env" up -d --wait db storage` (compose also starts `storage`'s `depends_on` services);
   - install PostgreSQL 15 client tools from the PGDG apt repo and put `/usr/lib/postgresql/15/bin` first on `PATH` (`real_capture.rs` requires it);
   - export `BACKUP_IT_DB_URL`, `BACKUP_IT_STORAGE_URL`, `BACKUP_IT_SERVICE_KEY` to `$GITHUB_ENV`;
   - guard step: fail if any `BACKUP_IT_*` is empty, if `pg_isready` fails, or if `curl -fsS $BACKUP_IT_STORAGE_URL/status` fails. This is what stops the 8 real-stack tests from passing vacuously (they only `eprintln!("skipped: ...")` and return).
5. `cargo llvm-cov --workspace --all-features --lcov --output-path lcov.info -- --include-ignored --test-threads=<N>` (`N` tuned by Build, start at 4, as in the backup-restore test report; Docker is preinstalled on `ubuntu-latest` for testcontainers). A test failure fails the job (no `--no-fail-fast` masking; keep `--no-fail-fast` only so all failures are listed).
6. `codecov/codecov-action@<current major>` with `token: ${{ secrets.CODECOV_TOKEN }}`, `files: apps/api/lcov.info`, `flags: rust`, `fail_ci_if_error: true`.
7. `if: always()` teardown: `docker compose ... down -v`.

**Job `js`** (matrix):

| `dir` | `flag` |
|---|---|
| `apps/web` | `web` |
| `apps/ducth-dev-website` | `website` |
| `packages/editor-prose` | `editor-prose` |

Steps: `actions/checkout`, `pnpm/action-setup@<current major>` (reads `packageManager`; editor-prose has none, so the action gets `version` from `apps/web/package.json` via `package_json_file`), `actions/setup-node@<current major>` with `node-version: 24`, `cache: pnpm`, `cache-dependency-path: ${{ matrix.dir }}/pnpm-lock.yaml`; then in `${{ matrix.dir }}`: `pnpm install --frozen-lockfile`, `pnpm lint`, `pnpm typecheck`, `pnpm run --if-present build`, `pnpm test:coverage`; then `codecov/codecov-action` with `files: ${{ matrix.dir }}/coverage/lcov.info`, `flags: ${{ matrix.flag }}`, `fail_ci_if_error: true`. A lint failure fails the job (lessons 2026-12-04).

Vitest coverage block (same in all three `vitest.config.ts`): `coverage: { provider: 'v8', reporter: ['text-summary', ['lcov', { projectRoot: '../..' }]], include: ['src/**'] }`. `projectRoot: '../..'` writes repo-relative `SF:` paths (`apps/web/src/...`) so Codecov never confuses same-named files across the two apps. No `codecov.yml` is added: flags come from the upload step, and Codecov's default total is what R12 checks (add one later only if the owner wants per-flag targets).

**Actions inventory (R7)** — all five workflows (outside `archived/`):

| Today | Where | Status | Replacement |
|---|---|---|---|
| `actions-rs/toolchain@v1` | ci | archived repo, Node 20, `set-output` | removed; `rust-toolchain.toml` + preinstalled rustup |
| `actions-rs/cargo@v1` | ci | archived repo, Node 20 | removed; plain `run: cargo ...` |
| `SierraSoftworks/setup-grcov@v1` | ci | `set-output`, grcov superseded | `taiki-e/install-action` (`cargo-llvm-cov`) |
| `coverallsapp/github-action@master` | ci | branch ref, Node 20; D3 | removed |
| `codecov/codecov-action@v4.0.1` | ci | old major, Node 20 | `codecov/codecov-action@<current major>` (v5 or newer) |
| `actions/checkout@v3` / `@v4` | all | v3 Node 20; mixed | one `actions/checkout@<current major>` everywhere |
| `docker/setup-qemu-action@v3.0.0` / `@v3` | release-my-cms-image / others | mixed | one `@<current major>` everywhere |
| `docker/setup-buildx-action@v3.3.0` / `@v3` | same | mixed | one `@<current major>` |
| `docker/login-action@v3.1.0` / `@v3` | same | mixed | one `@<current major>` |
| `docker/build-push-action@v5.3.0` / `@v6` | same | old major, mixed | one `@<current major>` |
| `docker/metadata-action@v5` | all release | check | `@<current major>` |
| new: `pnpm/action-setup`, `actions/setup-node`, `taiki-e/install-action` | ci | — | `@<current major>` |

Reference style: major tag (`@vN`) everywhere, the style the repo already uses. `<current major>` = major of `gh api repos/<owner>/<action>/releases/latest` at Build time. SHA pinning is a possible hardening step but is not asked for (see Risks).

### 5. README, scripts, docs — R13, R14

- `README.md`: delete the Coveralls badge (line 3); keep the Codecov badge `https://codecov.io/gh/doitsu2014/my-cms/branch/main/graph/badge.svg?token=7V6BYO0TJO` (the token is Codecov's public graph token, not the upload token); CI badge stays.
- `apps/api/take-coverage.sh`: replace the nightly/grcov body with `cargo llvm-cov --workspace --all-features --lcov --output-path lcov.info -- --include-ignored` (needs Docker; Supabase variables optional locally).
- Delete `.github/action-rs/grcov.yml` (only consumer was grcov).
- New `docs/development/dependencies.md`: Rust version 1.97 and where it is pinned (toolchain file + two Dockerfiles must match), Node 24, how CI coverage runs (stack, flags), how to reproduce locally, and the **Exceptions** table (`Package | Kept | Latest | Reason | Owner decision`), "None" if empty. Linked from `docs/README.md` under development.
- `CHANGELOG.md` `[Unreleased]` -> `### Changed`: one entry for the dependency/CI/coverage update.

### Files touched (summary)

`apps/api/*/Cargo.toml` (10), `apps/api/Cargo.lock`, Rust sources listed in §1, new `apps/api/rust-toolchain.toml`, `apps/api/Dockerfile`, `apps/api/take-coverage.sh`, `deployments/docker-swarm/apps/Dockerfile.fast`; for each of the three JS packages `package.json`, `pnpm-lock.yaml`, `vitest.config.ts`, sources listed in §2; `apps/web/tsconfig.json`, both `pnpm-workspace.yaml`, both `rsbuild.config.ts`, both `eslint.config.mjs`, new `packages/editor-prose/eslint.config.mjs`, two Node Dockerfiles; `.github/workflows/{ci-my-cms,publish-github-release-images,release-my-cms-admin-image,release-my-cms-ducth-dev-website-image,release-my-cms-image}.yml`; deleted `.github/action-rs/grcov.yml`; `README.md`, `CHANGELOG.md`, `docs/README.md`, new `docs/development/dependencies.md`. No database or API contract change.

## Diagrams

Use case:

```mermaid
flowchart LR
  Owner([Repository owner])
  Contributor([Contributor / coding agent])
  Releaser([Release workflow runner])
  UC1((Keep deps current<br/>R1 R2 R4))
  UC2((Open PR and get green CI<br/>R3 R8 R9 R10))
  UC3((Read a correct coverage figure<br/>R11 R12 R13))
  UC4((Build release images<br/>R5 R7))
  Owner --> UC1
  Owner --> UC3
  Contributor --> UC2
  Contributor --> UC3
  Releaser --> UC4
```

Changed flow: CI run on a pull request (`ci-my-cms.yml`):

```mermaid
sequenceDiagram
  participant GH as GitHub Actions
  participant R as job rust (apps/api)
  participant S as Supabase stack (db + storage, docker compose)
  participant J as job js (matrix: web, website, editor-prose)
  participant C as Codecov
  GH->>R: pull_request / push main
  GH->>J: pull_request / push main
  R->>R: rustup reads rust-toolchain.toml (1.97), add llvm-tools-preview
  R->>R: taiki-e/install-action cargo-llvm-cov
  R->>S: docker network create; compose up --wait db storage
  R->>R: install pg15 client; export BACKUP_IT_*
  R->>S: guard: pg_isready + GET /status
  alt stack not ready or vars empty
    R-->>GH: fail job
  end
  R->>R: cargo llvm-cov ... -- --include-ignored (testcontainers + real-stack tests)
  R->>C: codecov-action files=apps/api/lcov.info flags=rust fail_ci_if_error=true
  C-->>R: upload accepted (else job fails)
  R->>S: compose down -v (always)
  J->>J: pnpm/action-setup, setup-node 24, install --frozen-lockfile
  J->>J: lint, typecheck, build if present, vitest run --coverage
  J->>C: codecov-action files=<dir>/coverage/lcov.info flags=<flag> fail_ci_if_error=true
  C-->>J: upload accepted (else job fails)
  C->>C: merge flags into commit total (README badge on main)
```

Class, ER and state diagrams: none; the change alters no domain model, schema or state machine.

## Acceptance criteria

Baseline: run 49701514650 (`gh run view 49701514650 --log`). `<PR run>` = the CI run for this change's pull request head.

- **AC1 (R1, R4):** `cd apps/api && cargo update --dry-run --verbose 2>&1 | grep -E "Unchanged|Updating|Upgrading"` prints no line for any direct dependency of the 10 crates, except packages listed in the Exceptions table of `docs/development/dependencies.md`.
- **AC2 (R1):** `cd apps/api && grep -hE '^(sea-orm|sea-orm-migration|jsonwebtoken|reqwest|async-openai|opentelemetry|tower-http|sha2|hmac|html5ever) ' */Cargo.toml` shows only versions with majors `2`, `12`, `0.13`, `0.43`, `0.33`, `0.7`, `0.11`, `0.13`, `0.40` (or newer), and `cd apps/api && cargo build --all-features` exits 0.
- **AC3 (R2, R4):** In each of `apps/web`, `apps/ducth-dev-website`, `packages/editor-prose`: `pnpm outdated` exits 0 with empty output, or lists only Exceptions-table entries; `grep -c "set this to true or false" apps/*/pnpm-workspace.yaml` prints 0 for both files.
- **AC4 (R2):** `jq -r '.devDependencies.typescript, .devDependencies.vitest' apps/web/package.json` shows majors `7` and `5`; `jq -r '.devDependencies.eslint, .devDependencies["@rsbuild/core"], .dependencies["@apollo/client"]' apps/web/package.json apps/ducth-dev-website/package.json` shows majors `10`, `2`, `4`.
- **AC5 (R3):** Given the PR head, when `cd apps/api && cargo test --all --all-features -- --include-ignored` runs with Docker and `BACKUP_IT_*` set, then it exits 0 and the sum of "passed" over all `test result:` lines is at least baseline passed + 234.
- **AC6 (R3):** In `apps/web` and `apps/ducth-dev-website`: `pnpm build`, `pnpm lint`, `pnpm typecheck`, `pnpm test` each exit 0; in `packages/editor-prose`: `pnpm lint`, `pnpm typecheck`, `pnpm test` each exit 0. A lint failure is recorded as a failure, not waived.
- **AC7 (R3):** `git diff main --name-only --diff-filter=A -- apps/api | grep -i migration` prints nothing (no new schema migration; existing migration files may change only for sea-orm 2 API syntax, and `gateway/src/migration_tests.rs` and `domain_backup/src/migrations/tests.rs` pass under `--include-ignored`), and the per-package test counts in AC5/AC6 are not lower than on `main` (`--include-ignored` counts for Rust; `vitest run` totals for JS).
- **AC8 (R4):** `docs/development/dependencies.md` contains an "Exceptions" table with columns Package, Kept, Latest, Reason, Owner decision; every row has a non-empty Owner decision reference, or the table says "None".
- **AC9 (R5):** `grep -h '^FROM' apps/web/Dockerfile apps/ducth-dev-website/Dockerfile apps/api/Dockerfile deployments/docker-swarm/apps/Dockerfile.fast | awk '{print $2}' | sort -u` prints exactly `nginx:<n>.<n>-alpine`, `node:24-alpine`, `rust:1.97`, `rust:1.97-slim`; no `node:20`, no bare `nginx:alpine`.
- **AC10 (R5):** `docker build apps/api`, `docker build --build-context editor-prose=packages/editor-prose apps/web` and `docker build --build-context editor-prose=packages/editor-prose apps/ducth-dev-website` each exit 0 (or the release workflows' build steps succeed on a `workflow_dispatch` run).
- **AC11 (R5):** `git diff main -- 'deployments/**/docker-compose*.yaml'` is empty.
- **AC12 (R6):** `grep -E '^channel' apps/api/rust-toolchain.toml` prints `channel = "1.97"`; `grep -h '^FROM rust' apps/api/Dockerfile deployments/docker-swarm/apps/Dockerfile.fast | awk '{print $2}' | sort -u` prints exactly `rust:1.97` and `rust:1.97-slim`; `grep -rn nightly .github/workflows/*.yml` prints nothing; the `<PR run>` rust job log shows `rustc 1.97.` (matched by `grep -E 'rustc 1\.97\.[0-9]+'`) and no `-nightly`.
- **AC13 (R7):** `grep -nE 'actions-rs/|coverallsapp/|SierraSoftworks/setup-grcov|uses:.*@(master|main)\b' .github/workflows/*.yml` prints nothing.
- **AC14 (R7):** `grep -hoE 'uses: *[^ #]+' .github/workflows/*.yml | sed 's/uses: *//' | grep -v '^\./' | sort -u | cut -d@ -f1 | uniq -d` prints nothing (every action has exactly one reference across workflows).
- **AC15 (R7):** For each action `a@vN` from AC14's list, `gh api repos/$(echo a | cut -d/ -f1-2)/releases/latest --jq .tag_name` has major `N`; and `actionlint .github/workflows/*.yml` (e.g. `docker run --rm -v "$PWD:/repo" -w /repo rhysd/actionlint:latest`) exits 0.
- **AC16 (R8):** `gh run view <PR run> --log | grep -cE 'Node.js 20 is deprecated|set-output. command is deprecated'` prints 0, and `gh run view <PR run> --json conclusion -q .conclusion` prints `success`.
- **AC17 (R9):** In the `<PR run>` rust job log: the guard step passes; every `test result:` line reports `0 ignored`; `grep -c 'skipped: BACKUP_IT_'` is 0; the test summary lists `capture_writes_a_verifying_encrypted_package_and_flags_a_changed_object` as `ok`.
- **AC18 (R10):** The `<PR run>` shows three `js` matrix jobs (`apps/web`, `apps/ducth-dev-website`, `packages/editor-prose`), each `success`, each log containing the lint, typecheck, test-with-coverage steps, and a `build` step for the two apps.
- **AC19 (R11):** `grep -n 'fail_ci_if_error: true' .github/workflows/ci-my-cms.yml` matches every `codecov/codecov-action` step (count equal to `grep -c codecov/codecov-action`); in the `<PR run>`, each upload step succeeds and logs a Codecov upload/processing success line; `curl -s "https://api.codecov.io/api/v2/github/doitsu2014/repos/my-cms/commits/<head sha>/" ` lists uploads for flags `rust`, `web`, `website`, `editor-prose`.
- **AC20 (R11, R13):** `grep -ci coveralls README.md .github/workflows/*.yml` prints 0 for every file.
- **AC21 (R12):** Let `L` = sum of `LH` / sum of `LF` over `apps/api/lcov.info` and the three `coverage/lcov.info` artefacts of the `<PR run>` (or regenerated locally from the same commit with the same commands). Then `totals.coverage` from the Codecov commit API for `<head sha>` is within 1 percentage point of `100*L`.
- **AC22 (R13):** After merge, `curl -sIL "https://codecov.io/gh/doitsu2014/my-cms/branch/main/graph/badge.svg?token=7V6BYO0TJO"` returns HTTP 200 with `content-type: image/svg+xml`, and the percentage in the SVG equals Codecov's `main` head commit total; `grep -c 'badge' README.md` = 2 (CI + Codecov).
- **AC23 (R14):** `grep -cE 'grcov|nightly|RUSTC_BOOTSTRAP' apps/api/take-coverage.sh` prints 0 and the script contains `cargo llvm-cov`; `test -e .github/action-rs/grcov.yml` fails; `grep -n 'dependencies.md' docs/README.md` matches; `CHANGELOG.md` `[Unreleased]` has an entry naming the dependency/CI/coverage update.

## Risks

- **critical — D8 stop points (compatibility).** Likely blockers: (1) `typescript-eslint` support for TypeScript 7 (TS 7 drops the old compiler API that typed linting uses); (2) `@apollo/client` 4 peer range vs `graphql` 17; (3) ESLint 10 support in `eslint-plugin-react-hooks` / `eslint-plugin-react-refresh`; (4) async-openai 0.43 and sea-orm 2 breadth. Build must stop and report each one with evidence, never defer silently (R4/AC8).
- **critical — authentication code (security).** jsonwebtoken 9 -> 12 (crypto backend choice), hmac/sha2 digest 0.11, rand and reqwest TLS defaults touch JWT validation, admin/OAuth secrets and MCP credential hashing. Existing tests must pass unchanged. A changed hash/HMAC output would invalidate stored credentials. Human review of the diffs in `domain_auth`, `domain_mcp`, `gateway` is required before merge.
- **regulated-adjacent — data.** sea-orm 2 / sqlx 0.9 change query building and type mapping. No schema change is allowed (R3); any migration diff is a stop. The backup/restore real-stack tests (R9) now guard capture/restore behavior in CI.
- **Security — CI secrets and stack.** The Supabase CI stack uses throwaway, randomly generated secrets in `$RUNNER_TEMP`, never repo secrets; nothing is pushed. `CODECOV_TOKEN` is used only by the upload steps. Top-level `permissions: contents: read` narrows the CI token. Pull requests from forks get no `CODECOV_TOKEN`, so the upload with `fail_ci_if_error: true` would fail there. The repo is single-owner today, so this is accepted; revisit if fork PRs appear.
- **Security — action pinning.** Major tags (`@vN`) are mutable; SHA pinning is stronger but was not requested. Noted for the owner; not in scope.
- **Compatibility — CI duration and flakiness.** 234 testcontainer/Supabase tests add many containers; `--test-threads` must be tuned so the runner does not exhaust memory. Real-stack tests replace the stack's whole content, so they rely on their own serialisation (module docs). The compose stack needs `supabase_network` and `storage`'s `depends_on` services; if `.env.example` lacks values needed for `up --wait`, Build fills them in the CI env file, not in the compose files (D5).
- **Compatibility — images.** Node 24 still bundles corepack (removed from Node 25); a later Node bump must replace `corepack enable`. A newer `nginx` tag may change default config: `apps/web/nginx.conf` is copied over the default, so the impact should be small. Check the `/backup` proxy (lessons 2026-12-04) in the built image.
- **Compatibility — coverage number changes.** Switching grcov to cargo-llvm-cov, adding the 234 tests and adding JS flags will move the published percentage. That is the intended fix (D1), not a regression.
- **Rust version (resolved by D6).** The toolchain and images stay on 1.97. An upgraded crate with MSRV above 1.97 is a D8 stop, not a silent bump. The owner may raise the Rust version later in a separate decision.
- **editor-prose build gate (accepted design).** D4 asks for "build" on editor-prose, which has no bundle step. This spec uses `typecheck` as its build gate and adds ESLint for its lint gate (new devDependencies).

## Skills applied

none. No organization skill covers dependency upgrades or CI. `ui-ux-design` was not loaded because the intent has no UI. The project agent extension `.dtech-aidlc/agents/dtech-aidlc-designer.md` was read; its only guidance concerns UI-facing intents. The lessons in `.dtech-aidlc/lessons.md` (2026-12-04: lint failures are failures; `/backup` same-origin proxy) were applied in R3/AC6 and Risks.

## Screen designs

Not applicable. This is a non-UI intent: it changes dependencies, Dockerfiles, CI workflows and coverage reporting, and adds no screen or interaction. Any UI change forced by an upgrade (for example a renamed `lucide-react` icon) must look and behave the same (R3). No mockup was produced, and nothing conflicted with producing one.
