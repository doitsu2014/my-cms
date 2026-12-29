# AI autocomplete

AI autocomplete offers optional, opt-in one-sentence continuations while an author edits an
article or translation **body** in the admin CodeMirror 6 editor (`MarkdownEditor`, with plain and
Vim modes from `@replit/codemirror-vim`). The feature is off by default and disabled per browser
until the author turns on the **AI suggestions** switch and checks the per-editor draft consent box.
The site operator pays the configured provider's usage.

## Provider setup

Administrators configure the whole CMS at **Administration → AI settings**
(`/admin/ai-settings`; route `/admin/ai-settings`, `AdminOnlyRoute`). The screen and client live in
`apps/web/src/app/admin/ai-settings/`, `apps/web/src/domains/ai.ts` and
`apps/web/src/infrastructure/ai/ai-client.ts`; the API surface is in `apps/api/domain_ai/`.

- **Provider:** OpenAI API (`openai`) or Anthropic API (`anthropic`).
- **Endpoint URL:** defaults are `https://api.openai.com/v1` for OpenAI and
  `https://api.anthropic.com` for Anthropic. URLs are validated and normalized server-side:
  trailing `/` is removed, OpenAI bases end in exactly one `/v1`, Anthropic bases never end in
  `/v1`, and credentials, query strings or fragments are rejected. Endpoints are re-validated on
  every provider request. Proxied deployments (`HOST` other than a loopback IP) require HTTPS and
  public addresses; loopback HTTP endpoints are allowed only when the gateway binds to loopback
  (local development/tests).
- **API key:** write-only password field. The key is sent once in `PUT /ai/settings`, encrypted
  before persistence, and never returned to the browser. Leaving the field blank keeps the
  existing credential; entering a blank/whitespace-only value also keeps it. The field is cleared
  after a successful save.
- **Model discovery:** **Fetch models** calls `GET /ai/models`, which decrypts the stored key
  server-side and calls the configured provider (`GET {base}/models` for OpenAI,
  `GET {base}/v1/models?limit=1000` for Anthropic). Model identifiers are filtered to safe
  characters, sorted and deduplicated. The admin can pick a fetched model from the datalist or
  type a model identifier manually and use **Save model**.
- **Credential metadata** (`hasCredential`, `credentialKeyId`, `credentialUpdatedAt` and
  `keyStorageAvailable`) is displayed; key material and ciphertext are never displayed or returned.
- `GET /ai/models` and `PUT /ai/settings` are behind the gateway Administrator mount; `POST
  /ai/suggestions` is on the Protected mount (writer or administrator). `CmsTokenLayer` enforces
  authentication and roles; the domain handlers do not add their own auth layers.

## Credential encryption and key management

The provider credential is encrypted by the reusable `apps/api/secret_crypto` crate. `domain_backup`
uses the same crate and the same key; `secret_crypto` does not import backup internals:

- **Algorithm:** AES-256-GCM via `ring` 0.17, a fresh random 12-byte nonce per seal, stored as
  `base64(nonce(12) || ciphertext || tag(16))`, algorithm version `1` (`u16`).
- **AAD:** an unambiguous length-prefixed encoding of algorithm version, key id and caller context
  (`AI_PROVIDER_KEY_CONTEXT = "ai.provider_settings:1:api_key"`), so tampering with any of them
  fails authentication.
- **Key source:** the one encryption key of the CMS, which also encrypts backup packages. It is a
  mounted secret file, never an environment value or database column. `CMS_ENCRYPTION_KEY_FILE`
  defaults to `/run/secrets/cms_encryption_key`. In the Docker Compose stack the secret is declared as
  `cms_encryption_key` using `CMS_ENCRYPTION_KEY_SECRET_FILE`.
- **Key id:** `cms-` and the first 16 hex characters of a SHA-256 over a fixed text and the key. There is
  no id to choose. It is not secret; it is stored in `api_key_key_id` and logged once at start.
