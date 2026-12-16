# Spec: Please design and implement new menu / feature for authorization aspects management, in current behavior, it supports only MCP feature, and present in MCP connect page, break them out to separate the responsibility.

Binding user decisions (Design stage, 2026-12-16): (1) no new administrator API: only existing controls move; (2) fallback `mcp_` credentials move to the new page, and the MCP page becomes set-up only, with a short link to the new page; (3) menu entry and page name: **Authorization**; (4) user roles (`/admin/users`) are out of scope; (5) the new page is for writers and administrators (same as today), administrator-only controls stay administrator-only, no control is duplicated between the two pages, `/admin/mcp` stays (no redirect). No placeholder sections for future authorization aspects.

## Requirements

- **R1** (Outcome 1; Problem "Not discoverable"): The left menu has an entry **Authorization** under "Administration" that links to a new route `/admin/authorization`. Like "MCP connect" today, the entry is rendered for every signed-in user, and the page enforces the role rule (R5).
- **R2** (Outcome 1, 4; Problem "Mixed responsibility", "MCP-only framing"): `/admin/authorization` shows the page title "Authorization" and two sections, moved unchanged from `/admin/mcp`:
  - **Connected apps**: the signed-in user's OAuth grants (name, "verified by your admin" / "not verified" badge, connected date, last used / expired), with **Revoke** (or **Remove** for an expired grant) behind the existing confirmation dialog; loading, empty and error states are unchanged.
  - **Fallback credentials** (collapsed): issue an `mcp_` credential (secret shown once, with Copy), list with status badge, created and expiry dates, and **Revoke** for active rows; error states are unchanged.
  The page carries no MCP set-up content and no placeholder sections.
- **R3** (Outcome 3; decision 1, 5): On `/admin/authorization`, administrators see **Approve** / **Remove approval** on each Connected apps row; writers see the badge but no approval control. The API calls and their effects do not change (`GET /oauth/grants`, `DELETE /oauth/grants/{client_id}`, `PUT` / `DELETE /oauth/clients/{client_id}/verified`, `GET` / `POST /mcp/credentials`, `POST /mcp/credentials/{id}/revoke`).
- **R4** (Outcome 2; decision 2, 5): `/admin/mcp` keeps the page title "MCP connect", the server URL with Copy, the three numbered steps and the Technical details. It no longer shows Connected apps, Fallback credentials, or any Revoke / Remove / Approve / Remove approval / Issue control, and it makes no `/oauth/grants` or `/mcp/credentials` request. Step 3 reads "Done. The app appears under **Connected apps** on the Authorization page." with a link to `/admin/authorization`; the Technical details upgrade note says fallback credentials are on the Authorization page (same link). `/admin/mcp` does not redirect.
- **R5** (Outcome 3; signal 6): `/admin/authorization` applies the same gate as `/admin/mcp` today: while auth loads, a loading message; when not signed in, a redirect to `/admin/login?from=/admin/authorization`; with neither the writer nor the administrator role, an "Insufficient current role" alert and no data request.
- **R6** (Outcome 3; signal 7, 8; reviewer notes): Every doc that names `/admin/mcp` or "MCP connect" as the place for an authorization action names the Authorization page (`/admin/authorization`) instead: `docs/features/mcp.md` (lines 28-30), `docs/architecture/software-architecture.md` (line 47, `domain_auth` row), `docs/features/backup-restore.md` (line 212, Vietnamese text), `docs/features/mcp-security-review.md` (line 11, file scope list), and a `CHANGELOG.md` `[Unreleased]` entry. The consent page sentence "You can revoke it any time in Admin › MCP connect." (`apps/api/domain_auth/src/api/oauth/consent_page.rs:272`) becomes "... in Admin › Authorization." (copy only; see Risks, open point P1). Historical plans under `docs/plans/` are not edited.
- **R7** (signal 9): The behaviours covered today by `apps/web/src/app/admin/mcp/page.test.tsx` stay covered by Vitest tests, now split between the two pages; `pnpm test` and `pnpm lint` in `apps/web` pass.

## Design

Approach: move code, do not rewrite it. One new page component, two hooks moved by `git mv`, one route, one menu line. No API, schema or data change.

