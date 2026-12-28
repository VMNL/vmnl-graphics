// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Allocator submodule for VMNL Vulkan resource allocation.
//!
//! This module creates memory and command buffer allocators shared by the
//! graphics context.

use super::{
    allocator_config::invalid_allocator_config, AllocatorConfig, AllocatorInfo, MemoryBlockSize,
    VMNLInstance,
};
use std::sync::Arc;
use vulkano::{
    command_buffer::allocator::{
        StandardCommandBufferAllocator, StandardCommandBufferAllocatorCreateInfo,
    },
    descriptor_set::allocator::{
        StandardDescriptorSetAllocator, StandardDescriptorSetAllocatorCreateInfo,
    },
    device::Device,
    memory::{
        allocator::{GenericMemoryAllocatorCreateInfo, StandardMemoryAllocator},
        MemoryPropertyFlags,
    },
};

fn block_size_for_heap(heap_size: u64, requested: MemoryBlockSize) -> u64 {
    match requested {
        MemoryBlockSize::LegacyAutomatic if heap_size >= 1024 * 1024 * 1024 => 256 * 1024 * 1024,
        MemoryBlockSize::LegacyAutomatic => 64 * 1024 * 1024,
        MemoryBlockSize::Exact(bytes) => bytes,
    }
}

fn eligible_memory_type(flags: MemoryPropertyFlags) -> bool {
    !flags.intersects(
        MemoryPropertyFlags::LAZILY_ALLOCATED
            | MemoryPropertyFlags::PROTECTED
            | MemoryPropertyFlags::DEVICE_COHERENT
            | MemoryPropertyFlags::RDMA_CAPABLE,
    )
}

fn resolve_memory_configuration(
    memory_types: &[(usize, MemoryPropertyFlags)],
    heap_sizes: &[u64],
    requested: MemoryBlockSize,
) -> crate::VMNLResult<(Vec<u64>, u32)> {
    let mut memory_type_bits = u32::MAX;
    let mut block_sizes = Vec::with_capacity(memory_types.len());
    for (index, &(heap_index, flags)) in memory_types.iter().enumerate() {
        let eligible = eligible_memory_type(flags);
        if !eligible {
            memory_type_bits &= !(1 << index);
        }
        let heap_size = heap_sizes[heap_index];
        let block_size = block_size_for_heap(heap_size, requested);
        if block_size > vulkano::memory::allocator::DeviceLayout::MAX_SIZE {
            return Err(invalid_allocator_config(
                "memory block size exceeds the backend layout limit",
            ));
        }
        if matches!(requested, MemoryBlockSize::Exact(_))
            && eligible
            && heap_size != 0
            && block_size > heap_size
        {
            return Err(invalid_allocator_config(
                "memory block size exceeds a selected memory heap",
            ));
        }
        block_sizes.push(block_size);
    }
    Ok((block_sizes, memory_type_bits))
}

impl VMNLInstance {
    pub(super) fn resolve_allocator_info(
        device: &Arc<Device>,
        requested: AllocatorConfig,
    ) -> crate::VMNLResult<(AllocatorInfo, u32)> {
        let properties = device.physical_device().memory_properties();
        let memory_types: Vec<_> = properties
            .memory_types
            .iter()
            .map(|memory_type| (memory_type.heap_index as usize, memory_type.property_flags))
            .collect();
        let heap_sizes: Vec<_> = properties
            .memory_heaps
            .iter()
            .map(|heap| heap.size)
            .collect();
        let (block_sizes, memory_type_bits) = resolve_memory_configuration(
            &memory_types,
            &heap_sizes,
            requested.memory_block_size(),
        )?;
        Ok((AllocatorInfo::new(requested, block_sizes), memory_type_bits))
    }

