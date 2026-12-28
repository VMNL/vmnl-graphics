// SPDX-FileCopyrightText: 2026 VMNL Contributors
// SPDX-License-Identifier: MIT

//! CPU configuration and resolved context allocator settings.

use crate::{VMNLError, VMNLErrorKind, VMNLResult};

/// Target block size for each eligible Vulkan memory type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MemoryBlockSize {
    /// Uses the historical target of 64 MiB for heaps below 1 GiB, or 256 MiB otherwise.
    #[default]
    LegacyAutomatic,
    /// Uses this target in bytes for every eligible memory type.
    Exact(u64),
}

/// Requested configuration of the three allocators owned by a context.
///
/// A capacity is per pool, rather than a limit on all allocations. Configuration
/// is CPU-only. The default is the historical Vulkano configuration. Build
/// validates each request before creating its allocator. Memory block targets
/// can be resolved only after selecting a physical device.
///
/// Defaults are `LegacyAutomatic`, 32 primary command buffers, zero secondary
/// command buffers, and 32 descriptor sets per pool. Block sizes are bytes.
/// Primary and descriptor-set capacities must be positive and fit in `u32`;
/// secondary capacity may be zero and must fit in `u32`. Exact block targets
/// must be positive, fit the backend layout limit, and not exceed an eligible
/// heap on the selected device. Violations return `InvalidAllocatorConfig`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllocatorConfig {
    memory_block_size: MemoryBlockSize,
    primary_buffer_count: usize,
    secondary_buffer_count: usize,
    descriptor_set_count: usize,
}

impl Default for AllocatorConfig {
    fn default() -> Self {
        Self {
            memory_block_size: MemoryBlockSize::LegacyAutomatic,
            primary_buffer_count: 32,
            secondary_buffer_count: 0,
            descriptor_set_count: 32,
        }
    }
}

impl AllocatorConfig {
    /// Selects the memory block target. Exact values are bytes.
    #[must_use]
    pub const fn with_memory_block_size(mut self, value: MemoryBlockSize) -> Self {
        self.memory_block_size = value;
        self
    }

    /// Selects the number of primary command buffers allocated per pool.
    #[must_use]
    pub const fn with_primary_buffer_count(mut self, value: usize) -> Self {
        self.primary_buffer_count = value;
        self
    }

    /// Selects the number of secondary command buffers allocated per pool.
    #[must_use]
    pub const fn with_secondary_buffer_count(mut self, value: usize) -> Self {
        self.secondary_buffer_count = value;
        self
    }

    /// Selects the number of descriptor sets allocated per pool and layout.
    #[must_use]
    pub const fn with_descriptor_set_count(mut self, value: usize) -> Self {
        self.descriptor_set_count = value;
        self
    }

    /// Returns the requested block-size policy.
    #[must_use]
    pub const fn memory_block_size(self) -> MemoryBlockSize {
        self.memory_block_size
    }

    /// Returns the requested primary capacity per pool.
    #[must_use]
    pub const fn primary_buffer_count(self) -> usize {
        self.primary_buffer_count
    }

    /// Returns the requested secondary capacity per pool.
    #[must_use]
    pub const fn secondary_buffer_count(self) -> usize {
        self.secondary_buffer_count
    }

    /// Returns the requested descriptor-set capacity per pool and layout.
    #[must_use]
    pub const fn descriptor_set_count(self) -> usize {
        self.descriptor_set_count
    }

    pub(crate) fn validate(self) -> VMNLResult<()> {
        if let MemoryBlockSize::Exact(bytes) = self.memory_block_size {
            if bytes == 0 || bytes > vulkano::memory::allocator::DeviceLayout::MAX_SIZE {
                return Err(invalid_allocator_config(
                    "memory block size must be positive and fit the backend layout limit",
                ));
            }
        }
        if self.primary_buffer_count == 0 || u32::try_from(self.primary_buffer_count).is_err() {
            return Err(invalid_allocator_config(
                "primary pool capacity must fit in a nonzero u32",
            ));
        }
        if u32::try_from(self.secondary_buffer_count).is_err() {
            return Err(invalid_allocator_config(
                "secondary pool capacity must fit in u32",
            ));
        }
        if self.descriptor_set_count == 0 || u32::try_from(self.descriptor_set_count).is_err() {
            return Err(invalid_allocator_config(
                "descriptor pool capacity must fit in a nonzero u32",
            ));
        }
        Ok(())
    }
}

pub(crate) fn invalid_allocator_config(message: &'static str) -> VMNLError {
    VMNLError::new(VMNLErrorKind::InvalidAllocatorConfig(message))
}

/// Configuration applied to the context's allocators after selecting a GPU.
///
/// Block targets are indexed by Vulkan memory type, including excluded types.
/// These values describe configuration, not live or reserved memory.
/// Pools can grow and retain allocations for reuse. A block target can result
/// in a smaller physical block after an out-of-memory retry, or in a dedicated
/// allocation for a resource. Clones of the context share this immutable value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllocatorInfo {
    requested: AllocatorConfig,
    memory_block_sizes: Vec<u64>,
}

impl AllocatorInfo {
    pub(crate) fn new(requested: AllocatorConfig, memory_block_sizes: Vec<u64>) -> Self {
        Self {
            requested,
            memory_block_sizes,
        }
    }

    /// Returns the exact CPU-side request, including its automatic policy.
    #[must_use]
    pub const fn requested(&self) -> AllocatorConfig {
        self.requested
    }

    /// Returns block targets in bytes by selected-device memory-type index.
    #[must_use]
    pub fn memory_block_sizes(&self) -> &[u64] {
        &self.memory_block_sizes
    }

    /// Returns the resolved primary capacity per command pool.
    #[must_use]
    pub const fn primary_buffer_count(&self) -> usize {
        self.requested.primary_buffer_count
    }

    /// Returns the resolved secondary capacity per command pool.
    #[must_use]
    pub const fn secondary_buffer_count(&self) -> usize {
        self.requested.secondary_buffer_count
    }

    /// Returns the resolved set capacity per descriptor pool and layout.
    #[must_use]
    pub const fn descriptor_set_count(&self) -> usize {
        self.requested.descriptor_set_count
    }
}