| File | Change |
|---|---|
| `apps/web/src/app/admin/authorization/page.tsx` (new) | `export default function AdminAuthorizationPage()`. Body = the auth/role gate from `AdminMcpConnectPage` (lines 72-101, with `from=/admin/authorization` and loading text "Loading authorization…", role message "Writer or administrator is required to manage authorization.") plus, cut from `mcp/page.tsx`, the `ConfirmRevoke` dialog, `formatDate`, `credentialStatus`, `BADGE`, the `pending` state and `confirm` handler, the "Connected apps" `<section>` (lines 164-238) and the "Fallback credentials" `<details>` (lines 240-307). Header: `<h1>Authorization</h1>` and the line "Apps and credentials that can act on your CMS on your behalf." Copy of the secret uses `navigator.clipboard.writeText` inline (the 3-line `copyText` helper is not shared; each page keeps its own one-liner). Layout classes (`p-4 max-w-3xl mx-auto w-full space-y-6`, `card bg-base-100 border`) unchanged. |
| `apps/web/src/app/admin/authorization/use-oauth-grants.ts` | `git mv` from `apps/web/src/app/admin/mcp/use-oauth-grants.ts`, content unchanged. |
| `apps/web/src/app/admin/authorization/use-mcp-credentials.ts` | `git mv` from `apps/web/src/app/admin/mcp/use-mcp-credentials.ts`, content unchanged. |
| `apps/web/src/app/admin/mcp/page.tsx` | Delete the moved parts and the two hook imports and calls. Keep the gate (role message becomes "Writer or administrator is required to connect MCP apps."), header, "Connect an app" section and Technical details. Step 3 text and upgrade note per R4 using `Link` from `react-router-dom` to `/admin/authorization`. |
| `apps/web/src/App.tsx` | Import `AdminAuthorizationPage`; add `<Route path="/admin/authorization" element={<ProtectedRoute><AdminLayout><AdminAuthorizationPage /></AdminLayout></ProtectedRoute>} />` next to the `/admin/mcp` route (line 53). Not wrapped in `AdminOnlyRoute` (writers must reach it). |
| `apps/web/src/app/admin/components/left-menu.tsx` | Add `<li><MenuItem displayName="Authorization" slug="/admin/authorization" /></li>` in "Administration", directly before "MCP connect". Unconditional, matching "MCP connect". |
| `apps/web/src/app/admin/authorization/page.test.tsx` (new) | Move from `mcp/page.test.tsx` the tests for: issue secret shown once; fallback credentials collapsed with badge and dates; revoke credential failure; list failure; connected apps list with "—" / "Never"; empty state; grants load error; revoke only after confirmation with Cancel focused; writer sees badge without Approve; administrator approves and withdraws; approval failure. Add: role gate (insufficient role, redirect with `from=/admin/authorization`, loading); heading "Authorization" present and no "Connect an app" heading. Same `stubFetch` / `vi.mock` setup, route `/admin/authorization`. |
| `apps/web/src/app/admin/mcp/page.test.tsx` | Keep: Technical details, server URL copy, insufficient role, redirect, loading. Replace "has the three blocks…" with: "Connect an app" heading present; no "Connected apps" / "Fallback credentials" heading; no Revoke / Approve / Issue button; three steps; step 3 link `Authorization` has `href="/admin/authorization"`; `fetch` not called with `/oauth/grants` or `/mcp/credentials`. |
| `apps/web/src/app/admin/components/left-menu.test.tsx` | Add: for a writer, a link "Authorization" with `href="/admin/authorization"` is shown, and "MCP connect" still links to `/admin/mcp`. |
| `apps/api/domain_auth/src/api/oauth/consent_page.rs` | Line 272 copy: "Admin › MCP connect." -> "Admin › Authorization." No logic change. |
| Docs (R6) | `docs/features/mcp.md` 28 ("revoke it again from **Authorization** (`/admin/authorization`)"), 29 ("**Connected apps** (`/admin/authorization`) …", last sentence "Fallback `mcp_` credentials sit below in a collapsed section." kept, now true of the Authorization page; add one sentence: "The MCP connect page (`/admin/mcp`) only shows the server URL and set-up steps."), 30 ("from **Authorization** (`/admin/authorization`)"); `docs/architecture/software-architecture.md` 47 ("Connected apps, managed in the admin **Authorization** page `/admin/authorization`"); `docs/features/backup-restore.md` 212 ("tại trang **Authorization** (`/admin/authorization`)"); `docs/features/mcp-security-review.md` 11 (add `apps/web/src/app/admin/authorization/`); `CHANGELOG.md` `[Unreleased]` > `### Changed`: "Admin: Connected apps, app approval and fallback MCP credentials moved from **MCP connect** to the new **Authorization** page (`/admin/authorization`)." |

