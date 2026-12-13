# Conventions

This page is the entry point for the graphics repository's conventions. The detailed rules
remain in [Coding Instructions](INSTRUCTIONS.md), [Rust Guidelines](RUST.md) and
[Function Documentation](function_documentation.md).

## Rust code

- Use `snake_case` for crates, modules, functions, variables and fields; `PascalCase` for types
  and traits; `SCREAMING_SNAKE_CASE` for constants and statics.
- Boolean names use `is_`, `has_`, `can_` or `should_`; conversions follow Rust's `from_*`,
  `to_*`, `as_*` and `into_*` conventions.
- Prefer domain names, types and structured `Result` errors. Library `unwrap`/`expect` requires
  a documented invariant that makes failure impossible.
- Maintained Rust files under `crates/`, `examples/` and `tests/` start with the SPDX copyright
  and MIT license identifiers, followed by their module documentation. Generated and third-party
  files are not manually rewritten to add headers.
- Every unsafe block carries a `// SAFETY:` explanation of its verifiable invariant.
- Rustfmt determines formatting. Strict Clippy and the workspace lints provide automatic
  checks; see [Quality](quality.md).

## Architecture and API

Use the [architecture control model](architecture.md#explicit-client-control): defaults are
inspectable and replaceable, exact requests succeed as requested or return structured errors,
and fallback belongs to an explicit policy. Keep backend details private and lower-level VMNL
pipeline/geometry control in `raw`.

Document ownership, thread affinity, units, coordinates, valid ranges, defaults, errors,
allocation, uploads, waits and synchronization where the caller encounters them. Performance
guarantees require measurement. Other VMNL domains remain separate dependencies and repositories.

## Documentation and tests

Stable architecture and procedures live in `docs/`; public item contracts live in Rustdoc;
local README files provide navigation. Follow the category-specific comment formats in
[Function Documentation](function_documentation.md). API changes also follow the
[API change protocol](api/maintenance/api_change_protocol.md).

Choose the smallest deterministic test for a contract. Keep headless API tests, startup smoke
tests, GLFW-only platform probes and Vulkan/display tests separate as specified in
[Testing](testing.md). Visual examples demonstrate public workflows under `examples/` and follow
[Examples](examples.md).

Record one architecture decision per numbered file in [decisions/](decisions/README.md), using
the context, alternatives, choice, reason and consequences format used by `vmnl-net`. Distinguish
retrospective documentation from a dated historical decision and distinguish planned contracts
from implementation.

## Commits and review

Commit messages use `<type>[optional scope][!]: <description>`, with an imperative lowercase
description, no trailing period and a subject of at most 72 characters. Body lines are at most
80 characters, separated from the subject by a blank line. Allowed types and hook setup are
listed in [Coding Instructions](INSTRUCTIONS.md#commit-messages).

Run applicable checks in the order defined in
[Contributing](../CONTRIBUTING.md#before-submission). PR descriptions and human graphical
evidence follow that same document. Release notes and manual distribution follow
[Deployment](deployment.md).
