# Architecture

## Project Direction

VMNL Graphics is an independent Rust library for Vulkan rendering, windowing, input, and GPU
resources in engines, real-time applications, and games. It targets developers who want useful
defaults initially and progressively deeper control when they need to optimize or customize a
system.

The same application must be able to move through these control levels without changing its
conceptual model:

```text
documented defaults
  -> partial configuration
    -> fully explicit configuration
      -> VMNL raw API
        -> explicitly unstable backend interoperability when required
```

Every observable policy must be documented, inspectable after resolution, and replaceable. A
policy is observable when it affects output, errors, ownership, allocation, synchronization,
threading, performance, or platform behavior. Internal mechanisms without a contractual effect
remain implementation details.

VMNL does not require ownership of the application loop. Clients can drive each subsystem
directly; an optional high-level runner may provide a simpler path without removing manual control.

### Explicit Client Control

For supported graphics operations, the public API must let clients select every observable policy
explicitly, through high-level configuration and full VMNL raw control as appropriate. High-level
defaults remain inspectable and replaceable without requiring `raw`. Defaults apply to choices
left unspecified; an explicitly selected automatic policy follows its documented resolution rules.

An exact request must be honored or rejected with a structured error. VMNL must not silently drop
requirements, rewrite independent settings, convert data, or substitute an execution strategy to
make that request succeed. Hardware and platform restrictions constrain valid requests; they do
not authorize a different choice on the client's behalf.

Fallback behavior must belong to a named, documented, selectable policy. Expose its resolved result
and whether a fallback was used; a fallback policy must never weaken an exact request. Keep the
requested configuration distinguishable from its resolved values when resolution can change them.

A supported operation whose observable policy is fixed by VMNL without an explicit client override
has an API contract gap. Identify unsupported capabilities separately. Documenting an imposed choice
does not satisfy the explicit-control requirement.

## Domain Scope

This repository owns graphics only: Vulkan rendering, windows, events, input, monitors, 2D,
and explicit raw graphics control. Windowing and input belong to this crate.

Applications depend on the `vmnl_graphics` package and import `vmnl_graphics` directly. There is
no aggregate facade or optional audio/network feature. Other VMNL domains are independent projects;
using graphics neither owns their lifecycle nor changes their public contracts.

The crate keeps backend modules private. `common`, `d2`, and `raw` expose public graphics
concepts; `raw::__private` is reserved for derive macro expansion and is not client API.

## Workspace

The current workspace is defined in `Cargo.toml`.

Core crates:

- `crates/vmnl_graphics`: public graphics crate, windowing, input, raw rendering, and 2D types.
- `crates/vmnl_macros`: internal proc macros re-exported through the graphics crate's `raw` module.

The [example catalogue](../examples/README.md) lists runnable client workflows.

Test crates:

- `tests/api`: headless public API tests.
- `tests/gpu`: Vulkan/display tests.
- `tests/platform`: isolated GLFW backend probes without Vulkan.
- `tests/smoke`: executable startup checks without windows.

## Layers

```text
application
  -> vmnl_graphics
    -> window/input API
    -> 2D API
    -> raw Vulkan-facing API
    -> internal Vulkan/window backend
```

The macros crate depends only on its parsing/code-generation dependencies. Its expansions resolve
`vmnl_graphics`, including a dependency renamed by the client; clients do not depend on macros
or Vulkano directly to use the public derives.

## Stable Contract Requirements

These requirements define the stable architecture target, not a claim that `0.1.0` already
satisfies every requirement. In particular, automatic device/queue selection and the raw traits
currently coupled to Vulkano must be made configurable or isolated before they enter the stable
compatibility baseline; their present behavior remains documented in the API book. Choosing the
`0.1.0` version does not waive these requirements.

- Applications use `vmnl_graphics` directly; private macros and backend crates are not client dependencies.
- `vmnl_graphics` owns rendering, windowing, input, and GPU resource behavior.
- `raw` exposes lower-level VMNL pipeline, geometry, and resource control.
- Vulkan is the graphics backend; Vulkano remains an implementation detail of stable APIs.
- Backend interoperability, when provided, is isolated and explicitly unstable.
- Defaults never remove the corresponding explicit policy choice, and their resolved values remain
  inspectable.
- Ownership, thread affinity, allocations, expensive operations, and synchronization are explicit
  or documented at their public boundary.
- `Context` and `InputRuntime` share one GLFW runtime. Its first active owner fixes initialization
  settings; GLFW remains initialized until the last context, runtime handle, window, or native cursor
  owner drops. `InputRuntime` can initialize GLFW without a Vulkan instance or window, but still
  requires a usable GLFW platform backend.
