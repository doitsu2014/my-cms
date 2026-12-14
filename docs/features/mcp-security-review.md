# MCP OAuth security review: evidence pack

Status: **not reviewed.** This page prepares a human security review of the CMS OAuth authorization server and the MCP resource ([mcp.md](mcp.md)). It lists what to review, where the code is and which tests cover it. It does not record a result: the sign-off block below stays empty until a named human reviewer fills it. Until then the release decision is blocked and MCP mutations stay disabled.

## Scope

- Authorization server in `apps/api/domain_auth/src/oauth/` (`mod.rs`, `config.rs`, `metadata.rs`, `register.rs`, `authorize.rs`, `consent_page.rs`, `session.rs`, `token.rs`, `revoke.rs`, `store.rs`, `migrations.rs`, `rate_limit.rs`, `error.rs`), `apps/api/domain_auth/src/oauth_secrets.rs`, `apps/api/domain_auth/src/current_roles.rs`.
- MCP resource in `apps/api/domain_mcp/src/` (`protocol.rs`, `oauth_bearer.rs`, `credentials.rs`, `auth.rs`, `routes.rs`, `config.rs`).
- Gateway ingress in `apps/api/gateway/src/oauth_ingress.rs` and `apps/api/gateway/src/main.rs` (`compose_routers_with_limits`, connect info).
- Restore invalidation in `apps/api/domain_backup/src/infra/supabase/pg_restore.rs`.
- Web sign-in handoff in `apps/web/src/auth/oauth-handoff.ts` and `apps/web/src/app/admin/login/page.tsx`; admin MCP page `apps/web/src/app/admin/mcp/`.
- Deployment configuration: `deployments/docker-swarm/apps/docker-compose.yaml`, `.env.example` files, `deployments/k8s/charts/my-cms-api`.
- Out of scope: GoTrue itself, the website, MCP mutations (disabled in code).

Test paths below are relative to `apps/api/` unless they start with `apps/web`.

## Threat items

