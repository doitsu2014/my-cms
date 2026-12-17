---
name: clean-code
description: Clean Code practices for readable, small, well-tested changes. Use when writing or reviewing code and tests in a dtech-aidlc build, in any language.
---

# Clean Code

Apply to the code a change touches. Do not rewrite untouched code to meet these rules; record the debt for human review instead.

## Names
- Names say what a thing is or does in domain terms. No abbreviations, no `data`, `info`, `helper` or `manager` without a qualifier.
- Booleans read as questions (`is_published`, `has_translation`). Functions are verbs.
- Use the same word for the same concept across the codebase.

## Functions
- One function, one job, one level of abstraction. If you need "and" to describe it, split it.
- Keep functions short enough to read without scrolling. Prefer early returns to deep nesting.
- Few parameters; group related ones into a type when there are more than about three.
- No hidden side effects: a function named like a query does not mutate state.

## Duplication and simplicity
- Reuse what already exists in the codebase before writing something new.
- Remove duplication when the copies represent the same rule; leave it when they only look alike.
- Write the simplest code that meets the spec. No speculative options, flags or abstractions.
- Delete dead code and commented-out code you touch; do not leave TODOs without context.

## Comments
- Code explains *what*; comments explain *why* (a constraint, a trade-off, a non-obvious invariant).
- Keep comments true: update or remove them when the code changes.

## Errors
- Handle errors where you can act on them; otherwise propagate them with context.
- Never swallow an error silently.

## Tests
- Each test checks one behavior and its name states it (`rejects_empty_title`, not `test1`).
- Arrange, act, assert, with no logic in the test body.
- Tests are deterministic: no real time, network or order dependence.
- Cover the risky path and the edge cases named in the spec, not every line.