- **Old keys, transition only:** `AI_ENCRYPTION_KEY_ID` with `AI_ENCRYPTION_KEY_FILE` (default
  `/run/secrets/ai_encryption_key`), and the `AI_PREVIOUS_ENCRYPTION_KEY_ID` and
  `AI_PREVIOUS_ENCRYPTION_KEY_FILE` pair after an unfinished rotation. They open the stored credential
  and never encrypt. `CMS_PREVIOUS_ENCRYPTION_KEY_FILE` does the same when the one key is replaced. The
  full table is in the [README](../../README.md#encryption-key-settings).
- **Key file rules:** a regular, non-symlink file no larger than 4 KiB, containing standard
  base64 of exactly 32 bytes. On Unix its mode must be `0600` or `0400`. Missing, unreadable,
  invalid, symlinked or wrong-permission files yield `keyStorageAvailable: false`; startup is
  never aborted and credential operations fail closed. This applies to the one key and to every old
  AI key that is set. An unusable old backup key does not affect AI. The API log names the setting
  and a code, never the content or path.
- **Database storage:** the singleton table `ai_provider_settings` (migration
  `m20261228_000001_ai_provider_settings`) stores `provider`, `endpoint_url`, `model`,
  `api_key_ciphertext`, `api_key_key_id`, `api_key_alg_version`, `api_key_updated_at`,
  `updated_at` and `updated_by`. No plaintext credential column exists.
- **Fail-closed errors:** saving a key with unavailable key storage returns 503
  `AI_KEY_UNAVAILABLE`; a missing/corrupt credential, a stored key id not in the ring, or a key with
  the same id but other bytes returns 409 `AI_CREDENTIAL_UNREADABLE` and keeps the row; there is never a plaintext fallback. `Debug` implementations for
  keys, key rings and sealed secrets are redacted.

### Rotation (`my-cms-api ai rotate-credentials`)

The command moves the stored credential from an old key to the one encryption key. Use it once after
the [upgrade to one encryption key](../../deployments/docker-swarm/README.md#upgrade-to-one-encryption-key),
and again whenever the key is replaced.

1. Mount the new key as `cms_encryption_key` and keep the old key mounted: after the upgrade, the old
   AI key through `docker-compose.key-transition.yaml` (transition only); later, the key you replace
   through `CMS_PREVIOUS_ENCRYPTION_KEY_FILE`. Restart the API.
2. Run `my-cms-api ai rotate-credentials`. It reads `DATABASE_URL` and the mounted keys, decrypts each
   encrypted row with the key matching its stored key id in memory, re-seals it under the active key and
   updates the ciphertext, key id, algorithm version and timestamps in one transaction. It prints only
   counts (`rotated=… skipped=… failed=…`) and exits non-zero on any error without changing rows. Rows
   already on the active key id with a supported algorithm version are verified and counted as `skipped`
   without rewriting, so a second run is idempotent (`rotated=0 skipped=N failed=0`).
3. Check for `failed=0` and exit code 0, then remove the old key mount and restart. Keep the old key file
   and its id offline alongside old database backups.

### Backup implications

Database backups contain only ciphertext, key id and algorithm version; the encryption key file is
not in the database dump and must be stored separately and offline. Keep old key files with their ids
for as long as you keep old database backups, so that restored older rows remain decryptable.
Restoring an old backup brings back the row encrypted under the old AI key: mount that key again
(transition only) and run `rotate-credentials`, or re-enter the provider key.

### Lost-key recovery

If the encryption key (or all copies) is lost, stored provider credentials are unrecoverable, and so
are the backup packages made with it. Provision a new key file, restart the API (missing key storage is non-fatal), sign in as
administrator and re-enter the provider API key in **AI settings**. This overwrites the unreadable
ciphertext under the new key; then verify **Fetch models** and a suggestion. Never attempt plaintext
fallback. In a Kubernetes deployment the AI key storage reports `keyStorageAvailable: false` until
an operator mounts and wires the secret (the k8s chart is outside this intent and recorded as
deployment debt).

## Consent and privacy

- **Explicit opt-in:** each editor has its own unchecked **Allow sending this draft body to the AI
  provider** checkbox; it is not persisted across reloads or shared between editors. The
  **AI suggestions** switch is a separate per-browser preference, off by default.
- **Server enforcement:** every `POST /ai/suggestions` request must include `"draftConsent": true`.
  Missing or false consent is rejected with 403 `DRAFT_CONSENT_REQUIRED` before the provider or
  rate limiter is invoked; the message is "Explicit consent is required before sending draft text
  to the AI provider."
- **Minimal context:** only body context around the cursor is sent: at most 2,000 Unicode
  characters before and 500 after the cursor (line breaks preserved, sliced on code-point
  boundaries). Titles, summaries/previews, post metadata, author identity, CMS ids and credentials
  are never included. The provider system prompt asks for one short plain-text sentence, at most
  200 characters, with no Markdown or fences.
- **Provider output:** server-side normalization trims, strips matching wrapping quotes, collapses
  whitespace/newlines/tabs, removes control characters, keeps only the first sentence and enforces
  1–200 Unicode characters (truncating at a character boundary). Empty/invalid output returns a
  safe 502 `AI_PROVIDER_ERROR`. Output is never executed or interpreted.
- **Key handling:** the provider key is placed only in the provider authentication header
  (`Authorization: Bearer …` for OpenAI; `x-api-key` plus `anthropic-version: 2023-06-01` for
  Anthropic) over verified TLS in proxied deployments. It never appears in provider URLs, request
  bodies, prompts, CMS responses, browser storage or logs.
- **Sanitized errors and logs:** responses use stable codes and safe messages with no key,
  ciphertext, draft text or raw upstream body. Logs emit only safe fields (provider, operation or
  field, outcome, stable error code or status class); tests capture logs to prove absence of key,
  ciphertext, draft text and raw upstream bodies.
- **Provider endpoint safety (SSRF):** redirects are disabled, connect/request timeouts are 5 s/20
  s, response bodies are streamed with hard caps (64 KiB models, 16 KiB suggestions) before JSON
  parsing, and a custom DNS resolver rejects blocked addresses: private ranges (10/8, 172.16/12,
  192.168/16, 100.64/10), link-local/metadata (169.254/16 including 169.254.169.254, fe80::/10),
  multicast, unspecified/broadcast/reserved, IPv6 unique-local (fc00::/7) and all IPv4-mapped/
  IPv4-compatible IPv6 addresses. Loopback (127/8, ::1, localhost) is allowed only in loopback
  transport; proxied transport requires HTTPS and public addresses. Non-2xx upstream responses map
  to a bounded error without their body and are not retried automatically.

## Editor shortcuts and compatibility

The shortcuts work in both plain text and Vim modes (normal and insert) through a capture-phase
`keydown` listener on `editorView.dom` in
`apps/web/src/app/admin/components/inputs/markdown-editor/markdown-editor.tsx`.

| Action | Binding | Notes |
| --- | --- | --- |
| Request a suggestion | `Ctrl+Alt+Shift+Enter` | Immediate; consumed in both modes. Numpad Enter reports key `Enter` and works. Cancels a pending pause request or older request. |
| Accept a suggestion | `Alt+Enter` only | Consumes Alt-Enter always; inserts only when a non-document preview is visible. Alt-Enter never requests a suggestion. |
| Dismiss a suggestion | `Escape` | Intercepted only while a preview is visible; otherwise Vim and the editor's Escape/fullscreen behavior are unchanged. |
| Toggle/opt-in | **AI suggestions** switch and draft consent checkbox in the panel | Per-browser switch (default off) and per-editor consent (unchecked initially). |
| Non-shortcut fallback | **Insert suggestion** / **Dismiss suggestion** buttons in the preview region | Always available; buttons keep editor focus and are keyboard reachable. |

- **Handler precedence:** the capture listener runs before Vim and CodeMirror target handlers.
  Handled events call `preventDefault`, `stopPropagation` and `stopImmediatePropagation`, so no
  newline, Vim command or mode change occurs. Near-miss modifiers, Meta combinations,
  IME composition (`isComposing`, `keyCode === 229`, `Process`/`Dead`) and AltGraph/AltGr state
  never classify as bindings.
- **Lifecycle:** typing pauses (1,200 ms debounce) trigger requests only for user input changes
  and never for programmatic changes or the accepted-sentence insertion (`userEvent:
  'input.aiAccept'`). Any document change, selection move, Vim/plain or Vim mode change, switch-off,
  consent-off, dismiss, unmount or newer request aborts the in-flight request, clears debounce and
  clears preview/error/rate-limit state. Only the latest response for an unchanged document may
  become a preview. Accepted text is inserted at the captured anchor in one transaction with
  `isolateHistory.of('full')` and `userEvent: 'input.aiAccept'`, and does not change Vim mode.
- **Body-only scope:** only article and translation bodies are wired through `ArticleBodyField`
  (`subject="article"` → `article_body`, `subject="translation"` → `translation_body`). Title
  inputs and `previewContent`/translated preview textareas are plain form controls and can never
  trigger or display suggestions.
- **Automated evidence:** `suggestion-bindings.test.ts` covers key classification; jsdom tests
  cover the hook/panel state machine, accessibility, cancellation and rate-limit states;
  Chromium Playwright browser tests (`markdown-editor.ai.browser.test.tsx`,
  `blog-form.browser.test.tsx`) use real keyboard events in plain, Vim normal and Vim insert
  modes. Automated CI covers **Chromium only**; other browsers, operating systems, layouts and
  IMEs must not be claimed verified until recorded manually.

### Manual cross-platform compatibility matrix

Recorder: owner **Đức Trần** or a designated reviewer. Evidence location: the intent folder
`/repos/hub/.dtech-aidlc/intents/define-ai-autocomplete-behavior-and-prov/proof/` (or a named
manual-matrix record there). Fill one row per real platform/browser/layout check; leave blank rows
explicitly unverified. The preview buttons remain the fallback if a platform reserves a chord.

| Platform | Browser | Layout / input | Request (`Ctrl+Alt+Shift+Enter`) | Accept (`Alt+Enter`) | Dismiss (`Escape` with preview) | Result | Recorded by | Date | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| macOS | Safari | US, Option+Enter | Pending | Pending | Pending | Not recorded | — | — | — |
| macOS | Chrome | US, Option+Enter | Pending | Pending | Pending | Not recorded | — | — | — |
| macOS | Firefox | US, Option+Enter | Pending | Pending | Pending | Not recorded | — | — | — |
| Windows | Chrome | US, Alt+Enter browser/OS behavior | Pending | Pending | Pending | Not recorded | — | — | — |
| Windows | Edge | AltGr layout | Pending | Pending | Pending | Not recorded | — | — | — |
| Windows | Firefox | AltGr layout | Pending | Pending | Pending | Not recorded | — | — | — |
| Linux | Chrome | AltGr and window-manager shortcuts | Pending | Pending | Pending | Not recorded | — | — | — |
| Linux | Firefox | AltGr and window-manager shortcuts | Pending | Pending | Pending | Not recorded | — | — | — |
| Windows/macOS/Linux | Chrome/Firefox | Vietnamese/Telex IME composition | Pending | Pending | Pending | Not recorded | — | — | — |

Status of this matrix: **not yet manually verified**; automated tests do not replace it.

## Rate limiting

- **Policy:** 10 suggestion requests per 60-second sliding window per authenticated user, counting
  both pause-triggered and shortcut-triggered requests (invalid/consent-rejected requests do not
  reach the limiter; rejected requests are not counted).
- **Shared atomic storage:** `apps/api/domain_ai/src/infra/pg_rate_limiter.rs` uses one PostgreSQL
  transaction per request with `pg_advisory_xact_lock` keyed by a hash of `"ai-rate-limit:" +
  user_id`, database `now()`, deletes events older than 60 seconds for that user, counts the
  remaining events, and inserts a new event only when allowed. It is correct across API replicas;
  there is no in-memory counter. A periodic cleanup task deletes events older than one hour.
- **At the limit:** the 11th request in the window is rejected before provider invocation with
  HTTP 429, `Retry-After: <seconds>` and JSON
  `{"errorCode":"AI_RATE_LIMITED","message":"Too many AI suggestion requests. Try again in <seconds> seconds.","retryAfterSeconds":<seconds>}`
  where seconds is clamped to 1..=60. Other authenticated users have independent quotas; retry is
  allowed once the oldest event leaves the window.
- **UI behavior:** the editor shows the rate-limit alert with the retry wait and creates no
  automatic retry timer. Rate limiting is not a spend cap; the operator pays provider usage.

## Error codes and statuses

| HTTP | `errorCode` | Meaning |
| --- | --- | --- |
| 400 | `AI_VALIDATION_ERROR` | Malformed JSON, unknown fields or invalid settings/request values/context bounds. |
| 403 | `DRAFT_CONSENT_REQUIRED` | Missing or false `draftConsent`; provider is not called. |
| 409 | `AI_NOT_CONFIGURED` | No stored model/credential for model discovery or suggestions. |
| 409 | `AI_CREDENTIAL_UNREADABLE` | Stored ciphertext/key id/algorithm cannot be decrypted with the current key ring. |
| 429 | `AI_RATE_LIMITED` | Per-user quota exhausted; includes `retryAfterSeconds` and `Retry-After`. |
| 502 | `AI_PROVIDER_ERROR` | Bounded provider/normalization failure; no upstream body or key. |
| 503 | `AI_KEY_UNAVAILABLE` | The encryption key is missing, invalid or unavailable; fail closed. |

Routes: `GET /ai/settings`, `PUT /ai/settings`, `GET /ai/models` (Administrator);
`POST /ai/suggestions` (Protected: writer or administrator). Success bodies are bare JSON:
settings metadata, `{"models":[...]}`, and `{"suggestion":"..."}`. No response, log or error
contains key material, ciphertext, draft text or raw upstream bodies.

## Scope and review gates

- **In scope:** article and translation bodies in the admin `MarkdownEditor` only, provider
  settings UI, encrypted credential storage, server-side model discovery/suggestions, shared
  rate limiting, deployment secret wiring and operator documentation.
- **Out of scope / unchanged:** title, summary/`previewContent` and other fields; post/translation
  content schema; `domain_backup` behavior; the 10/min limit; operator-paid provider billing;
  TipTap production integration (the editor baseline is CodeMirror 6 with
  `@replit/codemirror-vim`). The k8s chart is unchanged (recorded debt).
- **Mandatory human gates before production/merge:** (1) security review of `secret_crypto`,
  credential endpoints, rotation and SSRF controls with written approval recorded in the intent
  folder; (2) the manual cross-platform shortcut matrix above completed by owner Đức Trần or a
  designated reviewer with evidence in the intent folder; (3) legal/operator review of sending
  unpublished draft text to an external provider (retention, residency, contractual terms and
  consent wording).

## Security review scope and evidence

Status: **not reviewed.** This section prepares a human security review; it does not record a
result. An agent must not fill the sign-off block below. Until a named human reviewer records
approval in the intent folder, the security-review gate is open.

| Area | What to review | Code path | Automated tests |
| --- | --- | --- | --- |
| Reusable encryption facility | AES-256-GCM, unique random 12-byte nonces, AAD bound to version/key id/context, key file regular/non-symlink/mode 0600 or 0400/max 4 KiB/exact 32 bytes, redacted Debug, no plaintext fallback. One key for AI credentials and backup packages: key id worked out from the key bytes, key bytes lent to `domain_backup`, old keys only open | `apps/api/secret_crypto/src/lib.rs`, `apps/api/secret_crypto/src/settings.rs`, `apps/api/domain_backup/src/package/crypto.rs` | `cargo test -p secret_crypto` (round trip, tamper nonce/ciphertext/tag/key id/alg/context, unique nonces, malformed/truncated input, key-file modes/types/content/size, redacted Debug) |
| Key configuration and fail-closed state | Missing/invalid/wrong-permission active, previous or old key config yields `Unavailable` without crashing startup; an old key never becomes the active key; old-key pair validation; two keys with one id refused; transport derivation | `apps/api/secret_crypto/src/settings.rs`, `apps/api/domain_ai/src/domain/config.rs` | `cargo test -p secret_crypto` and `cargo test -p domain_ai` config tests |
| Credential endpoints and responses | Write-only key, no key/ciphertext in responses or `Debug`, blank key keeps existing, single-transaction save, profile-only save keeps credential columns, no plaintext column | `apps/api/domain_ai/src/handlers/settings.rs`, `infra/db_settings_store.rs`, `infra/secret_cipher.rs` | handler/route tests and PostgreSQL testcontainer tests (`settings_store_keeps_credential_on_profile_save_and_never_stores_plaintext`, `handlers_work_with_db_store_limiter_and_share_quota_across_instances`) |
| Rotation, backup and lost-key recovery | Atomic all-or-nothing re-encryption, idempotent skip for active rows, unknown/wrong key fails closed without changes, counts only output, recovery by administrator re-entry | `apps/api/domain_ai/src/handlers/rotate_credentials.rs`, `apps/api/gateway/src/ai_cli.rs`, `apps/api/gateway/tests/ai_rotate_credentials.rs` | rotation unit tests + ignored PostgreSQL/binary test (`cargo test -p gateway -- --include-ignored`) |
| Provider endpoint SSRF | Pure URL/transport validation, literal blocked ranges, resolver-time address filtering, redirects disabled, 5 s/20 s timeouts, 64 KiB/16 KiB streaming caps, sanitized non-2xx errors without retry | `apps/api/domain_ai/src/domain/provider.rs`, `infra/http_provider_client.rs` | provider SSRF unit tests, wiremock client tests (paths/headers/bodies, redirects, caps, timeout, sanitized errors), resolver tests |
| Draft privacy and logging | Server-side consent enforcement before provider/limiter, capped body-only context, no title/summary/id/credential in prompts, key only in provider auth header, log capture tests proving no key/ciphertext/draft/raw upstream body | `apps/api/domain_ai/src/handlers/suggestions.rs`, `domain/suggestion.rs`, `infra/http_provider_client.rs` | consent/validation error-order tests, prompt-capture tests, log-capture tests, rate-limit tests |
| Shared quota atomicity | PostgreSQL transaction + advisory xact lock per user, DB clock, rejection inserts nothing, cleanup, concurrent multi-connection limit at 10 | `apps/api/domain_ai/src/infra/pg_rate_limiter.rs`, `integration_tests.rs` | `cargo test -p domain_ai -- --include-ignored` (sequential, isolation, shift-out-of-window, cleanup, concurrency) |
| Route authorization and deployment secret | Administrator-only settings/models, Protected suggestions, mounted secret wiring, fail-closed missing key | `apps/api/gateway/src/main.rs`, `apps/api/domain_ai/src/api/mod.rs`, `deployments/docker-swarm/apps/docker-compose.yaml` | gateway route auth tests, manifest/migration tests, `required_env_is_declared_in_deployment_files` |
| Editor shortcut and lifecycle safety | Capture-phase precedence, no Vim/plain regressions, no newline/mode change, preview non-document, cancellation/stale-response handling, body-only scope | `apps/web/src/app/admin/components/inputs/markdown-editor/`, `apps/web/src/app/admin/blogs/article-body-field.tsx` | jsdom hook/panel/bindings tests and Chromium real-keyboard browser tests |

## Security review sign-off

To be filled by a named human reviewer only. An agent must not fill or change this block.

- Reviewer:
- Date:
- Findings:
- Decision (approve / approve with conditions / reject):
