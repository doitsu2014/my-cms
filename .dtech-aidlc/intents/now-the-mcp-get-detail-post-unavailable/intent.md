# Intent: now the mcp get detail post unavailable to show contetn de tail and translate from mcp, improve to addres it

## Problem
<!-- What hurts, for whom, with evidence (quotes, numbers, links). -->

Requester, verbatim: "now the mcp get detail post unavailable to show contetn de tail and translate from mcp, improve to addres it".

An author working through an MCP client cannot usefully read a post's detail or work with its translations. Evidence:

- **Translation is not reachable from MCP at all.** The catalog has 12 tools and none concerns translation (`apps/api/domain_mcp/src/handlers/tools.rs:20-70`). The REST API already offers it: `POST /posts/{post_id}/translate`, `POST .../translate/background`, `GET .../translate/jobs`, `GET .../translate/jobs/{job_id}` (`apps/api/domain_posts/src/api/mod.rs:64-77`, `docs/features/ai-translation.md` "HTTP contract"). The translate handlers are not exported through `domain_posts::commands` (`apps/api/domain_posts/src/commands.rs:1-20`), the only module `domain_mcp` may import (R5, `docs/architecture/software-architecture.md:240`).
- **Translations cannot be changed from MCP.** `edit_post` drops `translations` before calling the modify handler (`tools.rs:173-183`), and its input schema has no translation field (`tools.rs:40-50`).
- **`get_post` detail is hard to consume.** The code does return content and translations (`handle_get_post`, `apps/api/domain_posts/src/handlers/post/read/read_handler.rs:164-184`), but as one undifferentiated JSON blob with no way to ask for one language or to leave the body out. Observed on the connected `my-cms` MCP server on 2026-12-16: `get_post` for post `8d6e21b0-…` returned 18,585 bytes and for `391fcace-…` 29,776 bytes of raw HTML-in-JSON, both ending in `"translations":[]`. In this Claude Code session both responses were too large to display inline (a context-saving plugin indexed them instead); other clients were not tested. The tool description says only "Read a full post by id" (`tools.rs:29`), so a client cannot know translations are included or what languages exist.
- **The connected server may be behind `main`.** Its tool descriptions ("Read a post by id", "List posts (bounded read)") differ from the current source, so part of the pain may be an older deployed build. Not verified.

Open question (not guessed): which exact symptom the requester saw for "unavailable to show content detail": an error, an empty/cut-off body, or missing translations. The outcome below covers all three readings.

## Who
<!-- Users or teams affected. Who asked. Who decides. -->

- Affected: CMS authors (writer or administrator role) who read, edit and translate posts through an MCP client instead of the admin UI.
- Asked by: the repository owner (ductranhuu), 2026-12-16.
- Decides: the repository owner, who is also product owner. Enabling any mutating MCP tool in an environment still depends on the human security review behind `MCP_MUTATIONS_ENABLED` (`docs/features/mcp-security-review.md`).

## Outcome
<!-- What is true when this is done. No solution design here. -->

- An MCP client can read one post's full detail (title, preview, full content, tags, category, publish state) and every existing translation of it, and can tell which languages exist.
- An MCP client can read the detail of a post in one chosen language without receiving every other language.
- A writer or administrator can, from MCP, ask for a post to be translated into a target language and can find out whether that request is pending, processing, completed or failed, with the failure reason. The result is the same translation the admin "AI Translate" action produces.
- Requesting a translation from MCP is refused under the same conditions as every other mutating MCP tool; reading stays available when mutations are off.
- Existing MCP tools keep working for clients that use them today.

## Signals of success
<!-- Each one checkable: metric + expected band, or an observable behavior. -->

1. For a post with translations in 2 languages, `get_post` returns the full source content plus both translations, each with language code, title, slug, preview content and content. Checked by an automated test in `apps/api/domain_mcp/tests/`.
2. Asking for one language of that post returns that language's title/preview/content and not the other language's content; asking for a language that does not exist returns a clear, non-crashing result that names the available languages. Automated test.
3. `tools/list` shows at least one translation tool, and the `get_post` description states that translations are returned. Automated test on the catalog.
4. With `MCP_MUTATIONS_ENABLED=true` and a writer actor, requesting a translation returns an identifier; a status read on it returns one of `pending`, `processing`, `completed`, `failed`; once `completed`, `get_post` includes the new language. Automated test with the AI provider stubbed, plus one manual run against a local stack.
5. With `MCP_MUTATIONS_ENABLED` unset or `false`, the same request returns `MUTATIONS_FAIL_CLOSED` and creates no row in `translation_jobs`. Automated test.
6. A caller without writer/administrator role cannot request a translation. Automated test.
7. Without `OPENAI_API_KEY`, the request returns a readable error result, not a transport failure. Automated test.
8. `domain_mcp` still imports `domain_posts` only through `domain_posts::commands` (grep shows no other `domain_posts::` path in `apps/api/domain_mcp/src`).
9. Existing suites pass unchanged: `cargo test -p domain_mcp -p domain_posts`.
10. `docs/features/mcp.md` lists the new or changed tools.

## Out of scope
<!-- What this intent will not do. Open questions. -->

Not in this intent:

- Changing how translation itself works (prompts, models, chunking, semantic reuse, paragraph validation).
- Admin UI or public-site changes.
- Changing the mutation gate, the role model, or enabling mutations in any environment.
- Deleting translations from MCP.
- Paging or SQL push-down for `list_posts` (already marked as known debt at `tools.rs:114`).
- Redeploying the connected MCP server; if it is behind `main`, that is a Deploy-stage matter.

Assumptions (defaults taken, to be confirmed at the gate):

- "translate from mcp" means triggering the existing server-side AI translation and reading its status, not a new translation engine.
- Background (job) translation is the path exposed, matching the admin workflow; whether the synchronous route is also exposed is left to Design.
- Reading translations and job status counts as read-only; only starting a translation is a mutation.

Open questions:

1. Should an MCP client also be able to write a translation it produced itself (the client is usually an LLM)? The domain accepts translations on post modify, but that path deletes every existing translation not present in the request (`apps/api/domain_posts/src/handlers/post/modify/modify_handler.rs:141-170`), so exposing it carries a data-loss risk. Left out until the owner asks for it.
2. Should full `get_post` content have a size limit or a "without body" option, given the 18-30 KB responses observed?
3. Should `list_posts` show which languages each post has?
4. Should the model and `forceRetranslate` be selectable from MCP, or fixed to the defaults (`gpt-4o-mini`, no force)?
