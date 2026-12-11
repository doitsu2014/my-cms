# Specification

Status: revised design after design-gate back. GoTrue remains the only identity system. Isolated GoTrue v2.179.0 is not an OAuth authorization server (`/.well-known` OAuth metadata and `/oauth/authorize` 404). This specification does **not** require OAuth authorization-code + PKCE against GoTrue, does not treat a pasted long-lived GoTrue JWT as the MCP credential, and does not enable image generation. **critical:** Remote MCP mutations stay fail-closed until human security review.

## Requirements

- **R1 — Remote access.** An authorized writer or administrator signs in with the existing CMS/GoTrue browser login, then uses an authenticated MCP connect page to obtain a short-lived, revocable, audience-bound MCP credential. A standards-based remote MCP client using Streamable HTTP may then discover and invoke CMS operations. No particular named client is guaranteed (clients that insist on a GoTrue OAuth authorization server are unsupported). Trace: Problem (AI software access), Outcome (authorized user).
- **R2 — Content and publishing.** Writers and administrators can create and edit posts and categories and publish posts; results identify the saved record and are inspectable in My-CMS. Trace: Outcome (posts, categories, publishing and inspection).
- **R3 — Tags.** Writers and administrators can independently create and rename tags and assign existing tags to posts and categories. Name conflicts are determined after trimming surrounding whitespace and comparing case-insensitively, while preserving the chosen display spelling; name and slug conflicts are rejected. A rename preserves identity and associations. Trace: Outcome and success signals (tag editing and associations).
- **R4 — Image generation.** The desired outcome is provider-generated images saved in the existing media library, optionally attached to a post only on request. This capability remains disabled until a provider and prompt-disclosure policy are approved and the operator configures an enforceable hard spending cap. Trace: Outcome (image generation, persistence and inspection).
- **R5 — Authorization and safety.** Only authenticated users with a **current** `my-headless-cms-writer` or `my-headless-cms-administrator` role (looked up after MCP credential verification) can edit or publish; no separate grant is introduced. Client confirmation is not a security boundary. No additional CMS-side per-mutation confirmation is required. Stale roles in a GoTrue JWT are insufficient. Trace: Outcome (no privilege escalation).
- **R6 — Truthful and safe results.** Report persisted identifiers and explicit failures; invalid or denied operations cause no unintended mutation. Trace: Outcome (inspectability and distinguishable failures).

## Design

### Identity constraint (non-negotiable)

- GoTrue (Supabase Auth) is the only identity system. Browser login stays `apps/web/src/app/admin/login/page.tsx` (`signInWithPassword` via `getSupabaseClient()`).
- `apps/api/domain_auth/src/lib.rs` (`SupabaseAuthLayer`, `validate_supabase_token`, `expected_audience` typically `authenticated`) continues to validate **GoTrue JWTs for CMS HTTP APIs only** (issue/revoke MCP credentials, existing admin APIs).
- Do **not** implement, proxy, or document OAuth authorization-code + PKCE, dynamic client registration, or authorization-server metadata against GoTrue. Do not call GoTrue `/oauth/authorize` or treat GoTrue as an MCP OAuth AS.
- Do **not** instruct users to paste a raw long-lived GoTrue access JWT into an MCP client as the MCP credential.

### MCP credential (CMS-issued)

After a successful existing GoTrue login, an authenticated MCP connect page (admin web, writer or administrator) calls a protected CMS API that issues a **CMS-owned** MCP credential:

- Short-lived (implementation chooses a fixed TTL measured in hours, not days; document the TTL in operator notes).
- Revocable: hashed record with `jti` (or opaque token id), `user_id`, `audience`, `expires_at`, `revoked_at`; user can revoke from the same page; replay of a revoked id is denied.
- Audience-bound to the MCP resource identifier (canonical Streamable HTTP URL of this CMS, e.g. origin + `/mcp`). Tokens for any other audience are rejected.
- Shown once (or copied once) on the connect page; never placed in query strings; never logged in full.
- Representation: opaque high-entropy secret **or** a JWT signed with a CMS-held secret distinct from the GoTrue JWT secret, with `sub` = GoTrue user UUID, `aud` = MCP resource, `iss` = CMS issuer (not GoTrue), `exp`, `jti`. Either form is verified by the MCP resource server, not by GoTrue.

