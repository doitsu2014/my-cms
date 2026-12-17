Before planning or implementing, load the project skills that match the code the plan touches, and apply them where they do not conflict with mandatory standard instructions.

- Always: `clean-architecture` and `clean-code`.
- Rust code (`apps/api`): `rust-programming`.
- Frontend code (`apps/web`, `apps/ducth-dev-website`, `packages/editor-prose`): `react-typescript`, plus `tailwind-daisyui` when markup, styles or UI interactions change.

What each skill covers:
- `rust-programming`: Rust idioms, error handling, async and checks for the API workspace. Do not apply Rust idioms to non-Rust code.
- `clean-architecture`: keep dependencies pointing inward, keep domain logic free of framework, transport and persistence details, and place new code in the layer the existing structure already uses, in both backend and frontend.
- `clean-code`: use clear names, small focused functions, no duplication, and tests that state intent.
- `react-typescript`: React 19, TypeScript, GraphQL data access, forms, i18n, Vitest tests and pnpm checks.
- `tailwind-daisyui`: daisyUI components, theme colors, responsive layout and accessibility.

In pass 1, name in `plan.md` which skills and principles shape each step. Do this within the standard template headings; do not add new ones.
In pass 2, apply them only to the code the plan touches. Do not refactor beyond the approved spec in the name of these principles; report the debt instead.
If a principle conflicts with the spec, `CLAUDE.md`, an app's `README.md`, existing repository conventions, or the standard builder rules, do not resolve it yourself. Record it in `plan.md` or report it for human review.
