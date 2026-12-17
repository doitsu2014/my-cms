---
name: rust-programming
description: Rust conventions for the my-cms API workspace (apps/api). Use when planning, writing, reviewing or testing Rust code in a dtech-aidlc build.
---

# Rust programming

Apply to Rust code under `apps/api` only. The toolchain is pinned in `apps/api/rust-toolchain.toml`; crates use edition 2021. Existing code in the same crate wins over this skill when they differ.

## Types and ownership
- Model domain states with enums and newtypes, not loose strings, booleans or integers, so invalid states cannot be represented.
- Borrow (`&str`, `&[T]`, `&T`) in parameters unless the function must own the value. Avoid `.clone()` just to satisfy the borrow checker; restructure first.
- Prefer iterators and `Option`/`Result` combinators when they read more clearly than loops; use a plain loop when they do not.

## Errors
- Return `Result`; never `unwrap()`, `expect()` or `panic!` on input, I/O, database or network paths. They are acceptable in tests and for invariants proven at the call site (say why in a comment).
- Define domain errors with `thiserror` (as the domain crates already do) and map them to HTTP responses in the API adapter layer, not in handlers.
- Propagate with `?`; add context where the cause would otherwise be lost.

## Async
- Never block inside async code: no `std::thread::sleep` or blocking file/network calls on the runtime; use the async equivalent or `spawn_blocking`.
- Do not hold a lock guard across `.await`.
- Build shared state (clients, caches, pools) once and pass it in; do not create it per request.

## Visibility and modules
- Keep items private by default; make them `pub(crate)` before `pub`. Expose a crate's public surface deliberately (for example `domain_posts::commands`).
- Follow the existing module layout of the crate you are changing.

## Safety
- No `unsafe` without an explicit spec requirement and a `// SAFETY:` comment.
- Never log secrets, tokens or personal data.

## Checks
From `apps/api`, before reporting a step done, run what covers it and read the output:
- `cargo fmt --check`
- `cargo clippy -p <crate> --all-targets` (fix new warnings you introduced)
- `cargo test -p <crate>` (narrowest scope that covers the step)
