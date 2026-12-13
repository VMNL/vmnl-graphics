# Build

VMNL Graphics is a Cargo workspace. It has no project-level CMake options or presets; CMake is
used while compiling native dependencies such as bundled GLFW and, when needed, shaderc.
Run the commands below from the repository root. For failures, start with the
[diagnostic table](#build-and-runtime-failures) and the detailed [Troubleshooting](troubleshooting.md) guide.

## Requirements

- Rust stable matching `workspace.package.rust-version`.
- Cargo.
- Just.
- C and C++ toolchains.
- CMake, Git, Python 3.
- `pkg-config`.
- Vulkan loader and headers.
- X11 and Wayland development headers used to build the bundled GLFW C sources.
- shaderc.

Install Just on the development machine and verify it with `just --version`. The Justfile runs
Cargo directly; system dependencies remain a prerequisite.

## Common Commands

```bash
just --list
just build
just build raw_triangle
just build-workspace
just hooks-install
just run
just run d2_rectangle
just test
just validate
```

`just build` and `just run` default to `d2_rectangle`. `just build-workspace` compiles every
workspace target. `just validate` runs the required non-GPU build, check, Rustdoc, and headless
test sequence.

## Recipes

```text
just example-new d2 outline_demo  scaffold and register a runnable example
just example-check            check the workspace and example catalogue
just test                  unit + API + smoke tests
just test-unit             unit tests
just test-api              API tests
just test-smoke            smoke tests
just test-consumer         standalone and renamed client dependencies
just test-platform         portable error conversion + GLFW Null backend
just test-platform-compile compile every platform probe without running it
just test-platform-null    isolated GLFW Null-backend probe
just test-platform-wayland Wayland contract; caller supplies nested Weston + X11 parent
just test-platform-x11     X11 contract; caller supplies X server/window manager
just input-test <backend>  native input contract; requires an explicit backend and active desktop
just input-test-vmnl <backend> public VMNL/Vulkan input scenario on its supported backend
just joystick-test <backend> <mode> opt-in Linux virtual joystick; runtime or window mode
just joystick-physical-test <backend> <profile> <mode> guided native physical-controller protocol
just test-gpu-compile      compile GPU tests without running them
just test-gpu              GPU/display tests
just doctest               Rustdoc examples
just test-comment          Rustdoc comment structure with Python 3
just check                 formatting and strict Clippy checks
just check-fmt             formatting check only
just check-clippy          strict workspace Clippy check only
just lint                  mutating format/fix pass
just docs                  Rustdoc build with warnings denied
just docs-api-check        non-mutating API book, inventory, snippet, and link checks
just docs-api-tools        install pinned API documentation tools under target/
just docs-api-update       regenerate reviewed API snapshot and indexes (mutating)
just hooks-install         enable repository-owned Git hooks for this clone
just bootstrap             install Linux system dependencies
```

`just lint` applies formatting and automatic fixes across the workspace. Inspect the worktree
first and use it only when those modifications are intended.

`just hooks-install` sets this clone's `core.hooksPath` to `.githooks`. The `commit-msg` hook
validates the subject, allowed type, optional scope, line lengths, and body separation before Git
creates a commit. It does not modify commit messages.

Use `just input-test x11|wayland|win32|cocoa` to run one native input contract. The selected
backend must match the host; display and permission prerequisites are checked before input is
injected. See [Testing](testing.md#native-input-contract) for backend-specific setup.

`just joystick-test x11|wayland runtime|window` requires pre-existing uinput write access and
read access to the newly created event node. The runtime client creates neither a window nor
Vulkan resources; the window client requires Vulkan/display support. Commands never change host
permissions. See [virtual joystick tests](testing.md#virtual-joystickgamepad-scenarios-issue-94)
for qualification scope, reports and the initialization profiles.

`just joystick-physical-test x11|wayland|win32|cocoa controller.json runtime|window` uses an explicit
expectation profile and an interactive operator on the matching native host, without uinput or
host permission changes. Windows/macOS execution and physical hardware remain unqualified.
See the [physical protocol](testing.md#physical-joystick-operator-protocol).

## Cargo build options

The root [`Cargo.toml`](../Cargo.toml), member manifests and [`Justfile`](../Justfile) define
the build configuration. Neither core crate currently declares a `[features]` table; there is
no graphics feature switch corresponding to the networking repository's CMake options.

| Option | Use | Example |
| --- | --- | --- |
| `-p <package>` | Select a crate or example; plain Cargo defaults to `vmnl_graphics` | `cargo build -p vmnl_graphics` |
| `--workspace --all-targets` | Compile all workspace targets, including tests and examples | `cargo build --workspace --all-targets` |
| `--release` | Use the release profile | `cargo build -p vmnl_graphics --release` |
| `--locked` | Refuse dependency resolution that would change the lockfile; used in CI | `cargo build -p vmnl_graphics --locked` |
| `--offline` | Resolve from locally available dependencies without network access; fails when missing | `cargo build -p vmnl_graphics --locked --offline` |
| `--target <triple>` | Select a Rust target; native dependencies still require a suitable cross toolchain | `cargo build -p vmnl_graphics --target x86_64-unknown-linux-gnu` |
| `--no-run` with `cargo test` | Compile test executables without starting native tests | `cargo test -p vmnl-gpu-tests --no-run` |

The development profile sets `opt-level = 3`. Release uses thin LTO and one codegen unit.
Optimization does not turn a development build into a release profile. Cargo normally writes
artifacts under `target/`; `CARGO_TARGET_DIR` can select a different directory. Custom targets
and profiles are configuration possibilities, not claims of platform qualification.

### Environment controls

| Variable | Effect and scope |
| --- | --- |
| `CARGO_TARGET_DIR` | Cargo artifact directory |
| `CARGO_BUILD_JOBS` | Limit parallel build jobs when native/Rust compilation exceeds available memory |
| `RUSTDOCFLAGS` | Rustdoc flags; `just docs` sets `-D warnings` |
| `PKG_CONFIG_PATH` | Additional native package metadata locations for `pkg-config` |
| `SHADERC_LIB_DIR` | Explicit shaderc library search directory; see [shaderc documentation](https://docs.rs/shaderc/0.10.1/shaderc/) |
| `DISPLAY` | X11 display used by native platform/window runs |
| `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR` | Wayland display socket and runtime directory |
| `VK_DRIVER_FILES` | Explicit Vulkan driver manifest selection; Linux joystick CI selects lavapipe this way |
| `VMNL_GPU_TEST_TIMEOUT` | Positive finite timeout in seconds for GPU discovery/cases; default 120 |
| `NO_COLOR` | Disable colored test summaries, for example `NO_COLOR=1 just test-api` |

These are build/runtime environment settings, not public VMNL API policies. Dedicated input
report variables and native setup are described in [Testing](testing.md).

## Test Summaries

Cargo test recipes stream Cargo output then print a final suite summary. Interactive terminals
use color, which `NO_COLOR=1 just test-api` disables. The summary distinguishes executed tests
from `just test-gpu-compile`, which reports compiled executables only. `just test-comment`
reports comment errors with the source file and line.

`just test` and `just validate` finish with a detailed recap of each executed suite or step,
followed by their aggregate. `just validate` remains a local non-GPU validation, not CI parity.

## Dependency Bootstrap

`just bootstrap` installs the system packages required for VMNL builds on supported Linux
distributions. It invokes the dedicated `./deps` script.

It requires `/etc/os-release` and invokes the appropriate package manager for the detected distro family.

## shaderc Discovery

### Debug Protocol

Hypothesis: shaderc is not discoverable.

Verification:

```bash
pkg-config --exists shaderc
pkg-config --modversion shaderc
pkg-config --variable=libdir shaderc
```

Instrumentation:

```bash
just build d2_rectangle
```

Decision:

- If `pkg-config` finds shaderc, retry the smallest failing Just recipe.
- If `pkg-config` does not find shaderc, run `just bootstrap` or install the system shaderc development package.
- If Vulkan fails at runtime, inspect loader/driver state separately from shaderc.

## API Documentation Tooling

The public API book uses these exact tools:

- `just 1.57.0` for workflow orchestration;
- precompiled `mdbook 0.5.4` (keeps VMNL source validation on Rust 1.95);
- `cargo-public-api 0.52.0` plus `nightly-2026-03-12`;
- `lychee 0.24.2`.

Install the nightly with `rustup toolchain install nightly-2026-03-12 --profile minimal`.
Run `./tools/api_docs_tools.sh` when Just is unavailable, or `just docs-api-tools` otherwise.
The script installs the pinned tools under `target/api-tools`; precompiled archives are SHA-256
verified. `docs-api-check`, `docs-api-update`, and `validate` invoke the recipe automatically.
Existing exact versions in `PATH` are reused. The check runs lychee offline with fragment
validation: it checks local paths/anchors without making network requests. Public surface
extraction omits blanket implementations only.

The earlier `nightly-2025-08-02` candidate emits rustdoc JSON format 55 without
`external_crates.*.path`; the currently published `cargo-public-api 0.52.0` parser expects that
field and fails before producing an inventory. The pinned 2026-03-12 nightly emits the compatible
format 57 while stable VMNL compilation remains on Rust 1.95.

`just docs-api-check` does not change tracked files, but may populate `target/api-tools`.
Snippet libraries are staged under `target/api-book-libs` with only the current
`libvmnl_graphics.rlib`. This staging operation replaces its own symlinks and preserves Cargo's
artifacts under `target/debug`, including older builds.
`just docs-api-update` rewrites only
`public_api_snapshot.md`, `public_symbol_index.md`, `method_index.md`,
`glfw_platform_inventory.md`, and `platform_compatibility.md`; review their diff.
See the [API change protocol](api/maintenance/api_change_protocol.md).

## GLFW platform prerequisites

Platform recipes never install system packages. `test-platform-null` requires no display server.
`test-platform-wayland` requires an already running Wayland compositor and a matching
`WAYLAND_DISPLAY`; CI uses Weston with Pixman, nested under Xvfb with Openbox. Xvfb's X11 input
seat satisfies the `wl_seat` requirement in GLFW 3.4.
`test-platform-x11` requires `DISPLAY` and
an EWMH-capable window manager; CI uses Xvfb with Openbox. These probes do not initialize Vulkan.

VMNL enables `glfw/src-build` so Linux does not silently substitute an arbitrary system GLFW 3.4
library for the audited bundled GLFW C 3.4.0 sources. CMake and the X11/Wayland development headers
therefore remain build prerequisites; installing `libglfw3-dev` does not change the selected C
implementation.

When adding or changing a GLFW call, follow the
[GLFW portability protocol](api/maintenance/glfw_portability_protocol.md) before running
`docs-api-update` and `docs-api-check`.

## Build and runtime failures

Keep the failing command, toolchain version, host/backend and first error. Retry the smallest
command for the affected layer; a successful compile does not establish native rendering.

| Symptom | First check or action | Detailed procedure |
| --- | --- | --- |
| `rustc` is too old | Compare `rustc --version` with `workspace.package.rust-version` | [Requirements](#requirements) |
| Native GLFW CMake/header error | Check C/C++ compiler, CMake and X11/Wayland development prerequisites | [GLFW prerequisites](#glfw-platform-prerequisites) |
| shaderc discovery or linker failure | Run the three `pkg-config` checks before changing compiler settings | [shaderc discovery](#shaderc-discovery) |
| shaderc compiler-cache mismatch | Verify discovery, then inspect the dependency-specific cache recovery procedure | [Cache mismatch](troubleshooting.md#shaderc-cmake-compiler-cache-mismatch) |
| Compilation is killed under memory pressure | Retry the same build with `CARGO_BUILD_JOBS=1`; retain the original diagnostic | [Cargo options](#cargo-build-options) |
| Loader or device initialization error | Run `vulkaninfo` in the same environment | [Vulkan diagnostics](troubleshooting.md#vulkan-loader-or-driver-failure) |
| GLFW initialization/window failure | Separate `just test`, `just test-gpu-compile` and native execution | [Display diagnostics](troubleshooting.md#glfw-or-display-failure) |
| X11 surface creation failure after initialization | Compare instance extensions with the native surface handle | [Surface mismatch](troubleshooting.md#x11-vulkan-surface-extension-mismatch) |
| Missing or wrong API documentation tool | Check pinned versions and installer behavior before installing tools | [Documentation tooling](#api-documentation-tooling) |

`just bootstrap` changes installed system packages; `just lint` changes source files;
`docs-api-update` rewrites generated documentation. None is a general-purpose response to an
unidentified build failure. Avoid deleting the entire `target/` directory to diagnose a single
native dependency cache.
