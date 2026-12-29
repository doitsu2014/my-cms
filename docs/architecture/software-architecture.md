# Software architecture

## Architectural position

My-CMS is a modular monolith. It is deployed as one Rust API process, but its
business capabilities live in independent domain crates. The `gateway` is a
thin composition root, not the place for feature logic. Domains can evolve
independently while operations, authentication, and the public API retain one
coherent boundary.

```mermaid
flowchart LR
  Admin["Admin app\napps/web"] -->|"REST + authenticated GraphQL"| Gateway
  Site["Ducth.dev website\napps/ducth-dev-website"] -->|"public GraphQL"| Gateway
  subgraph API["apps/api — one deployable Rust workspace"]
    Gateway["gateway\ncomposition root"]
    Interface["domain_interface\nstable domain contract"]
    Posts["domain_posts\nposts, categories, translations, GraphQL"]
    Auth["domain_auth\nauthorization server + CMS token layer"]
    Media["domain_media\nstorage and buckets"]
    Users["domain_user\nSupabase GoTrue administration"]
    Gateway --> Interface
    Interface --> Posts
    Interface --> Auth
    Interface --> Media
    Interface --> Users
  end
  Posts --> DB[("Supabase PostgreSQL\nSeaORM")]
  Media --> Storage["Supabase Storage"]
  Users --> GoTrue["Supabase GoTrue"]
  Auth --> GoTrue
```

The public website and admin are separate React/RSBuild applications. They
share API content and the rendered-article contract, but are independently
built and deployed.

## Backend composition

`apps/api/gateway/src/main.rs` creates a `Vec<Box<dyn DomainService>>` at
startup. The current manifest registers:

| Domain | Responsibility | External state |
| --- | --- | --- |
| `domain_posts` | Posts, categories, tags, translations (including validation of translations pushed through MCP), REST and GraphQL | CMS PostgreSQL |
| `domain_auth` | OAuth 2.1 authorization server (`/oauth/*`, first-party `cms-admin` and MCP clients, Connected apps, managed in the admin **Authorization** page `/admin/authorization`), `CmsTokenLayer` for the admin mounts | CMS PostgreSQL (OAuth tables) and the Supabase GoTrue admin API for live role lookups |
| `domain_media` | Media upload/read/delete and bucket management | Supabase Storage |
| `domain_user` | Administrative user operations | Supabase GoTrue management API |
| `domain_backup` | Backup and restore of an allowlisted Supabase instance (Database, Auth users, Storage) as one encrypted ZIP: jobs, worker, staging lifecycle, upload, preflight, restore with rollback | CMS PostgreSQL, a private staging volume, and each instance's PostgreSQL and Storage API |
| `domain_seo` | Administrator-managed validated SEO head assets and public delivery (`/seo/head-assets`, `/seo/head-assets/ducth-dev`) | CMS PostgreSQL (own migration table `seaql_migrations_seo`) |
| `domain_mcp` | Streamable HTTP MCP server for AI clients (`/mcp`, OAuth bearer and `mcp_` credentials, post/category/tag/translation tools, fail-closed mutation gate) | CMS PostgreSQL and `domain_posts::commands` |
| `domain_ai` | AI autocomplete provider settings, encrypted provider credential (`ai_provider_settings`), shared PostgreSQL rate limiter (`ai_rate_limit_events`) and server-side OpenAI/Anthropic model discovery and one-sentence suggestions: `/ai/settings` and `/ai/models` on the Administrator mount, `/ai/suggestions` on Protected; own migration table `seaql_migrations_ai`; secret `cms_encryption_key` (through `secret_crypto`) | CMS PostgreSQL and the configured provider endpoint (SSRF-controlled) |

The gateway owns process-level work:

1. Load environment and build shared dependency objects.
2. Connect one SeaORM database pool and build immutable and mutable GraphQL
   schemas once.
