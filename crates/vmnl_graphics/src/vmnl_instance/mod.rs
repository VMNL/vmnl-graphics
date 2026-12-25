// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! `VMNLInstance` module of the VMNL library, encapsulating Vulkan context initialization and management.
//! This module defines the `VMNLInstance` struct, which represents the core Vulkan context used by the graphical part of the library.
//! It is responsible for initializing and managing Vulkan resources such as the Vulkan instance,
//! physical device, logical device, graphics queue, memory allocator, and command buffer allocator.
//! The `Context` struct serves as a high-level wrapper around `VMNLInstance`,
//! providing a user friendly interface for interacting with the Vulkan context
//! without exposing the underlying implementation details.

mod allocator;
mod config;
mod context;
mod device;
mod physical_device;
mod queue;
mod selection;
mod vulkan_instance;

#[cfg(test)]
mod tests;

use crate::{
    common::ColorBlendOverrides,
    glfw_runtime::GlfwRuntime,
    texture::{TextureDefaults, TextureRetirementRegistry},
    VMNLError, VMNLErrorKind, VMNLResult,
};
pub use config::{ContextBuilder, DeviceConfig, DeviceFeature, LineWidthLimits};
pub use context::Context;
pub use selection::{
    GpuCandidate, GpuId, GpuSelection, GpuType, QueueFamilyInfo, QueueFamilySelection,
};
use std::{cell::Cell, rc::Rc, sync::Arc};
use vulkano::{
    command_buffer::allocator::StandardCommandBufferAllocator,
    descriptor_set::allocator::StandardDescriptorSetAllocator,
    device::{physical::PhysicalDevice, Device, DeviceExtensions, Queue},
    instance::Instance,
    memory::allocator::StandardMemoryAllocator,
};

/// Represents the core Vulkan context used by the graphical part of the library.
///
/// Encapsulates the Vulkan instance, physical device, logical device, graphics queue,
/// memory allocator, and command buffer allocator. Responsible for initializing and
/// managing Vulkan resources required for rendering operations.
#[derive(Debug)]
pub(crate) struct VMNLInstance {
    /// Vulkan instance representing the connection to the Vulkan library.
    pub(crate) instance: Arc<Instance>,
    /// Selected physical device (GPU).
    pub(crate) physical_device: Arc<PhysicalDevice>,
    /// Identity of the selected physical device, resolved at creation.
    pub(crate) gpu_id: GpuId,
    /// Logical device representing the application's interface to the GPU.
    pub(crate) device: Arc<Device>,
    /// Device queue used for submitting GPU work.
    pub(crate) graphics_queue: Arc<Queue>,
    /// Index of the graphics queue family supporting graphics operations.
    pub(crate) graphics_queue_family_index: u32,
    /// Memory allocator used to manage GPU memory (Vulkano `StandardMemoryAllocator`).
    pub(crate) memory_allocator: Arc<StandardMemoryAllocator>,
    /// Command buffer allocator used to allocate and reuse command buffers.
    pub(crate) command_buffer_allocator: Arc<StandardCommandBufferAllocator>,
    /// Descriptor set allocator used to bind raw shader resources.
    pub(crate) descriptor_set_allocator: Arc<StandardDescriptorSetAllocator>,
    /// GLFW context used for window management and input handling.
    pub(crate) glfw: Rc<GlfwRuntime>,
    /// Whether layout-dependent key-name queries are safe for the active backend.
    pub(crate) keyboard_name_queries_ready: Cell<bool>,
    /// Deferred texture images remain alive here until upload completion is observed.
    pub(crate) texture_retirements: TextureRetirementRegistry,
    pub(crate) texture_defaults: TextureDefaults,
    pub(crate) raw_color_blend_defaults: ColorBlendOverrides,
}

impl VMNLInstance {
    /// Initializes the `VMNLInstance` by creating the Vulkan instance, selecting a physical device,
    /// creating a logical device, and setting up memory and command buffer allocators.
    ///
    /// Returns a `VMNLResult<Self>` containing the initialized `VMNLInstance` on success.
    ///
    /// # Source
    /// <https://vulkano.rs/02-initialization/01-initialization.html#creating-an-instance>
    #[must_use = "VMNLInstance is required for Context initialization"]
    pub(crate) fn new(
        device_config: &DeviceConfig,
        texture_defaults: TextureDefaults,
        raw_color_blend_defaults: ColorBlendOverrides,
    ) -> VMNLResult<Self> {
        log::debug!("initializing VMNL instance");
        let glfw = GlfwRuntime::acquire(None)?;
        log::debug!(
            "initialized GLFW {} backend",
            crate::glfw_backend::backend_name(glfw.glfw())
        );
        let keyboard_name_queries_ready =
            Cell::new(glfw.glfw().get_platform() != glfw::Platform::Wayland);
        let instance: Arc<Instance> = Self::create_instance(glfw.glfw())?;
        let device_extensions: DeviceExtensions = DeviceExtensions {
            khr_swapchain: true,
            ..DeviceExtensions::empty()
        };
        let physical_device: Arc<PhysicalDevice> =
            Self::select_physical_device(&instance, &device_extensions, device_config)?;
        let gpu_id = GpuId::from_physical_device(&physical_device);
        let properties = physical_device.properties();
        log::debug!(
            "selected physical device: {} ({:?})",
            properties.device_name,
            properties.device_type
        );
        let graphics_queue_family_index: u32 = Self::select_graphics_queue_family_index(
            &physical_device,
            device_config.queue_selection(),
            gpu_id,
        )?;
        log::debug!("selected graphics queue family: {graphics_queue_family_index}");
        let (device, graphics_queue): (Arc<Device>, Arc<Queue>) = Self::create_device(
            &physical_device,
            graphics_queue_family_index,
            &device_extensions,
            device_config,
        )?;
        let memory_allocator = Self::create_memory_allocator(&device);
        let command_buffer_allocator = Self::create_command_buffer_allocator(&device);
        let descriptor_set_allocator = Self::create_descriptor_set_allocator(&device);

        log::debug!("initialized VMNL instance");
        Ok(Self {
            instance,
            physical_device,
            gpu_id,
            device,
            graphics_queue,
            graphics_queue_family_index,
            memory_allocator,
            command_buffer_allocator,
            descriptor_set_allocator,
            glfw,
            keyboard_name_queries_ready,
            texture_retirements: TextureRetirementRegistry::default(),
            texture_defaults,
            raw_color_blend_defaults,
        })
    }

    /// Enumerates the physical GPU candidates visible to a fresh Vulkan instance.
    ///
    /// This acquires the shared GLFW runtime and creates a temporary Vulkan
    /// instance to list devices and their queue families, then releases both.
    /// Returned identifiers are valid for the lifetime of that temporary
    /// instance; [`ContextBuilder::build`](super::ContextBuilder::build)
    /// revalidates an exact request against the devices visible to its own
    /// instance. Enumeration therefore requires native GLFW and Vulkan
    /// initialization and can fail before any candidate is returned.
    pub(crate) fn enumerate_gpu_candidates() -> VMNLResult<Vec<GpuCandidate>> {
        let glfw = GlfwRuntime::acquire(None)?;
        let instance: Arc<Instance> = Self::create_instance(glfw.glfw())?;
        let candidates = instance
            .enumerate_physical_devices()
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanInitFailed))?
            .map(|device| GpuCandidate::from_physical_device(&device))
            .collect();
        Ok(candidates)
    }
}

impl Drop for VMNLInstance {
    fn drop(&mut self) {
        log::trace!("dropping VMNL instance");
        self.texture_retirements.drain();
    }
}
