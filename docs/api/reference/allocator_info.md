# `AllocatorInfo`

## Public path and maturity

Import path: `vmnl_graphics::AllocatorInfo`. Added after the 0.1.0 baseline.

## Purpose and use cases

Inspects the requested and resolved settings of a built context through `Context::allocator_info()`.

## Public API

`requested()` returns the original `AllocatorConfig`. `memory_block_sizes()` borrows the block targets by selected-device memory-type index. `primary_buffer_count()`, `secondary_buffer_count()`, and `descriptor_set_count()` return resolved per-pool capacities.

## Construction, defaults, and validation

VMNL constructs this snapshot after selecting the physical device and validating the requested block sizes. The historical automatic policy resolves to 64 MiB when a type's heap is below 1 GiB, and 256 MiB otherwise.

## Units, coordinates, and valid ranges

Block targets are bytes. Indices are valid only for the selected device and include memory types excluded from allocation. Capacities count objects per pool and layout where applicable.

## Ownership, lifecycle, and threading

The snapshot is immutable and shared by clones of one single-threaded context. The borrowed slice lives as long as that context borrow.

## Errors, panics, and failure conditions

Getters are infallible. Invalid configuration is rejected during context construction.

## Allocation, transfers, synchronization, and GPU cost

Getters do not allocate or submit work. Block targets and pool capacities are configuration values. They are not reserved or live memory statistics. The allocator can retry with a smaller physical block after an out-of-memory result or allocate a dedicated resource. Pools can grow and retain resources for reuse.

## Platform, Vulkan, and display constraints

Resolution depends on the selected Vulkan device. Inspection needs a built context.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::{AllocatorConfig, Context, MemoryBlockSize};
# fn main() -> vmnl_graphics::VMNLResult<()> {
let requested = AllocatorConfig::default().with_memory_block_size(MemoryBlockSize::Exact(8 * 1024 * 1024));
let context = Context::builder().allocators(requested).build()?;
assert_eq!(context.allocator_info().requested(), requested);
# Ok(())
# }
```

Related: [`AllocatorConfig`](allocator_config.md), [`Context`](context.md).
