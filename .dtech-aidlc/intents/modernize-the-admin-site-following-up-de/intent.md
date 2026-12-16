# Intent: Modernize four admin features to the redesign mockups

## Problem

Four Administration pages in `apps/web` are harder to use than they need to be. The before/after rationale in `design/pages/admin-redesign/index.html` names the pain points (current production is mocked in `design/pages/admin/`):

- **Users** (`/admin/users`): editing leaves the list for a separate page, so admins lose their place and filters; own-account ban/delete are "silently disabled" with no reason shown.
- **Backup** (`/admin/backup`): state is a "single banner"; "the routine task ... shares a scroll with the destructive one" (backup and restore on one page); job details sit in a panel under the table.
- **Authorization** (`/admin/authorization`): Approve and Revoke are not visually separated; fallback credentials have the same weight as the main path; the one-time credential reveal has no explicit "I've copied it" step.
- **MCP connect** (`/admin/mcp`): the server URL, "the one thing every user needs", is not prominent; setup involves "guesswork" per client.

Proposed by requester (binding decisions, already made):

1. Implement only these four pages, following `design/pages/admin-redesign/` (`backup.html`, `users.html`, `authorization.html`, `mcp-connect.html`, `_layout.js` for the refined shared shell, `index.html` for rationale).
2. Visual and UX change only: same features, data, states and safety rules as production; no new backend capabilities. All guards stay: restore needs a passed preflight plus the typed target id; production restore disabled; cannot delete or ban own account; credentials shown once; admin-only routes.
   - "Admin-only routes" here means **keep the current route and role guards exactly as they are**; Design must not tighten or loosen access. Today (`apps/web/src/App.tsx`): Users and Backup are behind `AdminOnlyRoute`; Authorization and MCP connect are open to Writer or Administrator (role check inside each page), with approving / removing approval of an OAuth client shown to Administrators only.
3. Stack stays DaisyUI 5 + Tailwind 4, `emerald` / `dark` themes, Roboto (`design/DESIGN.md` §2).
4. Users: the detail drawer becomes the main edit UI. `/admin/users/create` and `/admin/users/edit/:id` stay as redirects that open `/admin/users` with the drawer (new-user form, or the given user), so bookmarks still work.
5. Known mockup issues not to copy:
   - Users mockup count text ("Showing 12 of 12" against 10 rows, page 1 of 2): the real count must match the rows shown.
   - Backup mockup "Mockup only" preview-state control strip: not part of the product.
   - MCP connect client snippet menu paths are illustrative: verify each against the client's real UI, or keep the wording generic.

No user tickets, metrics or usage data were found for this intent; the only evidence is the design rationale above.

## Who

- **Administrators**: use all four pages. Users and Backup are admin-only (`AdminOnlyRoute` in `apps/web/src/App.tsx`).
- **Writers**: use Authorization and MCP connect, which allow Writer or Administrator (`authorization/page.tsx`, `mcp/page.tsx`). They do not see the admin-only approve control on Authorization and cannot open Users or Backup.

## Outcome

Administrators can manage users and run and restore backups, and Writers and Administrators can review connected apps and credentials and connect an MCP client, on pages that match the redesign, with every production capability and safety guard intact and nothing new to learn on the backend side.

## Signals of success

- Each of the four routes matches its mockup's structure (sections, tabs, drawers, stepper, filter chips, hero card) when compared side by side with `design/pages/admin-redesign/*.html`, on both `emerald` and `dark` themes.
- Guards are still enforced, each covered by a passing test:
  - Restore cannot start without a passed preflight and the exact target id typed; changing the target resets both.
  - Production restore is disabled.
  - Ban and delete on the signed-in admin's own row are locked, with the reason visible.
  - An MCP credential value is shown once and is gone after dismissal.
  - Revoking an app requires a confirm dialog.
  - Existing route and role guards are unchanged: Users and Backup stay admin-only; Authorization and MCP connect stay Writer-or-Administrator; admin-only parts inside them (approving / removing approval of an OAuth client) stay admin-only.
- Opening `/admin/users/create` lands on `/admin/users` with the new-user drawer open; opening `/admin/users/edit/<id>` lands on `/admin/users` with that user's drawer open.
- Every action available on the four production pages today is still reachable (checked against the `design/pages/admin/` mockups and the current pages).
- None of the three known mockup issues appears in the app: users count matches visible rows and page; no "Mockup only" strip on Backup; MCP snippets are verified or generic.
- In `apps/web`: `pnpm test` (vitest) passes, `pnpm lint` passes, and the TypeScript build (`pnpm build`) has no type errors.
- No changes to backend services, API contracts or database schema in the diff.
- Admin pages outside the four render and behave as before.

## Out of scope

- Carrying the redesign patterns to the remaining admin pages (dashboard, blogs, categories, media, SEO head assets, login): follow-up intent.
- Any new backend capability, new data, new states, or change to a safety rule.
- Changing the stack, themes or typeface (`design/DESIGN.md` §2).
- Fixing or updating the mockups themselves.
- The public site (`design/DESIGN.md` part B).

Open questions for Design (not answered here):

- `_layout.js` refines the shared admin shell, which the unchanged admin pages also use. Does the refined shell apply to all admin pages, or only to the four?
- How is the drawer state addressed in the URL on `/admin/users` (needed for the redirects)? Not specified in the mockups.
