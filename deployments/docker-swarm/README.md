# deployments/docker-swarm/

Self-hosted Docker Compose stacks for local development. Each component lives
in its own folder with its own compose file, env file, and reset script. All
three stacks share one external Docker network (`supabase_network`).

## Layout

```
docker-swarm/
├── bootstrap.sh         one-time: creates the shared external network
├── README.md            this file
│
├── supabase/            self-hosted Supabase platform
│   ├── docker-compose.yaml
│   ├── docker-compose.expose.yaml   optional override: exposes ports directly on host
│   ├── .env / .env.example
│   ├── reset.sh
│   └── volumes/          bind-mounted config + data (db SQL, Kong, Supavisor, secrets)
│
├── apps/                my-cms API + admin frontend + Jaeger
│   ├── docker-compose.yaml
│   ├── .env / .env.example
│   └── reset.sh
│
└── traefik/             reverse proxy (file-based routing, no Docker socket)
    ├── docker-compose.yaml
    ├── .env / .env.example
    ├── reset.sh
    └── dynamic/my-cms.yml    router/middleware/service definitions
```

## First-time setup

```bash
cd deployments/docker-swarm
./bootstrap.sh                       # creates the external supabase_network

cp supabase/.env.example supabase/.env
cp apps/.env.example     apps/.env
cp traefik/.env.example  traefik/.env   # optional — defaults work for local dev

# edit secrets in supabase/.env and apps/.env (POSTGRES_PASSWORD, JWT_SECRET, ANON_KEY, SERVICE_ROLE_KEY)
# both files must agree on these shared values

rm -rf supabase/volumes/db/data      # only on first boot — let init SQL run fresh
```

## Daily workflow

```bash
cd deployments/docker-swarm

./supabase/reset.sh                  # full reset: wipes volumes, starts Supabase + Traefik, seeds admin
./supabase/reset.sh --restart        # restart only (keep volumes, no re-seed)

./apps/reset.sh                      # full reset: stops, wipes apps volumes, starts API + frontend + Jaeger + ducth-dev-website
./apps/reset.sh --restart            # restart only
./apps/reset.sh --rebuild my-cms-api # rebuild one image and recreate its container

The `ducth-dev-website` container joins the same stack once `my-cms-api` is healthy.

./traefik/reset.sh                   # ensure proxy is up (idempotent)
./traefik/reset.sh --restart         # restart proxy
```

## Access points

| URL                              | Purpose                                       |
|----------------------------------|-----------------------------------------------|
| http://localhost                 | All four routes on port 80 (Host header matches) |
| http://localhost:8989            | my-cms API (direct)                           |
| http://localhost:3002            | Admin frontend (direct)                       |
| https://ducth.dev                 | Public reader (via Traefik Host rule)         |
| http://localhost:16686           | Jaeger UI (direct)                            |
| http://localhost:8080            | Traefik dashboard                             |

When `CMS_HOST` is set to a real hostname (e.g. `ducth.dev`), Cloudflare
terminates SSL and Traefik routes on `:80`.

## Component isolation

- **Code vs deployment**: nothing under `deployments/` is built into app images.
  The apps compose file only references `../../apps/{api,web}` as build context.
- **Supabase vs apps**: two compose files, two env files, two reset scripts.
  Either can start independently of the other as long as the network exists.
- **No direct host ports**: every compose file routes through Traefik on `:80`.
  The optional `supabase/docker-compose.expose.yaml` override is the only
  exception (activated by `EXPOSE_*_PORT` env vars in `supabase/.env`).
- **Per-component .env**: each stack owns its own secrets. Only the secrets that
  are genuinely shared (`POSTGRES_PASSWORD`, `JWT_SECRET`, `ANON_KEY`,
  `SERVICE_ROLE_KEY`) need to agree across files.

## AI autocomplete credential encryption and rotation checklist

AI autocomplete provider settings are managed in `/admin/ai-settings`; the provider API key is
encrypted in the CMS database under a mounted master key. See
[AI autocomplete](../../docs/features/ai-autocomplete.md) for the full feature and security-review
scope.

- [ ] Provision `ai_encryption_key` as a base64-encoded 32-byte master key
  (`openssl rand -base64 32`), on a regular host file with mode 0600 or 0400, never in git, env or a
  database dump. Set `AI_ENCRYPTION_KEY_SECRET_FILE` to its host path and `AI_ENCRYPTION_KEY_ID` to
  its label (Compose default `ai-key-1`). The API reads it at `/run/secrets/ai_encryption_key` and
  requires mode 0600 or 0400; verify the **mounted** mode and ownership, not only the host mode.
- [ ] For local Compose, create an empty placeholder file (`mkdir -p secrets && touch
  secrets/ai_encryption_key`): Compose fails when a declared secret file is missing even before a
  provider key is stored. For a real Swarm stack, replace `file:` with `external: true`.
