// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! VMNL-owned types for explicit GPU and graphics queue family selection.
//!
//! These types let clients enumerate physical-device candidates, request an
//! exact GPU or graphics queue family, and inspect the resolved choice without
//! depending on Vulkano.

use vulkano::device::{physical::PhysicalDevice, physical::PhysicalDeviceType, QueueFlags};

/// Unambiguous identity of a physical GPU.
///
/// The identity combines the PCI vendor and device IDs with the Vulkan device
/// UUID when the driver reports one. Two GPUs that share a display name still
/// have distinct identities, because the UUID differs per physical device.
///
/// Identifiers are obtained from [`Context::enumerate_gpu_candidates`](super::Context::enumerate_gpu_candidates) and
/// remain valid for the lifetime of the Vulkan instance that produced them;
/// a later [`ContextBuilder::build`](super::ContextBuilder::build) revalidates an exact request against the
/// devices visible to its own instance. An identifier is not a stable
/// cross-process or cross-boot handle: drivers may renumber devices, so do not
/// persist it as a long-term preference without a named fallback policy.
///
/// # Example
///
/// ```rust
/// use vmnl_graphics::GpuId;
///
/// let id = GpuId::from_parts(0x10de, 0x2684, Some([7; 16]));
/// assert_eq!(id.vendor_id(), 0x10de);
/// assert_eq!(id.device_id(), 0x2684);
/// assert_eq!(id.device_uuid(), Some([7; 16]));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GpuId {
    vendor_id: u32,
    device_id: u32,
    device_uuid: Option<[u8; 16]>,
}

impl GpuId {
    /// Builds an identity from its raw parts.
    ///
    /// This is the same triple reported by Vulkan physical-device properties.
    /// It is public so clients can compare, store, and construct identities in
    /// tests; forging an identity only selects a device if it matches a real
    /// enumerated GPU.
    ///
    /// # Arguments
    ///
    /// - `vendor_id`: PCI vendor ID of the GPU.
    /// - `device_id`: PCI device ID of the GPU.
    /// - `device_uuid`: Vulkan device UUID, if the driver reports one.
    #[must_use]
    pub const fn from_parts(vendor_id: u32, device_id: u32, device_uuid: Option<[u8; 16]>) -> Self {
        Self {
            vendor_id,
            device_id,
            device_uuid,
        }
    }

    /// Returns the PCI vendor ID of the GPU.
    #[must_use]
    pub const fn vendor_id(&self) -> u32 {
        self.vendor_id
    }

    /// Returns the PCI device ID of the GPU.
    #[must_use]
    pub const fn device_id(&self) -> u32 {
        self.device_id
    }

    /// Returns the Vulkan device UUID, if the driver reports one.
    ///
    /// Drivers without UUID support report `None`; such devices are identified
    /// by the vendor/device ID pair alone, which can collide for two identical
    /// cards on old drivers.
    #[must_use]
    pub const fn device_uuid(&self) -> Option<[u8; 16]> {
        self.device_uuid
    }

    pub(crate) fn from_physical_device(device: &PhysicalDevice) -> Self {
        let properties = device.properties();
        Self::from_parts(
            properties.vendor_id,
            properties.device_id,
            properties.device_uuid,
        )
    }
}

/// VMNL-owned classification of a physical GPU, mirroring the ranking input.
///
/// The variant order matches the automatic ranking preference:
/// discrete GPUs rank highest, CPUs lowest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GpuType {
    /// Dedicated graphics card.
    Discrete,
    /// GPU integrated into the CPU package.
    Integrated,
    /// Virtualized GPU provided by a hypervisor.
    Virtual,
    /// Software rasterizer running on the CPU.
    Cpu,
    /// Any other device type.
    Other,
}

impl GpuType {
    pub(crate) const fn from_physical_device_type(device_type: PhysicalDeviceType) -> Self {
        match device_type {
            PhysicalDeviceType::DiscreteGpu => Self::Discrete,
            PhysicalDeviceType::IntegratedGpu => Self::Integrated,
            PhysicalDeviceType::VirtualGpu => Self::Virtual,
            PhysicalDeviceType::Cpu => Self::Cpu,
            _ => Self::Other,
        }
    }
}

/// Capabilities of one queue family of a physical GPU.
///
/// Queue families are identified by their index within the owning GPU; the
/// index alone is only meaningful together with the GPU identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueFamilyInfo {
    index: u32,
    queue_count: u32,
    supports_graphics: bool,
    supports_compute: bool,
    supports_transfer: bool,
    timestamp_valid_bits: Option<u32>,
}

impl QueueFamilyInfo {
    pub(crate) fn from_queue_family_properties(
        index: u32,
        properties: &vulkano::device::QueueFamilyProperties,
    ) -> Self {
        Self {
            index,
            queue_count: properties.queue_count,
            supports_graphics: properties.queue_flags.contains(QueueFlags::GRAPHICS),
            supports_compute: properties.queue_flags.contains(QueueFlags::COMPUTE),
            supports_transfer: properties.queue_flags.contains(QueueFlags::TRANSFER),
            timestamp_valid_bits: properties.timestamp_valid_bits,
        }
    }

