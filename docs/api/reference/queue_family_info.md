# `QueueFamilyInfo`

## Public path and maturity

Import path: `vmnl_graphics::QueueFamilyInfo`. Status: 0.1.0.

## Purpose and use cases

Capabilities of one queue family of a physical GPU, as listed by
[`GpuCandidate::queue_families`](gpu_candidate.md). Clients use it to choose an exact graphics
queue family through [`QueueFamilySelection::Exact`](queue_family_selection.md).

## Public API

`index() -> u32`, `queue_count() -> u32`, `supports_graphics() -> bool`,
`supports_compute() -> bool`, `supports_transfer() -> bool`,
`timestamp_valid_bits() -> Option<u32>`. Derives `Clone`, `Debug`, `PartialEq`, `Eq`. Fields are
private.

## Construction, defaults, and validation

Produced by GPU enumeration and by `Context::queue_family_info()` for the resolved family. Clients
do not construct it. The index is only meaningful together with the owning [`GpuId`](gpu_id.md).

## Units, coordinates, and valid ranges

`index` counts queue families from zero within the owning GPU. `queue_count` is at least 1.
`timestamp_valid_bits`, when present, is in the range 36..=64.

## Ownership, lifecycle, and threading

A copied CPU value describing immutable hardware capabilities; valid while the owning Vulkan
instance lives.

## Errors, panics, and failure conditions

Inspection is infallible. Requesting an exact family that is absent or lacks graphics support
fails `ContextBuilder::build` with `UnsupportedQueueFamilySelection`.

## Allocation, transfers, synchronization, and GPU cost

Enumeration reads physical-device properties; inspection copies scalars without allocation or GPU
work.

## Platform, Vulkan, and display constraints

Reflects Vulkan queue-family properties; no display requirement.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::Context;
# fn main() -> vmnl_graphics::VMNLResult<()> {
let context = Context::new()?;
let family = context.queue_family_info();
assert_eq!(family.index(), context.queue_family_index());
assert!(family.supports_graphics());
# Ok(())
# }
```

Related: [`GpuCandidate`](gpu_candidate.md), [`QueueFamilySelection`](queue_family_selection.md),
and [`Context`](context.md).
