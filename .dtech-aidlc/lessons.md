# Lessons

- 2026-12-04: When API binds `0.0.0.0`, `HOST_NOT_ALLOWED`/`TLS_REQUIRED` are intended unless the proxy sets `Host` and `X-Forwarded-Proto: https`; do not remove host/TLS policy to unblock local UI.
- 2026-12-04: Backup HTTP API has no CORS; local web must use empty `PUBLIC_BACKUP_API_URL` and same-origin nginx `/backup` proxy.
- 2026-12-04: Direct Storage on `:5000` does not serve `/storage/v1`; instance `storage_url` must be `http://supabase-storage:5000` (or Kong-prefixed URL), not a stripped `/storage/v1` origin.
- 2026-12-04: Treat pooler CRLF, empty compose `.env`, Kong OOM, Storage IPv6 healthcheck, and empty frontend anon key as local-setup until reproduced on a clean documented stack.
- 2026-12-04: Record lint failures separately from restore defects; do not waive `pnpm lint` because backup/restore jobs succeeded.
- 2026-12-04: A deploy `review.md` of not-ready is stale once later isolated restore evidence exists; maintain against the latest `test-report.md`.
