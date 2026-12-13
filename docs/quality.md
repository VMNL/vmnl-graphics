# Quality

The repository checks formatting, static analysis, public documentation, headless behavior and
selected native platform scenarios in [`.github/workflows/ci.yml`](../.github/workflows/ci.yml).
This document describes the configured checks, not the result of a particular CI run or the
remote branch-protection settings. Recorded native results belong in [Testing](testing.md) and
[Platform Support](platform_support.md).

## Tools

| Tool or check | Role | Local entry point |
| --- | --- | --- |
| Rustfmt | Consistent Rust formatting | `just check-fmt` |
| Clippy | Workspace-wide static analysis, including all targets and features, with warnings denied | `just check-clippy` |
| Comment checker | Required Rustdoc/comment structure | `just test-comment` |
| Example catalogue checker | Agreement between examples, workspace members and catalogue | `just example-check` |
| Cargo tests | Unit, public API, smoke and platform contracts | See [Testing](testing.md) |
| Standalone consumer checker | Direct and renamed `vmnl_graphics` dependencies outside the workspace | `just test-consumer` |
| Rustdoc | Documentation build with warnings denied | `just docs` |
| API book checks | Public surface snapshot, symbol/method coverage, snippets, generated inventories and local links | `just docs-api-check` |

The workspace lint configuration lives in [`Cargo.toml`](../Cargo.toml). It enables Clippy's
`all`, `pedantic` and `cargo` groups, warns on unchecked conversions, `unwrap`, `expect`, panic
and unfinished code, and denies undocumented unsafe blocks, missing safety documentation and
`dbg!`. Multiple dependency versions are allowed by the workspace lint configuration.
Item-level allowances must be assessed with the surrounding contract; enabling a lint does not
prove the absence of every defect it targets.

## Workflow

`CI` runs on pull requests, pushes to `main` and manual dispatch. A newer run cancels an older
run in the same workflow/ref group. Actions are pinned to commit hashes. Cargo commands in the
workflow use `--locked`; `CARGO_INCREMENTAL=0` avoids producing unused incremental artifacts on
fresh hosted workspaces.

| Job | Environment | Checks |
| --- | --- | --- |
| Quality | Ubuntu 24.04, Rust 1.95.0 | Rustfmt, comment structure, example catalogue and strict Clippy |
| Validation | Ubuntu 24.04, macOS 15 and Windows 2022; Rust 1.95.0 and stable on each | Workspace build, unit/API/smoke tests, standalone consumers and portable platform tests |
| Documentation | Ubuntu 24.04, after validation | Rustdoc, doctests and complete API book checks with pinned documentation tools |

Linux validation also runs blocking X11 and nested Weston/Wayland backend probes and four
virtual-joystick backend/mode scenarios. Joystick window mode explicitly selects lavapipe
software Vulkan. These targeted scenarios do not execute the general GPU/rendering suite.
Windows and macOS native backend probes have `continue-on-error: true` and remain experimental;
their failure does not fail that step's job. Platform JSON records, Linux display diagnostics
and joystick evidence are uploaded as artifacts. See [Testing](testing.md) for qualification
thresholds and the scope of each recorded result.

The API documentation check also runs Python tooling regressions, mdBook snippet tests and
builds, the GLFW portability inventory check, and lychee with offline fragment validation.
Offline link checking does not establish external URL availability.

## Local contribution checks

The applicable commands and their required order are defined once in
[Before Submission](../CONTRIBUTING.md#before-submission). `just validate` is the local non-GPU
sequence; native CI fixtures have additional prerequisites. `just lint` changes files and is
not the validation command.

Commit subjects and bodies follow [Conventions](conventions.md). `just hooks-install` enables
the repository's local `commit-msg` hook for that clone. The CI YAML does not contain a separate
commit-message job; remote ruleset enforcement is described in [Coding Instructions](INSTRUCTIONS.md#commit-messages).

## Limits and remaining work

- No line/branch coverage threshold, mutation-testing job, sanitizer job or benchmark gate is
  configured in this workflow. The networking repository's guarantees must not be inferred here.
- The general Vulkan/display tests require an explicit local run. Compilation alone does not
  validate rendered output, native lifetime behavior or hardware-driver compatibility.
- Windows/macOS native input probes and physical-controller qualification retain the limits
  recorded in [Platform Support](platform_support.md).
- Automatic GPU identity, queue and allocator selection, and backend-coupled raw traits remain
  gaps against the stable architecture target; see [Architecture](architecture.md#stable-contract-requirements).
- This repository has no automatic release/publication job. Manual publication prerequisites,
  dependency ordering and blockers are owned by [Deployment](deployment.md).

No numerical performance, coverage or defect-reduction baseline is asserted without a measured
workload and a revision-specific report.