Not done (YAGNI): shared hooks folder, a redirect, a menu role filter, an "all clients" admin list, any placeholder section, Postman changes (no API change).

## Diagrams

Use case (actors and goals after the change):

```mermaid
flowchart LR
  W([Writer])
  A([Administrator])
  subgraph AuthorizationPage["/admin/authorization - AdminAuthorizationPage"]
    U1[List connected apps]
    U2[Revoke / Remove connected app]
    U3[Approve / Remove approval]
    U4[Issue / list / revoke fallback credential]
  end
  subgraph McpPage["/admin/mcp - AdminMcpConnectPage"]
    U5[Copy MCP server URL, read set-up steps]
    U6[Follow link to Authorization]
  end
  W --> U1 & U2 & U4 & U5
  A --> U1 & U2 & U3 & U4 & U5
  U6 --> AuthorizationPage
```

Sequence: navigation and page load (changed flow):

```mermaid
sequenceDiagram
  actor User as Writer or Administrator
  participant Menu as LeftMenu (left-menu.tsx)
  participant Router as App.tsx routes
  participant Page as AdminAuthorizationPage
  participant Grants as useOAuthGrants
  participant Creds as useMcpCredentials
  participant API as API gateway
  User->>Menu: click "Authorization"
  Menu->>Router: navigate /admin/authorization
  Router->>Page: ProtectedRoute > AdminLayout > page
  Page->>Page: useAuth(): loading / not signed in / role check
  alt no writer or administrator role
    Page-->>User: "Insufficient current role" alert, no requests
  else allowed
    Page->>Grants: enabled = true
    Grants->>API: GET /oauth/grants
    Page->>Creds: enabled = true
    Creds->>API: GET /mcp/credentials
    API-->>Page: grants, credentials
    Page-->>User: Connected apps table, Fallback credentials (collapsed)
  end
```

Sequence: actions on the Authorization page (unchanged calls, new location):

```mermaid
sequenceDiagram
  actor User
  participant Page as AdminAuthorizationPage
  participant Grants as useOAuthGrants
  participant Creds as useMcpCredentials
  participant API as API gateway
  User->>Page: Revoke (row)
  Page-->>User: ConfirmRevoke dialog (Cancel focused)
  User->>Page: confirm Revoke
  Page->>Grants: revoke(client_id)
  Grants->>API: DELETE /oauth/grants/{client_id}
  opt administrator only
    User->>Page: Approve / Remove approval
    Page->>Grants: setVerified(client_id, flag)
    Grants->>API: PUT or DELETE /oauth/clients/{client_id}/verified
  end
  User->>Page: Issue MCP credential
  Page->>Creds: issue()
  Creds->>API: POST /mcp/credentials
  API-->>User: secret shown once
  User->>Page: Revoke credential
  Page->>Creds: revoke(id)
  Creds->>API: POST /mcp/credentials/{id}/revoke
```

Class / ER / state: none. No data model, schema or state machine changes.

## Acceptance criteria

Run web checks from `apps/web`: `pnpm test` (Vitest, jsdom, Testing Library) and `pnpm lint` (ESLint).

