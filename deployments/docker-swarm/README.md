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
│   ├── docker-compose.key-transition.yaml   transition only: also mounts the old encryption keys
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

## Encryption key

One key encrypts new backup packages and the AI provider key stored in the CMS database. The API
finds it through `CMS_ENCRYPTION_KEY_FILE`; Compose mounts it as the secret `cms_encryption_key`. All
settings are in the root [encryption key settings](../../README.md#encryption-key-settings).

- [ ] Create the key and store an offline copy away from the backups. Whoever has it can read every
  package made with it and the AI provider key; without it, nobody can.

  ```bash
  cd deployments/docker-swarm/apps
  mkdir -p secrets
  openssl rand -base64 32 > secrets/cms_encryption_key && chmod 600 secrets/cms_encryption_key
  ```

- [ ] Set `CMS_ENCRYPTION_KEY_SECRET_FILE` in `.env` to its path on the host. The file must be a
  regular file with mode 0600 or 0400. Check the **mounted** file, not only the host file:
  `docker compose exec my-cms-api stat -c '%a %U %F' /run/secrets/cms_encryption_key`.
- [ ] Without a key yet, create an empty placeholder (`touch secrets/cms_encryption_key`): Compose does
  not start when a declared secret file is missing. For a real Swarm stack, replace `file:` with
  `external: true`.
- [ ] There is no key id to choose. It is worked out from the key (`cms-` and 16 hex characters), is
  not secret, and is logged once when the API starts.

A missing or unusable key never stops the CMS, and nothing is stored unencrypted. With
`BACKUP_ENABLED=true` and all other backup settings valid, `GET /backup/status` then says `disabled`
with `KEY_UNAVAILABLE`, and backup jobs and uploads are refused.
`GET /ai/settings` says `keyStorageAvailable: false`, and saving a provider key gives 503
`AI_KEY_UNAVAILABLE`. The API log names the setting and one of these codes, never the content or path:

| Code in the log | Meaning |
|---|---|
| `KEY_FILE_UNREADABLE` | The file is missing or cannot be read |
| `KEY_FILE_NOT_REGULAR` | The path is a symlink or not a regular file |
| `KEY_FILE_INSECURE_MODE` | The mode is not 0600 or 0400 |
| `KEY_FILE_TOO_LARGE` | The file is over 4 KiB |
| `INVALID_KEY` | The content is empty, not base64, or not 32 bytes |
| `KEY_ID_MISSING`, `KEY_ID_INVALID` | An old key file is set without its id, or the old id is not allowed |
| `KEY_FILE_SETTING_MISSING` | The id of the previous AI key is set without its file setting |
| `KEY_ID_CONFLICT` | Two loaded keys have the same id but different bytes |

## Upgrade to one encryption key

For a deployment that has separate backup and AI keys. The Compose files must change together with the
API image: a new image with the old settings starts, but backup is off and AI provider keys cannot be
saved until the new key is mounted. Stored data is not touched. An old key only opens old data; it is
never used in place of the new key.

Do not run `apps/reset.sh` during the upgrade: it does not use the transition file, and without
`--restart` or `--rebuild` it deletes the volume with the stored packages.

1. **Record the upload evidence first**, while the old API still runs. See
   [Record why uploads fail](#record-why-uploads-fail-before-the-new-api). It cannot be repeated
   after the new API image is deployed.
2. **Save the old keys.** Write down both old key ids (from `.env`; an unset AI id was `ai-key-1`) and
   keep offline copies of both old key files. Each file must have mode 0600 or 0400, as seen inside the
   container. The old API did not check this for the backup key; the new one refuses a looser mode
   (`KEY_FILE_INSECURE_MODE`).

   ```bash
   cd deployments/docker-swarm/apps
   docker compose exec my-cms-api sh -c 'stat -c "%a %n" /run/secrets/*'
   ```

3. **Create the new key** and store an offline copy away from the backups:

   ```bash
   openssl rand -base64 32 > secrets/cms_encryption_key && chmod 600 secrets/cms_encryption_key
   ```

4. **Set `CMS_ENCRYPTION_KEY_SECRET_FILE` in `.env`.** Leave the old values in place: the transition
   file reads them. If you never had one of the two old keys, remove its blocks from
   `docker-compose.key-transition.yaml`; the header of that file explains this, and also what to do
   after an unfinished AI key rotation. Compose stops with a message when the old backup key id is not
   set.
5. **Deploy the API first, then the admin web app**, with both files. Leave out `--build` if you do not
   build the images from this checkout.

   ```bash
   docker compose -f docker-compose.yaml -f docker-compose.key-transition.yaml --env-file .env up -d --build my-cms-api
   docker compose -f docker-compose.yaml -f docker-compose.key-transition.yaml --env-file .env up -d --build my-cms-frontend
   ```

   Until the new web app is deployed, the **old** page does not know the reason `KEY_UNAVAILABLE` and
   shows only "Backup status is unavailable." Read `GET /backup/status` or the API log for the reason.
6. **Check.** `GET /backup/status` says `ready`, AI settings show no key warning, and **Fetch models**
   works. Upload an old package if none is stored, and run preflight on it: it must pass.
7. **Move the AI provider key to the new key.** Expect `failed=0` and exit code 0. With one stored key,
   the first run prints `rotated=1 skipped=0 failed=0` and a second run `rotated=0 skipped=1 failed=0`.
   Then create a new backup.

   ```bash
   docker compose -f docker-compose.yaml -f docker-compose.key-transition.yaml --env-file .env \
     exec my-cms-api /app/my-cms-api ai rotate-credentials
   ```

8. **Remove an old key only when nothing needs it.** Old packages are not encrypted again. The copies on
   the server expire after 30 days, but downloaded packages do not: keep the old backup key and its id
   offline with them. To stop using both old keys, deploy with `docker-compose.yaml` alone.

### Restoring an old package later

If the package contains the schema with the AI settings, restoring it also brings back the AI row as it
was, encrypted under the old AI key. AI requests then give 409 `AI_CREDENTIAL_UNREADABLE`. Mount the
old AI key again and repeat step 7, or enter the provider key again in AI settings.

### Reading a package offline

`my-cms-api backup decrypt <zip> <out-dir>` accepts the new key, the old backup key, or both. All keys
are checked before the output folder is created. In the running API container with the transition file,
both keys are loaded and nothing has to be set. To read an old package with **only the old key**, use a
container that does not mount the new key, with the old key's pair of settings (transition only):

```bash
# old.zip is in ./work, which receives the folder "decrypted".
# BACKUP_ENCRYPTION_KEY_*: transition only.
docker run --rm --network none \
  -v "$PWD/secrets/backup_encryption_key:/run/secrets/backup_encryption_key:ro" \
  -v "$PWD/work:/work" \
  -e CMS_ENCRYPTION_KEY_FILE= \
  -e BACKUP_ENCRYPTION_KEY_FILE=/run/secrets/backup_encryption_key \
  -e BACKUP_ENCRYPTION_KEY_ID=<old key id> \
  my-cms-api:dev /app/my-cms-api backup decrypt /work/old.zip /work/decrypted
```

`-e CMS_ENCRYPTION_KEY_FILE=` counts as "not set". The command then looks at the default path
`/run/secrets/cms_encryption_key` and continues with the old key only if **no file is there**. The
Compose container always has a file there, so in it the empty value does not skip the new key: a good
key is loaded as well, and an empty placeholder still ends with `INVALID_KEY`. If
`CMS_ENCRYPTION_KEY_FILE` is set to a path, that file must be usable.

### Going back to the old image

The old image can read data made with the new key. Write down the `cms-…` id from the API log, take the
Compose file from before the upgrade, and change these old settings (transition only) in `.env`: point
`BACKUP_ENCRYPTION_KEY_SECRET_FILE` and `AI_ENCRYPTION_KEY_SECRET_FILE` to the new key file, and set
`BACKUP_ENCRYPTION_KEY_ID` and `AI_ENCRYPTION_KEY_ID` to the `cms-…` id. If the AI row still uses the
old AI key, mount that key as the `AI_PREVIOUS_ENCRYPTION_KEY_*` pair, as the comments in the old
Compose file show.

The old image has room for one backup key only, so it then cannot open older packages.

### Replacing the key later

1. Mount the current key file as an extra secret and set `CMS_PREVIOUS_ENCRYPTION_KEY_FILE` to its path
   in the container. Put a new key in `cms_encryption_key`, keep an offline copy, and restart the API. An
   unusable previous key makes **both** features unavailable, so that old data does not fail later
   without a clear cause.
2. Run `ai rotate-credentials` as in step 7 above and create a new backup.
3. Remove the previous key only when no package needs it, as in step 8 above.

### Lost key

Without the key, its packages and the stored AI provider key cannot be decrypted. There is no way
around this. Create a new key, restart the API, enter the provider key again in AI settings, check
**Fetch models**, and create a new backup.

### Record why uploads fail, before the new API

The cause of the failing uploads of packages over 100 MB on the live site is **unverified**. The likely
cause is a request limit of 100 MB at Cloudflare. Run these steps on the live site **before** the new
API image is deployed. Merging to `main` publishes a new `latest` image within minutes, so do it before
the merge if you can. Save the redacted results, with date and person, as `evidence/upload-live-cause.md`
in the folder of the intent `unify-backup-and-ai-settings-under-one-e`. No tokens, cookies or e-mail
addresses.

1. **Cloudflare in front?** Run `curl -sI https://cms-api.ducth.dev/backup/status`. Record the `server`
   header and whether `cf-ray` is there.
2. **Size limit?** Send zeros without a login, once with 90,000,000 and once with 110,000,000 bytes. The
   login check refuses both, so nothing is stored. 401 for the small one and 413 from Cloudflare for the
   large one shows that the limit applies.

   ```bash
   head -c 110000000 /dev/zero | curl -s -o /dev/null -D - -w '%{http_code} %{time_total}\n' \
     -X POST -H 'Content-Type: application/zip' --data-binary @- \
     'https://cms-api.ducth.dev/backup/packages?target=probe'
   ```

3. **Real failure.** Upload the same package in the Restore tab. Record the message, status, `server`
   header, response body and duration.
4. **Traefik.** Note whether its access log has that `POST /backup/packages`, with status and duration. No
   line means that the request was stopped before Traefik.
5. **Storage budget.** An API restart changes this result.

   ```sql
   SELECT state, count(*), sum(bytes_reserved) FROM backup_allocations
   WHERE state <> 'deleted' GROUP BY state;
   ```

The cause is confirmed only when step 3 agrees with one of the other steps. If this was not done before
the deployment, the cause stays "unverified", even if uploads then work.

## AI autocomplete provider credential

The provider settings are managed in `/admin/ai-settings`. See
[AI autocomplete](../../docs/features/ai-autocomplete.md) for the feature and the security-review scope.

- [ ] The provider key is encrypted in the CMS database under the [encryption key](#encryption-key).
  Database backups hold only the encrypted text, the key id and the algorithm version. Keep the
  encryption key offline beside them.
- [ ] After restoring a database backup, provide the key it was encrypted with, or enter the provider key
  again in AI settings.
- [ ] Encrypted text whose key is not loaded, or does not fit, gives 409 `AI_CREDENTIAL_UNREADABLE`. The
  row is kept. Never log key material, encrypted text or draft text.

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
- [ ] Provision `backup_instances` as a private JSON array, not in the browser or
  repository, and the [encryption key](#encryption-key) `cms_encryption_key`.
  Losing the key makes its packages unreadable. The Compose secret file paths are
  set by `BACKUP_INSTANCES_SECRET_FILE` and `CMS_ENCRYPTION_KEY_SECRET_FILE`; the
  API reads them at `/run/secrets/backup_instances` and
  `/run/secrets/cms_encryption_key`.
  Both must be regular files with mode 0600 or 0400 and readable by the API
  process. Verify the **mounted** modes and ownership,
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
- [ ] Set `BACKUP_ENABLED=true`, exact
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
  `api-buff` middleware. The Restore tab uploads a package in parts of 8 MiB, so
  each proxy must accept requests of that size, with `PUT` and `DELETE`. A
  package sent in one request with `POST /backup/packages` needs limits and
  timeouts for the whole file.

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
  - **`KEY_UNAVAILABLE`:** the encryption key is missing or cannot be used. The API
    log names the setting and a code, see [Encryption key](#encryption-key).
  - **`INVALID_CONFIG` or not ready:** inspect secret mounts/modes, private
    staging directory, allowlists, bounds and runtime health without exposing
    secret contents. A 202 or an HTTP 200 status endpoint alone is not evidence
    of a successful backup.
