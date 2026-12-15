# Live run: not performed (2026-12-14)

No live run was performed. The Test stage (agent) had no environment that meets the R12 prerequisites, so every step below is `not run`. Nothing here was marked passed without a run.

- Environment: none available. The R12 runbook (`docs/features/mcp.md`, "Live verification runbook") needs a long-running gateway started from `deployments/docker-swarm/apps/docker-compose.yaml` with real secrets, a TLS-terminating proxy that sends exactly one `X-Forwarded-Proto: https`, a real GoTrue (Supabase stack) with one writer user and one user without a CMS role, and a human with a browser. The test machine is a developer workstation without a TLS-fronted deployment, without a reachable real GoTrue stack and without a human at a browser during the Test stage.
- Client: none. MCP Inspector was not started.
- Date: 2026-12-14 (Test stage date; no run happened on it)
- Operator: none (agent only)

| Step | Result (pass / fail / not run) | Notes |
| --- | --- | --- |
| 1 Gateway ready (from docker-swarm files, `/healthz` 200) | not run | No live environment. The in-process gateway integration tests (`gateway_process_starts_without_mutations_flag`, see `test-report.md`) start the gateway binary against a throwaway Postgres and are not a substitute for this step (no docker-swarm files, no real secrets, no TLS proxy). AC6.4 stays `not checked`. |
| 2 Discovery | not run | Only covered by in-process router tests (`as_and_rs_metadata_match_env`). |
| 3 Registration | not run | Only covered by in-process router tests (`register_is_public_only_and_rate_limited`, `register_rejects_unsafe_redirect_uris`). |
| 4 Browser login from logged out reaches consent | not run | Needs a human browser and real GoTrue. Unit tests cover the pieces (`session_handoff_sets_cookie_and_redirects`, `authorize_with_session_cookie_shows_consent`, `src/auth/oauth-handoff.test.ts`, login page tests) but not the browser path end to end. AC2.6 stays `not checked`. |
| 5 Consent | not run | In-process only (`consent_csrf_and_role_denial`, `consent_page_escapes_and_shows_redirect_host`). |
| 6 Token exchange | not run | In-process only (`code_exchange_refresh_rotate_and_logs_omit_secrets`). |
| 7 MCP read 200 | not run | In-process only (`oauth_and_legacy_bearers_work_and_revoke_blocks`). |
| 8 Refresh | not run | In-process only (`refresh_requires_same_client_id`, `concurrent_refresh_succeeds_once`). |
| 9 Revoke then 401 | not run | In-process only (`http_revoke_then_mcp_is_unauthorized`). |
| 10 Non-writer refusal | not run | In-process only (`consent_csrf_and_role_denial`). |

## Consequences for the concern ledger

- Concern 2 (never run against a live gateway) stays `open` in `docs/features/mcp.md`.
- AC2.6, AC6.4 and the live steps of AC12.2 are `not checked` in `test-report.md`.
- Concern 8 stays `open` until runbook step 4 is seen working in a real browser.

## What a human operator must do

Follow the runbook in `docs/features/mcp.md`, copy the run-log template into a new version of this file, fill every row with the observed result, and attach status codes or screenshots.
