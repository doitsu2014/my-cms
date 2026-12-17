---
name: react-typescript
description: React 19 + TypeScript conventions for the my-cms frontends (apps/web admin, apps/ducth-dev-website public site, packages/editor-prose). Use when planning, writing, reviewing or testing frontend code in a dtech-aidlc build.
---

# React + TypeScript

Applies to `apps/web` (admin), `apps/ducth-dev-website` (public site) and `packages/editor-prose` (shared article rendering). The stack is React 19, TypeScript 6, Rsbuild, Apollo Client 4 (GraphQL), React Router 7, Vitest and Testing Library, managed with pnpm. Each app is built, linted and tested on its own. Existing code and the app's `README.md` win over this skill when they differ.

## TypeScript
- Strict typing: no `any`, no non-null `!` and no `as` casts to silence the compiler. Narrow with type guards or validate with zod instead.
- Type props with an exported `interface`/`type` next to the component. Use `import type` for type-only imports.
- Type GraphQL results at the call site (`client.query<ResultType>`); do not let `data` flow through untyped.

## Components
- Function components and hooks only. One component per file, named after what it renders.
- Keep components presentational where possible; move data fetching and mutations into hooks or the infrastructure layer.
- Derive values during render instead of copying them into state. Use `useEffect` only to sync with something outside React (DOM, subscriptions, timers), and clean it up.
- Follow `eslint-plugin-react-hooks`: no conditional hooks, complete dependency arrays. Do not disable the rule to silence a warning.
- Stable, meaningful `key`s from data ids, never the array index for lists that change.
- Admin modals use `ModalDialog` (`apps/web/src/app/admin/components/modal-dialog.tsx`) as described in `apps/web/README.md`: mount it only while open, and use `data-autofocus`, not `autoFocus`.

## Data (GraphQL)
- Queries live under the app's `infrastructure/graphql` (`graphQL` in the admin) folder; components do not build query strings inline.
- Handle loading, error and empty states for every request. Surface errors to the user (admin: `sonner` toast) instead of only logging them.
- The public site uses only the public GraphQL API; never ship admin tokens, service-role keys or other secrets in frontend code or `config` files.

## Forms (admin)
- Use `react-hook-form` with a zod schema from `src/schemas/` via `@hookform/resolvers`. Validate at the form; the API still validates on its own.
- Disable submit and block modal dismissal while a request is in flight.

## Text and i18n
- Public site: user-visible text goes through `react-i18next` with keys in `src/i18n/locales`; add every new key to every locale.
- Follow each app's metadata policy (the admin stays `noindex, nofollow`; see `apps/web/README.md`).

## Tests
- Vitest + Testing Library. Query by role and accessible name (`getByRole('button', { name: … })`), not by class or test id unless nothing else works.
- Drive interactions with `@testing-library/user-event`; assert what the user sees, not component internals.
- Mock the network boundary (GraphQL client or `fetch`), not React components.
- Place tests next to the code (`*.test.ts(x)`) or in the existing `__tests__` folder of that area.

## Checks
From the app or package directory, run what covers the step and read the output (the same commands CI runs):
- `pnpm lint`
- `pnpm typecheck`
- `pnpm test` (or `pnpm vitest run <path>` for the narrowest scope)
- `pnpm build` when the change touches config, routing or entry points
