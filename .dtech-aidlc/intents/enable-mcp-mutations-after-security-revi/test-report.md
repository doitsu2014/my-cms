# Test report: Enable MCP mutations after security review so clients can create, edit, and publish posts, tags, and categories

## Commands run

| Command | Exit code | Result |
| --- | --- | --- |
| `cargo test --manifest-path apps/api/Cargo.toml -p domain_mcp --test protocol -- --test-threads=1` | 0 | 13 passed, 0 failed |
| `cargo test --manifest-path apps/api/Cargo.toml -p gateway --test mcp_mutations_fail_closed -- --test-threads=1` | 0 | 5 passed, 0 failed |
| `cargo test --manifest-path apps/api/Cargo.toml -p gateway oauth_ingress` | 0 | unittests: 4 passed (`oauth_ingress_*`); integration filter: 0 tests matching name in `mcp_mutations_fail_closed` |
| `cargo build --manifest-path apps/api/Cargo.toml` | 0 | `Finished dev` in 48.46s |
| `rg mcp:write` in `apps/api/**/*.rs` | 0 (no matches) | No `mcp:write` in API Rust |
| Inspect `docs/features/mcp-security-review.md` Sign-off | n/a | Fields empty |
| Inspect `docs/features/mcp.md` operator notes and concern 1 | n/a | No “only false is accepted”; concern 1 is human gate, not “review never happened” as code-block |

`git log` on this intent: `891de30` (step 1 policy), `748e0b2` (step 2 gateway), `f6cfaf7` (step 3 protocol), `75fb2ba` (step 4 docs). Branch `main` ahead of origin by 4 commits. Working tree: intent folder untracked only.

## Results

Protocol (`domain_mcp` `--test protocol`):

```
running 13 tests
test create_post_fail_closed_when_flag_false ... ok
test gotrue_jwt_is_rejected ... ok
test grant_is_mcp_read_only ... ok
test http_revoke_then_mcp_is_unauthorized ... ok
test initialize_requires_bearer_and_sends_www_authenticate ... ok
test invalid_mutating_args_are_validation_or_domain_without_write ... ok
test mutating_call_with_revoked_token_is_unauthorized ... ok
test mutating_call_without_bearer_is_unauthorized ... ok
test mutating_call_without_writer_or_admin_is_denied ... ok
test mutating_tools_succeed_when_flag_true_for_writer ... ok
test mutation_gate_defaults_closed_and_rejects_unapproved_configuration ... ok
test oauth_and_legacy_bearers_work_and_revoke_blocks ... ok
test tools_catalog_omits_image_generation ... ok
test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 16.27s
```

Gateway mutation process tests:

```
running 5 tests
test gateway_process_exits_nonzero_when_mcp_mutations_malformed ... ok
test gateway_process_exits_nonzero_without_mcp_resource_url ... ok
test gateway_process_starts_when_mcp_mutations_enabled ... ok
test gateway_process_starts_when_mcp_mutations_false ... ok
test gateway_process_starts_without_mutations_flag ... ok
test result: ok. 5 passed; 0 failed; ... finished in 13.67s
```

Host/TLS (`oauth_ingress_*` in `gateway` unittests):

```
test tests::oauth_ingress_proxied_allowed_host_https_passes ... ok
test tests::oauth_ingress_proxied_requires_single_https_proto ... ok
test tests::oauth_ingress_loopback_accepts_loopback_host_only ... ok
test tests::oauth_ingress_proxied_foreign_host_is_refused ... ok
test result: ok. 4 passed; 0 failed; 39 filtered out
```

Build: `Finished dev profile [unoptimized + debuginfo] target(s) in 48.46s` (existing unused-dep / missing-debug warnings only).

## Acceptance criteria check

| ID | Verdict | Evidence |
| --- | --- | --- |
| AC-R1 | **not checked** (human) | Sign-off in `docs/features/mcp-security-review.md` is empty (`Reviewer:` / `Date:` / `Findings:` / `Decision` have no values). Agents must not fill it. Production writes are not approved by this report. |
| AC-R2a | **pass** | `gateway_process_starts_without_mutations_flag` and `gateway_process_starts_when_mcp_mutations_false` ok (healthz 200 in those tests). |
| AC-R2b | **pass** | `gateway_process_starts_when_mcp_mutations_enabled` ok. |
| AC-R2c | **pass** | `gateway_process_exits_nonzero_when_mcp_mutations_malformed` ok. |
| AC-R2d | **pass** | `mutation_gate_defaults_closed_and_rejects_unapproved_configuration` ok. |
| AC-R3 | **pass** | `mutating_tools_succeed_when_flag_true_for_writer` ok (create/edit/publish post; tag; category). |
| AC-R4a | **pass** | `mutating_call_without_bearer_is_unauthorized`, `mutating_call_with_revoked_token_is_unauthorized` ok. |
| AC-R4b | **pass** | `mutating_call_without_writer_or_admin_is_denied` ok. |
| AC-R4c | **pass** | `create_post_fail_closed_when_flag_false` ok. |
| AC-R5 | **pass** | `invalid_mutating_args_are_validation_or_domain_without_write` ok. |
| AC-R6 | **pass** | `tools_catalog_omits_image_generation` ok. |
| AC-R7 | **pass** | Four `oauth_ingress_*` tests ok; intent did not change `oauth_ingress.rs`. |
| AC-R8 | **pass** | `grant_is_mcp_read_only` ok; `rg mcp:write` on `apps/api` Rust: no hits. |
| AC-R9 | **pass** | Covered by `mutating_tools_succeed_when_flag_true_for_writer` (`publish_post` via existing modify; no extra confirm tool). |
| AC-R10 | **pass** | `docs/features/mcp.md` operator notes: default off; `true` after human Sign-off; malformed fails; no “only `false` is accepted”. Concern 1: open human residual, not “review never happened” as the code-path story. Sign-off fields still empty in git. |
| AC-R11 | **not checked** | Live `GET https://cms-api.ducth.dev/healthz` and mutating `POST /mcp` are Deploy after human Decision. Not run. |

## Gaps

- AC-R1: human Sign-off; tester must not fill it.
- AC-R11: production mutating call; Deploy after Decision.
- Full workspace test suite beyond `domain_mcp` protocol, gateway mutation process tests, and `oauth_ingress_*` was not run (plan names those commands).
- Image generation remains unmet product AC6 (catalog omit is the check here).
- No MCP Inspector live session in this stage.
