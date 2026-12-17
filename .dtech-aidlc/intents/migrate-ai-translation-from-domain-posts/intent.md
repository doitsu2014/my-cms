# Intent: Migrate AI translation from domain_posts to domain_mcp; drop OpenAI key — the user's AI platform translates via MCP tools and pushes results back

## Problem

Post translation is done by the CMS server itself calling OpenAI, so the server must hold an OpenAI key and pay for a second AI, even when the author is already working from an AI platform connected over MCP.

Requester's words (verbatim): "migrate ai translation in domain_posts to domain _ mcp => and dont need Open API Key in there anymore, because user will do translate with domain _ mcp by tools and user's ai platform will handle the process translate then push back to mcp and mcp will update stuff".

Proposed by requester (a solution, recorded here, not yet designed): translation moves to `domain_mcp` tools; the user's AI platform produces the translation and pushes it back through MCP; the server stores it; `OPENAI_API_KEY` is no longer needed.

Evidence in the code today:

- **The API cannot start without the key.** `apps/api/domain_posts/src/service.rs:43-48` lists `OPENAI_API_KEY` in `required_env`, and `docs/architecture/software-architecture.md:244` states: "A missing `OPENAI_API_KEY`, by contrast, prevents the post domain from passing configuration validation." Yet `apps/api/.env.example:85` and `deployments/docker-swarm/apps/.env.example:112` label it "OpenAI (optional)". The key is also wired into `deployments/docker-swarm/apps/docker-compose.yaml:72,123` and `deployments/k8s/charts/my-cms-api/templates/secret.yaml:25` / `values.yaml:132`.
- **The MCP translation tool is only a remote control for the server-side OpenAI call.** `translate_post` (`apps/api/domain_mcp/src/handlers/tools.rs:71,280-292`) calls `domain_posts::commands::start_translation_job`; the client then polls `get_translation_job`. `docs/features/mcp.md:65`: "call `translate_post {id, language}`, poll `get_translation_job {jobId}` until `completed` or `failed`, then read `get_post {id, language}`."
- **An MCP client has no way to hand a translation to the CMS.** `docs/features/mcp.md:63`: "Edits never change translations (use `translate_post`)." So the user's AI, which can already read the post with `get_post`, cannot save what it translates.
- **Post content leaves to a third party outside the reviewed boundary.** `docs/features/mcp.md:67`: "`translate_post` sends post content to OpenAI and is **outside the scope of the current security review**".
- **Size of the server-side AI surface in `apps/api/domain_posts`:** the `async-openai` dependency (`Cargo.toml:15`); `src/handlers/ai/` (client factory, curated model catalogue); `src/handlers/post/translate/` (chunking, prompt, paragraph-coverage validator, `jobs.rs`); `src/handlers/vector_store/` (pgvector embeddings via `text-embedding-3-small`, similarity reuse at 0.95); routes `POST /posts/{id}/translate`, `POST /posts/{id}/translate/background`, `GET /posts/{id}/translate/jobs[/{job_id}]`, `GET /ai/models` (`docs/features/ai-translation.md`, HTTP contract table).
- **The admin UI depends on that surface.** `apps/web/src/app/admin/blogs/blog-form.tsx` has "AI Translate" (line 816) and "Re-translate" (line 904) buttons, fetches `/ai/models` (line 157) and posts to `/posts/{id}/translate/background` (lines 363, 437), then polls jobs.

No usage or cost numbers (translations per month, OpenAI spend) were found in the repository; none are claimed here.

## Who

- **Affected:** authors (writer/administrator role) who translate posts — today from the admin post form, or from an MCP-connected AI platform. Operators who deploy the API and must provision `OPENAI_API_KEY` (docker-swarm and k8s). Readers of the public site are affected only indirectly: they consume `post_translations` (`apps/ducth-dev-website/src/lib/i18n/getLocalizedPost.ts`).
- **Asked by:** the project owner (the requester of this intent).
- **Decides:** the project owner, at the Plan gate and on the open questions below.

## Outcome

- An author working from an AI platform connected to the CMS over MCP can get a post translated by that platform and have the result saved as the post's translation for the chosen language, without the CMS server calling any AI provider.
- The CMS API starts and runs fully with no OpenAI credential configured anywhere (local, docker-swarm, k8s).
- Post content is no longer sent by the server to OpenAI for translation.
- Saved translations keep reaching the public site exactly as they do today.
- Documentation describes translation as it actually works after the change.

## Signals of success

1. With `OPENAI_API_KEY` unset, the API starts and the `domain-posts` config validation passes (today it fails with `MissingEnv("OPENAI_API_KEY")`).
2. `grep -ri OPENAI_API_KEY` over `apps/`, `deployments/` and both `.env.example` files returns no matches.
3. From an MCP client, with no OpenAI key on the server: read a post, submit a translation for a language it does not yet have, then `get_post {id, language}` returns exactly the submitted title, preview and content. Covered by an automated test in `apps/api/domain_mcp/tests/`.
4. The translation saved in signal 3 is returned by the public GraphQL post query for that language (the public site shows it).
5. A translation submitted through MCP by a credential without mutating permission is refused, and the stored translation is unchanged (automated test).
6. During a translation done through MCP, the API process makes zero outbound requests to `api.openai.com` (no OpenAI client is constructed in the translation path; checkable by code search and by running with outbound network to OpenAI blocked).
7. `docs/features/ai-translation.md`, `docs/features/mcp.md`, `docs/architecture/software-architecture.md` and `README.md` no longer state that the server calls OpenAI for translation or that `OPENAI_API_KEY` is required.
8. `cargo test` for the API workspace and `pnpm lint` / tests for `apps/web` pass.

## Out of scope

Not part of this intent:

- Category translation (authored manually today; not generated by this pipeline).
- Changing how the public site resolves or falls back between languages.
- Adding any other server-side AI provider in place of OpenAI.
- Translation quality review or approval workflows.

Open questions for the project owner (not answered here):

1. **Admin UI:** are the "AI Translate" and "Re-translate" buttons in `apps/web/src/app/admin/blogs/blog-form.tsx` removed, or kept in some form? If removed, how does an author without an MCP-connected AI platform translate a post — manual entry only?
2. **HTTP endpoints:** are `POST /posts/{id}/translate`, `/translate/background` and `GET /posts/{id}/translate/jobs[...]` removed outright, or kept/deprecated for existing API clients? (No translate requests exist in `docs/postman_collection/`.)
3. **Model catalogue:** does `GET /ai/models` (and `apps/web/src/domains/ai-model.ts`) go away?
4. **Embeddings / semantic reuse:** what happens to the pgvector `embeddings` table and the 0.95-similarity reuse — dropped (with a migration), left in place unused, or kept by some other means? They depend on OpenAI embeddings today.
5. **Existing jobs:** is the `translation_jobs` table (and its history) kept, migrated or dropped? Do the MCP tools `translate_post` / `get_translation_job` keep their names and meaning, change, or disappear?
6. **Re-translate:** may an MCP client replace an existing translation for a language, or only add a missing one? (Today `translate_post` over MCP never replaces.)
7. **Quality safeguards:** the server currently rejects a translation that drops too many source paragraphs and asks the model to preserve HTML structure. Must the server still validate a translation pushed by the client's AI, or is that now the client's responsibility?
8. **Security review:** `docs/features/mcp-security-review.md` does not cover translation writes. Is updating that review part of this intent?
9. **Deployed secrets:** who removes the existing `OPENAI_API_KEY` secret from running environments, and is the key revoked?
