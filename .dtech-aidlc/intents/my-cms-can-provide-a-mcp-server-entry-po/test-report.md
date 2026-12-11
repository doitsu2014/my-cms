# Test report: my-cms can provide a MCP server Entry Point to help writers ( users with role write / or have permission ) can use mcp on AI software to create and edit posts, category, tags, generste image.

## Commands run
- `git status --short && git diff --stat && git diff -- .dtech-aidlc/intents/my-cms-can-provide-a-mcp-server-entry-po` — exit 0; status/diff inspected; no tracked intent diff was present.
- `git diff --check && git diff -- apps/api/domain_auth/src/lib.rs apps/api/domain_posts/src/handlers/tag_helper/mod.rs apps/api/domain_posts/src/migrations/mod.rs apps/api/gateway/src/main.rs apps/web/src/App.tsx apps/web/src/auth/ProtectedRoute.tsx` — exit 0.
- `cargo test --offline --manifest-path apps/api/Cargo.toml --workspace` — exit 0.
- `cargo build --offline --manifest-path apps/api/Cargo.toml --workspace` — exit 0.
- `cargo test --offline --manifest-path apps/api/Cargo.toml -p domain_mcp -p domain_auth -p domain_posts -p gateway --bin my-cms-api` — exit 0; gateway binary target only due to `--bin`; not a substitute for the full workspace tests.
- `cargo test --offline --manifest-path apps/api/Cargo.toml -p domain_mcp` — exit 0, repeated; package tests completed normally.
- `pnpm --dir apps/web test` — exit 0.
- `pnpm --dir apps/web build` — exit 0.

## Results
- Full Rust workspace tests passed: 524 passed, 0 failed, 233 ignored across test binaries; 226 ignored tests in one suite and other ignored tests include infrastructure-dependent PostgreSQL/testcontainer coverage. The ignored tests are not counted as verified.
- Full Rust workspace build succeeded (`Finished dev profile`).
- Web: 34 test files, 205 tests passed, 0 failed. Web build succeeded (`ready built`); warnings included stale Browserslist data and CSS optimizer's unknown `@property` rule.
- Focused MCP package tests passed (10 total in the observed 4 + 3 + 3 test groups); no live MCP client E2E or browser interaction was run in this test pass.
- Implementation/operator notes state MCP credentials are CMS-issued, audience-bound, revocable, eight-hour TTL; raw GoTrue JWT is not the MCP credential. GoTrue is not an OAuth authorization server here: OAuth authorization-code + PKCE/AS metadata is explicitly unsupported and not an acceptance-path prerequisite. Current-role lookup is described as GoTrue admin API lookup; current JWT validation's issuer check remains unresolved.
- Mutation policy remains fail-closed: `MCP_MUTATIONS_ENABLED` unset/`false` only; `true` is rejected and request Host/forwarded-host headers do not authorize mutations. No human security review has occurred; this report does not approve remote mutation enablement.
- Image generation remains disabled; no provider/media-storage call verification was performed in this pass.

## Acceptance criteria check
- AC1 — not checked — Rust MCP tests passed, but no actual MCP 2025-03-26 Streamable HTTP client completed the GoTrue browser sign-in → credential issue → initialize/discovery → authorized tool-call flow in this run. OAuth AS/authorization endpoints are correctly not treated as required; raw GoTrue JWT rejection, invalid/revoked/expired/wrong-audience cases were not live-end-to-end exercised here.
- AC2 — not checked — no authorized content mutations or admin reload inspection were performed. Mutation gate intentionally remains closed.
- AC3 — not checked — no writer/admin/no-current-role publish attempts were made. Remote mutations remain disabled, pending human security review.
- AC4 — not checked — full posts suite passed (53 passed, 2 ignored) but the required real-PostgreSQL checks for tag normalization, display spelling, slug conflicts, preserved associations, concurrent requests, and migration collision behavior were not established; integration tests are skipped/ignored where they require unavailable database infrastructure.
- AC5 — pass for tool-discovery absence only — the reviewed `mcp-tools-list.json` fixture contains the discovered CMS tools and no image-generation tool; source test behavior and MCP docs also say image generation is omitted. No provider/storage call counters were exercised, so the zero-call condition is not independently verified. Configuration cannot enable generation per operator documentation.
- AC6 — not checked / unmet by design — generation is disabled; provider, prompt disclosure, hard cap and media-library behavior are not implemented/approved for this criterion.
- AC7 — not checked — no live adversarial authorization matrix or connect-page browser/accessibility/mobile checks were run. Security review remains outstanding; documentation says JWT issuer validation and CSRF/session, proxy/TLS/host, logging/redaction, rate limits, replay and transaction topics need human review. Mutation default-disabled behavior has unit coverage, but the wider AC7 is not demonstrated.
- AC8 — not checked — no real-database rollback/no-partial-write or REST/GraphQL regression checks for the specified invalid content/tag/association cases were run. Workspace test suite passed, with database-dependent tests ignored.
- AC9 — not checked — no live credential revoke/expiry/replay, URL leakage inspection, non-loopback insecure transport, host/origin denial, or client-metadata fetch check was performed end to end. Unit coverage does not prove deployment ingress policy.

## Gaps
- No actual MCP wire-protocol client + isolated PostgreSQL/GoTrue E2E flow, no authenticated browser session or role-removal/revoke/expiry matrix, and no remote mutation attempts (appropriately blocked by policy).
- No visual/browser inspection at desktop or phone widths; no screenshot or approved connect-page mockup evidence. Accessibility and issue-once/revoke/error UI states remain unverified.
- PostgreSQL/testcontainer-backed tests were ignored or unavailable; complete taxonomy concurrency/migration/association and REST/GraphQL integration evidence is missing.
- Human security review and deployment trusted-network/ingress policy approval are absent. JWT issuer validation remains unresolved. `MCP_MUTATIONS_ENABLED` only accepts unset/false; true fails startup. Do not enable remote mutations based on these test results.
- Image generation is disabled and AC6 is intentionally unmet. AC5's absent-tool observation does not prove zero provider/storage calls with counters.
- No live smoke test was performed in this run; checked-in/local MCP smoke output files were not treated as freshly executed test evidence.
