# Production-readiness revision plan

Intent: `my-cms-can-provide-a-mcp-server-entry-po`. This revision addresses the manual-test finding that mutation authorization currently trusts the request-controlled `Host` header. It does not declare production readiness or security approval.

## Steps

1. **Replace request-controlled mutation authorization.** Remove `mutations_allowed(host)` as a production security boundary in `apps/api/domain_mcp/src/auth.rs` and `protocol.rs`. Introduce an explicit deployment-controlled gate such as `MCP_MUTATIONS_ENABLED=false` by default, validated at startup, with a separate non-secret deployment policy proving the listener is on the intended private/trusted network. If the product needs loopback-only development mutations, make that a test/development-only mode selected by environment and reject it when the deployment is not explicitly non-production. Do not infer trust from `Host`, `X-Forwarded-Host`, or other client-controlled headers. Add tests for forged loopback Host on a non-loopback deployment, default-disabled behavior, invalid configuration, and enabled/disabled policy combinations. No remote mutation success until the security review approves the exact deployment policy.

2. **Harden the credential boundary.** Review `apps/api/domain_mcp/src/credentials.rs`, `routes.rs`, and the migration. Keep the opaque HMAC-bound credential, 8-hour TTL, audience binding, revocation and plaintext-once response. Add tests for constant-time comparison, replay after revoke, expiry, wrong audience, raw GoTrue JWT rejection, ownership on list/revoke, logs never containing the secret, and database failure fail-closed. Confirm `MCP_CREDENTIAL_HMAC_KEY` is distinct from `SUPABASE_JWT_SECRET`, is required at startup, and is supplied from the production secret manager rather than a file checked into the repository.

3. **Harden current-role authorization.** Review `apps/api/domain_auth/src/current_roles.rs` and MCP auth wiring. Verify issuer/audience/signature on the initial GoTrue JWT through the existing auth layer, then perform current-role lookup from the verified subject using a trusted internal GoTrue URL and service credential. Add a contract test against the supported GoTrue admin API path and a documented local compatibility adapter only if the deployed topology genuinely requires it; do not silently rewrite paths in production. Deny missing or malformed `banned_until`, deleted users, role removal, identity mismatch, lookup timeout/error and service-key errors. Add issuer validation to the existing JWT path if the production contract requires it, without weakening existing REST authorization.

4. **Verify MCP protocol and authorization end to end.** Start isolated Postgres/GoTrue and the API with disposable secrets and a documented topology. Use an actual MCP 2025-03-26 Streamable HTTP client, not only oneshot unit assertions. Exercise existing GoTrue sign-in, credential issue, credential redaction, MCP initialize, authenticated tools/list, current-role removal, revoke, expiry, wrong audience, raw GoTrue JWT as Bearer, and non-loopback mutation denial. Exercise no content mutation until step 1 and the human security review are complete. Confirm image tools are absent and no provider/storage calls occur.

5. **Verify content and taxonomy data integrity.** Run the full domain-posts suite with real PostgreSQL, including standalone tag create/rename conflict normalization (trim + case-insensitive), display spelling, slug collision, existing associations, concurrent requests, migration collision failure, and REST/GraphQL reuse regression. Run the gateway and domain-auth suites. Any unavailable database or skipped test is reported as blocked, not passed.

6. **Verify the admin connect UI and operator configuration.** Run the web test suite, inspect the connect page at desktop and phone widths, and verify sign-in redirect, insufficient role, issue-once secret display/copy, expiry, revoke and error states. Document the exact environment variables, secret-manager requirements, trusted network/ingress policy, token TTL, audience, local-only test setup, disabled image boundary, rollback trigger and post-deploy checks in `docs/features/mcp.md`. The missing visual mockup remains a human review item; do not treat the manual test report as a design mockup.

7. **Security and release gate.** Produce evidence for a human security review covering credential issuance, hashing, revocation, current-role freshness, JWT issuer/audience validation, proxy/TLS/host policy, trusted mutation gate, CSRF/session behavior on the connect page, logging/redaction, rate limits, replay, database transactions, and denial behavior. The feature is not ready for remote production mutations until that review is explicitly approved. Image generation remains disabled because provider, prompt disclosure and hard-spend cap are not approved.

## Files touched

- `apps/api/domain_mcp/src/auth.rs`, `protocol.rs`, `credentials.rs`, `routes.rs`, tests and migration as needed.
- `apps/api/domain_auth/src/lib.rs`, `current_roles.rs` and tests as needed for issuer validation and current-role contract.
- `apps/api/domain_posts/src/handlers/tag_helper/`, migrations and tests for full data-integrity evidence.
- `apps/web/src/app/admin/mcp/` and related tests.
- `docs/features/mcp.md` and the AI-DLC test/review artifacts.
- Deployment configuration only when the trusted mutation policy is explicitly defined; never add secrets to tracked files.

## Test approach

- Test first for the forged-Host vulnerability, default-disabled production behavior, credential replay/revocation/expiry/audience, issuer and current-role freshness, secret redaction, and transaction/concurrency behavior.
- Use real PostgreSQL and the isolated local GoTrue stack for integration evidence. Clearly label any compatibility proxy as test-only; production must use the actual configured GoTrue admin route.
- Use the real MCP client wire flow plus browser UI interaction. Unit tests alone do not establish production readiness.
- Required evidence before shipping remote mutations: full test outputs, live isolated E2E results, deployment-policy review, human security approval, and rollback/post-deploy checks.

## Current status

- Local implementation exists and focused tests pass.
- Live loopback smoke passes for API health, MCP initialize, credential issue after current-role fix, tools/list, image-tool omission and non-loopback mutation denial.
- The prior manual implementation used a request-controlled `Host` header; this revision treats that as a production blocker and requires its removal.
- No production deployment, commit or security approval is claimed.
- Implementation revision: the mutation flag currently accepts only unset or `false`; `true` fails startup because the private/trusted deployment policy has not been approved. There is no development-only mutation mode. Host and forwarded-host headers do not control mutation authorization.
- The current GoTrue JWT validation checks signature and audience but not issuer; issuer requirements and compatibility remain unresolved. Actual MCP-client/GoTrue E2E, browser visual checks, complete taxonomy integration coverage and human security review remain outstanding.
- Prior verification: domain_mcp 10 tests passed; domain_auth 32 passed; domain_posts 53 passed and 2 ignored; web 205 passed.
- Gateway failure investigation: the manifest test expected six services despite MCP registration; the four backup tests used a canonicalized Windows temp path with a verbatim prefix rejected by CFG-04. Updated only the gateway test expectation and platform-specific fixture path handling; production backup and MCP policy are unchanged.
- Verification: `cargo test --offline --manifest-path apps/api/Cargo.toml -p gateway --bin my-cms-api` — 34 passed, 0 failed, 4 ignored (all require Docker PostgreSQL testcontainers; not verified). All five previously failing tests passed.
- Focused MCP verification: `cargo test --offline --manifest-path D:/Workspace/doitsu-technology/my-cms/apps/api/Cargo.toml -p domain_mcp` — 10 passed, 0 failed across unit and integration tests; 0 doc tests. The default-closed mutation policy test passed.
- No commits or gate decisions were made; outstanding integration and security-review items above remain open.
