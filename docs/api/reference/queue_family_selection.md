# `QueueFamilySelection`

## Public path and maturity

Import path: `vmnl_graphics::QueueFamilySelection`. Status: 0.1.0.

## Purpose and use cases

Policy for choosing the graphics queue family on the selected GPU. Set through
`DeviceConfig::with_queue_selection`. The family index is resolved against the GPU chosen by
[`GpuSelection`](gpu_selection.md), so the two policies stay independent.

## Public API

Variants `Automatic` (default) and `Exact(u32)`. Derives `Clone`, `Copy`, `Debug`, `Default`,
`PartialEq`, `Eq`, `Hash`.

## Construction, defaults, and validation

`Automatic` picks the first queue family of the selected GPU that supports graphics operations,
preserving the existing behavior. `Exact(u32)` requires exactly that family index on the selected
GPU; it is revalidated at build time and never falls back to another family.

## Ownership, lifecycle, and threading

A copied CPU policy with no backend handle.

## Errors, panics, and failure conditions

An exact family that is absent on the selected GPU or lacks graphics support fails
`ContextBuilder::build` with `UnsupportedQueueFamilySelection`.

## Allocation, transfers, synchronization, and GPU cost

No cost while configuring. Build resolves the family against the already-selected physical device.

## Platform, Vulkan, and display constraints

The index addresses a family within the selected GPU only; it is not a global queue identifier.

## Example and related types

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::{DeviceConfig, QueueFamilySelection};

let config = DeviceConfig::default().with_queue_selection(QueueFamilySelection::Exact(2));
assert_eq!(config.queue_selection(), QueueFamilySelection::Exact(2));
```

Related: [`QueueFamilyInfo`](queue_family_info.md), [`GpuSelection`](gpu_selection.md), and
[`DeviceConfig`](device_config.md).
