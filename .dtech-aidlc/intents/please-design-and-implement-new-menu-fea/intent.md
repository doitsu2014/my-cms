# Intent: Please design and implement new menu / feature for authorization aspects management, in current behavior, it supports only MCP feature, and present in MCP connect page, break them out to separate the responsibility.

## Problem

Authorization management has no home of its own in the admin app. It lives inside the "MCP connect" page, which was built as a set-up guide for connecting an MCP client.

Requester's words: "In current behavior, it supports only MCP feature, and is present in the MCP connect page; break them out to separate the responsibility."

What `/admin/mcp` holds today (`apps/web/src/app/admin/mcp/page.tsx`, 318 lines, one component `AdminMcpConnectPage`, routed in `apps/web/src/App.tsx:53`, menu entry "MCP connect" in `apps/web/src/app/admin/components/left-menu.tsx:70`):

| Section on the page | What it is | Code / API |
|---|---|---|
| "MCP connect" steps and server URL | MCP set-up guide | `page.tsx` (`mcp-connect-heading`) |
| "Connected apps" table: list, **Disconnect** | Authorization: the OAuth grants the signed-in user gave | `use-oauth-grants.ts` -> `GET /oauth/grants`, `DELETE /oauth/grants/{client_id}` |
| "verified by your admin" / "not verified" badge, **Approve** / **Remove approval** (administrators only) | Authorization: an organization-wide trust decision on an OAuth client | `use-oauth-grants.ts` -> `PUT` / `DELETE /oauth/clients/{client_id}/verified` (administrator mount, `apps/api/domain_auth/src/api/oauth/mod.rs`) |
| "Fallback credentials" (collapsed): issue, list, revoke | Authorization: `mcp_` access credentials | `use-mcp-credentials.ts` -> `GET` / `POST /mcp/credentials`, `POST /mcp/credentials/{id}/revoke` |

What hurts:

- **Mixed responsibility.** Three of the four sections are authorization management; one is a set-up guide. Commit 2451944 (#74) added an administrator-only action to this page, described in its own message as "Admin > MCP connect: status badge per connected app, Approve / Remove approval for administrators". An administrator's trust decision now sits on a page named after a connection how-to.
- **Not discoverable.** The left menu has no entry that names authorization, access, or connected apps. The only way in is "MCP connect".
- **MCP-only framing of things that are not MCP-specific.** OAuth clients, grants and the approval flag belong to the auth domain (`apps/api/domain_auth`), not to MCP. `docs/features/mcp.md` line 29 is the only place they are documented.
- **Administrator approval is limited to the administrator's own apps.** `GET /oauth/grants` returns only the signed-in user's grants (`apps/api/domain_auth/src/api/oauth/grants.rs`, `grants::list(..., &actor.user_id)`), and Approve is a button on those rows. An administrator therefore cannot see or approve an app that only other users have connected, although approval changes what every user sees on the consent page. Whether closing this gap belongs to this intent is an open question (see Out of scope).

Proposed by requester: a new menu / feature for authorization management, separate from the MCP connect page.

No usage numbers or user complaints were found in the repository; the evidence above is from code and docs only.

## Who

- **Affected:** administrators (approve OAuth clients); writers and administrators (review and disconnect their connected apps, issue and revoke fallback credentials). `/admin/mcp` is available to these two roles only (`page.tsx:74-75`).
- **Asked:** the repository owner (the requester of this intent).
- **Decides:** the repository owner, as product owner, at the Plan gate.

## Outcome

- Authorization management has its own place in the admin app, reachable from the left menu under a name that says what it is.
- The MCP connect page is only about connecting an MCP client. It no longer carries authorization management.
- Every authorization capability available today is still available after the change, to the same roles, with the same effect.
- The new place is not framed as MCP-only, so later authorization aspects have somewhere to go.

## Signals of success

1. The left menu shows an entry for authorization management, and following it opens a page that is not `/admin/mcp`.
2. On `/admin/mcp`, there is no "Connected apps" table and no Approve / Remove approval / Disconnect control. The set-up steps and the server URL are still there.
3. From the new place, a writer can list their connected apps and disconnect one; after disconnecting, the app is gone from the list and its token is refused by `POST /mcp` (401).
4. From the new place, an administrator can approve an app and remove the approval; the consent page then shows "verified by your admin" / "not verified" accordingly. A writer sees the badge but no Approve control.
5. Fallback credentials can still be issued, listed and revoked from exactly one place in the admin app (which place: assumption A2).
6. A user with neither the writer nor the administrator role cannot use the new page, as on `/admin/mcp` today.
7. Step 5 of the MCP set-up guide ("The app appears under Connected apps below", `page.tsx:143`) points to where connected apps now are, and that pointer works.
8. `docs/features/mcp.md` describes the new location; no doc still says connected apps or approval are on `/admin/mcp`.
9. The web test suite and `pnpm lint` pass; the behaviors covered today in `apps/web/src/app/admin/mcp/page.test.tsx` (list, disconnect, approve, role-gated controls, credentials) are still covered by tests.

## Out of scope

- Changing what approval means, the consent or sign-in pages, or the OAuth protocol behavior.
- Role and user management (`/admin/users`), SEO, backup.
- Changing who may do what (role rules stay as they are).
- New authorization concepts (scopes, per-tool permissions, policies, audit views).

Assumptions (defaults taken; the product owner can overrule at the gate):

- **A1. What moves:** "Connected apps" (list, Disconnect) and the administrator approval controls move out of the MCP connect page.
- **A2. Fallback credentials** move too, because issuing and revoking credentials is authorization management. Weaker default: they are MCP-specific (`/mcp/credentials`), so keeping them on the MCP page is also defensible.
- **A3. Visibility:** the new menu entry is visible to the same roles as today's page (writer and administrator); administrator-only controls stay administrator-only.
- **A4. Link back:** the MCP connect page keeps a short pointer to the new place instead of duplicating any control.
- **A5. Old URL:** `/admin/mcp` stays as the MCP set-up page; no redirect is needed.

Open questions:

- **Q1 (changes the size of the work).** Should an administrator see and approve apps connected by *any* user, not only their own? Today that is impossible in the UI, and it needs a new administrator API (list all OAuth clients). Default taken here: **not in this intent**; this intent only moves what exists. Say so if it must be included.
- **Q2.** The name of the menu entry and page (for example "Authorization", "Access", "Connected apps") is left to Design.
- **Q3.** Should "authorization aspects" also cover anything beyond OAuth apps and MCP credentials today (for example user roles)? Default: no.