3. Ask every domain to validate configuration and perform startup health checks.
4. Gather each domain's migration descriptors and dispatch its migrations.
5. Merge the domains' bare routers by mount type.
6. Apply the shared cookie manager and role-aware authentication layers, then
   bind the HTTP listener.

The domain interface in `apps/api/domain_interface/src/lib.rs` is intentionally
small. A domain implements `DomainService` to declare its identity, required
environment, migrations, health behavior, and route registrations. It receives
`DomainContext`, which holds the shared database pool and the two already-built
GraphQL schemas. The interface contains no feature entities, command handlers,
or generated models.

## Route and authorization model

Every domain returns `RouteRegistration` values with one of three mount types.
The gateway merges the router first, then applies the policy exactly once:

| Mount | Who can call it | Examples |
| --- | --- | --- |
| Public | Anyone | `/`, `/health`, `/healthz`, immutable post GraphQL |
| Protected | `writer` or `administrator` role | Post/category CRUD, mutable post GraphQL |
| Administrator | `administrator` role | Domain-owned administration routes such as bucket and user management |
| AdministratorIngress | `administrator` role, behind ingress limits | The `/backup/**` routes of `domain_backup` |

The protected, administrator and backup mounts all sit behind `CmsTokenLayer`.
It accepts only an `Authorization: Bearer` CMS access token issued for the API
audience (`CMS_API_RESOURCE_URL`, default the issuer) with scope `cms:api`.
Cookies are never read. MCP tokens are issued for the other audience
(`MCP_RESOURCE_URL`, scope `mcp:read`) and get 401 here, and GoTrue JWTs get 401
too. Roles come from a live GoTrue admin-API lookup, not from token claims.
Each gateway process caches positive lookups for at most 30 s, so a revoked role
or a ban takes effect within 30 s.

### AI domain composition and shared crypto

`domain_ai` registers two bare routers: the Administrator mount with prefix `/ai` for
`GET/PUT /ai/settings` and `GET /ai/models`, and the Protected mount with prefix `/ai/suggestions`
for suggestion requests (writer or administrator). It owns `ai_provider_settings` and
`ai_rate_limit_events` in its own `seaql_migrations_ai` table and uses the deployment secret
`cms_encryption_key` for credential encryption; a missing key never stops startup
(`keyStorageAvailable: false`). `secret_crypto` is a reusable shared library facility
(AES-256-GCM with random nonces, key id/algorithm version/AAD and private key-file validation)
used by `domain_ai` and `domain_backup`; it is not a domain, is not in the gateway manifest, and
depends on neither of them. Its `settings` module is the only reader of the key settings: it gives
each domain a ring of one active key, which encrypts, and old keys, which only open old data. The
two domains have separate rings, so an unusable old key of one does not affect the other. The key
id is worked out from the key bytes. The operator CLI `my-cms-api ai rotate-credentials` re-encrypts stored provider
keys under the active key. `domain_posts` still calls no AI provider; model discovery and
suggestions belong to `domain_ai`.

### Admin sign-in

