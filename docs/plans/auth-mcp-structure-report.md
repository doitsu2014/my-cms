# domain_auth / domain_mcp structure report

Date: 2026-12-15 · Scope: `apps/api/domain_auth`, `apps/api/domain_mcp`
Reference: [software architecture § Domain internals](../architecture/software-architecture.md#domain-internals)

## 1. Baseline: what "clean" means in this repo

The other domains already agree on one layout. That layout is the target here,
not a new textbook one:

```text
src/
  lib.rs        mod declarations + re-exports only
  service.rs    DomainService impl (composition entry point)
  api/          Axum adapters: extract, call handler, map to response
  handlers/     commands/queries: business rules, orchestration
  domain/       config, errors, value types, pure rules
  infra/        SQL / HTTP clients (domain_backup uses this name)
  migrations/   schema owned by this domain
```

Dependencies point inward: `api → handlers → domain`, with `infra` used by
handlers. `domain_posts`, `domain_media`, `domain_user` and `domain_backup`
follow it. `domain_auth` and `domain_mcp` don't: both are flat, and each file
mixes HTTP, business rules, SQL and env reads.

`ports/` traits (as in `domain_backup`) are **not** recommended here. Backup has
several implementations per port (fs vs. db vs. Supabase). Auth and MCP have one
store each, so a trait would be an interface with one implementation.

## 2. Current state

### domain_auth (≈2.9k src lines)

| File | Lines | What's in it | Layer(s) mixed |
|---|---|---|---|
| `lib.rs` | 634 | Whole JWT middleware (config, claims, Tower layer, `validate_supabase_token`) + tests | crate root doing the work of a module |
| `factory.rs` | 360 | `auth_layer_from_env` (~60 lines) + 290 lines of tracing-capture tests | ok, misnamed |
| `current_roles.rs` | 215 | Role constants, `has_writer_or_admin`, Supabase admin HTTP client | domain + infra |
| `oauth_secrets.rs` | 87 | HMAC key, secret generation, issuer validation, env read | domain + config |
| `oauth/authorize.rs` | 340 | Axum handlers, CSRF, redirect building, role check, code issuance | api + handler + domain |
| `oauth/token.rs` | 181 | Axum handler, PKCE, refresh rotation, role check | api + handler |
| `oauth/store.rs` | 358 | Raw SQL repository | infra (fine, wrong folder) |
| `oauth/session.rs`, `register.rs`, `revoke.rs`, `metadata.rs` | 28–156 | handler + validation in one fn | api + handler |
| `oauth/consent_page.rs` | 96 | HTML rendering | api (view) |
| `oauth/rate_limit.rs` | 219 | limiter + Axum extractor | api |
| `oauth/migrations.rs` | 120 | schema | migrations (wrong folder) |
| `domain/env.rs` | 69 | `AUTH_REQUIRED_ENV` + `validate()` | **dead code** |
| `main.rs` | 3 | `eprintln!("not implemented")` | **dead code** |
| `observability.rs` | 1 | doc comment only | **dead code** |

### domain_mcp (≈1.1k src lines)

| File | Lines | What's in it | Layer(s) mixed |
|---|---|---|---|
| `protocol.rs` | 195 | JSON-RPC parse, bearer auth, role check, dispatch | api + handler |
| `routes.rs` | 163 | credential REST handlers + route table + role check | api + handler |
| `credentials.rs` | 247 | key from env, hashing, token parsing, SQL issue/list/revoke/verify | domain + infra + config |
| `tools.rs` | 185 | tool catalog + calls into `domain_posts` internals | handler, cross-domain |
| `oauth_bearer.rs` | 25 | dual-bearer verification, reads `domain_auth`'s SQL store | handler, cross-domain |
| `auth.rs` | 26 | actor builder + mutation-flag policy (reads env) | domain + config; misnamed |
| `config.rs` | 36 | `McpConfig` | domain |
| `migrations.rs` | 52 | schema | migrations (wrong folder) |

## 3. Findings (ranked)

### F1: domain_mcp reads domain_auth's tables through its store module (boundary)

`domain_mcp/src/oauth_bearer.rs:1` imports `domain_auth::oauth::store` and
calls `store::verify_access_token`. The architecture doc says *"a shared
database pool does not make database tables shared ownership"*. Right now MCP
depends on auth's persistence module, so any change to auth's schema or SQL can
break MCP.

**Fix:** auth exposes one public function, `domain_auth::verify_access_token(conn, token, audience) -> Option<Subject>`,
and makes `oauth::store` `pub(crate)`. MCP calls only that function.

### F2: domain_mcp imports domain_posts' internal handler paths (boundary)

`domain_mcp/src/tools.rs:2-17` imports
`domain_posts::handlers::category::create::create_handler::…`,
`…::modify::modify_request::…` and so on: 8 deep paths into another domain's
internals. Moving any file inside `domain_posts` breaks MCP. The architecture
doc requires *"an explicit design"* for cross-domain feature dependencies, and
none is written down.

**Fix:** add a `domain_posts::commands` module that re-exports the 7 operations
MCP uses (create/edit post, publish, create/edit category, create/rename tag)
plus their request types and `AppError`. MCP imports only
`domain_posts::commands::*`. Record the MCP → posts dependency in
`software-architecture.md § Data and integration boundaries`.

### F3: one role check is written four times, with an env read per call

The same "lookup from env → roles(sub) → has_writer_or_admin" sequence appears in:

- `domain_auth/src/oauth/authorize.rs:179` `role_allowed`
- `domain_auth/src/oauth/token.rs:124` `current_role_allows`
- `domain_mcp/src/protocol.rs:105` `authorize_actor`
- `domain_mcp/src/routes.rs:155` `issue_allowed`

**Fix:** add one function in auth, `pub async fn current_roles_if_writer(sub) -> Option<Vec<String>>`,
next to `CurrentRoleLookup`. All four call sites become one line. The per-call
`from_env()` is a documented exception (R5 exception 1), so it can stay. It
then lives in one place.

### F4: env reads are scattered despite the "read once" rule (R5)

`oauth/config.rs` and `mcp/config.rs` both say config is read once per router
build. Other files still call `std::env::var` directly:

- `domain_mcp/src/auth.rs:25`: `mutations_allowed()` reads `MCP_MUTATIONS_ENABLED` on **every tool call**
- `domain_mcp/src/credentials.rs:52`: `hmac_key_from_env`
- `domain_mcp/src/service.rs:44`: reads the mutation flag again to validate it
- `domain_auth/src/oauth_secrets.rs:59`: `oauth_key_from_env`
- `domain_auth/src/factory.rs:51`: reads Supabase vars that `OAuthConfig` also reads

**Fix:** move `mutations_enabled: bool` and `hmac_key` into `McpConfig`, and
`validate_config` becomes `McpConfig::from_env().map(drop)`. Fold
`oauth_key_from_env` into `OAuthConfig::from_lookup`. Only `config.rs` (and the
documented role-lookup exception) should read the environment.

### F5: dead code in domain_auth

- `src/main.rs`: stub binary that only prints "not implemented". Delete it, and
  delete the `[[bin]]` entry if there is one.
- `src/observability.rs`: a single doc line. Delete it, and update the comments in
  `domain_media/src/observability/mod.rs:5` and `domain_user/src/observability/mod.rs:5`
  that point to it.
- `src/domain/env.rs`: `AUTH_REQUIRED_ENV` / `validate()` is used only by its own
  tests. It has also drifted: it lists 3 vars, while
  `DomainAuthService::required_env` lists 6. Delete it, which empties `domain/mod.rs`.

### F6: domain_auth/lib.rs is a 634-line module

The crate root holds the whole Supabase JWT middleware. Move it to `src/jwt.rs`
(config, claims, layer, `validate_supabase_token`) and merge `factory.rs` into
it, since `auth_layer_from_env` is the constructor for that layer. `lib.rs` keeps
only `mod` lines and `pub use` re-exports, so the public API is unchanged.

### F7: handlers mix HTTP and business rules

`oauth/authorize.rs` (340 lines) and `oauth/token.rs` contain extraction,
CSRF/origin checks, PKCE, role checks, code/token issuance and response
building in the same functions. `mcp/protocol.rs` and `mcp/routes.rs` work the
same way. Following the posts/media layout means splitting each into:

- `api/…`: extract form/query/headers, rate-limit, call the handler, map the
  error to a response or redirect.
- `handlers/…`: `issue_code`, `exchange_code` (PKCE + single use),
  `rotate_refresh`, `register_client` (validation), `revoke`,
  `issue_credential`, `call_tool`. These take plain types and return
  `Result<_, OAuthError>`, with no Axum dependency.

This makes the security-critical logic (PKCE, single-use codes, refresh
rotation) unit-testable without the HTTP harness. Today it is covered mainly by
`tests/oauth_http.rs` (822 lines).

### F8: small duplications and naming

- JWT shape sniff is written twice: `credentials.rs:69 looks_like_jwt` and inline at
  `oauth_bearer.rs:14`. Keep one.
- `domain_mcp/src/auth.rs` doesn't do authentication. It builds an actor and holds the
  mutation policy. Rename it to `domain/policy.rs`.
- `credentials.rs` has three concerns: token format/hashing (domain), SQL (infra)
  and env key loading (config). Split it into `domain/credential.rs` and
  `infra/credential_store.rs`.
- Migrations live in `oauth/migrations.rs` and `migrations.rs`. Every other
  domain uses `src/migrations/`.
- `ENV_LOCK` is defined in both `domain_auth/src/test_lock.rs` and
  `domain_mcp/src/service.rs:91`. You could move `with_env_var` + `ENV_LOCK` into
  `test_helpers`, but it's low priority.

## 4. Target layout

### domain_auth

```text
src/
  lib.rs                 mods + pub use (public API unchanged + verify_access_token, current_roles_if_writer)
  service.rs
  jwt.rs                 ← lib.rs body + factory.rs
  api/oauth/
    mod.rs               ← oauth/mod.rs (routes, registrations)
    authorize.rs token.rs register.rs revoke.rs session.rs metadata.rs   (thin adapters)
    consent_page.rs rate_limit.rs error.rs (IntoResponse impl)
  handlers/oauth/
    authorize.rs         issue_code, preflight rules
    token.rs             exchange_code (PKCE), rotate_refresh
    register.rs          redirect-URI/metadata validation
  domain/
    config.rs            ← oauth/config.rs (+ oauth key loading)
    roles.rs             ← role consts, has_writer_or_admin, current_roles_if_writer
    secrets.rs           ← oauth_secrets.rs
    error.rs             OAuthError enum (no axum)
  infra/
    oauth_store.rs       ← oauth/store.rs (pub(crate))
    role_lookup.rs       ← CurrentRoleLookup HTTP client
  migrations/            ← oauth/migrations.rs
deleted: main.rs, observability.rs, domain/env.rs, factory.rs
```

### domain_mcp

```text
src/
  lib.rs  service.rs
  api/
    mcp.rs               ← protocol.rs transport (parse JSON-RPC, map errors)
    credentials.rs       ← routes.rs REST adapters + registrations
  handlers/
    bearer.rs            ← oauth_bearer.rs (calls domain_auth::verify_access_token)
    credentials.rs       issue/list/revoke rules
    tools.rs             ← tools.rs (imports domain_posts::commands only)
  domain/
    config.rs            McpConfig (+ hmac_key, mutations_enabled)
    policy.rs            ← auth.rs
    credential.rs        token format, hashing, VerifyError
  infra/
    credential_store.rs  ← SQL from credentials.rs
  migrations/            ← migrations.rs
```

## 5. Plan (phased, each phase is one PR, behavior unchanged)

| Phase | Items | Risk | Effort |
|---|---|---|---|
| **P1: cleanup** | F5 delete dead code; F6 move JWT out of `lib.rs`; F8 rename `auth.rs`, dedupe JWT sniff, move migrations folders | Very low: moves only, public re-exports kept | ~½ day |
| **P2: boundaries** | F1 auth facade + `pub(crate) store`; F2 `domain_posts::commands`; F3 single role check; F4 env into config | Low–medium: touches auth/MCP security paths, existing `tests/` cover them | ~1 day |
| **P3: layer split** | F7 `api/` vs `handlers/` vs `infra/` for OAuth and MCP; add unit tests for PKCE / code single use / refresh rotation at the handler level | Medium: large diff in security code; needs focused review | ~2 days |

P1 and P2 give most of the value: they fix the two boundary violations and remove
dead or duplicated code. P3 is the full folder alignment. Do it as one dedicated
PR, or file by file the next time each OAuth endpoint changes.

Acceptance for every phase: `cargo test -p domain_auth -p domain_mcp -p gateway`
and clippy pass, with no change in `tests/oauth_http.rs` / `tests/protocol.rs`
expectations.

## 6. Out of scope / not recommended

- `ports/` traits for `OAuthStore` / `CredentialStore`: each has only one implementation (see §1).
- Merging the two crates: auth owns the authorization server and MCP owns the
  resource server. The split matches the OAuth roles and the doc's ownership rule.
- Moving `CurrentRoleLookup::from_env()` into config: it is a deliberate R5 exception
  that picks up rotated service keys without a restart.