    /// Initializes the command buffer allocator for the Vulkan device.
    ///
    /// # Arguments
    /// - `device`: Reference-counted pointer to the Vulkan logical device.
    ///
    /// # Source
    /// <https://vulkano.rs/03-buffer-creation/01-buffer-creation.html#creating-a-buffer>
    #[inline]
    #[must_use = "command buffer allocator is required for submitting commands to the GPU and should be shared across the application for efficient command buffer reuse"]
    pub(super) fn create_command_buffer_allocator(
        device: &Arc<Device>,
        info: &AllocatorInfo,
    ) -> Arc<StandardCommandBufferAllocator> {
        StandardCommandBufferAllocator::new(
            device.clone(),
            StandardCommandBufferAllocatorCreateInfo {
                primary_buffer_count: info.primary_buffer_count(),
                secondary_buffer_count: info.secondary_buffer_count(),
                ..Default::default()
            },
        )
        .into()
    }

    /// Initializes the descriptor set allocator for shader resource bindings.
    #[inline]
    #[must_use = "descriptor set allocator is required for binding shader resources"]
    pub(super) fn create_descriptor_set_allocator(
        device: &Arc<Device>,
        info: &AllocatorInfo,
    ) -> Arc<StandardDescriptorSetAllocator> {
        Arc::new(StandardDescriptorSetAllocator::new(
            device.clone(),
            StandardDescriptorSetAllocatorCreateInfo {
                set_count: info.descriptor_set_count(),
                ..Default::default()
            },
        ))
    }