| Item | What to check | Code path | Tests |
| --- | --- | --- | --- |
| Issuance | Codes and tokens are 256-bit OS randomness, opaque (not JWTs); codes live 10 min, access 1 h, refresh 8 h | `oauth_secrets.rs` `generate_secret`; `oauth/token.rs` `mint_pair`, `issue_pair`; `oauth/authorize.rs` `issue_code` | `code_exchange_refresh_rotate_and_logs_omit_secrets` (`domain_auth/tests/oauth_http.rs`); `secrets_are_opaque_and_distinct` (`domain_auth/tests/oauth_storage.rs`) |
| Hashing | Only HMAC-SHA-256 hashes stored, per-purpose domain separation, key ≥32 bytes and distinct from the GoTrue and legacy keys | `oauth_secrets.rs` `OAuthSecretKey`; `oauth/store.rs`; `oauth/config.rs` | `hashed_tokens_lookup_by_access_purpose_only` (`oauth_store.rs`); `key_must_be_strong_and_separate_from_existing_keys`, `hashes_are_keyed_and_change_on_rotation` (`oauth_storage.rs`); `validate_config_fails_when_oauth_key_missing_or_short_or_reused` |
| Audience / resource binding | Tokens only for `MCP_RESOURCE_URL`; `/mcp` checks the stored resource and scope `mcp:read` | `oauth/authorize.rs` `AuthorizationRequest::validate`; `oauth/token.rs` `issue_from_code`; `oauth/store.rs` `lookup_access`; `domain_mcp/src/oauth_bearer.rs` | `token_rejects_wrong_resource`, `authorize_rejects_wrong_resource_and_missing_pkce_and_bad_redirect`, `as_and_rs_metadata_match_env` |
| Revocation | RFC 7009 revoke of access and refresh; refresh revoke cascades to its access token; MCP refuses revoked tokens | `oauth/revoke.rs`; `oauth/store.rs` `revoke_presented` | `revoking_refresh_revokes_linked_access`, `http_revoke_then_mcp_is_unauthorized`, `oauth_and_legacy_bearers_work_and_revoke_blocks` |
| Role lookup and service key | Current writer/administrator role read per request with the service-role key; deny on any lookup error; refresh re-checks the role. Service-key compromise is critical | `current_roles.rs` `CurrentRoleLookup`, `has_writer_or_admin`; `oauth/authorize.rs` `role_allowed`; `oauth/token.rs` `current_role_allows`; `domain_mcp/src/protocol.rs` `authorize_actor` | `consent_csrf_and_role_denial`, `refresh_denied_after_role_removed`, `denies_removed_forged_disabled_and_malformed_roles`, `lookup_reads_current_roles_and_denies_http_failures`, `role_lookup_debug_redacts_key` |
| Host / TLS / proxy | Loopback bind: loopback `Host` only; proxied bind: issuer/resource hosts only and exactly one `X-Forwarded-Proto: https`; rightmost `X-Forwarded-For` trusted only when proxied | `gateway/src/oauth_ingress.rs`; `domain_backup/src/domain/policy.rs`; `oauth/rate_limit.rs` `client_key`; `oauth/config.rs` (https required when proxied) | `oauth_ingress_proxied_foreign_host_is_refused`, `oauth_ingress_proxied_requires_single_https_proto`, `oauth_ingress_proxied_allowed_host_https_passes`, `oauth_ingress_loopback_accepts_loopback_host_only`, `validate_config_requires_resource_url_and_https_when_proxied` |
| CSRF and consent | Double-submit `oauth_csrf` (constant-time compare), foreign `Origin` refused, `Secure` on https, consent page escapes client data and labels the name as self-declared | `oauth/authorize.rs` `authorize_post`, `csrf_valid`, `origin_allowed`; `oauth/consent_page.rs` | `consent_csrf_and_role_denial`, `consent_post_rejects_foreign_origin`, `consent_cookies_secure_on_https_issuer`, `consent_page_escapes_and_shows_redirect_host` |
| Session handoff cookie (D1) | `oauth_session` carries the GoTrue access JWT: HttpOnly, `SameSite=Lax`, `Path=/oauth`, ≤10 min and ≤ token expiry, `Secure` on https, cleared after a code is issued. **Risk:** a stolen cookie grants full CMS API access for its lifetime (an opaque server-side session id was the rejected alternative) | `oauth/session.rs`; `apps/web/src/auth/oauth-handoff.ts` | `session_handoff_sets_cookie_and_redirects`, `authorize_with_session_cookie_shows_consent`; `apps/web/src/auth/oauth-handoff.test.ts` |
| Login CSRF on `POST /oauth/session` | An attacker binding a victim browser to the attacker's account: mitigated by a mandatory `Origin` equal to the login page origin and `return_to` limited to `/oauth/authorize?`. Reviewer to confirm sufficiency | `oauth/session.rs` `origin_ok`, `return_to_ok` | `session_handoff_rejects_bad_origin_return_to_and_token` |
| DCR redirect validation | Absolute URIs, no fragment, no script/data/file schemes, `http` only for loopback, caps on count/length/name; no redirect before an exact match (open redirect fixed) | `oauth/register.rs` `validate_redirect_uri`; `oauth/authorize.rs` `preflight`, `redirect_with` | `register_rejects_unsafe_redirect_uris`, `authorize_never_redirects_to_unregistered_uri`, `redirects_preserve_existing_query` |
| Unbounded DCR rows | Registration is public and only rate-limited per client key; nothing limits the total number of client rows | `oauth/register.rs` | `register_is_public_only_and_rate_limited` (rate limit only). **Open residual** |
| Logging redaction | No token, code, verifier, secret key or JWT in logs or `Debug` output | `oauth/token.rs`, `oauth/authorize.rs` (`tracing` fields), `oauth/error.rs`, `IssuedCredential` / `CurrentRoleLookup` / `OAuthConfig` / `McpConfig` / `NewCode` / `SessionForm` `Debug` | `code_exchange_refresh_rotate_and_logs_omit_secrets`, `oauth_and_legacy_bearers_work_and_revoke_blocks`, `issued_credential_debug_redacts_plaintext`, `role_lookup_debug_redacts_key` |
| Rate limits | Per-router sliding window per route and client, idle eviction, 10 000-key cap (fail closed), per instance only | `oauth/rate_limit.rs` | `token_and_authorize_bursts_return_429`, `register_is_public_only_and_rate_limited`, `idle_keys_are_removed_after_window`, `new_keys_refused_at_max_keys`, `forwarded_for_ignored_when_not_trusted`, `rightmost_forwarded_for_is_key_when_trusted` |
| Replay | Codes and refresh tokens consumed in one `UPDATE ... RETURNING`; refresh bound to its `client_id`; PKCE S256 required | `oauth/store.rs` `consume_code`, `consume_refresh`; `oauth/token.rs` `rotate_refresh` | `concurrent_code_exchange_succeeds_once`, `concurrent_refresh_succeeds_once`, `refresh_requires_same_client_id` |
| Refresh reuse detection | Reuse of a rotated refresh token does not revoke the token family (RFC 9700 recommendation). **Open residual** | `oauth/store.rs` `consume_refresh` | none |
| Restore | Restore marks all OAuth codes used and tokens revoked in the restore transaction; legacy `mcp_` credentials are not revoked (D2) | `domain_backup/src/infra/supabase/pg_restore.rs` `RESTORE_CREDENTIAL_INVALIDATION`, `restore_script` | `restore_invalidation_sql_covers_oauth_tables_only`, `restore_script_invalidates_after_the_data_load`; `restore_invalidates_oauth_codes_and_tokens` (needs a Supabase stack, not run yet) |
| Purge | Expired rows deleted hourly 24 h after expiry; a wrong `WHERE` would force re-authorization, not leak data | `oauth/store.rs` `purge_expired`; `domain_auth/src/service.rs` `spawn_purge` | `purge_expired_deletes_only_old_rows` |
| GoTrue JWT issuer check gap | `validate_supabase_token` checks signature and audience but not the `iss` claim. Not changed by this intent. **Open residual** | `domain_auth/src/lib.rs` `validate_supabase_token` | none |
| Mutations | `MCP_MUTATIONS_ENABLED=true` fails startup; runtime always returns `false` | `domain_mcp/src/auth.rs` `mutation_policy`, `mutations_allowed` | `mutation_gate_defaults_closed_and_rejects_unapproved_configuration`, `gateway_process_exits_nonzero_when_mcp_mutations_enabled`, `gateway_process_starts_without_mutations_flag` |

## Sign-off

To be filled by a named human reviewer only. An agent must not fill or change this block.

- Reviewer:
- Date:
- Findings:
- Decision (approve / approve with conditions / reject):