- [ ] Keep an offline copy of the key file and its key id. Database backups hold only ciphertext,
  key id and algorithm version. Keep old key files alongside old database backups so restored rows
  remain decryptable; after restoring a database backup, provide the matching key file/key id or
  re-enter the provider key in AI settings.
- [ ] Rotation: generate a new 32-byte key and a new key id; mount it as the active key
  (`AI_ENCRYPTION_KEY_FILE=/run/secrets/ai_encryption_key`,
  `AI_ENCRYPTION_KEY_ID=<new-id>`) and the old key as previous
  (`AI_PREVIOUS_ENCRYPTION_KEY_FILE=/run/secrets/ai_previous_encryption_key`,
  `AI_PREVIOUS_ENCRYPTION_KEY_ID=<old-id>`), declaring and mounting
  `ai_previous_encryption_key` in Compose; restart the API; run
  `my-cms-api ai rotate-credentials` (reads `DATABASE_URL` and the key ring) and check that it
  prints counts only (`rotated=… skipped=… failed=…`) and exits zero. A second run is idempotent
  (`rotated=0 skipped=…`). Confirm rows use the new key id, then remove the previous key mount and
  secret declaration and restart the API.
- [ ] Lost-key recovery: if the master key is lost, stored provider credentials cannot be
  decrypted. Provision a new key file and key id, restart, sign in as administrator, re-enter the
  provider API key in AI settings (overwriting the unreadable ciphertext under the new key), and
  verify Fetch models and a suggestion. Never fall back to plaintext.
- [ ] Fail-closed checks: a missing, invalid or looser-mode key file must not stop the CMS; `GET
  /ai/settings` reports `keyStorageAvailable: false`, saving a key returns 503 `AI_KEY_UNAVAILABLE`,
  and ciphertext whose key id is not in the key ring returns 409 `AI_CREDENTIAL_UNREADABLE`. Never
  log key material, ciphertext or draft text.

## Backup deployment checklist for another environment

