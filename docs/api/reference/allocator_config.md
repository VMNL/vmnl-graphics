# `AllocatorConfig`

## Public path and maturity

Import path: `vmnl_graphics::AllocatorConfig`. Added after the 0.1.0 baseline.

## Purpose and use cases

Configures the context-owned memory, command-buffer, and descriptor-set allocators. `ContextBuilder::allocators` accepts one value and `allocator_config` inspects the request without initializing GLFW or Vulkan.

## Public API

`with_memory_block_size(MemoryBlockSize)`, `with_primary_buffer_count(usize)`, `with_secondary_buffer_count(usize)`, and `with_descriptor_set_count(usize)` replace independent fields. Matching getters return each request. `Default` preserves the historical behavior.

## Construction, defaults, and validation

The defaults are `LegacyAutomatic`, 32 primary command buffers, zero secondary command buffers, and 32 descriptor sets per pool. CPU validation runs at `ContextBuilder::build` before native initialization. The selected GPU constrains exact memory block sizes after device selection.

## Units, coordinates, and valid ranges

Block sizes are bytes. Capacities are counts per pool, not global limits. Primary and descriptor-set counts must be positive and fit in `u32`; secondary count may be zero and must fit in `u32`. Exact block sizes must be positive and fit in the backend layout and selected heap.

## Ownership, lifecycle, and threading

The value is CPU-owned, `Copy`, and contains no backend handle. A built context fixes its settings for its lifetime. Clones share the same allocators.

## Errors, panics, and failure conditions

Setters are infallible. `build` returns `InvalidAllocatorConfig` for invalid or unsupported settings.

## Allocation, transfers, synchronization, and GPU cost

Configuration is CPU-only. Building creates allocator objects. Pools allocate and retain resources when needed. The capacity does not describe reserved or live memory.

## Platform, Vulkan, and display constraints

CPU configuration is headless. Building requires the context's usual Vulkan and GLFW prerequisites. Block targets depend on the selected GPU.

## Example and related types

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::{AllocatorConfig, Context, MemoryBlockSize};
let config = AllocatorConfig::default()
    .with_memory_block_size(MemoryBlockSize::Exact(8 * 1024 * 1024))
    .with_primary_buffer_count(8);
assert_eq!(Context::builder().allocators(config).allocator_config(), config);
```

Related: [`AllocatorInfo`](allocator_info.md), [`MemoryBlockSize`](memory_block_size.md), and [`ContextBuilder`](context_builder.md).
