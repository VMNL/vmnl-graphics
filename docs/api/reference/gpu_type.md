# `GpuType`

## Public path and maturity

Import path: `vmnl_graphics::GpuType`. Status: 0.1.0.

## Purpose and use cases

VMNL-owned classification of a physical GPU, reported per [`GpuCandidate`](gpu_candidate.md).
The variant set mirrors the input of the automatic ranking policy: discrete GPUs rank highest,
CPUs lowest.

## Public API

Variants `Discrete`, `Integrated`, `Virtual`, `Cpu`, `Other`; the enum is `#[non_exhaustive]`.
Derives `Clone`, `Copy`, `Debug`, `PartialEq`, `Eq`, `Hash`.

## Construction, defaults, and validation

Produced by enumeration; clients do not construct it. Comparison is infallible.

## Ownership, lifecycle, and threading

A plain copied value with no backend handle.

## Errors, panics, and failure conditions

None.

## Allocation, transfers, synchronization, and GPU cost

None.

## Platform, Vulkan, and display constraints

Maps Vulkan `VkPhysicalDeviceType` to VMNL-owned variants without exposing the backend type.

## Example and related types

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::GpuType;

assert_ne!(GpuType::Discrete, GpuType::Cpu);
```

Related: [`GpuCandidate`](gpu_candidate.md) and [`GpuSelection`](gpu_selection.md).
