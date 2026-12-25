# `GpuSelection`

## Public path and maturity

Import path: `vmnl_graphics::GpuSelection`. Status: 0.1.0.

## Purpose and use cases

Policy for choosing the physical GPU when building a [`Context`](context.md). Set through
`DeviceConfig::with_gpu_selection`.

## Public API

Variants `Automatic` (default) and `Exact(GpuId)`. Derives `Clone`, `Copy`, `Debug`, `Default`,
`PartialEq`, `Eq`, `Hash`.

## Construction, defaults, and validation

`Automatic` preserves the existing device-type ranking and backend enumeration tie order.
`Exact(GpuId)` requires the GPU with that identity; it is revalidated when the owning
`ContextBuilder` builds and is honored or rejected with a structured error — it never falls back
to another GPU. All selection modes honor the required device features.

## Ownership, lifecycle, and threading

A copied CPU policy with no backend handle.

## Errors, panics, and failure conditions

An unknown identity fails with `UnknownGpuSelection`; an identified GPU that lacks the baseline
extensions, a graphics queue family, or a required feature fails with
`IncompatibleGpuSelection`.

## Allocation, transfers, synchronization, and GPU cost

No cost while configuring. Build re-enumerates physical devices on its own Vulkan instance and
revalidates the request.

## Platform, Vulkan, and display constraints

Exact selection requires the identity to come from a compatible enumeration; identifiers are
valid for the lifetime of the Vulkan instance that produced them.

## Example and related types

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::{DeviceConfig, GpuId, GpuSelection};

let id = GpuId::from_parts(0x10de, 0x2684, None);
let config = DeviceConfig::default().with_gpu_selection(GpuSelection::Exact(id));
assert_eq!(config.gpu_selection(), GpuSelection::Exact(id));
```

Related: [`GpuId`](gpu_id.md), [`DeviceConfig`](device_config.md), and
[`QueueFamilySelection`](queue_family_selection.md).