    /// Initializes the memory allocator for the Vulkan device.
    ///
    /// # Arguments
    /// - `device`: Reference-counted pointer to the Vulkan logical device.
    ///
    /// # Source
    /// <https://vulkano.rs/03-buffer-creation/01-buffer-creation.html#creating-a-memory-allocator>
    #[inline]
    #[must_use = "memory allocator is required for writing buffers and images to GPU memory"]
    pub(super) fn create_memory_allocator(
        device: &Arc<Device>,
        info: &AllocatorInfo,
        memory_type_bits: u32,
    ) -> Arc<StandardMemoryAllocator> {
        Arc::new(StandardMemoryAllocator::new(
            device.clone(),
            GenericMemoryAllocatorCreateInfo {
                block_sizes: info.memory_block_sizes(),
                memory_type_bits,
                ..Default::default()
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Context, VMNLError, VMNLErrorKind, VMNLResult};
    use vulkano::{
        buffer::{Buffer, BufferCreateInfo, BufferUsage},
        command_buffer::{allocator::CommandBufferAllocator, CommandBufferLevel},
        descriptor_set::{
            allocator::DescriptorSetAllocator,
            layout::{
                DescriptorSetLayout, DescriptorSetLayoutBinding, DescriptorSetLayoutCreateInfo,
                DescriptorType,
            },
        },
        memory::allocator::{AllocationCreateInfo, MemoryTypeFilter},
        shader::ShaderStages,
    };

    #[test]
    fn legacy_threshold_and_exact_request() {
        assert_eq!(
            block_size_for_heap(1024 * 1024 * 1024 - 1, MemoryBlockSize::LegacyAutomatic),
            64 * 1024 * 1024
        );
        assert_eq!(
            block_size_for_heap(1024 * 1024 * 1024, MemoryBlockSize::LegacyAutomatic),
            256 * 1024 * 1024
        );
        assert_eq!(block_size_for_heap(8, MemoryBlockSize::Exact(7)), 7);
    }

    #[test]
    fn historical_memory_type_exclusions_are_preserved() {
        assert!(eligible_memory_type(MemoryPropertyFlags::HOST_VISIBLE));
        for forbidden in [
            MemoryPropertyFlags::LAZILY_ALLOCATED,
            MemoryPropertyFlags::PROTECTED,
            MemoryPropertyFlags::DEVICE_COHERENT,
            MemoryPropertyFlags::RDMA_CAPABLE,
        ] {
            assert!(!eligible_memory_type(
                MemoryPropertyFlags::HOST_VISIBLE | forbidden
            ));
        }
    }

    #[test]
    fn synthetic_memory_properties_resolve_targets_and_mask() -> VMNLResult<()> {
        let gib = 1024 * 1024 * 1024;
        let mib = 1024 * 1024;
        let flags = MemoryPropertyFlags::HOST_VISIBLE;
        let excluded = flags | MemoryPropertyFlags::LAZILY_ALLOCATED;
        let memory_types = [(0, flags), (0, excluded), (1, flags), (2, excluded)];
        let heaps = [gib - 1, gib, 4 * mib];

        let (sizes, mask) =
            resolve_memory_configuration(&memory_types, &heaps, MemoryBlockSize::LegacyAutomatic)?;
        assert_eq!(sizes, [64 * mib, 64 * mib, 256 * mib, 64 * mib]);
        assert_eq!(mask, !0b1010);

        let (sizes, mask) =
            resolve_memory_configuration(&memory_types, &heaps, MemoryBlockSize::Exact(2 * mib))?;
        assert_eq!(sizes, [2 * mib; 4]);
        assert_eq!(mask, !0b1010);

        let Err(error) =
            resolve_memory_configuration(&memory_types, &heaps, MemoryBlockSize::Exact(2 * gib))
        else {
            return Err(VMNLError::new(VMNLErrorKind::VulkanValidationFailed));
        };
        assert!(matches!(
            error.kind(),
            VMNLErrorKind::InvalidAllocatorConfig(_)
        ));

        let excluded_small_heap = [(0, flags), (1, excluded)];
        let (sizes, mask) = resolve_memory_configuration(
            &excluded_small_heap,
            &[gib, 4 * mib],
            MemoryBlockSize::Exact(8 * mib),
        )?;
        assert_eq!(sizes, [8 * mib; 2]);
        assert_eq!(mask, !0b10);
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn configured_pools_grow_and_reuse_allocations() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let requested = AllocatorConfig::default()
            .with_memory_block_size(MemoryBlockSize::Exact(64 * 1024))
            .with_primary_buffer_count(2)
            .with_secondary_buffer_count(1)
            .with_descriptor_set_count(2);
        let context = Context::builder().allocators(requested).build()?;
        let state = &context.inner;
        assert_command_buffer_pools_grow(state)?;
        assert_descriptor_pools_grow(state)?;
        assert_memory_blocks_grow_and_reuse(state)
    }

    fn assert_command_buffer_pools_grow(state: &VMNLInstance) -> VMNLResult<()> {
        let family = state.graphics_queue_family_index;
        for (level, capacity) in [
            (CommandBufferLevel::Primary, 2),
            (CommandBufferLevel::Secondary, 1),
        ] {
            let allocate = || {
                state
                    .command_buffer_allocator
                    .allocate(family, level)
                    .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanCommandBufferCreationFailed))
            };
            let mut allocations = Vec::new();
            // Fill two pools completely so the next allocation must reset or replace a pool.
            for _ in 0..2 * capacity {
                allocations.push(allocate()?);
            }
            assert!(Arc::ptr_eq(
                &allocations[0].pool,
                &allocations[capacity - 1].pool
            ));
            assert!(!Arc::ptr_eq(
                &allocations[0].pool,
                &allocations[capacity].pool
            ));
            let reuse_pool = allocations[capacity].pool.clone();
            for allocation in allocations {
                // SAFETY: This allocation is live, was never submitted, and is returned once
                // through the same allocator. No recorded or pending GPU work refers to it.
                unsafe { state.command_buffer_allocator.deallocate(allocation) };
            }
            let mut reused = Vec::new();
            for _ in 0..capacity {
                let allocation = allocate()?;
                assert!(Arc::ptr_eq(&allocation.pool, &reuse_pool));
                reused.push(allocation);
            }
            for allocation in reused {
                // SAFETY: Each allocation is live, unsubmitted, and returned exactly once
                // to its allocator after the identity assertions above.
                unsafe { state.command_buffer_allocator.deallocate(allocation) };
            }
        }
        Ok(())
    }

    fn assert_descriptor_pools_grow(state: &VMNLInstance) -> VMNLResult<()> {
        let mut layout_info = DescriptorSetLayoutCreateInfo::default();
        let mut binding =
            DescriptorSetLayoutBinding::descriptor_type(DescriptorType::UniformBuffer);
        binding.stages = ShaderStages::VERTEX;
        layout_info.bindings.insert(0, binding);
        let layout = DescriptorSetLayout::new(state.device.clone(), layout_info)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanDescriptorSetLayoutCreationFailed))?;
        let first = state
            .descriptor_set_allocator
            .allocate(&layout, 0)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanDescriptorSetCreationFailed))?;
        let second = state
            .descriptor_set_allocator
            .allocate(&layout, 0)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanDescriptorSetCreationFailed))?;
        let third = state
            .descriptor_set_allocator
            .allocate(&layout, 0)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanDescriptorSetCreationFailed))?;
        let fourth = state
            .descriptor_set_allocator
            .allocate(&layout, 0)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanDescriptorSetCreationFailed))?;
        assert!(Arc::ptr_eq(&third.pool, &fourth.pool));
        assert!(Arc::ptr_eq(&first.pool, &second.pool));
        assert!(!Arc::ptr_eq(&first.pool, &third.pool));
        let reuse_pool = third.pool.clone();
        // SAFETY: Each descriptor allocation is live, belongs to this allocator, and is deallocated once.
        unsafe {
            state.descriptor_set_allocator.deallocate(first);
            state.descriptor_set_allocator.deallocate(second);
            state.descriptor_set_allocator.deallocate(third);
            state.descriptor_set_allocator.deallocate(fourth);
        }
        let reused_first = state
            .descriptor_set_allocator
            .allocate(&layout, 0)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanDescriptorSetCreationFailed))?;
        let reused_second = state
            .descriptor_set_allocator
            .allocate(&layout, 0)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanDescriptorSetCreationFailed))?;
        assert!(Arc::ptr_eq(&reused_first.pool, &reuse_pool));
        assert!(Arc::ptr_eq(&reused_second.pool, &reuse_pool));
        // SAFETY: The descriptor allocation is live and is deallocated once through its allocator.
        unsafe {
            state.descriptor_set_allocator.deallocate(reused_first);
            state.descriptor_set_allocator.deallocate(reused_second);
        }
        Ok(())
    }

    fn assert_memory_blocks_grow_and_reuse(state: &VMNLInstance) -> VMNLResult<()> {
        let mut buffers = Vec::new();
        for _ in 0..24 {
            let buffer = Buffer::from_iter(
                state.memory_allocator.clone(),
                BufferCreateInfo {
                    usage: BufferUsage::TRANSFER_SRC,
                    ..Default::default()
                },
                AllocationCreateInfo {
                    memory_type_filter: MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                    ..Default::default()
                },
                vec![0u8; 4096],
            )
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanMemoryAllocationFailed))?;
            buffers.push(buffer);
        }
        let block_counts: Vec<_> = state
            .memory_allocator
            .pools()
            .iter()
            .map(|pool| pool.blocks().count())
            .collect();
        assert!(block_counts.iter().sum::<usize>() >= 2);
        for pool in state.memory_allocator.pools() {
            for block in pool.blocks() {
                assert_eq!(block.device_memory().allocation_size(), 64 * 1024);
            }
        }
        drop(buffers);
        let buffer = Buffer::from_iter(
            state.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::TRANSFER_SRC,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            vec![0u8; 4096],
        )
        .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanMemoryAllocationFailed))?;
        assert_eq!(
            state
                .memory_allocator
                .pools()
                .iter()
                .map(|pool| pool.blocks().count())
                .collect::<Vec<_>>(),
            block_counts
        );
        drop(buffer);
        Ok(())
    }
}
