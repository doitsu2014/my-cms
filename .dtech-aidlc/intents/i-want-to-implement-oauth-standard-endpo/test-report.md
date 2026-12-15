# Test report

## Commands run

Commands below were run from the repository root unless specified. Exit codes are from the process invocation.

| Command | Exit code | Evidence |
|---|---:|---|
| `cargo test -p domain_auth oauth_secrets --lib` (run from repo root) | 101 | Cargo could not find a `Cargo.toml` at the root. This attempt did not execute tests. |
| `cargo test -p domain_auth oauth_secrets --lib` (run from `apps/api`) | 0 | Completed but matched no tests: `running 0 tests`; 32 library tests filtered out. This is not evidence for the OAuth primitive by itself. |
| `cargo test --manifest-path apps/api/Cargo.toml -p domain_auth --test oauth_storage` | 0 | `running 3 tests`; all 3 passed, 0 failed. Tests cover secret format/distinctness, short or reused key rejection, keyed/deterministic hashing, purpose separation, and a changed hash for a replacement key. |
| `cargo test --manifest-path apps/api/Cargo.toml -p domain_auth` | 0 | `domain_auth` library: 32 passed, 0 failed; `oauth_storage`: 3 passed, 0 failed; binary/doc tests completed without failures. |
| `cargo test --manifest-path apps/api/Cargo.toml --workspace` | 0 | Full API workspace test suite and doc-tests completed successfully. |
| `cargo build --manifest-path apps/api/Cargo.toml --workspace` | 0 | Workspace build completed; `Finished 'dev' profile`. |

The successful Cargo runs emit existing workspace resolver and `CurrentRoleLookup` missing-`Debug` warnings; the OAuth secret module also warns that `OAuthSecretPurpose` does not implement `Debug`. No warning was treated as a test failure.

## Results

The implemented increment is limited to an in-memory OAuth secret primitive in `apps/api/domain_auth/src/oauth_secrets.rs`: OS CSPRNG-generated 256-bit opaque URL-safe secrets, HMAC-SHA-256 with explicit purpose separation, and constructor rejection for key material shorter than 32 bytes or byte-for-byte equal to the supplied legacy/GoTrue keys. The focused integration tests and broader test/build commands passed as recorded above.

This does not implement the OAuth authorization server, persistence, configuration/loading of the AS key, key lifecycle/rotation, authorization or token endpoints, or MCP bearer-token integration. Passing primitive tests do not establish OAuth endpoint or profile conformance. The existing MCP initialization authentication bypass is outstanding; no check in this run exercises or resolves it.

## Acceptance criteria check

The spec's acceptance criteria AC0–AC9 plus AC1a, AC1b, AC4a, and AC8a are release-level end-to-end checks (spec.md, “Acceptance criteria”). No full criterion is satisfied by this primitive-only increment. Each is blocked/not checked for release; the bounded evidence noted below applies only to the key/secret primitive and must not be read as conformance evidence.

| Criterion | Verdict | Evidence / reason |
|---|---|---|
| AC0 | Blocked / not checked | Requires client registration, HTTPS redirect validation, GoTrue login/consent handoff, PKCE, one-time code exchange, resource-bound tokens, and denial cases. Those flows/endpoints are not implemented. Primitive generation tests alone do not check it. |
| AC0a | Blocked / not checked | Atomic refresh rotation/replay-family revocation, access-token invalidation, expiry policy, and failure-closed role/storage behavior are not implemented. A test showing that a changed key changes a hash is not an operational rotation test. |
| AC1 | Blocked / not checked | No discovery, authorization, or token endpoints or real-client interoperability tests exist; no MCP/OAuth profile conformance is claimed. |
| AC2 | Blocked / not checked | Authorization/code validation and production-handler/router checks for the listed MCP methods were not run as part of this increment. The initialization-auth bypass remains outstanding. |
| AC3 | Blocked / not checked | OAuth GoTrue identity and role checks, attribution, and raw-GoTrue-JWT rejection in an OAuth flow are not integrated or exercised. |
| AC4 | Blocked / not checked | No persisted token validation, expiry, resource targeting, revocation, cross-replica behavior, or concurrent code-exchange behavior is implemented or checked. |
| AC5 | Blocked / not checked | No disposable deployment, legacy credential lifecycle/rollback test, or log/database/redirect secret-leakage check was performed. |
| AC6 | Not checked | Mutation startup configuration, tool availability, host/TLS policy, and ingress checks are unrelated to the primitive-focused evidence and were not run. |
| AC6a | Not checked | No deployed stack, DNS, TLS, proxy, canonical URL, or exact route evidence was exercised. |
| AC7 | Blocked / not checked | Operator OAuth issue/revoke/rotate/recovery documentation and a disposable deployment walkthrough are not part of this increment. |
| AC8 | Blocked / not checked | Consent and grant-management UI, browser behavior, accessibility, role/session errors, and durable revocation are not implemented or checked. |
| AC1a | Blocked / not checked | CIMD/DCR discovery, metadata fetching/validation, SSRF protections, abuse controls, and metadata capability claims are not implemented or tested. |
| AC1b | Blocked / not checked | No versioned compatibility matrix or independent Claude web/Desktop/Code deployed interoperability tests were performed. |
| AC4a | Blocked / not checked | No shared-PostgreSQL primary-read, replica, restart, partition, or confirmed-revocation tests were implemented or run. |
| AC8a | Blocked / not checked | No browser/API consent handoff, configured web origin, CSRF/subject/reuse/concurrency test, staging evidence, or security-review disposition exists. |
| AC9 | Not checked (release blocker) | No named qualified human OAuth/security reviewer or review disposition was provided or performed. Automated tests cannot satisfy this criterion. |

## Gaps

- Only the secret-generation/keyed-hash primitive was tested. Persistence and hash-only storage, AS key configuration/loading, key rotation lifecycle, endpoints, consent, OAuth/MCP integration, and initialization-auth bypass remain outstanding.
- The key-reuse test verifies equality rejection against key byte values supplied directly to the constructor; it does not prove runtime configuration loads the correct legacy or GoTrue key material.
- No endpoint/profile conformance, real-client, browser, ingress/deployment, multi-replica, failure-injection, log-redaction, migration/rollback, or human security-review evidence was produced.
- `cargo test -p domain_auth oauth_secrets --lib` reported success with zero executed tests due to filtering; the dedicated `oauth_storage` integration test is the actual focused evidence.
- The workspace build/test runs emitted compiler warnings, including a warning for `OAuthSecretPurpose` lacking `Debug`; these are non-failing but remain visible.