This is an operator checklist, not a deployment command. Adapt the local Compose
stack to the target environment; do not run its destructive reset scripts against
existing data. The complete settings and bounds are in the root
[backup configuration](../../README.md#backup-and-restore-configuration). Record
the results of the checks below; repository configuration alone does not prove a
deployment works.

### Configure and secure

- [ ] Select the source instances and confirm their database/Storage endpoints,
  network reachability, supported PostgreSQL major version and credentials. The
  API image includes PostgreSQL 15 client tools. Grant the database principal
  the access needed for snapshot, catalog and data reads, including the selected
  app schemas, captured `auth` tables and Storage metadata. Restore also needs
  the database privileges for its transaction, including `TRUNCATE` and
  `session_replication_role`, plus Storage write/delete access; validate these
  privileges on an authorized non-production target. Restrict credentials to the
  necessary scope and protect the service-role key.
- [ ] Provision `backup_instances` as a private JSON array and
  `backup_encryption_key` as a base64-encoded 32-byte master key, not in the
  browser or repository. Generate the key securely, for example with
  `openssl rand -base64 32`, and keep a protected offline copy with its
  `BACKUP_ENCRYPTION_KEY_ID`; losing the key makes its packages unreadable.
  The Compose secret file paths are set by `BACKUP_INSTANCES_SECRET_FILE` and
  `BACKUP_ENCRYPTION_KEY_SECRET_FILE`; the API reads them at
  `/run/secrets/backup_instances` and `/run/secrets/backup_encryption_key`.
  The instances file must be a regular file with mode 0600 or 0400; both files
  must be readable by the API process. Verify the **mounted** modes and ownership,
  not just host modes.
  Compose requires both files to exist even when backup is disabled. For an
  actual Swarm deployment, adapt the `file:` declarations to external secrets
  and verify their mounted permissions; do not assume the defaults satisfy the
  API's mode check.
- [ ] For each instance, supply `id`, `label`, `environment`, `db_url`,
  `storage_url`, `service_role_key`, and `app_schemas`. For a Supabase gateway,
  `storage_url` is the Storage API base, for example
  `https://supabase.example.test/storage/v1` **without a trailing slash**; the
  adapter appends `/bucket` and object paths. Do not use the gateway root or a
  dashboard URL. For non-local instances use HTTPS for Storage and
  `sslmode=require` or `sslmode=verify-full` in `db_url`; use verified TLS and
  a trusted CA wherever supported. An instance marked `production` cannot be
  restored by this implementation.
- [ ] Set `BACKUP_ENABLED=true`, `BACKUP_ENCRYPTION_KEY_ID`, exact
  `BACKUP_ALLOWED_ORIGINS`, `BACKUP_ALLOWED_HOSTS` for a non-loopback bind,
  and the required timeout/header limits from the root configuration table.
  Provide the private, absolute `BACKUP_STORAGE_ROOT` directory with mode 0700,
  writable by the API. Protect its volume and capacity; keep one API replica
  because staging and locking are node-local.

### Frontend and ingress

- [ ] Build the production frontend using the Dockerfile default
  `PUBLIC_BACKUP_API_URL=runtime` (do not pass an empty build argument). Configure
  the runtime `PUBLIC_REST_API_URL` to the browser-reachable API origin, e.g.
  `https://api.example.test`; backup then uses that origin's `/backup` routes.
  If deliberately using an empty REST base, the frontend instead uses
  `/api/backup` and the ingress must route that prefix to the API's `/backup`
  path. Ensure browser origin/CORS policy and the backup origin allowlist match.
  The `PUBLIC_BACKUP_API_URL` switch is a **build-time** setting, not a runtime
  override. Empty is for the local rsbuild proxy (`apps/web/.env.example`) or
  the explicitly configured `deployments/local-test` nginx proxy; the normal
  production nginx serves the SPA and has no `/backup` proxy.
- [ ] Terminate TLS at a trusted ingress and prevent clients from reaching the
  API directly or bypassing the trusted proxy, including via shared container
  networks and local host access. Loopback-only host port publishing is not by
  itself a complete trust boundary. The API checks the forwarded header but does
  not authenticate which peer sent it. For proxied `HOST=0.0.0.0`, the proxy must
  supply exactly one `X-Forwarded-Proto: https` only for a genuinely HTTPS
  request, and forward an allowed Host. Never force this header to `https` for
  arbitrary HTTP requests. Restrict origin ingress to the intended upstream TLS
  proxy, and ensure every hop strips or replaces untrusted client forwarding
  headers. With the provided HTTP-only Traefik stack behind a TLS terminator,
  set `TRAEFIK_ENTRYPOINTS_WEB_FORWARDEDHEADERS_TRUSTEDIPS` to the actual,
  tightly scoped upstream proxy CIDRs; the loopback default is not a remote
  proxy configuration. Do not enable `forwardedHeaders.insecure` or trust all
  sources. Preserve the dedicated `api-backup` route without the 50 MB
  `api-buff` middleware and set appropriate upstream upload limits and timeouts.

### Validate before relying on backup

- [ ] Through the actual HTTPS browser/ingress path, sign in with an account
  bearing the administrator role `my-headless-cms-administrator`. Check the
  Network tab: `GET /backup/status` returns JSON with `state: "ready"`,
  `disabled_reason: null`, and `admissions_open: true`; `GET /backup/instances`
  returns the intended instance IDs. Check that an unauthenticated or non-admin
  request is denied. Do not place tokens in logs, screenshots or issue reports.
- [ ] On an authorized source, create a backup in `/admin/backup` or send an
  authenticated `POST /backup/jobs` with JSON `{"instance_id":"<source-id>"}`
  and a unique `Idempotency-Key`. A new job returns 202 and `job.id`; acceptance
  is not success. Poll `GET /backup/jobs/<job-id>` until terminal and record
  `status`, `step`, `reason_code` and warnings. Require `succeeded`, then
  download the ZIP via the UI or `GET /backup/jobs/<job-id>/download`, record
  its checksum, and verify offline decryption with the retained key. Protect the
  downloaded and decrypted data. Follow the
  [staging restore drill](../../docs/development/backup-restore-drill.md) on an
  explicitly authorized non-production target to test upload, preflight,
  restore and data verification; restore replaces target data. The drill's status
  prerequisite refers to `enabled`; use `state: "ready"` as specified above
  instead. Do not treat a backup-only test as proof of recoverability.
- [ ] Diagnose failures using the response body, content type and job's safe
  reason code, not HTTP status alone:
  - **200 with HTML instead of JSON:** likely the SPA fallback, not a working
    backup API. Check the built frontend URL, runtime config, ingress route and
    path rewriting; rebuilding is required to change the build-time switch.
  - **403 `TLS_REQUIRED`:** trace the actual HTTPS request across each proxy;
    check trusted upstream CIDRs and that exactly one `X-Forwarded-Proto: https`
    reaches the API. Fix the trust chain rather than spoofing or forcing it.
  - **Job failed `STORAGE_UNAVAILABLE`:** check the instance's `/storage/v1`
    base, DNS/network/TLS reachability from the API, Storage health and its
    service-role permissions. The capture probes Storage even with no objects.
  - **`INVALID_CONFIG` or not ready:** inspect secret mounts/modes, key, private
    staging directory, allowlists, bounds and runtime health without exposing
    secret contents. A 202 or an HTTP 200 status endpoint alone is not evidence
    of a successful backup.