Persist credentials in a new table owned by `domain_mcp` (or a tightly scoped module in `domain_auth` used only for issuance/revocation), migrated through the existing `DomainService` migration path. Store only a keyed hash of the secret, never the plaintext.

Issuance routes use existing `SupabaseAuthLayer` so only a logged-in CMS user can mint credentials. Issuance must still call `CurrentRoleLookup` and refuse users who currently lack writer/admin.

### MCP resource server

- Add `apps/api/domain_mcp/` as a workspace domain service; register it in `apps/api/Cargo.toml`, `apps/api/gateway/Cargo.toml`, and `apps/api/gateway/src/main.rs` `manifest`, using `DomainService`, `RouteRegistration`, `DomainContext`, and `AuthenticatedActor` from `apps/api/domain_interface/src/lib.rs`. Keep MCP transport adapters out of post/media business logic.
- Protocol: MCP **2025-03-26**, Streamable HTTP at `/mcp`. Pin a maintained Rust MCP implementation and test the wire protocol. No named-client guarantee.
- On each MCP request: (1) extract Bearer credential; (2) verify signature/hash, expiry, revocation, and audience against CMS records; (3) take `sub` from the **verified MCP credential**; (4) call `domain_auth::current_roles::CurrentRoleLookup::roles(verified_subject)` (`apps/api/domain_auth/src/current_roles.rs`) against GoTrue admin `GET /auth/v1/admin/users/{id}` with the service key; (5) allow only if lookup returns `my-headless-cms-writer` and/or `my-headless-cms-administrator`; (6) build `AuthenticatedActor` with those **current** `app_roles`, not `extract_app_roles` from a GoTrue JWT.
- Fail closed on missing/invalid credential, lookup failure, deleted/banned user, empty roles, or mismatched user id (`CurrentRoleLookup` already denies those cases).
- Never treat an MCP session id, client-supplied roles, or GoTrue JWT `app_metadata.roles` as sufficient authorization for MCP tools.
- Do not register `/mcp` behind `SupabaseAuthLayer` as if the MCP Bearer were a GoTrue JWT; that would accept stale JWT roles and the wrong audience (`authenticated`).
- Apply existing host/TLS and proxy-trust policy; do not relax `HOST_NOT_ALLOWED` / `TLS_REQUIRED` for MCP. Non-loopback traffic requires TLS.

### Content and taxonomy

- `apps/api/domain_posts/src/api/mod.rs` remains the REST/GraphQL registration. Share application operations with existing `handlers/post/create`, `handlers/post/modify`, `handlers/category/create`, `handlers/category/modify`. Existing REST and GraphQL contracts stay unchanged.
- MCP tools: bounded list/read plus create/edit/publish post, create/edit category, create/rename tag, assign tags to post/category. No delete, bulk, translation, user administration, or backup tools.
- Tool schemas use existing domain fields and UUID identifiers. Writes return id and persisted state only after commit. Invalid references and validation errors make no partial changes. Tag assignment is transactional with the targeted content update.
- Concurrent updates keep existing domain semantics; report errors rather than claiming success.
- Standalone tag operations beside `apps/api/domain_posts/src/handlers/tag_helper/`. Existing content-workflow tag reuse in `create/create_handler.rs` is unchanged for REST/GraphQL. Standalone MCP create/rename rejects duplicates after trim + case-insensitive compare, preserves display spelling, and uses existing slug rules. Enforce uniqueness with DB constraints or equivalent serialization. Rename keeps the same tag id and `post_tags` / `category_tags` associations. Pre-existing collisions are handled in migration/tests, never silent merge.

### Image generation feature boundary