- **AC1 (R1):** Given a signed-in writer, when `LeftMenu` renders in a `MemoryRouter`, then a link named "Authorization" with `href="/admin/authorization"` is in the "Administration" group, and "MCP connect" still links to `/admin/mcp`. Test: `apps/web/src/app/admin/components/left-menu.test.tsx`.
- **AC2 (R1, R5):** Given `App.tsx`, when a writer opens `/admin/authorization`, then `AdminAuthorizationPage` renders inside `ProtectedRoute` and `AdminLayout` without `AdminOnlyRoute`. Check: `grep -n '/admin/authorization' apps/web/src/App.tsx` shows one route line without `AdminOnlyRoute`; manual: as a writer, the page shows the "Authorization" heading.
- **AC3 (R2):** Given a writer on `/admin/authorization` and `GET /oauth/grants` returning one grant with null dates, when the page loads, then the heading "Authorization", the section headings "Connected apps" and "Fallback credentials" are shown, the row shows "—" and "Never", and there is no "Connect an app" heading. Test: `apps/web/src/app/admin/authorization/page.test.tsx`.
- **AC4 (R2):** Given the Authorization page, then the moved Connected apps states keep working: empty list shows "No apps are connected yet."; a failing list shows the `GRANTS_LIST_FAILED` alert; Revoke opens a dialog with Cancel focused, Cancel sends no `DELETE`, confirming sends `DELETE /oauth/grants/{client_id}` and the row disappears. Test: `authorization/page.test.tsx`.
- **AC5 (R2):** Given the Authorization page, then the moved Fallback credentials behaviour keeps working: the section is collapsed; issuing shows the secret once in "MCP credential (shown once)"; rows show status badge, created and expiry dates; a failing revoke keeps the row and shows `REVOKE_FAILED`; a failing list shows `LIST_FAILED`. Test: `authorization/page.test.tsx`.
- **AC6 (R3):** Given a writer, then each row shows the approval badge and no "Approve" button. Given an administrator, when they click "Approve <name>", then `PUT /oauth/clients/{client_id}/verified` is sent and the badge becomes "verified by your admin"; when they click "Remove approval of <name>", `DELETE` is sent and the badge becomes "not verified"; a failing call shows `GRANT_VERIFY_FAILED`. Test: `authorization/page.test.tsx`.
- **AC7 (R4):** Given a writer on `/admin/mcp`, when the page loads, then "Connect an app", the server URL with "Copy MCP server URL", three steps and Technical details are shown; there is no "Connected apps" or "Fallback credentials" heading and no Revoke, Remove, Approve or "Issue MCP credential" button; `fetch` is never called with a URL containing `/oauth/grants` or `/mcp/credentials`. Test: `apps/web/src/app/admin/mcp/page.test.tsx`.
- **AC8 (R4):** Given `/admin/mcp`, then step 3 contains a link "Authorization" with `href="/admin/authorization"`, and the Technical details upgrade note links to `/admin/authorization` and no longer says "below". Test: `mcp/page.test.tsx`.
- **AC9 (R5):** Given `/admin/authorization`: with `loading = true`, "Loading authorization…" is shown; with `authenticated = false`, the user lands on `/admin/login` (test route renders "login page content"); with no roles, an alert matching /insufficient current role/i is shown and `fetch` is not called. Test: `authorization/page.test.tsx`.
- **AC10 (R6):** Command `grep -rn "admin/mcp\|MCP connect" docs/features docs/architecture apps/api/domain_auth/src` returns only lines that describe MCP set-up (the MCP connect page or its URL), none that say connected apps, approval, disconnect/revoke or fallback credentials are there. `grep -n "admin/authorization" docs/features/mcp.md docs/architecture/software-architecture.md docs/features/backup-restore.md docs/features/mcp-security-review.md CHANGELOG.md` returns at least one line per file.
- **AC11 (R6):** Given the consent page HTML from `consent_page.rs`, then it contains "Admin › Authorization" and not "Admin › MCP connect". Command: `cargo test -p domain_auth consent_page` in `apps/api` passes, and `grep -n "MCP connect" apps/api/domain_auth/src/api/oauth/consent_page.rs` returns nothing.
- **AC12 (R7):** Command: in `apps/web`, `pnpm test` exits 0 and `pnpm lint` exits 0. Every test name removed from `mcp/page.test.tsx` has a counterpart in `authorization/page.test.tsx` (reviewer compares the two `it(` lists in the diff).
- **AC13 (R3, R2, signal 3-4, manual):** Given a running stack, a writer connects an MCP client, opens Admin > Authorization, revokes the app; then `POST /mcp` with the app's token returns 401. An administrator approves the app on Authorization; the consent page then shows "verified by your admin"; after Remove approval it shows "not verified".

