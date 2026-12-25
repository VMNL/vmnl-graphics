# `GpuId`

## Public path and maturity

Import path: `vmnl_graphics::GpuId`. Status: 0.1.0.

## Purpose and use cases

Unambiguous identity of a physical GPU for exact selection. Combines the PCI vendor ID, PCI device
ID, and the Vulkan device UUID when the driver reports one, so two GPUs sharing a display name
still have distinct identities.

## Public API

`from_parts(vendor_id: u32, device_id: u32, device_uuid: Option<[u8; 16]>) -> GpuId`,
`vendor_id() -> u32`, `device_id() -> u32`, `device_uuid() -> Option<[u8; 16]>`. Derives `Clone`,
`Copy`, `Debug`, `PartialEq`, `Eq`, `Hash`. Fields are private.

## Construction, defaults, and validation

Identities are obtained from [`Context::enumerate_gpu_candidates`](context.md) or constructed from
raw parts for comparison and tests. Forging an identity only selects a device when it matches a
real enumerated GPU; an unknown identity fails at build time with `UnknownGpuSelection`.

## Units, coordinates, and valid ranges

Plain integer and byte-array data; no units. `device_uuid` is `None` on drivers without UUID
support, in which case the vendor/device pair alone identifies the GPU and can collide for two
identical cards.

## Ownership, lifecycle, and threading

A copied CPU value with no backend handle. Identifiers are valid for the lifetime of the Vulkan
instance that produced them; `ContextBuilder::build` revalidates an exact request against its own
instance. Do not persist an identifier as a long-term preference without a named fallback policy.

## Errors, panics, and failure conditions

Pure data; construction and comparison are infallible. Using a stale or unknown identity in
[`GpuSelection::Exact`](gpu_selection.md) fails `ContextBuilder::build` with a structured error.

## Allocation, transfers, synchronization, and GPU cost

No allocation, GPU, or synchronization cost.

## Platform, Vulkan, and display constraints

Reflects Vulkan physical-device properties; no display requirement.

## Example and related types

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::GpuId;

let id = GpuId::from_parts(0x10de, 0x2684, Some([7; 16]));
assert_eq!(id, GpuId::from_parts(0x10de, 0x2684, Some([7; 16])));
assert_ne!(id, GpuId::from_parts(0x10de, 0x2684, Some([8; 16])));
```

Related: [`GpuCandidate`](gpu_candidate.md), [`GpuSelection`](gpu_selection.md), and
[`Context`](context.md).
