// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Physical device submodule for VMNL Vulkan initialization.
//!
//! This module ranks and selects a Vulkan physical device compatible with the
//! required extensions, graphics queue support, and requested device features.

use super::{DeviceConfig, DeviceFeature, GpuId, GpuSelection, VMNLInstance};
use crate::{VMNLError, VMNLErrorKind, VMNLResult};
use std::sync::Arc;
use vulkano::{
    device::{
        physical::{PhysicalDevice, PhysicalDeviceType},
        DeviceExtensions, QueueFlags,
    },
    instance::Instance,
};

impl VMNLInstance {
    /// Assigns a priority value to a physical device type for selection purposes.
    /// Discrete GPUs are given the highest priority, followed by integrated GPUs, virtual GPUs, and CPUs.
    ///
    /// Returns a `u32` priority value, where higher values indicate a more preferred device type.
    ///
    /// # Arguments
    /// - `device_type`: The type of the physical device (e.g. `DiscreteGpu`, `IntegratedGpu`, etc.).
    #[inline]
    #[must_use = "physical device priority is used for device selection and should be stable"]
    pub(super) const fn physical_device_priority(device_type: PhysicalDeviceType) -> u32 {
        match device_type {
            PhysicalDeviceType::DiscreteGpu => 1000,
            PhysicalDeviceType::IntegratedGpu => 100,
            PhysicalDeviceType::VirtualGpu => 50,
            PhysicalDeviceType::Cpu => 10,
            _ => 0,
        }
    }

    /// Selects a suitable physical device based on required extensions, graphics support and features.
    ///
    /// Returns an `Arc<PhysicalDevice>` pointing to the selected physical device.
    ///
    /// # Arguments
    /// - `instance`: Reference to the Vulkan instance used to enumerate physical devices.
    /// - `required_extensions`: Device extensions that the selected physical device must support.
    /// - `device_config`: Features that must be supported together before device ranking.
    ///
    /// # Source
    /// <https://vulkano.rs/02-initialization/01-initialization.html#enumerating-physical-devices>
    #[must_use = "physical device is required for device initialization"]
    pub(super) fn select_physical_device(
        instance: &Arc<Instance>,
        required_extensions: &DeviceExtensions,
        device_config: &DeviceConfig,
    ) -> VMNLResult<Arc<PhysicalDevice>> {
        let devices: Vec<Arc<PhysicalDevice>> = instance
            .enumerate_physical_devices()
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanInitFailed))?
            .collect();
        let baseline = |physical_device: &&Arc<PhysicalDevice>| {
            physical_device
                .supported_extensions()
                .contains(required_extensions)
                && physical_device
                    .queue_family_properties()
                    .iter()
                    .any(|queue| queue.queue_flags.contains(QueueFlags::GRAPHICS))
        };
        let supports = |physical_device: &&Arc<PhysicalDevice>, feature: DeviceFeature| {
            feature.is_set_in(physical_device.supported_features())
        };

        match device_config.gpu_selection() {
            GpuSelection::Automatic => Self::select_device_for_requirements(
                devices.iter().filter(|device| baseline(device)),
                device_config,
                supports,
                |physical_device| {
                    Self::physical_device_priority(physical_device.properties().device_type)
                },
            )
            .map(std::clone::Clone::clone),
            GpuSelection::Exact(requested) => Self::select_exact_device_for_requirements(
                devices.iter(),
                requested,
                device_config,
                |device| GpuId::from_physical_device(device),
                baseline,
                supports,
            )
            .map(std::clone::Clone::clone),
        }
    }

    /// Resolves an exact GPU request against enumerated candidates.
    ///
    /// The request fails with a structured error when no candidate carries the
    /// requested identity, or when the identified GPU fails the baseline
    /// extension/graphics-queue requirement or a requested feature. It never
    /// falls back to another candidate.
    pub(super) fn select_exact_device_for_requirements<T>(
        candidates: impl IntoIterator<Item = T>,
        requested: GpuId,
        device_config: &DeviceConfig,
        id_of: impl Fn(&T) -> GpuId,
        baseline_ok: impl Fn(&T) -> bool,
        supports: impl Fn(&T, DeviceFeature) -> bool,
    ) -> VMNLResult<T> {
        let exact = candidates
            .into_iter()
            .find(|candidate| id_of(candidate) == requested)
            .ok_or_else(|| VMNLError::new(VMNLErrorKind::UnknownGpuSelection { requested }))?;
        let missing_features: Vec<DeviceFeature> = device_config
            .required_features()
            .iter()
            .copied()
            .filter(|&feature| !supports(&exact, feature))
            .collect();
        if !baseline_ok(&exact) || !missing_features.is_empty() {
            return Err(VMNLError::new(VMNLErrorKind::IncompatibleGpuSelection {
                requested,
                missing_features,
            }));
        }
        Ok(exact)
    }

    /// Ranks candidates that satisfy the complete requested feature set.
    ///
    /// The caller supplies feature inspection and device ranking for the candidate type.
    pub(super) fn select_device_for_requirements<T>(
        candidates: impl IntoIterator<Item = T>,
        device_config: &DeviceConfig,
        supports: impl Fn(&T, DeviceFeature) -> bool,
        priority: impl Fn(&T) -> u32,
    ) -> VMNLResult<T> {
        candidates
            .into_iter()
            .filter(|candidate| {
                device_config
                    .required_features()
                    .iter()
                    .all(|&feature| supports(candidate, feature))
            })
            .max_by_key(priority)
            .ok_or_else(|| {
                let required_features = device_config.required_features();
                VMNLError::new(if required_features.is_empty() {
                    VMNLErrorKind::VulkanUnsupportedFeature
                } else {
                    VMNLErrorKind::DeviceRequirementsNotMet {
                        required_features: required_features.to_vec(),
                    }
                })
            })
    }
}
