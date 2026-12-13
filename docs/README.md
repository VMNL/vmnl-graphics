# VMNL Graphics Technical Documentation

This directory is the canonical technical documentation for VMNL Graphics `0.1.0`.

Local `README.md` files are only navigation aids for their directory. Public API contracts belong in Rustdoc. Behavior must be covered by tests.

## Index

- [API](API.md): portal to the exhaustive client-facing API book.
- [Architecture](architecture.md): project direction, control model, domain scope, boundaries, and
  current workspace layout.
- [Build](build.md): toolchain, system dependencies, shaderc/Vulkan discovery, Justfile usage.
- [Coding Instructions](INSTRUCTIONS.md): project coding and documentation standards.
- [Contributing](../CONTRIBUTING.md): contribution workflow and commit convention.
- [Conventions](conventions.md): entry point for Rust, documentation, API and commit rules.
- [Decisions](decisions/README.md): numbered architecture records with context, alternatives,
  rationale, implementation evidence and accepted consequences.
- [Deployment](deployment.md): compatibility, milestones, distribution, manual releases, and
  publication status and prerequisites.
- [Examples](examples.md): visual example rules and command conventions.
- [Function Documentation](function_documentation.md): comment formats for public APIs, backend
  code, tests, examples, and tooling.
- [Getting Started](getting_started.md): clone, build, test, and run the first visual example.
- [Platform Support](platform_support.md): validated platforms and local environment scope.
- [Quality](quality.md): configured quality tools, CI jobs, evidence and remaining limits.
- [References](references.md): external technical sources linked to their uses in graphics.
- [Rust Instructions](RUST.md): rust coding guidelines.
- [Testing](testing.md): unit, API, smoke, platform, GPU, and doctest conventions.
- [Troubleshooting](troubleshooting.md): shaderc, Vulkan, GLFW, and display diagnostics.

## Documentation Rules

- `docs/*.md`: stable technical concepts, procedures, and invariants.
- `*/README.md`: short local orientation only.
- Rustdoc: public types, functions, and API-level contracts.
- Tests: executable behavior, not narrative documentation.
- Examples: user-facing visual programs that open a window.
