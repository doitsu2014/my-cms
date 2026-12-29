# Upload through real proxies

Checks that a backup package larger than a proxy's limit for one request reaches the CMS from the
Restore tab. It uses the release API, the built web app in headless Chromium, nginx and Traefik 3.3
on this computer. No Docker is needed. All data, keys and the login are generated for one run.

| Run | Proxy | Old route, one request | Restore tab, in parts |
|---|---|---|---|
| 1 | nginx, 100 MB per request | Must answer 413 | Must give a package reference |
| 2 | Traefik 3.3 with its default time limits, client slowed to 1.25 MB/s | Only recorded | Must give a package reference |

The package is a real one: the CMS backs up a test database with random bytes, 110 to 130 MB. After
each upload the preflight must pass.

## Run it

```sh
(cd apps/api && cargo build --release)
(cd apps/web && pnpm install && pnpm build)
PG_URL=postgres://user:password@127.0.0.1:5432 \
TRAEFIK_BIN=/path/to/traefik \
OUT_DIR=/path/to/output \
node deployments/local-test/upload-proxy-check/run.mjs
```

It takes about 4 minutes. The exit code is 1 when an expectation is not met.

| Variable | Default | Meaning |
|---|---|---|
| `PG_URL` | required | PostgreSQL 15 with pgvector; the user must be allowed to create databases |
| `TRAEFIK_BIN` | `traefik` on `PATH` | Traefik 3.3; check the download against its published checksum |
| `NGINX_BIN`, `PSQL_BIN`, `PG_DUMP_BIN` | from `PATH` | `pg_dump` must be version 15 |
| `API_BIN` | `apps/api/target/release/my-cms-api` | |
| `WEB_APP` | `apps/web` | Holds `dist` and Playwright with its Chromium |
| `OUT_DIR` | `./upload-proxy-check-output` | Gets `output.txt` and the pictures |
| `OUT_PREFIX` | empty | Put before each output file name |
| `KEEP_WORK_DIR` | unset | `1` keeps the temporary folder with the logs and the throwaway keys |

Node 22 or later is needed.

## What is not the real thing

- Supabase is a stub: password login, role lookup and an empty Storage. The CMS has no login bypass.
  It checks the login token and issues its own session, as in production.
- There is no TLS and no Cloudflare. This check says nothing about the live site.
