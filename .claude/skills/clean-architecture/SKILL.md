---
name: clean-architecture
description: Clean Architecture boundaries for my-cms, mapped to its existing domain crates and layers. Use when deciding where new code belongs or how domains depend on each other in a dtech-aidlc build.
---

# Clean Architecture

The source of truth is `docs/architecture/software-architecture.md`. This skill summarizes it as rules for the builder. If the two disagree, follow the document and report the gap.

## Dependency rule
Dependencies point inward. Inner layers do not know about outer ones.

In the API domain crates (for example `domain_posts`) the flow is:

```text
api/ (Axum adapter) → handlers/ (commands/queries) → domain/ (rules, support) → entities/ or external integration
```

- `api/`: extract request data and state, call a handler, return the project response envelope. No business rules or database queries here.
- `handlers/`: use-case logic, validation, transactions and orchestration.
- `domain/`: business rules and domain types, independent of Axum and HTTP.
- `entities/` and `migrations/`: persistence, owned by the domain that owns the data.

## Domain boundaries
- Each domain crate owns its routes, state, schema, migrations and validation. A shared database pool does not mean shared tables.
- The gateway only composes domains through their `DomainService` and the manifest. It does not import their handlers or entities.
- Cross-domain calls go through a designed public surface (for example `domain_mcp` → `domain_posts::commands`), never into another domain's internals.
- A cross-domain transaction or new dependency between domains needs an explicit design in the spec first. If it is missing, stop and report it.

## Placing new code
- Put new code in the layer and crate where similar code already lives.
- Add a trait or abstraction only when there are two real implementations or a test needs the seam. Do not add layers "for later".
- Keep framework, HTTP and SQL types out of domain logic when the existing code already does; do not restructure code the spec does not touch.

## Testing by layer
- Test business rules at the handler or domain level, without HTTP when possible.
- Test adapters (routes, status codes, response envelope) with the existing test helpers (`test_helpers`).

## Frontend layering
The frontends (`apps/web`, `apps/ducth-dev-website`) follow the same inward direction:

```text
app/ or pages/ (routes, screens) → components/ (UI) → domains/ + schemas/ (types, validation, rules) ← infrastructure/ (GraphQL client, queries, data access)
```

- Screens compose components and call infrastructure through hooks or data-access functions (for example `apps/web/src/infrastructure/das/`). Components do not build GraphQL queries themselves.
- `domains/` and `schemas/` hold plain TypeScript types, zod schemas and pure functions. No React, Apollo or `fetch` there.
- The two apps do not import from each other. Shared code goes in `packages/` (as `editor-prose` already does) only when both apps really need it.
