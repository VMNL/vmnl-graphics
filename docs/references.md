# References

Technical references for the graphics implementation and its documentation. These entries link
external material to concrete repository uses; they do not reconstruct a research log or assert
when contributors read a source. Dependency versions are defined by the manifests and lockfile.

## Vulkan synchronization and presentation

- Source: Khronos Group, [Vulkan specification — Synchronization and Cache Control](https://docs.vulkan.org/spec/latest/chapters/synchronization.html).

Execution and memory dependencies, fences and semaphores provide the reference for GPU resource
lifetime and submission. The renderer's synchronization code lives in
[`window/render`](../crates/vmnl_graphics/src/window/render/mod.rs). See decisions
[0002](decisions/0002-vulkan-backend.md) and [0009](decisions/0009-texture-lifecycle.md).

## Vulkano

- Sources: [Vulkano](https://vulkano.rs/), already cited by context initialization and allocator
  Rustdoc; [Vulkano source](https://github.com/vulkano-rs/vulkano).

The Rust Vulkan abstraction used for instances, devices, buffers, pipelines and synchronization.
VMNL's manifest selects the `vmnl_vulkano` package under the local dependency name `vulkano`;
the upstream website is conceptual documentation, not proof that the fork has identical behavior.
The exact fork and backports are recorded in [Deployment](deployment.md#publication-status-and-prerequisites).

## GLFW 3.4

- Sources: GLFW, [Introduction to the API](https://www.glfw.org/docs/3.4/intro_guide.html) and
  [Vulkan guide](https://www.glfw.org/docs/3.4/vulkan_guide.html).

Initialization, termination, platform/thread constraints, required Vulkan extensions and native
surfaces inform the shared runtime and window backend. The repository's Rust `glfw` dependency
version and bundled C source version are separate. See decisions
[0003](decisions/0003-bundled-glfw.md) and [0005](decisions/0005-shared-glfw-runtime.md), and the
[GLFW portability protocol](api/maintenance/glfw_portability_protocol.md).

## Shader compilation

- Source: [shaderc 0.10.1 documentation](https://docs.rs/shaderc/0.10.1/shaderc/).

GLSL/HLSL-to-SPIR-V compilation and native shaderc discovery. VMNL's shader source boundary is
[`common/shader.rs`](../crates/vmnl_graphics/src/common/shader.rs); build prerequisites and
discovery diagnostics are in [Build](build.md#shaderc-discovery).

## Rust workspace and lint tooling

- Sources: Rust project, [Cargo workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html)
  and [Clippy usage](https://doc.rust-lang.org/clippy/usage.html).

Shared package metadata, dependencies, profiles and lint configuration are declared in the root
[`Cargo.toml`](../Cargo.toml). [Quality](quality.md) records the commands actually configured by
this repository; current upstream recommendations do not replace its pinned toolchain contract.

## Linux virtual input

- Source: Linux kernel, [uinput module](https://docs.kernel.org/input/uinput.html).

Userspace creation of virtual input devices underlies the opt-in joystick driver. This tests
native input delivery without adding a production event-injection API. Device access,
acknowledgements, cleanup and qualification limits are recorded in
[Testing](testing.md#virtual-joystickgamepad-scenarios-issue-94).

## Elapsed time and duration

- Sources: Rust standard library, [Instant](https://doc.rust-lang.org/std/time/struct.Instant.html)
  and [Duration](https://doc.rust-lang.org/std/time/struct.Duration.html), cited by the `time`
  module's Rustdoc.

Monotonic elapsed-time measurement and nonnegative duration arithmetic support the separate
`Clock` and caller-advanced `Timer` contracts. See decision [0010](decisions/0010-time-primitives.md).
