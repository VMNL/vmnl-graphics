# `MemoryBlockSize`

## Public path and maturity

Import path: `vmnl_graphics::MemoryBlockSize`. Added after the 0.1.0 baseline.

## Purpose and use cases

Chooses how the context resolves target sizes for its memory allocator's per-type pools.

## Public API

`LegacyAutomatic` follows the historical heap-size rule. `Exact(u64)` requests one target size in bytes for every eligible type. `Default` selects `LegacyAutomatic`.

## Construction, defaults, and validation

The automatic target is 64 MiB for a heap below 1 GiB and 256 MiB otherwise. Exact values must be positive and fit the selected heap and backend layout. `ContextBuilder::build` rejects invalid values.

## Units, coordinates, and valid ranges

Values are byte counts for a block target. A memory type's heap size comes from the selected GPU.

## Ownership, lifecycle, and threading

The policy is copied into the context's immutable allocator snapshot. It contains no handles.

## Errors, panics, and failure conditions

An invalid exact request returns `InvalidAllocatorConfig` during context build.

## Allocation, transfers, synchronization, and GPU cost

The target does not constrain all resources to one physical allocation size. The backend can retry smaller blocks on memory exhaustion and can allocate dedicated memory. It does not report live or reserved bytes.

## Platform, Vulkan, and display constraints

Automatic resolution needs the selected Vulkan device. CPU construction needs no native runtime.

## Example and related types

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::{AllocatorConfig, MemoryBlockSize};
let config = AllocatorConfig::default().with_memory_block_size(MemoryBlockSize::Exact(8 * 1024 * 1024));
assert_eq!(config.memory_block_size(), MemoryBlockSize::Exact(8 * 1024 * 1024));
```

Related: [`AllocatorConfig`](allocator_config.md), [`AllocatorInfo`](allocator_info.md).