## Risks

- **Security, authorization boundary (critical, needs human review).** The new route must keep the writer-or-administrator gate (R5) and must not gate on role in the client only for data: the API already enforces roles (`/oauth/grants` per user; `/oauth/clients/{id}/verified` on the administrator mount; `/mcp/credentials` role check), so a UI mistake would expose buttons, not data. Moving code verbatim keeps the `isAdmin` check around Approve; AC6 and AC9 test it.
- **Secret display.** The fallback credential secret is shown once; the move must keep it in component state only (no URL, no storage). Unchanged code; AC5 covers it.
- **Compatibility, bookmarks and muscle memory.** `/admin/mcp` stays and links to the new page, so bookmarks still work; users who look for Connected apps on the MCP page find a link in step 3. No API change, so MCP clients, Postman and the API are unaffected.
- **Consent page copy (open point P1).** The intent lists the consent page as out of scope for behaviour. Leaving its sentence would send users to the wrong page to revoke access, so this spec changes that one sentence only. If the product owner wants the consent page untouched, drop the `consent_page.rs` row and AC11; the stale pointer then remains.
- **Menu visibility.** The entry is shown to every signed-in user, like "MCP connect" today; users without writer or administrator role see the role alert. Hiding it by role is a small follow-up if wanted.
- **Known limit kept (decision 1).** An administrator still sees only apps they connected themselves, so they cannot approve an app only other users have connected. Unchanged by this intent.
- **Data:** none. No migration, no stored data touched. Not regulated.

## Skills applied

- `ui-ux-design` (project skill, `.claude/skills/ui-ux-design`): screens, states and an illustrative HTML mockup.
- Supplemental project extension `.dtech-aidlc/agents/dtech-aidlc-designer.md` (followed; no conflicts with standard instructions).

## Screen designs

Illustrative mockup (not production code, sample data only): [mockups/design-preview.html](mockups/design-preview.html). It opens locally without a server. A toolbar switches role (writer / administrator), page (Authorization / MCP connect) and Connected apps state (data / empty / error / loading). Styling approximates the DaisyUI `emerald` theme used by `apps/web/src/App.css`; it does not load DaisyUI.

| Screen / interaction | Requirements | System paths |
|---|---|---|
| Left menu, "Administration" group: Users, (SEO head assets, Backup for administrators), **Authorization**, MCP connect; active item highlighted | R1 | `apps/web/src/app/admin/components/left-menu.tsx`, `menu-item.tsx` |
| Authorization page header and two cards: Connected apps table, Fallback credentials (collapsed) | R2 | `apps/web/src/app/admin/authorization/page.tsx` (new) |
| Connected apps row: badge; Approve / Remove approval for administrators only; Revoke / Remove | R2, R3 | same; `authorization/use-oauth-grants.ts` |
| Revoke confirmation dialog, Cancel focused first, Escape or Cancel closes | R2 | `ConfirmRevoke` moved into `authorization/page.tsx` |
| Connected apps empty, error and loading states | R2 | same |
| Fallback credentials: Issue, secret shown once with Copy, rows with status and Revoke | R2 | `authorization/use-mcp-credentials.ts` |
| MCP connect page after the change: server URL + Copy, three steps with link to Authorization in step 3, Technical details with link | R4 | `apps/web/src/app/admin/mcp/page.tsx` |
| Insufficient role alert, loading, login redirect | R5 | not depicted in the mockup; unchanged pattern from `mcp/page.tsx` lines 83-101 |

Intentionally nonfunctional in the mockup: no network calls; Issue shows a fake secret; Copy, Approve, Revoke only change local sample state; the menu items other than Authorization and MCP connect do nothing. Mobile: the admin layout's drawer behaviour is not reproduced; the mockup shows the menu stacked above the content below 768 px and the table scrolls horizontally. Evidence not available: no screenshots of the current running admin app were taken; the mockup is based on reading the code.