- No enabled provider. If an image tool is advertised, it always returns `generation_disabled`, makes no provider or storage call, and cannot be enabled by configuration alone. Omitting the tool is allowed if discovery documents unavailability.
- Future work must use `apps/api/domain_media/src/service.rs`. Provider, prompt disclosure, and hard cap remain **critical** blockers for R4 only.

### Screen designs

Maps to R1/R5 and AC1/AC7.

- **Existing login** (`apps/web/src/app/admin/login/page.tsx`, session via `apps/web/src/auth/AuthContext.tsx`): unchanged password sign-in; unauthenticated visit to MCP connect redirects here with `from` preserving the connect path.
- **MCP connect (new admin route):** for a signed-in writer/admin: explain that the value is a short-lived MCP credential for this CMS resource only, not a GoTrue JWT; issue (show secret once, labelled, copy control); list active credentials with expiry; revoke. States: loading, not signed in (redirect), insufficient current role, issue success, issue failure, revoked, expired. Keyboard-operable, labelled, visible focus, usable at mobile width. Do not display GoTrue JWTs or service keys.
- **Out of scope on this page:** OAuth consent, PKCE, redirect_uri, client registration.

**Mockup conflict (human review):** `ui-ux-design` asks for `mockups/design-preview.html` under the intent directory. This designer assignment is restricted to a single output file (`spec.md`). No new mockup was created. Existing `mcp-manual-test.html` in the intent directory is leftover investigation UI, not this connect-page design, and must not be treated as the approved mockup. Desktop/mobile visual checks of a new mockup were not performed.

## Diagrams

```mermaid
flowchart LR
  W[Web browser existing GoTrue login]
  P[MCP connect page]
  I[CMS credential issuer]
  C[Remote MCP client]
  M[domain_mcp Streamable HTTP]
  R[CurrentRoleLookup]
  G[GoTrue admin users API]
  D[domain_posts application operations]
  DB[(CMS database)]
  W --> P
  P --> I
  I --> C
  C --> M
  M --> R
  R --> G
  M --> D
  D --> DB
```

```mermaid
sequenceDiagram
  participant U as Writer browser
  participant L as Existing login page
  participant GT as GoTrue identity
  participant P as MCP connect page
  participant I as CMS credential issuer
  participant C as Remote MCP client
  participant M as domain_mcp Streamable HTTP
  participant R as CurrentRoleLookup
  participant D as domain_posts
  U->>L: signInWithPassword
  L->>GT: existing CMS login
  GT-->>L: GoTrue session JWT
  U->>P: open connect page
  P->>I: issue MCP credential (GoTrue JWT on CMS API)
  I->>R: current roles before issue
  R-->>I: writer or admin
  I-->>P: short-lived audience-bound MCP credential
  P-->>C: user configures client with MCP credential
  C->>M: Streamable HTTP tool call Bearer MCP credential
  M->>M: verify credential hash expiry audience revocation
  M->>R: roles(verified sub)
  R-->>M: current writer or admin or deny
  M->>D: authorized operation
  D-->>M: persisted result or error
  M-->>C: identifier and state or explicit error
```

## Acceptance criteria