- VMNL creates no hidden worker runtime. Any managed execution mode is opt-in and documents its
  threads, lifecycle, and shutdown behavior.
- Determinism is claimed only for inputs and environment decisions controlled by VMNL; backend or
  platform-dependent ordering is reported as such.
- No public singleton owns application-visible state. A private backend synchronization primitive
  is permitted only when its scope and invariant are documented.

## Current Implementation Boundaries

- `WindowBuilder::swapchain(SwapchainConfig)` configures image-count and composition policies.
  `Window::swapchain_info()` snapshots requested and installed buffering, alpha and presentation
  values. Exact image counts are verified after creation; a mismatch during recreation retires
  the window and requires rebuilding it. Surface color policy remains independent.

- `WindowBuilder::surface_color` selects a surface's format and presentation color space together.
  The window exposes the request and resolved pair and keeps the pair across swapchain recreation.

- `vmnl_graphics` is the public dependency and import boundary.
- `ContextBuilder::device(DeviceConfig)` configures required device features and exposes support/activation inspection through `Context`; GPU identity, queue and allocator selection remain automatic.
- `vmnl_graphics` owns rendering, windowing, input, and GPU resource behavior.
- `InputRuntime` and `Context` share the same GLFW owner; standalone input access does not create a
  Vulkan instance or window.
- `raw` exposes lower-level VMNL pipeline, geometry, and resource control in `0.1.0`; backend-coupled traits remain explicitly unstable. Polygon rasterization and line width are fixed at pipeline creation and validated against enabled features and inspectable GPU limits.
- `WindowBuilder::render_target(RenderTargetConfig)` optionally allocates depth-only attachments per swapchain image, recreated on resize. Defaults remain color-only. `RenderTargetInfo` exposes actual color format, samples and depth; raw target preflight retains the exact originating window's device/render-pass identity, including across resize. Matching descriptions do not allow cross-window pipeline sharing. Raw pipelines opt into immutable depth comparison/writes; high-level 2D always disables them. Submission waits for the acquired image's previous depth-use fence before reuse, without a device-wide wait.
- 2D rendering is available.
- `time::Clock` measures active elapsed time from `std::time::Instant` without GLFW initialization, a Vulkan device, heap allocation, global locks, or blocking; each clock's pause/resume/restart transitions are explicit and independent of event processing, rendering, and other clocks. `time::Timer` accumulates only caller-supplied durations with exact `u128` arithmetic, so timers need no OS clock read and stay deterministic under any supplied delta sequence.
- Internal backend details stay private unless they are deliberate public API.

## Public API Maturity

The current version of `vmnl_graphics` is `0.1.0`. This initial API baseline follows the
compatibility and deprecation policy in [`deployment.md`](deployment.md). Feature availability,
backend independence, and native qualification remain separate from the version number.

| Area | Maturity | Scope |
|------|----------|-------|
| `window` and input | Available | Window lifecycle, events, monitors, keyboard, and mouse. |
| `d2` | Available | 2D shapes and rendering primitives. |
| `raw` | Available within limits | Lower-level pipeline and geometry control; backend-coupled traits remain unstable. |
| `time` | Accepted for 0.2.0 | Owned elapsed-time `Clock` on `std::time::Instant`, caller-advanced one-shot/repeating `Timer`, and the standard `Duration` re-export; no window, GPU, or backend dependency. |

Rustdoc defines the contract of a public item. This table only describes the current subsystem maturity.

## Design Principles

- Do not create abstractions without a concrete use case.
- Prefer simple implementations before generic frameworks.
- Do not add future-proof code without current requirements.
- Avoid creating managers, factories, or wrappers unless they solve a real problem.
- Reject invalid public combinations with structured errors before crossing backend or FFI
  boundaries when practical.
- Measure performance claims; otherwise describe only observable structure and costs.

## Non-goals

- Mobile and Web targets.
- Graphics backends other than Vulkan.
- A mandatory editor, physics engine, scripting runtime, UI framework, or full asset pipeline.
- A public ECS maintained solely as a test harness.

A minimal asset path may be added when required by a supported graphics or reference application
workflow. Broader engine facilities require a concrete use case and remain optional.

## Development Order

1. Maintain the current `0.1.0` window/input, raw graphics, and 2D baseline, including its documented limits.
2. Add textures and the accepted `time` API (`Clock` elapsed-time measurement and caller-advanced `Timer`) for `0.2.0` without breaking the published `0.1.0` contracts.
3. Develop text and batching from the public graphics primitives.
4. Add optional graphics composition helpers from existing public primitives.
5. Complete the stable Rust surface, C ABI, C++ wrapper, platform qualification, and reference
   applications required for `1.0.0`.

Release criteria and distribution policy are defined in [`deployment.md`](deployment.md).
