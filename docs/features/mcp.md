# MCP resource (OAuth + CMS-issued fallback credentials)

Status: Streamable HTTP resource at `/mcp` (MCP JSON-RPC **2025-03-26** and **2025-06-18**, see [Protocol versions](#protocol-versions)). Authorization practice selected for this CMS: **MCP Authorization, 2025-06-18** plus the RFCs named in the `improve-oauth-solution` spec (RFC 6749 authorization-code, RFC 6750, RFC 7636 S256, RFC 8414, RFC 8707, RFC 9728, RFC 7009, RFC 7591 public DCR, RFC 9700 BCP). This is a product selection, **not** a conformance certificate. Image generation is omitted. Mutating tools are refused unless `MCP_MUTATIONS_ENABLED=true`, and `true` is allowed only after a named human signs off [mcp-security-review.md](mcp-security-review.md); that sign-off is still empty, so mutations stay disabled. Request headers and network location never enable them.

The CMS OAuth authorization server issues tokens for two audiences: the MCP resource (`MCP_RESOURCE_URL`, scope `mcp:read`) and the admin API (`CMS_API_RESOURCE_URL`, default `OAUTH_ISSUER`, scope `cms:api`), the latter only to the first-party client `cms-admin` (the admin app). A token for one audience is refused by the other. See "Admin sign-in" in [software-architecture.md](../architecture/software-architecture.md).

Passing `cargo test -p domain_auth --test oauth_storage` (primitive hashing tests) is **not** a complete OAuth solution.

## How authorization works

1. MCP clients discover the resource at `GET /.well-known/oauth-protected-resource/mcp` (`resource` = `MCP_RESOURCE_URL`) and the authorization server at `{OAUTH_ISSUER}/.well-known/oauth-authorization-server`.
2. Public clients register at `POST /oauth/register` (no `client_secret`). Redirect URIs must be absolute, without fragment, not `javascript:` / `data:` / `file:` / `vbscript:`, and `http` only for loopback hosts (`127.0.0.1`, `localhost`, `[::1]`); at most 10 URIs of at most 2048 characters, and a `client_name` of at most 100 characters. They run authorization-code + S256 PKCE at `GET/POST /oauth/authorize` and `POST /oauth/token`, with `resource` exactly `MCP_RESOURCE_URL` and scope `mcp:read`. `POST /oauth/revoke` revokes access or refresh tokens; revoking a refresh token also revokes the access token issued with it.
3. `/oauth/authorize` never redirects to a `redirect_uri` before the client exists and the URI exactly matches a registered one; otherwise it answers a 400 page. Error and code redirects keep any query the registered URI already has.
4. A signed-out browser is sent to the CMS login (`/admin/login?from=/oauth/authorize?...`, or `OAUTH_LOGIN_URL`). After signing in, the login page posts the GoTrue access token to `POST /oauth/session`, which checks the `Origin` (the login page's origin) and that `return_to` is an `/oauth/authorize?` request, then sets the `oauth_session` cookie (HttpOnly, `SameSite=Lax`, `Path=/oauth`, at most 10 minutes and never past the token expiry, `Secure` on an https issuer) and returns to the consent page. A visitor who is already signed in gets a "Continue to authorization" button. The cookie is cleared once a code is issued.
5. The login page shows the connecting app's `client_name` (as text, marked "not verified") and a Sign in · Review · Done stepper. Only users with a **current** `my-headless-cms-writer` or `my-headless-cms-administrator` role (via `CurrentRoleLookup`) may consent. The consent page labels the client name as declared by the client (not verified) and shows the redirect host. The consent `POST` is refused when it carries a foreign `Origin`, and needs the `oauth_csrf` double-submit value (`Secure` on an https issuer). After **Allow**, the server answers with an "Access granted" page (S4) that forwards to the client's `redirect_uri` with the code; **Deny** redirects with `error=access_denied`. Errors (invalid link, no access, page expired, too many attempts, server error) use one branded page with plain-language copy and a strict CSP.
6. Issued access tokens are **opaque** (not GoTrue JWTs), HMAC-hashed with `OAuthSecretPurpose::AccessToken` and `OAUTH_SECRET_KEY`. Access TTL 1 hour; refresh 8 hours, rotated. Codes and refresh tokens are consumed in one SQL statement, so a concurrent replay cannot succeed twice. A refresh token works only for the client it was issued to and only while the user still holds the writer or administrator role. Tokens issued before the client-binding migration cannot be refreshed. Expired codes and tokens are purged hourly 24 hours after expiry.
7. `POST /mcp` (including `initialize`) requires `Authorization: Bearer`. Unauthorized responses are HTTP 401 with `WWW-Authenticate` pointing at the RFC 9728 URL. **This is a breaking change** for clients that probed `initialize` without a token: they must complete the OAuth flow (or use a fallback `mcp_` credential) and reconnect.
8. Dual Bearer: a valid OAuth access token **or** a valid legacy `mcp_<id>.<secret>` credential. A raw GoTrue JWT is rejected. After verification, `CurrentRoleLookup` runs again.

Do **not** treat GoTrue as an OAuth authorization server. Do **not** paste a GoTrue access JWT into an MCP client.

## Tools

`tools/list` returns these 13 tools, each with `annotations` (`readOnlyHint`, and for write tools `destructiveHint` and `idempotentHint`) that clients use to decide approval prompts. Read-only tools always run; mutating tools are refused with `MUTATIONS_FAIL_CLOSED` unless `MCP_MUTATIONS_ENABLED=true`. Every call needs a caller with the writer or administrator role.

| Tool | Kind | Purpose |
|---|---|---|
| `list_posts` | read-only | Newest-first page of post summaries (`published`, `limit` 1-100, `offset`); no content. |
| `get_post` | read-only | One post by `id`: content, `contentFormat` (`markdown`, or `html` for a body that is not converted yet; also on every translation, and kept by `includeContent: false`), tags, category, publish state, `translations[]` and `availableLanguages` (sorted codes). `language` returns only that translation as `translation` (no source body, no `translations`; unknown code is `LANGUAGE_NOT_FOUND` with the available list). `includeContent: false` drops the `content` bodies (previews stay) and adds `contentOmitted: true` (the key is absent otherwise). `includeTranslations: false` leaves out the `translations` array and keeps the source `content` and `availableLanguages` (`language` wins and ignores it). A result larger than `MCP_MAX_RESULT_BYTES` is `RESULT_TOO_LARGE`, never truncated. An unknown `id` is `NOT_FOUND: post <id> not found`; a non-string `language` or a non-boolean `includeContent` or `includeTranslations` is `VALIDATION`. Every `get_post` error ends with ` Next step: <action>`. A success also carries the same JSON object as `structuredContent`, described by the tool's `outputSchema`; an error never does. |
| `list_categories` | read-only | Categories (ids for `categoryId`). |
| `create_post` | mutating | Create a post. `content` is GitHub-style Markdown, declared with `contentFormat: "markdown"`. |
| `edit_post` | mutating | Edit a post's source-language fields; only the fields given change. `content` replaces the whole body (read it with `get_post`, revise, send the full text) and must be Markdown, declared with `contentFormat: "markdown"`; `contentFormat` without `content` is refused. Sending Markdown for an `html` post converts it, and the old HTML is kept as a backup. Pass `rowVersion` from `get_post` so a concurrent edit is rejected. Translations are kept; a `translations` argument is refused with `VALIDATION` (use `save_post_translation`). |
| `publish_post` | mutating | Publish a post. |
| `create_category` | mutating | Create a category. |
| `edit_category` | mutating | Edit a category; only the fields given change. |
| `create_tag` | mutating | Create a standalone tag. |
| `rename_tag` | mutating | Rename a standalone tag. |
| `assign_tags_to_post` | mutating | Replace a post's tags. |
| `assign_tags_to_category` | mutating | Replace a category's tags. |
| `save_post_translation` | mutating | Save a translation you produced for post `id` in `language` (e.g. `de`, `pt-BR`; read the source with `get_post {id}`). Creates the language or replaces the existing one (matched case-insensitively). `content` is Markdown, declared with `contentFormat: "markdown"`, also when the source is `html`. The server checks coverage and raw HTML against the source. Returns `{translationId, language, replaced}`. |

### Arguments

Every tool's `inputSchema` in `tools/list` names its fields and the required ones. Field names are camelCase. Results hold a single text content item with JSON (or the new id for create tools).

`get_post` is the only tool with an `outputSchema`. Its successful result holds the post twice, with equal values: as JSON in `result.content[0].text` (as before) and as an object in `result.structuredContent`. Both are always sent, whatever protocol version the client negotiated. A failed `get_post` has `isError: true` and the error text only.

| Tool | Required | Optional |
|---|---|---|
| `list_posts` | — | `published`, `limit` (default 20, max 100), `offset` |
| `get_post` | `id` | `language`, `includeContent` (default `true`), `includeTranslations` (default `true`) |
| `list_categories` | — | — |
| `create_post` | `title`, `content`, `contentFormat`, `categoryId` | `previewContent`, `published` (default `false`), `tagNames`, `thumbnailPaths` (default `[]`) |
| `edit_post` | `id` | `title`, `content`, `contentFormat` (required with `content`), `previewContent`, `categoryId`, `published`, `tagNames`, `thumbnailPaths`, `rowVersion` |
| `publish_post` | `id` | `rowVersion` |
| `create_category` | `displayName`, `categoryType` (`Blog` or `Other`) | `parentId`, `tagNames` |
| `edit_category` | `id` | `displayName`, `categoryType`, `parentId`, `tagNames`, `rowVersion` |
| `create_tag` | `name` | — |
| `rename_tag` | `id`, `name` | — |
| `assign_tags_to_post` / `assign_tags_to_category` | `id`, `tagNames` | — |
| `save_post_translation` | `id`, `language`, `title`, `content`, `contentFormat` | `previewContent` |

Edits are partial: the server reads the current record and lays the given fields over it, so an omitted `tagNames` keeps the existing tags. `rowVersion` is an optional optimistic-concurrency check; without it the current version is used. Edits never change translations (use `save_post_translation`). `list_posts` pages in memory after loading every post (`apps/api/domain_mcp/src/handlers/tools.rs`); fine for this CMS's size, move paging into SQL if the post count grows large.

Translate flow: read the source with `get_post {id}`, translate it with your own AI, save it with `save_post_translation {id, language, title, previewContent, content, contentFormat: "markdown"}`, then read `get_post {id, language}`. The server calls no AI provider. Validation and replace rules: [ai-translation.md](ai-translation.md).

New or changed text that is not declared as Markdown is refused, whoever sends it: `New or changed content must be Markdown. Send contentFormat "markdown".` A client with an older `tools/list` does not know the field and gets this text; reconnect or refresh it.

`save_post_translation` writes text that the public site renders; its threats and mitigations are the **Translation write** row of [mcp-security-review.md](mcp-security-review.md).

## Protocol versions

`initialize` answers with the version the client asked for when it is `2025-03-26` or `2025-06-18`. For any other version, or none, it answers `2025-06-18`, and the client decides whether to continue. Later versions are not advertised. Tool results do not depend on the negotiated version.

**Known deviation:** the 2025-06-18 specification says a server must answer `400` to an unsupported version in the `MCP-Protocol-Version` header. This server ignores the header, because enforcing it could break clients that work today. The server is stateless and does not remember the version of a session.

## Read, revise, save with an AI harness

1. `get_post {id}` returns the full post (`content`, `contentFormat`, `previewContent`, `tagNames`, `categoryId`, `published`, `rowVersion`, `translations[]`, `availableLanguages`).
2. Revise the text, then `edit_post {id, content, contentFormat: "markdown", rowVersion}` with the full revised body in Markdown and the `rowVersion` from step 1. A stale `rowVersion` is rejected (`Row version is not matched`); read again and retry.
3. `get_post {id}` to confirm. For another language use `save_post_translation`; `edit_post` never changes translations.

Writes need `MCP_MUTATIONS_ENABLED=true`, which is allowed only after the named human sign-off in [mcp-security-review.md](mcp-security-review.md). Until then `edit_post` returns `MUTATIONS_FAIL_CLOSED`.

## Diagnosing "get_post returns basic fields" / "cannot edit"

Run the five requests below against the deployment in question, then read the outcome table. Use a non-production deployment, or production only after the sign-off in [mcp-security-review.md](mcp-security-review.md). The token comes from the environment, never from this page: `export MCP_TOKEN=<access token>`, `export MCP_URL=<MCP_RESOURCE_URL>`, `export POST_ID=<post uuid>`, `export ROW_VERSION=<rowVersion from step 3>`, `export CONTENT=<full revised body, JSON-safe text>`. Step 4 is a write; it only changes data when the mutation flag is on.

```sh
call() { curl -sS "$MCP_URL" -H "Authorization: Bearer $MCP_TOKEN" -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' -d "$1"; echo; }

# 1. initialize: note serverInfo.version
call '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"diag","version":"0"}}}'
# 2. tools/list: every tool should carry annotations; edit_post should be listed
call '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
# 3. get_post: expect content, previewContent, rowVersion, translations, availableLanguages
call "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"get_post\",\"arguments\":{\"id\":\"$POST_ID\"}}}"
# 4. edit_post: sends CONTENT as the whole body and ROW_VERSION from step 3
call "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"edit_post\",\"arguments\":{\"id\":\"$POST_ID\",\"content\":\"$CONTENT\",\"contentFormat\":\"markdown\",\"rowVersion\":$ROW_VERSION}}}"
# 5. get_post again: content should equal $CONTENT and rowVersion should be one higher
call "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"get_post\",\"arguments\":{\"id\":\"$POST_ID\"}}}"
```

| What you see | Cause | Action |
|---|---|---|
| (a) `serverInfo.version` or the image tag predates #77/#78, or step 3 has no `availableLanguages` | Old build | Upgrade the image to a build that includes #77 and #78 (full `get_post`, `save_post_translation`). |
| (b) Step 4 returns `MUTATIONS_FAIL_CLOSED` | Mutation flag off | Expected until the named human sign-off in [mcp-security-review.md](mcp-security-review.md); only then set `MCP_MUTATIONS_ENABLED=true`. |
| (c) Steps 3 to 5 show the full post and the saved content, but the client shows less | Client side | Reconnect or refresh the connector so it fetches `tools/list` again, and enable the write tools in the client. For large posts use `includeContent: false` or `language`. |
| (d) Anything else (other errors, step 5 does not show the change) | Not explained here | Open a new intent with the recorded responses. |

### Build version

`initialize` reports `serverInfo.version` as `<crate version>+<short commit sha>` (for example `0.1.1+0123456`). The sha is baked in at image build time from `MY_CMS_BUILD_SHA` (the release workflow passes the commit). `+unknown` means the image was built without it (local build or an old pipeline); compare the sha with the commit you expect to be deployed.

### Troubleshooting: `get_post` shows `{}` or no content

Collect facts before changing anything, and never paste the token.

1. **Which build?** Run step 1 of the diagnosis above and read `serverInfo.version`. A version without `+sha`, or a sha older than the fix you expect, is an old build. Workaround: redeploy the current image.
2. **What does the server really send?** Fetch the raw JSON-RPC response with `curl` (step 3 above, token from `$MCP_TOKEN`) or with MCP Inspector, and look at the HTTP status, `result.content[0].text` and `result.structuredContent`. Both must hold the same full post; a build without `structuredContent` is older than this feature. If they do, the server is fine and the client is hiding it (steps 3 and 4). The server no longer answers a `get_post` call with an empty text: failures come back as `isError: true` with a code (`NOT_FOUND`, `VALIDATION`, `LANGUAGE_NOT_FOUND`, `RESULT_TOO_LARGE`, `DOMAIN`, `INTERNAL`) and a ` Next step:`. `INTERNAL: empty tool result` is the last-resort guard: report the tool name and time to the CMS operator.
3. **Stale tool catalog.** The client may hold an older `tools/list`. A catalog from an older build has no `outputSchema` for `get_post`, so the client may not use `structuredContent`. Workaround: reconnect or refresh the connector so it fetches the catalog again.
4. **Client output-size limit.** A long post with translations can be larger than the client shows (a 40 000 character body is covered by a test, but clients may truncate or collapse large results). Workaround: read in parts. `get_post {id, includeTranslations: false}` returns the source body and `availableLanguages`; then `get_post {id, language}` returns one translation. `get_post {id, includeContent: false}` returns the metadata only. A result over `MCP_MAX_RESULT_BYTES` (default 8 MiB) is refused with `RESULT_TOO_LARGE` and the same part-wise instructions; nothing is truncated.
5. **Arguments.** `includeContent: false` returns no `content` on purpose (`contentOmitted: true`); `language` returns `translation` and no source `content`. Drop both arguments to get the full post. Wrong argument types are rejected with `VALIDATION`.

### Evidence procedure

Run this against the exact public URL the connector uses. Never write the token to a file or to a record: pass it only through `$MCP_TOKEN`. Posts may be unpublished, so record sizes and hashes, not bodies.

- E1 Deployed build: the running image digest (`docker service inspect my-cms-api --format '{{.Spec.TaskTemplate.ContainerSpec.Image}}'` or `kubectl get pod -o jsonpath='{..imageID}'`), matched against the release workflow run that pushed it.
- E2 Raw response: `curl -sS -D headers.txt -o body.json -w '%{http_code} %{size_download}\n' -H "Authorization: Bearer $MCP_TOKEN" -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' --data '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_post","arguments":{"id":"<failing id>"}}}' "$MCP_URL"`. Record the status, the headers (`Content-Type`, `Content-Length`, `Content-Encoding`, `Transfer-Encoding`, proxy headers), the size and `sha256sum body.json`. Repeat with `includeContent:false` for comparison. Redact before sharing: the article is in the response twice, so save the filter below as `redact.jq` and run `jq -f redact.jq body.json` on the whole response. It replaces every `title`, `slug`, `previewContent` and `content` string in both forms with its byte length, and leaves error texts readable. A text that is not JSON is replaced, not printed.

  ```jq
  def mask: if type == "string" then "<\(utf8bytelength) bytes>" else . end;
  def redact: walk(if type == "object" then with_entries(if (.key | IN("title", "slug", "previewContent", "content")) then .value |= mask else . end) else . end);
  if (.result | type) != "object" or .result.isError == true then .
  else .result |= ((if has("structuredContent") then .structuredContent |= redact else . end)
    | (if (.content | type) == "array" then .content |= map(if .type == "text" then .text |= ((fromjson? | redact | tojson) // "<unparsed text>") else . end) else . end)) end
  ```

  The filter does not mask `createdBy` and `lastModifiedBy` (they can hold an email address; tags have them too) or `thumbnailPaths`. Remove these three by hand, in both forms, before sharing the output. Never share `body.json` itself.
- E3 The same call from inside the host or cluster to the API port (bypassing the proxy), to compare size and sha256 with E2.
- E4 Size data: `SELECT p.id, octet_length(p.content) AS source_bytes, coalesce(sum(octet_length(t.content)),0) AS translation_bytes FROM posts p LEFT JOIN post_translations t ON t.post_id = p.id GROUP BY p.id ORDER BY octet_length(p.content) + coalesce(sum(octet_length(t.content)),0) DESC LIMIT 10;` then compare the failing post with a working one.
- E5 Server log: look for the `mcp tool call` line for the connector's call. It has `tool`, `outcome` (`ok` or the error code), `result_bytes`, `duration_ms` and `user_agent`; the `mcp client` line after `initialize` has `client_name`, `client_version` and `protocol_version` (the version the client asked for, not the negotiated one). `result_bytes` counts the text only, not `structuredContent`. The logs never hold the arguments, the result text or the token.
- E6 Client comparison: the same default call from MCP Inspector or Claude Code against the same URL.
- E7 Threshold probe (only when E2 equals E3 and is complete while the connector shows `{}`): call `get_post` from the connector for posts of increasing size from E4, and with `includeTranslations:false`. The largest `result_bytes` (E5) the connector still shows is the threshold T; set `MCP_MAX_RESULT_BYTES` to T so the connector gets `RESULT_TOO_LARGE` with part-wise instructions instead of `{}`. This lowers the limit for every client. A threshold measured with a build that did not send `structuredContent` is no longer valid: the response body is now larger for the same `result_bytes`, so measure it again.

## Operator notes

- Env (all required, read once when the gateway composes its routers): `OAUTH_ISSUER` (public API URL, **not** equal to `SUPABASE_URL`), `MCP_RESOURCE_URL` (canonical `/mcp` URL; no loopback default any more), `OAUTH_SECRET_KEY` (≥32 bytes, distinct from `MCP_CREDENTIAL_HMAC_KEY` and `SUPABASE_JWT_SECRET`), `MCP_CREDENTIAL_HMAC_KEY` (required, non-empty, distinct from `SUPABASE_JWT_SECRET`), plus existing `SUPABASE_URL` / `SUPABASE_JWT_SECRET` / `AUTHORIZATION_AUDIENCE` / `SUPABASE_SERVICE_ROLE_KEY` / `DATABASE_URL`. Optional: `OAUTH_LOGIN_URL` (default `/admin/login`), `OAUTH_RATE_LIMIT_PER_MINUTE` (default 30). When `HOST` is not a loopback IP (proxied bind, e.g. `0.0.0.0`) `OAUTH_ISSUER` and `MCP_RESOURCE_URL` must be `https`, and startup fails otherwise. Supply secrets through the deployment secret manager, never a checked-in file. Set `SUPABASE_INTERNAL_URL` to the trusted internal GoTrue base when needed. Web: `PUBLIC_OAUTH_ISSUER_URL` (optional; defaults to `PUBLIC_REST_API_URL`, then same origin).
- Declared in `apps/api/.env.example`, `deployments/docker-swarm/apps/.env.example`, the `my-cms-api` environment of `deployments/docker-swarm/apps/docker-compose.yaml` and the `my-cms-api` Helm chart (`appConfig` / `appSecrets`). The gateway test `required_env_is_declared_in_deployment_files` fails when a required variable is missing from any of them.
- Host / TLS: `/oauth/*`, `/.well-known/oauth-authorization-server`, `/.well-known/oauth-protected-resource/mcp` and `/mcp` follow the backup routes' policy. A loopback bind accepts only loopback `Host` names on `PORT`; a proxied bind accepts only the `OAUTH_ISSUER` / `MCP_RESOURCE_URL` hosts and needs exactly one `X-Forwarded-Proto: https`, else 403 `HOST_NOT_ALLOWED` / `TLS_REQUIRED`. Terminate TLS in front of the gateway; do not weaken this check for clients.
- Rate limits are per gateway instance and per route (`register`, `authorize`, `token`, `session`), held in memory and not shared across replicas. The client key is the TCP peer address; behind the single trusted proxy (Traefik, proxied bind) it is the **rightmost** `X-Forwarded-For` entry, which only that proxy can set. Idle keys are evicted and at most 10 000 keys are tracked (new keys are refused at the cap). With the Helm chart's autoscaling the effective limit grows with the pod count.
- Restore: a restore marks every OAuth authorization code used and every OAuth access / refresh token revoked, in the same database transaction as the data load. All MCP clients must reconnect (authorize again). Registered clients are kept. Fallback `mcp_` credentials are **not** revoked: one revoked after the backup point becomes valid again until it expires (at most 8 hours); revoke it again from **Authorization** (`/admin/authorization`) after a restore (residual risk, decision D2). OAuth tables are in a backup only when the instance's `app_schemas` includes the schema the `domain_auth` migrations created them in (`public` by default); otherwise the restore neither brings them back nor needs to invalidate them.
- **Connected apps** (`/admin/authorization`): lists the apps the signed-in user authorized, with connected date, last use (updated at most once a minute) and status, from `GET /oauth/grants`; **Revoke** (**Remove** for an expired app) calls `DELETE /oauth/grants/{client_id}`, which revokes that client's access and refresh tokens for the user (unredeemed authorization codes are not revoked; they expire after 10 minutes) (the first-party `cms-admin` cannot be revoked here). **Approve** (administrators only) calls `PUT /oauth/clients/{client_id}/verified` (`DELETE` withdraws it, both on the administrator mount; 404 for unknown or first-party clients): the consent page then shows "verified by your admin" instead of "not verified", and `oauth_clients.verified_at` / `verified_by` record when and by whom. It approves that one registration, not an app name: an app that registers again gets a new `client_id` and starts unverified. The sign-in page keeps "not verified" because it only sees URL parameters. Fallback `mcp_` credentials sit below in a collapsed section. The MCP connect page (`/admin/mcp`) only shows the server URL and set-up steps.
- Rotate `OAUTH_SECRET_KEY` after an incident (invalidates hashed OAuth material). Revoke OAuth tokens via `POST /oauth/revoke`. Revoke fallback credentials from **Authorization** (`/admin/authorization`).
- `MCP_MAX_RESULT_BYTES` (optional, default `8388608`, 8 MiB): the largest tool result text in bytes. It measures `result.content[0].text` only, so the `structuredContent` copy in a `get_post` result does not count. With a text of `T` bytes the HTTP body of `get_post` is between `2T` and `3T`, plus a small envelope (up to about 24 MiB at the default limit). To keep the body under `B` bytes, set the variable to `B / 3`. A larger result is replaced by `RESULT_TOO_LARGE` (size, limit, "Nothing was truncated", and how to read the post in parts); the server never truncates. It must be a positive integer, and a bad value fails startup (`MCP_MAX_RESULT_BYTES must be a positive integer`). It is read once at startup.
- `MCP_MUTATIONS_ENABLED` defaults to `false` (unset or `false`). `true` is a valid startup value only after a named human fills the Sign-off Decision in [mcp-security-review.md](mcp-security-review.md) with `approve` or `approve with conditions`. Malformed values still fail startup (`MCP_MUTATIONS_ENABLED must be false or true`). Host, `X-Forwarded-*`, and Bearer presence do not authorize mutations. After flipping the flag, restart the gateway process so `validate_config` and the request path both see the new value. Do not disable Host/TLS checks for desktop clients. Do not set `true` in checked-in compose, Helm, swarm, or example env values as part of enabling writes.
- Image generation is not advertised. **AC6 remains unmet.**
- Pre-existing tag names that collide after trim + case-insensitive compare cause the uniqueness migration to **fail**; do not merge them silently.

## Concern ledger

Concerns 1-12 of intent `new-intent-to-full-fill-concerns-of-oaut`. `resolved` rows link the test that proves them; `open` and `accepted` rows state the residual risk.

| # | Concern | Status | Evidence | Residual risk |
| --- | --- | --- | --- | --- |
| 1 | Human security review has not passed | open | [Evidence pack](mcp-security-review.md) (sign-off empty; code accepts `MCP_MUTATIONS_ENABLED=true` after review) | Production writes stay off until a named reviewer fills Sign-off. Operators must not set the flag in production before that Decision. |
| 2 | Never run against a live gateway | open | [Live verification runbook](#live-verification-runbook) (no run yet) | End-to-end behaviour with real GoTrue, TLS proxy and an MCP client is unverified. |
| 3 | Host/TLS half of AC-R9 (and doc criteria) checked only by reading | resolved | `oauth_ingress_*` tests in [`gateway/src/main.rs`](../../apps/api/gateway/src/main.rs) | Documentation criteria remain reading checks by nature. |
| 4 | Mutation-gate test accepted a generic config error | resolved | `gateway_process_exits_nonzero_when_mcp_mutations_malformed`, `gateway_process_starts_when_mcp_mutations_enabled`, `gateway_process_starts_without_mutations_flag` in [`mcp_mutations_fail_closed.rs`](../../apps/api/gateway/tests/mcp_mutations_fail_closed.rs) | — |
| 5 | `initialize` Bearer break not announced | resolved | [`CHANGELOG.md`](../../CHANGELOG.md) `[Unreleased]`; admin MCP page note (`apps/web/src/app/admin/mcp/page.test.tsx`, "shows the initialize upgrade note") | Existing clients still break until they reconnect (no transition period). |
| 6 | Restore could resurrect revoked OAuth tokens | open | `restore_invalidation_sql_covers_oauth_tables_only` in [`pg_restore.rs`](../../apps/api/domain_backup/src/infra/supabase/pg_restore.rs); `restore_invalidates_oauth_codes_and_tokens` in [`real_restore.rs`](../../apps/api/domain_backup/src/infra/tests/real_restore.rs) needs a Supabase stack and has not been run | Until the stack test runs, the end-to-end restore effect is unproven. Fallback `mcp_` credentials are not revoked by a restore (D2). |
| 7 | Website use of the OAuth server never decided | accepted by the requester (decision Q3) on 2026-12-14 | MCP-only sentence at the top of this page | The website cannot use this server; that would need a new intent. |
| 8 | Browser sign-in step may not work outside tests | open | `session_handoff_sets_cookie_and_redirects`, `session_handoff_rejects_bad_origin_return_to_and_token`, `authorize_with_session_cookie_shows_consent` in [`oauth_http.rs`](../../apps/api/domain_auth/tests/oauth_http.rs); `apps/web/src/auth/oauth-handoff.test.ts` | Not yet seen working in a real browser (runbook step 4). The `oauth_session` cookie carries the GoTrue JWT (D1): a stolen cookie grants CMS API access until it expires (≤10 minutes). |
| 9 | Deployments would not start (env undeclared) | resolved | `required_env_is_declared_in_deployment_files` in [`gateway/src/main.rs`](../../apps/api/gateway/src/main.rs) | A start from the docker-swarm files with real secrets has not been run (runbook step 1). |
| 10 | Rate limiter global, spoofable key, unbounded | resolved | `idle_keys_are_removed_after_window`, `new_keys_refused_at_max_keys`, `forwarded_for_ignored_when_not_trusted`, `rightmost_forwarded_for_is_key_when_trusted` in [`rate_limit.rs`](../../apps/api/domain_auth/src/oauth/rate_limit.rs) | Limits are per instance (see Operator notes). |
| 11 | Silent loopback defaults | resolved | `validate_config_requires_resource_url_and_https_when_proxied` ([`domain_auth/src/service.rs`](../../apps/api/domain_auth/src/service.rs)), `validate_config_requires_resource_url` ([`domain_mcp/src/service.rs`](../../apps/api/domain_mcp/src/service.rs)), `gateway_process_exits_nonzero_without_mcp_resource_url` | — |
| 12 | No purge of old rows; CSRF cookie without `Secure` | resolved | `purge_expired_deletes_only_old_rows` in [`oauth_store.rs`](../../apps/api/domain_auth/tests/oauth_store.rs); `consent_cookies_secure_on_https_issuer` in [`oauth_http.rs`](../../apps/api/domain_auth/tests/oauth_http.rs) | — |

## Live verification runbook

Run against a long-running gateway; record the result in the run log below (the Test stage keeps it as `live-run.md` in the intent directory). Never mark a step passed without running it.

Prerequisites:

- The gateway started from `deployments/docker-swarm/apps/docker-compose.yaml` with real secrets (`OAUTH_SECRET_KEY`, `MCP_CREDENTIAL_HMAC_KEY` and the Supabase keys), `HOST=0.0.0.0`, `OAUTH_ISSUER` / `MCP_RESOURCE_URL` on the public https host.
- A TLS-terminating proxy in front (Traefik with a TLS entrypoint, or TLS terminated upstream) that sends exactly one `X-Forwarded-Proto: https`.
- Real GoTrue (the Supabase stack) with one user holding `my-headless-cms-writer` and one user with no CMS role.
- Client: MCP Inspector (`npx @modelcontextprotocol/inspector`), transport Streamable HTTP, server URL `MCP_RESOURCE_URL`. A second client (for example Claude Code) is optional.

Steps:

1. Gateway ready: `GET https://<host>/healthz` returns 200.
2. Discovery: the Inspector reads `/.well-known/oauth-protected-resource/mcp` and `/.well-known/oauth-authorization-server` (both 200, `resource` = `MCP_RESOURCE_URL`).
3. Registration: dynamic client registration returns 201 with a `client_id`.
4. Browser login from logged out: starting signed out, the browser lands on `/admin/login`, shows "An MCP client asked to connect", and after signing in reaches the consent page without manual headers or cookies.
5. Consent: the page shows the client name as self-declared and the redirect host; Allow redirects to the client with `code` and `state`.
6. Token exchange: the client receives an opaque access token and a refresh token.
7. MCP read: `initialize` and `tools/list` return 200.
8. Refresh: the refresh grant returns a new pair; the old refresh token is refused.
9. Revoke then 401: after revoking the access token, `POST /mcp` returns 401 with `WWW-Authenticate`.
10. Non-writer refusal: the user without a CMS role gets 403 at consent (no code issued).

Run-log template:

```markdown
# Live run: <date>

- Environment: <host, gateway commit, proxy, GoTrue version>
- Client: <MCP Inspector version> (+ optional second client)
- Operator: <name>

| Step | Result (pass / fail / not run) | Notes (status codes, screenshots) |
| --- | --- | --- |
| 1 Gateway ready | | |
| 2 Discovery | | |
| 3 Registration | | |
| 4 Browser login from logged out reaches consent | | |
| 5 Consent | | |
| 6 Token exchange | | |
| 7 MCP read 200 | | |
| 8 Refresh | | |
| 9 Revoke then 401 | | |
| 10 Non-writer refusal | | |
```

## Security review (not passed)

No intent so far claims a passed security review or an OAuth-conformant deployment. Threat items, code paths and tests are listed in the [security review evidence pack](mcp-security-review.md); its sign-off block is empty until a named human reviewer fills it. Remaining human review items: issuance, hashing, audience/`resource` bind, revocation, `CurrentRoleLookup` wiring (service-key compromise is critical), TLS/host/proxy, CSRF/session handling (including the `oauth_session` cookie), logging/redaction, rate limits, replay, transactions, restore, and denial behavior. JWT validation checks signature and audience but does not currently configure an issuer check.

For local testing, use isolated PostgreSQL and GoTrue instances, disposable secrets, a trusted internal admin route and loopback-only ingress; keep `MCP_MUTATIONS_ENABLED` unset or `false`. A compatibility proxy used for local testing is not a production route. Do not expose mutation endpoints or treat a passing smoke test as approval. A suitable rollback trigger is any credential leak, unexpected authorization, or role lookup failure pattern; disable MCP ingress, revoke affected tokens/credentials, and rotate compromised secrets (`OAUTH_SECRET_KEY`, `MCP_CREDENTIAL_HMAC_KEY`). After any approved deployment, check ingress/TLS, current-role denial, revocation, credential redaction, and absence of image tools without issuing content mutations.