    /// Returns the family index within the owning GPU.
    #[must_use]
    pub const fn index(&self) -> u32 {
        self.index
    }

    /// Returns the number of queues available in this family (at least 1).
    #[must_use]
    pub const fn queue_count(&self) -> u32 {
        self.queue_count
    }

    /// Returns whether this family supports graphics operations.
    #[must_use]
    pub const fn supports_graphics(&self) -> bool {
        self.supports_graphics
    }

    /// Returns whether this family supports compute operations.
    #[must_use]
    pub const fn supports_compute(&self) -> bool {
        self.supports_compute
    }

    /// Returns whether this family supports transfer operations.
    #[must_use]
    pub const fn supports_transfer(&self) -> bool {
        self.supports_transfer
    }

    /// Returns the timestamp precision in bits, if timestamps are supported.
    #[must_use]
    pub const fn timestamp_valid_bits(&self) -> Option<u32> {
        self.timestamp_valid_bits
    }
}

/// One enumerated physical GPU with its capabilities.
///
/// Produced by [`Context::enumerate_gpu_candidates`](super::Context::enumerate_gpu_candidates). The display name is
/// diagnostic only; use [`GpuCandidate::id`] for selection, because names can
/// repeat across identical GPUs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuCandidate {
    id: GpuId,
    name: String,
    gpu_type: GpuType,
    queue_families: Vec<QueueFamilyInfo>,
}

impl GpuCandidate {
    pub(crate) fn from_physical_device(device: &PhysicalDevice) -> Self {
        let properties = device.properties();
        Self {
            id: GpuId::from_physical_device(device),
            name: properties.device_name.clone(),
            gpu_type: GpuType::from_physical_device_type(properties.device_type),
            queue_families: device
                .queue_family_properties()
                .iter()
                .enumerate()
                .map(|(index, family)| {
                    QueueFamilyInfo::from_queue_family_properties(
                        u32::try_from(index).unwrap_or(u32::MAX),
                        family,
                    )
                })
                .collect(),
        }
    }

    /// Returns the unambiguous identity used for exact selection.
    #[must_use]
    pub const fn id(&self) -> GpuId {
        self.id
    }

    /// Returns the driver-reported display name. Diagnostic only; not unique.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the VMNL classification of the GPU.
    #[must_use]
    pub const fn gpu_type(&self) -> GpuType {
        self.gpu_type
    }

    /// Returns all queue families of this GPU, ordered by family index.
    #[must_use]
    pub fn queue_families(&self) -> &[QueueFamilyInfo] {
        &self.queue_families
    }

    /// Returns the queue family with the given index, if present.
    #[must_use]
    pub fn queue_family(&self, index: u32) -> Option<&QueueFamilyInfo> {
        self.queue_families
            .iter()
            .find(|family| family.index == index)
    }
}

/// Policy for choosing the physical GPU when building a [`Context`](super::Context).
///
/// The default is [`GpuSelection::Automatic`], which preserves the existing
/// device-type ranking and backend enumeration tie order. An exact request is
/// honored or rejected with a structured error; it never falls back to another
/// GPU.
///
/// # Example
///
/// ```rust
/// use vmnl_graphics::{DeviceConfig, GpuId, GpuSelection};
///
/// let id = GpuId::from_parts(0x10de, 0x2684, None);
/// let config = DeviceConfig::default().with_gpu_selection(GpuSelection::Exact(id));
/// assert_eq!(config.gpu_selection(), GpuSelection::Exact(id));
/// assert_eq!(DeviceConfig::default().gpu_selection(), GpuSelection::Automatic);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GpuSelection {
    /// Rank compatible GPUs by device type and pick the best; equal ranks
    /// follow backend enumeration order.
    #[default]
    Automatic,
    /// Require exactly this GPU. Fails with a structured error when the GPU is
    /// unknown, lacks the baseline extensions or a graphics queue family, or
    /// does not support every required feature.
    Exact(GpuId),
}

/// Policy for choosing the graphics queue family on the selected GPU.
///
/// The default is [`QueueFamilySelection::Automatic`], which picks the first
/// queue family supporting graphics operations. The family index is resolved
/// against the GPU chosen by [`GpuSelection`], so the two policies stay
/// independent. An exact request is honored or rejected with a structured
/// error; it never falls back to another family.
///
/// # Example
///
/// ```rust
/// use vmnl_graphics::{DeviceConfig, QueueFamilySelection};
///
/// let config = DeviceConfig::default().with_queue_selection(QueueFamilySelection::Exact(2));
/// assert_eq!(config.queue_selection(), QueueFamilySelection::Exact(2));
/// assert_eq!(
///     DeviceConfig::default().queue_selection(),
///     QueueFamilySelection::Automatic
/// );
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum QueueFamilySelection {
    /// Pick the first queue family of the selected GPU that supports graphics.
    #[default]
    Automatic,
    /// Require exactly this family index on the selected GPU. Fails with a
    /// structured error when the family is absent or lacks graphics support.
    Exact(u32),
}