The admin site is the first-party OAuth client `cms-admin`. Its startup upsert
is the only source of the `first_party` flag. See
[the auth UX plan, §6.2](../plans/auth-mcp-ux-plan.md#62-admin-sign-in-sequence-target):

1. `/admin/login` (or any protected page) starts PKCE and goes to
   `/oauth/authorize?client_id=cms-admin`.
2. After the GoTrue sign-in, the server checks the current role. For
   `cms-admin` it skips the consent page and redirects to
   `/admin/auth/callback`.
3. The callback redeems the code at `/oauth/token`. The access token stays in
   memory and the refresh token in `sessionStorage`. The admin refreshes
   silently and loads `/oauth/me` for the email and roles it shows.
4. An expired session opens a sign-in pop-up over the current page, so unsaved
   edits survive. Sign-out revokes the refresh token.

### Backup domain mount and ingress layers

`domain_backup` registers its routes under `Mount::AdministratorIngress` with the
prefix `/backup`. The gateway merges these registrations into a separate router
instead of the plain administrator router and wraps it, outermost to
innermost, with the request timeout (`BACKUP_REQUEST_TIMEOUT_SECS`, answers 408;
`POST /backup/packages` and an uploaded part use `BACKUP_UPLOAD_TIMEOUT_SECS`),
the header-size limit (`BACKUP_MAX_HEADER_BYTES`, answers 431 before
authentication), the administrator auth layer, and then the routes
(`compose_routers_with_limits` in `apps/api/gateway/src/main.rs`). Only the
backup routes get these ingress layers; every other mount keeps its layering.
The domain itself adds no authentication layer.

Backup is off unless `BACKUP_ENABLED=true`. Access is checked in this order:
administrator role, a `Host` allowlist, TLS, then `Origin` (for `POST`, `PUT` and
`DELETE`). A loopback `HOST`
uses the strict loopback `Host` list; any other bind is the proxied transport
and needs `BACKUP_ALLOWED_HOSTS` and a single `X-Forwarded-Proto: https` from
the trusted proxy (`TLS_REQUIRED` otherwise). Backup migrations use their own
table (`seaql_migrations_backup`) and run with the other domains' migrations.
For the `BACKUP_*` keys see the README; for behaviour and open items see
[backup and restore](../features/backup-restore.md), and for the staging drill
see [the restore drill](../development/backup-restore-drill.md).

### Backup and restore components

All backup logic stays in `apps/api/domain_backup`; the gateway only composes
routers and ingress layers.

- **Instance registry**: instances come only from the server-side allowlist
  secret (`BACKUP_INSTANCES_FILE`); the browser sends an instance id. Restore
  into `environment: production` is disabled in code.
- **Capture adapter** (`infra/supabase/pg_capture.rs`): one `SERIALIZABLE, READ
  ONLY, DEFERRABLE` snapshot, `pg_dump` 15 `--snapshot` for the app schemas and
  `auth.users`/`auth.identities`, Storage objects read through the Storage API
  and reconciled against the snapshot's listing.
- **Restore adapter** (`infra/supabase/pg_restore.rs`, behind the
  `RestoreAdapter` port): decrypts to a private temp dir, checks the
  `pg_restore --list` allowlist, applies the database in one `psql
  --single-transaction`, applies Storage through the Storage API, then verifies.
  The worker takes a recovery point of the target first and rolls back from it
  on failure; the job ends `recovery-required` if rollback also fails.
- **Package** (`package/`): one ZIP of Stored entries, a plaintext manifest and
  tag, components sealed with AES-256-GCM under a per-package data key wrapped
  by the encryption key (Docker secret `cms_encryption_key`). A package is opened
  with the key named in its manifest. ZIP safety checks run before any key use.
- **Upload** (`handlers/uploads/`): the admin UI sends a package in parts of 8 MiB.
  A session, one per administrator and at most 2 hours, is kept in memory, so an
  API restart ends it. `POST /backup/packages` still takes a package in one request.
- **Staging**: the `backup_staging` volume at `BACKUP_STORAGE_ROOT` (mode 0700,
  single replica) holds packages, uploads and restore temp files, tracked by the
  allocation ledger; created packages and recovery points expire after 30 days,
  uploads after 24 hours.
- **Audit**: `backup_audit` is append-only and written before each side effect;
  it carries actor, source, target, job, package, outcome and reason code, never
  secrets or data.

```mermaid
flowchart TB
    Web["admin UI /admin/backup"] -->|HTTPS via Traefik| GW["gateway ingress layers"]
    GW --> H["domain_backup handlers"]
    H --> DB[("CMS PostgreSQL: jobs, packages, audit")]
    H --> STG["backup_staging volume"]
    W["worker"] --> CAP["capture adapter"]
    W --> RES["restore adapter"]
    W --> DB
    CAP --> PKG["package: crypto, manifest, zip_safety"]
    RES --> PKG
    CAP --> STG
    RES --> STG
    CAP --> INST[("instance PostgreSQL + Storage API")]
    RES --> INST
    SEC["Docker secrets: backup_instances, cms_encryption_key"] --> H
    SEC --> W
```

Text fallback: the admin UI calls the gateway over HTTPS through Traefik; the
gateway applies the backup ingress layers and hands requests to the
`domain_backup` handlers, which read and write job, package and audit rows in
the CMS database and files in the staging volume. A worker runs the capture
adapter (backup, recovery point) and the restore adapter; both use the package
module, the staging volume, and the target instance's PostgreSQL and Storage
API. The two Docker secrets are read by the handlers and the worker.

### Backup runtime and worker start

Runtime start happens in the domain's `startup_health`, after the gateway has
run the migrations: the service builds the runtime (stores, fixture storage and
namespace lock), starts it (lock, epoch, reconciliation, start-up cleanup, then
admissions) and builds the worker for that epoch. A failure never aborts the
gateway; the runtime stays not ready and the API answers `BACKUP_NOT_READY`.
When a runtime exists, the gateway spawns two drivers: a worker driver that
calls `worker_step` every 2 seconds (one job at a time) and a scheduler driver
that calls `scheduler_step` every 60 seconds, which runs recovery after a
database outage or the due sweep and cleanup tick.

Domains must not add their own global authentication or cookie layers. Keeping
routers bare prevents a route receiving a different security envelope depending
on where it is composed. The gateway currently applies the cookie manager and
Supabase role layers; new process-wide concerns belong at that same boundary.

`domain_posts` owns its HTTP surface, including
`/posts/graphql/immutable` (public) and `/posts/graphql/mutable` (protected).
The gateway builds shared schemas, while the post domain registers their HTTP
mounts. This keeps API ownership with the domain and process composition with
the gateway.

## Domain internals

`domain_posts` follows a clear inward flow:

```text
Axum adapter (api/) → command/query handler (handlers/) →
domain support (domain/) → SeaORM entity or external integration
```

HTTP adapters extract Axum state and request data, call a handler, and return
the project response envelope. Business rules, database operations and
translation validation belong in handlers/domain—not in gateway or
route definitions. Migrations and SeaORM entities remain owned by the domain
that owns the data.

`domain_media` and `domain_user` encapsulate their own API state. The gateway
constructs that state once, so caches and HTTP clients are shared for the life
of the process rather than recreated per request.

## Data and integration boundaries

- CMS relational data lives in Supabase PostgreSQL and is accessed through
  SeaORM from its owning domain.
- Admin API authentication uses CMS access tokens from `domain_auth`'s
  authorization server. Users still sign in with Supabase GoTrue, and roles are
  looked up live through the GoTrue admin API. User administration uses the
  Supabase service-role client, which must remain server-side.
- Media bytes and bucket policy live in Supabase Storage.
- `domain_posts` calls no AI provider. Translations arrive through the
  `domain_mcp` tool `save_post_translation` (or manual admin editing) and are
  validated in `domain_posts` before they are stored. Editor AI autocomplete is
  owned by `domain_ai`, which encrypts the provider credential with
  `secret_crypto` and calls the configured OpenAI/Anthropic endpoint server-side.
- `domain_mcp` calls `domain_posts` only through `domain_posts::commands`.

## Rules for extending the system

Add a new capability as a domain only when it has a coherent ownership boundary
(routes, state, migrations, and health behavior). Add its `DomainService`
implementation, then register it in the gateway manifest. Do not import its
handlers or entities into the gateway.

Cross-domain transactions and feature dependencies need an explicit design
first. A shared database pool does not make database tables shared
ownership. Keep the owning domain responsible for its schema, commands,
validation, and migrations; use a designed integration point for everything
else.

The gateway manifest registers eight domains: posts, auth, media, user, SEO,
backup, MCP, and AI. Record a non-trivial change through AI-DLC and follow
[agent workflow](../development/agent-team.md). Requirements are in
`aidlc/spaces/default/knowledge/aidlc-shared/`.
