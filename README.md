[![API CI](https://github.com/doitsu2014/my-cms/actions/workflows/ci-my-cms.yml/badge.svg)](https://github.com/doitsu2014/my-cms/actions/workflows/ci-my-cms.yml)
[![codecov](https://codecov.io/gh/doitsu2014/my-cms/branch/main/graph/badge.svg?token=7V6BYO0TJO)](https://codecov.io/gh/doitsu2014/my-cms)

![My-CMS architecture overview](docs/assets/my-cms-repository-thumbnail.jpg)

# My-CMS

My-CMS is a self-hosted, API-first publishing platform. It provides a Rust gateway API, a React administrative console, a public reader website, and a self-hosted Supabase platform for PostgreSQL, authentication, and object storage.

The current backend is a **pluggable domain-service workspace**. One deployable `my-cms-api` binary composes the posts, authentication, media, and user domains behind consistent HTTP, authorization, migration, and tracing boundaries.

## What is included

- **Content API** — REST endpoints for posts, categories, media, and users, plus public immutable and authenticated mutable GraphQL endpoints.
- **Editorial workflow** — a React 19 admin interface with DaisyUI, Tailwind CSS, TipTap, Apollo Client, Supabase authentication, and shared `editor-prose` rendering.
- **Public reader** — the `ducth-dev-website` React application reads the public GraphQL API and renders the same prose package used by the admin.
- **Domain-owned backend** — posts own content, categories, tags, translations, GraphQL contribution, and canonical migrations; media owns Supabase Storage access; users own Supabase Admin operations; auth owns JWT verification.
- **Post translation** — your own AI platform translates a post through MCP (`get_post`, then `save_post_translation`); the server validates and stores it and calls no AI provider. See [Post translation](docs/features/ai-translation.md).
- **AI autocomplete** — optional, off-by-default one-sentence suggestions in article and translation bodies, configured by an administrator with a provider, endpoint, encrypted write-only API key and fetched or manual model id. See [AI autocomplete](docs/features/ai-autocomplete.md).
- **Self-hosted platform** — Docker Compose runs Supabase (PostgreSQL + pgvector, GoTrue, Storage, Kong, Studio, and supporting services), Traefik, Jaeger, the API, and both web apps.

## Architecture

```mermaid
flowchart TB
    Admin["Admin web app\nReact + Rsbuild"]
    Reader["Public reader\nducth-dev-website"]
    Client["API clients"]
    Proxy["Traefik\nlocal routing and edge concerns"]

    Admin --> Proxy
    Reader --> Proxy
    Client --> Proxy
    Proxy --> Gateway

    subgraph API["my-cms-api gateway binary (Axum)"]
        Gateway["Gateway composition root\nhealth endpoints • startup checks\nshared middleware • migration orchestration"]
        Contract["domain_interface\nDomainService contract\nDomainContext • route and migration descriptors"]
        Posts["domain_posts\nREST • GraphQL • categories • translations\nSeaORM entities and migrations"]
        Auth["domain_auth\nSupabase JWT validation\nwriter/admin authorization"]
        Media["domain_media\nmedia and bucket APIs\nSupabase Storage adapter"]
        Users["domain_user\nuser administration\nSupabase Admin adapter"]

        Gateway --> Contract
        Contract --> Posts
        Contract --> Auth
        Contract --> Media
        Contract --> Users
    end

    subgraph Supabase["Self-hosted Supabase platform"]
        Database[("PostgreSQL + pgvector")]
        GoTrue["GoTrue\nusers and JWTs"]
        Storage["Storage\nS3-compatible object API"]
    end

    Posts --> Database
    Auth --> GoTrue
    Users --> GoTrue
    Media --> Storage
    Jaeger["Jaeger\nlocal observability service"]
```

### How requests are composed

At startup, the gateway creates one database connection and builds immutable and mutable GraphQL schemas. It asks each registered `DomainService` for route registrations, then merges them into three route groups:

| Route group | Who can use it | Examples |
| --- | --- | --- |
| Public | Anyone | `/health`, public media, `/posts/graphql/immutable` |
| Protected | CMS writers and administrators with a valid Supabase JWT | post and category CRUD (with translations), `/posts/graphql/mutable`, media operations |
| Administrator | CMS administrators with a valid Supabase JWT | user management and media bucket management |

The gateway applies cross-cutting authentication and cookie handling once, rather than embedding them in every domain router. It also collects domain migration descriptors and runs their migrations against the shared connection. The operator CLI is available as `my-cms-api migrate up`, `down`, `status`, or `--list`.

For the detailed source map and API route topology, see [Software architecture](docs/architecture/software-architecture.md).

## Repository layout

```text
my-cms/
├── apps/
│   ├── api/                       Rust Cargo workspace
│   │   ├── gateway/               `my-cms-api` composition root and migration CLI
│   │   ├── domain_interface/      Stable contract for domain services
│   │   ├── domain_posts/          Content, GraphQL, translations, migrations
│   │   ├── domain_auth/           Supabase JWT authentication
│   │   ├── domain_media/          Media and bucket service
│   │   └── domain_user/           User administration service
│   ├── web/                       React administrative application
│   └── ducth-dev-website/         Public reader website
├── packages/editor-prose/         Shared rich-text presentation package
├── deployments/
│   ├── docker-swarm/              Local Supabase, apps, and Traefik Compose stacks
│   └── k8s/                       Helm charts
├── docs/                          Architecture and feature documentation
└── aidlc/                         AI-DLC method, intents, and project knowledge
```

## Technology

| Area | Current implementation |
| --- | --- |
| API | Rust, Axum 0.8, Tokio, SeaORM 1.1, async-graphql 7 |
| Backend structure | Gateway composition root plus `DomainService` implementations |
| Data | PostgreSQL + pgvector through self-hosted Supabase |
| Authentication | Supabase GoTrue JWTs, with writer and administrator role gates |
| Media | Supabase Storage API and image delivery endpoints |
| Admin | React 19, TypeScript, Rsbuild, DaisyUI 5, Tailwind CSS 4, TipTap, Apollo Client |
| Public web | React 19, Rsbuild, React Router, i18next, Express production server |
| Operations | Docker Compose, Traefik, Jaeger, GitHub Actions |

## Run locally

The local environment uses three independent Compose stacks connected through the external `supabase_network`: Supabase, application services, and Traefik. The reset scripts are intended for local development; a full reset removes the relevant local volumes.

```bash
cd deployments/docker-swarm

# One time: create the shared Docker network.
./bootstrap.sh

# Create local configuration files and set real development secrets.
cp supabase/.env.example supabase/.env
cp apps/.env.example apps/.env
cp traefik/.env.example traefik/.env

# Start Supabase and the reverse proxy, then the API, admin, reader, and Jaeger.
./supabase/reset.sh
./apps/reset.sh
```

The shared `POSTGRES_PASSWORD`, `JWT_SECRET`, `ANON_KEY`, and `SERVICE_ROLE_KEY` values in `supabase/.env` and `apps/.env` must match. See the [local Docker stack guide](deployments/docker-swarm/README.md) for prerequisites, restart-only commands, direct port exposure, and routing details.

| Local address | Service |
| --- | --- |
| `http://localhost:8989` | My-CMS API |
| `http://localhost:3002` | Admin web app |
| `http://localhost:3001` | Public reader website |
| `http://localhost:16686` | Jaeger UI |
| `http://localhost:8080` | Traefik dashboard |

## Develop and verify

Backend commands run from `apps/api`; frontend commands run from their application directory.

```bash
# API workspace
cd apps/api
cargo check
cargo test
cargo fmt -- --check
cargo clippy

# Inspect or apply domain-owned migrations through the gateway binary
cargo run -p gateway --bin my-cms-api -- migrate status
cargo run -p gateway --bin my-cms-api -- migrate up

# Admin frontend
pnpm --dir ../web test
pnpm --dir ../web build

# Public reader
pnpm --dir ../ducth-dev-website test
pnpm --dir ../ducth-dev-website build
```

## Encryption key settings

One key encrypts new backup packages and the stored AI provider key. It is a file, never an environment value: a regular file (no symlink) of at most 4 KiB with the base64 of 32 bytes and mode 0600 or 0400. Create it with `openssl rand -base64 32`. Its id is worked out from the key (`cms-` and 16 hex characters), so there is no id to choose; the API logs it once at start.

| Key | Default or required value | Notes |
| --- | --- | --- |
| `CMS_ENCRYPTION_KEY_FILE` | default `/run/secrets/cms_encryption_key` | The one key. Required for backup and for saving AI provider keys. Keep an offline copy: without it, packages and the stored provider key cannot be decrypted. |
| `CMS_PREVIOUS_ENCRYPTION_KEY_FILE` | optional | The key before it, only while you replace the key. It opens old data and never encrypts. If it is set but unusable, both features are unavailable. |
| `BACKUP_ENCRYPTION_KEY_FILE` | default `/run/secrets/backup_encryption_key`, used only when the id is set | **Transition only.** Old backup key. Opens old packages, never encrypts. |
| `BACKUP_ENCRYPTION_KEY_ID` | optional | **Transition only.** Id of the old backup key, as written in the old packages. A file setting without an id is an error. |
| `AI_ENCRYPTION_KEY_FILE` | default `/run/secrets/ai_encryption_key`, used only when the id is set | **Transition only.** Old AI key. Opens the stored provider key, never encrypts. |
| `AI_ENCRYPTION_KEY_ID` | optional; `ai-key-1` in the Compose transition file | **Transition only.** Id of the old AI key. A file setting without an id is an error. |
| `AI_PREVIOUS_ENCRYPTION_KEY_FILE` | optional, needs its id | **Transition only.** The AI key before the old one, if a rotation was left unfinished. |
| `AI_PREVIOUS_ENCRYPTION_KEY_ID` | optional, needs its file | **Transition only.** Id of that key. |

An empty value counts as not set. An old key is never used in place of the one key. A missing or unusable key never stops the CMS and nothing is stored unencrypted: `GET /backup/status` reports `disabled` with `KEY_UNAVAILABLE`, `GET /ai/settings` reports `keyStorageAvailable: false`, and the API log names the setting and a code. An unusable old backup key affects only backup, and an unusable old AI key only AI. Deployments with separate backup and AI keys follow the [upgrade steps](deployments/docker-swarm/README.md#upgrade-to-one-encryption-key).

## Backup and restore configuration

Backup and restore is administrator-only. It backs up and restores the database (app schemas plus the `auth` users, identities and sessions) and Supabase Storage objects of an allowlisted instance, as one encrypted ZIP package (AES-256-GCM, a per-package data key wrapped by the [encryption key](#encryption-key-settings)). It is off unless `BACKUP_ENABLED=true`; a missing or invalid setting never stops the CMS: backup is disabled with `INVALID_CONFIG`, or with `KEY_UNAVAILABLE` when all other settings are valid but the encryption key cannot be used, and `GET /backup/status` reports the reason. The `/backup/**` routes sit behind the administrator auth layer, a request timeout and a header-size limit. Bearer tokens are the only accepted credential.

Transport: when the gateway binds a loopback `HOST` (`127.0.0.1`, `::1`) the strict loopback Host check applies. Any other bind (the Compose stack uses `HOST=0.0.0.0`) is the proxied transport: it needs `BACKUP_ALLOWED_HOSTS` and a request that carries exactly one `X-Forwarded-Proto: https` from the trusted proxy, else `403 TLS_REQUIRED`. The API port is published on `127.0.0.1` only, so that header can come only from Traefik. A package holds password hashes and is encrypted, but treat the encryption key and the instances file as secrets.

Every setting below is read by `apps/api/domain_backup/src/domain/config.rs`. Settings marked fixed accept only the owner-approved value; any other value disables backup with `INVALID_CONFIG`.

| Key | Default or required value | Notes |
| --- | --- | --- |
| `BACKUP_ENABLED` | default: unset (disabled, `NOT_CONFIGURED`) | Must be exactly `true` to enable. |
| `BACKUP_INSTANCES_FILE` | default `/run/secrets/backup_instances` | JSON array of instances (`id`, `label`, `environment` `local`/`staging`/`production`, `db_url`, `storage_url`, `service_role_key`, `app_schemas`). A Docker secret; on Unix the file mode must be 0600 or 0400. Non-`local` instances need `sslmode=require` or `verify-full` and an `https` Storage URL. Restore into `production` is disabled in code. |
| `BACKUP_STORAGE_ROOT` | required when enabled | Absolute, link-free, private (mode 0700) directory for packages, uploads and restore temp files (the `backup_staging` volume). |
| `BACKUP_ALLOWED_ORIGINS` | required when enabled | Comma-separated exact origins, for example `http://localhost:3002`; no wildcard. |
| `BACKUP_ALLOWED_HOSTS` | required for a non-loopback bind | Comma-separated Host names (optional `:port`) the proxy forwards, for example `cms-api.ducth.dev`. |
| `BACKUP_REQUEST_TIMEOUT_SECS` | required when enabled; owner-approved value `30` | Ingress timeout (CFG-17). The API answers 408 `REQUEST_TIMEOUT` past it, except for `POST /backup/packages` and an uploaded part, which use `BACKUP_UPLOAD_TIMEOUT_SECS`. |
| `BACKUP_MAX_HEADER_BYTES` | required when enabled; owner-approved value `16384` | Header-size limit (CFG-18), name plus value bytes of all headers. The API answers 431 `HEADER_TOO_LARGE` over it, before authentication. |
| `BACKUP_MAX_STORAGE_OBJECTS` | default `10000`, range 1..100000 | Maximum Storage objects in one backup; more fails the job. |
| `BACKUP_UPLOAD_TIMEOUT_SECS` | default `600`, range 10..3600 | Deadline of one uploaded part, or of a whole package sent with `POST /backup/packages`. |
| `BACKUP_JOB_DEADLINE_SECS` | default `600`, range 60..3600 | Budget of one job step (capture, package, each restore step, rollback). |
| `BACKUP_ALLOC_MAX_BYTES` | default `268435456`, range 1 MiB..256 MiB | Largest package or upload. |
| `BACKUP_TOTAL_MAX_BYTES` | default `1073741824`, at least `BACKUP_ALLOC_MAX_BYTES` | Total bytes across allocations. |
| `BACKUP_STAGING_EXPIRY_SECS` | default `86400` (fixed) | Allocation expiry, 24 h (uploads; created packages are kept 30 days). |
| `BACKUP_ORPHAN_GRACE_SECS` | default `3600` (fixed) | Orphan grace, 1 h. |
| `BACKUP_SWEEP_INTERVAL_SECS` | default `900` (fixed) | Sweep period, 15 min. |
| `BACKUP_CLEANUP_MAX_ATTEMPTS` | default `3` (fixed) | Cleanup retries. |
| `BACKUP_CLEANUP_BACKOFF_SECS` | default `60` (fixed) | Cleanup backoff, 1 min. |
| `BACKUP_MAX_CONCURRENT_JOBS` | default `1` (fixed) | One queued or running job. |
| `BACKUP_RETENTION_DAYS` | default `30` (fixed) | Audit and job retention. |
| `BACKUP_ESCALATION_OWNER` | default `project_owner` (fixed) | Escalation owner shown in status. |

The operator CLI `my-cms-api backup decrypt <package.zip> <out-dir>` verifies and decrypts a package offline with the encryption key, the old backup key, or both (see [reading a package offline](deployments/docker-swarm/README.md#reading-a-package-offline)); any other `backup` subcommand prints usage and exits non-zero. See `docs/features/backup-restore.md` for the restore drill.

Backup tables use their own migration table, `seaql_migrations_backup`; the backup migrations run on every `migrate up` and gateway start, whether or not backup is enabled. `my-cms-api migrate down` and `migrate status` cover the posts migrator only; `migrate --list` prints the posts, SEO, AI and backup identities in that order.

## AI autocomplete configuration

AI autocomplete in the admin editor is configured in **AI settings** (`/admin/ai-settings`) by an administrator: provider (OpenAI API or Anthropic API), endpoint URL, write-only provider API key, server-side **Fetch models**, and a model chosen from the fetched list or typed manually. The provider key is encrypted in PostgreSQL (`ai_provider_settings`) with AES-256-GCM under the [encryption key](#encryption-key-settings); it is never returned to the browser, stored in environment variables or written to logs. Draft text is sent only after explicit per-editor consent (off by default), and suggestion requests are limited to 10 per minute per authenticated user through a shared PostgreSQL sliding window.

There are no other AI settings in the environment. Without a usable encryption key, `GET /ai/settings` reports `keyStorageAvailable: false`, saving a provider key gives 503 `AI_KEY_UNAVAILABLE`, and a stored key that cannot be opened gives 409 `AI_CREDENTIAL_UNREADABLE`.

Move a stored provider key from an old key to the encryption key with the operator CLI `my-cms-api ai rotate-credentials` (uses `DATABASE_URL` and the mounted keys, re-encrypts in one transaction, prints counts only and is safe to repeat). See [AI autocomplete](docs/features/ai-autocomplete.md) for provider setup, key permissions, rotation, backup and lost-key recovery.

AI tables use their own migration table, `seaql_migrations_ai`; the AI migrations run on every `migrate up` and gateway start. `my-cms-api migrate down` and `migrate status` still cover the posts migrator only; `migrate --list` prints the posts, SEO, AI and backup identities in that order.

## Documentation and change process

- [Documentation index](docs/README.md) — entry point for current project documentation.
- [Software architecture](docs/architecture/software-architecture.md) — workspace, gateway, and domain ownership details.
- [Post translation](docs/features/ai-translation.md) — MCP save flow, validation, and replace behaviour.
- [AI autocomplete](docs/features/ai-autocomplete.md) — provider setup, encrypted credential storage and rotation, consent/privacy, shortcuts and the manual compatibility matrix.
- [Editor prose contract](docs/features/editor-prose-contract.md) — shared TipTap reader rendering across the admin and public website.
- [Agent workflow](docs/development/agent-team.md) — Claude Code and AI-DLC delivery rules.
- [Project knowledge](aidlc/spaces/default/knowledge/aidlc-shared/) — current requirements migrated from the removed spec tree.
- [Postman collection](docs/postman_collection/) — REST and GraphQL request examples.
- [Local Docker stack](deployments/docker-swarm/README.md) — Compose setup and operational commands.
- [Changelog](CHANGELOG.md) — released changes.

## License

Released under the terms of the [LICENSE](LICENSE) file (MIT OR Apache-2.0).
