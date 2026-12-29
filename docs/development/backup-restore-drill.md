# Backup and restore drill (staging)

Run this drill on a staging instance before anyone relies on backup and restore, and again after changing the Supabase version, the backup package format or the master key handling. It follows the behaviour in [backup and restore](../features/backup-restore.md) sections 9 and 14, and the release conditions in section 7. Nothing here has been verified on a real run yet: record the result of each step the first time you do it.

Restore into `environment: production` is disabled in code (`PRODUCTION_RESTORE_DISABLED`). Do not try to work around it; the drill is what has to pass before that is reconsidered.

## Before you start

- A staging instance and a source instance in the `backup_instances` secret, each with `environment` set (`staging` or `local`). The restore target must not be `production`.
- `BACKUP_ENABLED=true`, `BACKUP_STORAGE_ROOT` on the `backup_staging` volume, and the two secrets `backup_instances` and `cms_encryption_key` mounted (see the README configuration table). `GET /backup/status` must report `enabled` with `disabled_reason: null`.
- An administrator account for the admin UI at `/admin/backup`, or an administrator JWT for the API (the Postman collection `docs/postman_collection/my-cms-backup.postman_collection.json` runs create, download, preflight, restore and the negative checks against a live API with `postman collection run`, see its description for the token variables; it has no upload request, so exercise upload through the admin UI or `curl` in the steps below).
- The encryption key. Check that you hold the offline copy (next section) before step 1.
- Note the target's current state: user count, a few known users, bucket list, object count and a few object checksums. You compare these in step 8.
- Pick a quiet time. Restore replaces the target's database rows (app schemas, `auth.users`, `auth.identities`) and Storage objects; every user on the target has to sign in again afterwards.

## Encryption key: offline copy and loss