- **AC1 (R1, R5).** Given an MCP 2025-03-26 Streamable HTTP test client, when a writer completes existing CMS/GoTrue browser login and the connect page issues an MCP credential, then initialization, discovery, and an authorized tool call using that credential succeed. Record the test client. Invalid login, cancelled connect, expired/revoked credential, wrong audience, or a raw GoTrue JWT presented as the MCP Bearer establish no usable MCP session. Hitting GoTrue `/oauth/authorize` or OAuth AS metadata is not part of the happy path and is not required to pass.
- **AC2 (R2, R6).** Given a writer or administrator with a valid MCP credential, when each creates and edits a post and a category, then responses identify the committed records and the admin application shows the requested state after reload.
- **AC3 (R2, R5).** Given a writer, administrator, and authenticated user without either **current** role, when each attempts publication on a separate unpublished post, then the first two succeed and the third is denied with its post still unpublished. No extra CMS-side mutation confirmation is required. Client confirmation dialogs, if any, are not treated as authorization.
- **AC4 (R3, R6).** Given a tag assigned to a post and a category, when an authorized user renames it, then its ID and both assignments remain unchanged and the chosen display spelling is visible. Given an existing tag named `News`, when an authorized user attempts standalone creation or renames a different tag to `  nEwS  `, then each attempt returns a conflict and changes no records or associations. Given a non-conflicting chosen name such as `My News`, when an authorized user creates or renames a tag, then the saved name retains that display spelling. Concurrent standalone create or rename attempts with names equal after trim and case-insensitive comparison, or with the same slug, produce at most one success; conflicting attempts return errors and do not alter existing associations.
- **AC5 (R4, R5, R6).** Given generation is disabled, when any user attempts generation or discovers tools, then the capability is absent or explicitly `generation_disabled`, and provider and media-storage call counts remain zero. A configuration flag alone cannot enable generation.
- **AC6 (R4).** Given future explicit provider and prompt-disclosure approval and an enforceable operator-configured hard cap, when an authorized user generates an image successfully, then it appears in the existing media library and is attached to a specified post only when requested. Without any prerequisite or when the cap is exhausted, generation is rejected before a billable provider call. Unmet while generation is disabled.
- **AC7 (R1, R5).** Given unauthenticated callers, users without current writer/admin roles, forged roles in any token, invalid/expired/revoked MCP credentials, a credential for another audience, or a valid GoTrue JWT whose `app_metadata.roles` still lists writer after those roles were removed in GoTrue admin, when they invoke a protected MCP tool, then the call is rejected before database, provider, or storage side effects. Connect-page states are labelled, keyboard-operable, and usable at mobile width; the MCP secret is shown only once at issue time, not the GoTrue JWT.
- **AC8 (R2, R3, R6).** Given invalid content, conflicting standalone tag name/slug, or an invalid association, when an authorized user submits a mutation, then it returns an explicit error and records remain unchanged. Existing REST/GraphQL content-workflow tag reuse is unchanged.
- **AC9 (R1, R5).** Given an issued MCP credential, when the user revokes it or it expires, then subsequent MCP calls fail. Credential plaintext does not appear in URLs. Non-loopback insecure transport and disallowed host/origin requests are rejected without weakening existing gateway policy. CMS does not fetch client-supplied metadata URLs as part of MCP connect (there is no dynamic client registration).

## Risks

- **critical — Remote mutations:** fail closed until human security review of credential issuance, storage hashing, audience binding, revocation, `CurrentRoleLookup` wiring, transport, and proxy trust. Do not expose `/mcp` mutations in production before that review.
- **critical — Role freshness:** `SupabaseAuthLayer` still trusts JWT `app_metadata.roles` for existing CMS APIs. MCP must not reuse that path. Lookup uses a service key against GoTrue admin; compromise of that key is **critical**. Host, TLS, and key distribution need human review.
- **critical — Provider spending and disclosure:** no provider or prompt disclosure is approved. Generation stays disabled.
- **Compatibility:** many MCP clients assume an OAuth AS. No named-client guarantee. REST/GraphQL, content-workflow tag reuse, media rules, and host/TLS policy stay unchanged.
- **Data:** tag uniqueness migrations may hit existing collisions; never silently merge. Concurrent edits keep existing overwrite semantics.
- **Prompt injection:** CMS content returned to a client is untrusted. Authorize each tool call independently of content or client instructions.
- **Credential UX:** users might still paste a GoTrue JWT; AC1/AC7 require that this does not authorize MCP.

## Skills applied

- `dtech-aidlc-design`: specification structure. Delegation and gate steps do not apply to this direct designer assignment and explicit no-gate instruction. `plan.md` was not edited (stale).
- `ui-ux-design`: connect-page and login reuse, states, accessibility, responsive requirements. Single-file restriction blocked `mockups/design-preview.html`; conflict recorded under Screen designs for human review.
- Organization security/compliance/brand/architecture skills: none present as loadable organization skills beyond project `CLAUDE.md` / `docs/` architecture already cited. `docs/features/mcp.md` remains investigation notes and must not be read as selecting a GoTrue OAuth AS.
