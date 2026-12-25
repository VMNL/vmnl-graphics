# `GpuCandidate`

## Public path and maturity

Import path: `vmnl_graphics::GpuCandidate`. Status: 0.1.0.

## Purpose and use cases

One enumerated physical GPU with its identity, display name, classification, and queue families.
Produced by [`Context::enumerate_gpu_candidates`](context.md); clients request an exact candidate
through [`GpuSelection::Exact`](gpu_selection.md).

## Public API

`id() -> GpuId`, `name() -> &str`, `gpu_type() -> GpuType`,
`queue_families() -> &[QueueFamilyInfo]`, `queue_family(index: u32) -> Option<&QueueFamilyInfo>`.
Derives `Clone`, `Debug`, `PartialEq`, `Eq`. Fields are private.

## Construction, defaults, and validation

Produced only by enumeration. The display name is diagnostic and not unique; use `id()` for
selection. Enumeration lists every physical device visible to a fresh Vulkan instance; a GPU
without the baseline device extensions or a graphics queue family is still listed but cannot be
selected.

## Ownership, lifecycle, and threading

An owned CPU value; cloning copies the candidate list. Identities remain valid for the lifetime of
the temporary Vulkan instance that produced them and are revalidated at build time.

## Errors, panics, and failure conditions

Enumeration can fail with the GLFW or Vulkan initialization error before any candidate is
returned.

## Allocation, transfers, synchronization, and GPU cost

Enumeration acquires the shared GLFW runtime and creates a temporary Vulkan instance, then releases
both; it allocates the candidate list on the CPU. No device is created.

## Platform, Vulkan, and display constraints

Requires native GLFW and Vulkan initialization; no display or window is required.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::Context;
# fn main() -> vmnl_graphics::VMNLResult<()> {
for candidate in Context::enumerate_gpu_candidates()? {
    println!("{} ({:?})", candidate.name(), candidate.gpu_type());
}
# Ok(())
# }
```

Related: [`GpuId`](gpu_id.md), [`GpuType`](gpu_type.md), [`QueueFamilyInfo`](queue_family_info.md),
and [`GpuSelection`](gpu_selection.md).