- The encryption key is the Docker secret `cms_encryption_key` (base64 of 32 random bytes, `openssl rand -base64 32`). It also encrypts the AI provider key. Each package has its own data key, wrapped by the encryption key; the package holds only the key id and the wrapped data key.
- Keep an offline copy outside the deployment (password manager or sealed offline storage, separate from the backups). Its id is worked out from the key, so there is no id to keep with it. An old backup key does need its id: keep both with the old packages. Check that you can read the copies back.
- If the encryption key is lost, every package made with it is permanently unreadable. There is no recovery path in the code or the package.
- One key encrypts; old keys can be mounted to open old packages, but packages are never encrypted again. A package whose key id is not loaded is rejected at preflight (`UNKNOWN_KEY_ID`), and one made with other key bytes under the same id with `CHECKSUM_MISMATCH`. Created packages expire on the server after 30 days, but downloaded packages do not: keep the old key and its id for as long as you may need an old package. See the [upgrade steps](../../deployments/docker-swarm/README.md#upgrade-to-one-encryption-key) and [replacing the key](../../deployments/docker-swarm/README.md#replacing-the-key-later).
- Packages made before the objects-listing fix (the Storage listing entry was `storage/objects.json.enc`, now `storage/objects.jsonl.enc`) cannot be restored: their restore fails in `storage_apply` and rolls back. Make a new backup. Their format version is unchanged, so preflight does not warn.
- A package contains password hashes, so treat a decrypted package and the offline key copy with the same care as production data.

## Steps

1. **Create a backup.** In `/admin/backup` pick the source instance and create a backup, or `POST /backup/jobs` with `{"instance_id": "<source>"}` and an `Idempotency-Key`. Wait for status `succeeded`. Record the job id, duration, and the `warnings` count: a warning means objects changed or disappeared during capture and were flagged in the manifest. The backup does not pause writes and is not point-in-time. A `failed` job shows the `step` and `reason_code`.
2. **Download the package.** Use the download button, or `GET /backup/jobs/<id>/download` and save the body as `backup-<instance>-<job>.zip`. Record the file size and SHA-256 (`shasum -a 256`).
3. **Decrypt offline.** On a trusted machine with the key file (mode 0600 or 0400):

   ```sh
   export CMS_ENCRYPTION_KEY_FILE=/path/to/cms_encryption_key
   my-cms-api backup decrypt backup-<instance>-<job>.zip ./decrypted
   ```

   For a package made with the old backup key, set that key instead (transition only). `CMS_ENCRYPTION_KEY_FILE` must then be empty or not set, with no file at `/run/secrets/cms_encryption_key`; or set it to the new key file as well, to load both keys:

   ```sh
   export CMS_ENCRYPTION_KEY_FILE=
   export BACKUP_ENCRYPTION_KEY_FILE=/path/to/old_backup_encryption_key
   export BACKUP_ENCRYPTION_KEY_ID=<old key id>
   ```

   In a container, pass the empty value with `-e CMS_ENCRYPTION_KEY_FILE=` and do not mount the new key, see [reading a package offline](../../deployments/docker-swarm/README.md#reading-a-package-offline). A key file with a looser mode gives `KEY_FILE_INSECURE_MODE`, and two keys with one id but different bytes `KEY_ID_CONFLICT`; the output directory is then not created.

   The output directory must not exist; it is created with mode 0700. It receives `manifest.json` and the decrypted components (`database.dump`, `auth.dump`, `storage/buckets.json`, `storage/objects.jsonl`, `storage/blobs/<index>`). A non-zero exit and a reason code mean the package or the key is wrong. Delete the directory when done. This step proves the package can be read without the running service.
4. **Upload to the target.** In the restore panel pick the staging target and upload the ZIP. It is sent in parts of 8 MiB, shows its progress, and can be cancelled or resumed. With `curl` you can send the whole file in one request, `POST /backup/packages?target=<staging>` with `Content-Type: application/zip`; a proxy that limits a request, for example to 100 MB, refuses a larger file. Both return the package with its id. A 422 means the ZIP failed the structural safety checks and was discarded. An uploaded package expires after 24 hours; the upload does not change the target.
5. **Run preflight.** `POST /backup/preflight` with `{"package_id", "target_instance_id"}`. Read the verdict: source, target, environment, components, current versus incoming counts, warnings. It must be `passed`. A rejection carries a reason code (for example `CHECKSUM_MISMATCH`, `UNKNOWN_KEY_ID`, `INCOMPATIBLE_TARGET` when the PG major, app migration heads, `auth.schema_migrations` or `storage.migrations` differ). Preflight is read-only and can be repeated. The warning about users signing in again and MFA re-enrolment is expected.
6. **Restore.** Type the target id as confirmation and start the restore, or `POST /backup/restore` with `{"package_id", "target_instance_id", "confirm_target"}` and an `Idempotency-Key`. The target must have no other active job. Follow the job `step`: `recovery_point`, `db_apply`, `storage_apply`, `verify`. The worker takes a recovery point of the target first (kept 30 days), so a failed restore can roll back.
7. **Check the outcome.** See "What the final states mean" below. Record the total duration for the recovery-time evidence.
8. **Verify the target.** Compare with the notes from "Before you start": user and identity counts, a sample of users can sign in (everyone must sign in again, MFA must be re-enrolled), buckets and their settings, object count and the checksums of the sample objects, and the application pages that use the data. Check the audit rows for the job (`restore.confirmed`, `recovery_point.created`, and `rollback.applied` or `rollback.failed` if relevant).
9. **Clean up.** Delete the decrypted directory and the downloaded ZIP unless you need them. Expired packages and recovery points are removed by the cleaner.

Also drill the failure paths once on staging: stop the Storage service during `storage_apply` (or use the fault hook of the integration tests) and confirm the job ends `failed` with `ROLLED_BACK` and the target data equals the state before the restore.

## What the final states mean

| Job result | Meaning | What to do |
| --- | --- | --- |
| `succeeded` | Restore applied and `verify` passed. | Verify the target (step 8). |
| `failed`, reason `ROLLED_BACK` | A step failed, then the target was rolled back to the recovery point and verified. The target should equal its state before the restore. | Read `step` and the reason, fix the cause, repeat from preflight. Compare the target with your notes. |
| `failed`, any other reason, step `recovery_point` or earlier | The target was not changed. | Fix the cause (for example Storage unavailable, `PACKAGE_EXPIRED`, `PREFLIGHT_REQUIRED`) and retry. |
| `recovery-required`, reason `ROLLBACK_FAILED` | The restore failed and the rollback also failed. The target may be inconsistent. The job carries the recovery point package id. | Stop using the instance. The recovery point is kept for 30 days. Restore it by hand with `my-cms-api backup decrypt` and the standard PostgreSQL and Storage tools, or restore from an earlier backup after fixing the cause. Escalate to the project owner. |
| `recovery-required`, reason `INTERRUPTED_AFTER_TARGET_CHANGE` | The API process stopped or the job passed its deadline after the target was changed; nothing rolled it back. The target may be inconsistent. | Same as above. Do not start another restore on that instance until the state is understood. |

A partial success is never reported as `succeeded`.

## Limits to remember

- One encryption key, no key recovery. Old packages are not encrypted again.
- Restore into production is disabled; the drill is the precondition for lifting that in a separate change.
- Backups are not point-in-time and do not pause writes; flagged objects show as warnings.
- MFA factors, sessions and refresh tokens are not backed up; users sign in again after a restore.
- Package, component and recovery-point limit: 256 MiB (`BACKUP_ALLOC_MAX_BYTES`); up to `BACKUP_MAX_STORAGE_OBJECTS` Storage objects (default 10000). Re-measure on a representative dataset before raising them.
- The API runs as a single replica; staging is node-local.
- The tests that need Docker and the local Supabase stack run locally and are not part of CI.
