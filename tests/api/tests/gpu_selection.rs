// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Headless contracts for explicit GPU and graphics queue family selection.

use vmnl_graphics::{
    Context, ContextBuilder, DeviceConfig, DeviceFeature, GpuId, GpuSelection, GpuType,
    QueueFamilySelection, VMNLError, VMNLErrorKind,
};

#[test]
fn device_config_defaults_to_automatic_selection() {
    let config = DeviceConfig::default();
    assert_eq!(config.gpu_selection(), GpuSelection::Automatic);
    assert_eq!(config.queue_selection(), QueueFamilySelection::Automatic);
    assert!(Context::builder()
        .device_config()
        .required_features()
        .is_empty());
    assert_eq!(
        ContextBuilder::default().device_config().gpu_selection(),
        GpuSelection::Automatic
    );
    assert_eq!(
        Context::builder().device_config().queue_selection(),
        QueueFamilySelection::Automatic
    );
}

#[test]
fn selection_policies_are_stored_independently() {
    let id = GpuId::from_parts(0x10de, 0x2684, Some([1; 16]));
    let config = DeviceConfig::default()
        .with_gpu_selection(GpuSelection::Exact(id))
        .with_queue_selection(QueueFamilySelection::Exact(2));
    assert_eq!(config.gpu_selection(), GpuSelection::Exact(id));
    assert_eq!(config.queue_selection(), QueueFamilySelection::Exact(2));

    // Setting one policy never rewrites the other.
    let gpu_only = DeviceConfig::default().with_gpu_selection(GpuSelection::Exact(id));
    assert_eq!(gpu_only.gpu_selection(), GpuSelection::Exact(id));
    assert_eq!(gpu_only.queue_selection(), QueueFamilySelection::Automatic);
    let queue_only = DeviceConfig::default().with_queue_selection(QueueFamilySelection::Exact(1));
    assert_eq!(queue_only.gpu_selection(), GpuSelection::Automatic);
    assert_eq!(queue_only.queue_selection(), QueueFamilySelection::Exact(1));
}

#[test]
fn selection_policies_combine_with_feature_requirements() {
    let id = GpuId::from_parts(0x8086, 0x9b41, None);
    let config = DeviceConfig::default()
        .require_features([DeviceFeature::WideLines, DeviceFeature::FillModeNonSolid])
        .with_gpu_selection(GpuSelection::Exact(id));
    assert_eq!(
        config.required_features(),
        &[DeviceFeature::WideLines, DeviceFeature::FillModeNonSolid]
    );
    assert_eq!(config.gpu_selection(), GpuSelection::Exact(id));
    assert_eq!(config.queue_selection(), QueueFamilySelection::Automatic);
}

#[test]
fn builder_device_replaces_the_whole_selection_config() {
    let first = DeviceConfig::default().with_queue_selection(QueueFamilySelection::Exact(3));
    let second = DeviceConfig::default()
        .require_feature(DeviceFeature::LargePoints)
        .with_gpu_selection(GpuSelection::Exact(GpuId::from_parts(1, 2, None)));
    let builder = Context::builder().device(first).device(second.clone());
    assert_eq!(
        builder.device_config().queue_selection(),
        QueueFamilySelection::Automatic
    );
    assert_eq!(
        builder.device_config().gpu_selection(),
        GpuSelection::Exact(GpuId::from_parts(1, 2, None))
    );
    assert_eq!(
        builder.device_config().required_features(),
        &[DeviceFeature::LargePoints]
    );
}

#[test]
fn gpu_id_identity_uses_vendor_device_and_uuid_not_the_name() {
    let a = GpuId::from_parts(0x10de, 0x2684, Some([1; 16]));
    let same = GpuId::from_parts(0x10de, 0x2684, Some([1; 16]));
    let other_uuid = GpuId::from_parts(0x10de, 0x2684, Some([2; 16]));
    let other_device = GpuId::from_parts(0x10de, 0x2685, Some([1; 16]));
    let no_uuid = GpuId::from_parts(0x10de, 0x2684, None);
    assert_eq!(a, same);
    assert_ne!(a, other_uuid);
    assert_ne!(a, other_device);
    assert_ne!(a, no_uuid);
    assert_eq!(a.vendor_id(), 0x10de);
    assert_eq!(a.device_id(), 0x2684);
    assert_eq!(a.device_uuid(), Some([1; 16]));
    assert_eq!(no_uuid.device_uuid(), None);
}

#[test]
fn gpu_type_classification_is_vmnl_owned() {
    assert_eq!(GpuType::Discrete, GpuType::Discrete);
    assert_ne!(GpuType::Discrete, GpuType::Cpu);
}

#[test]
fn selection_error_kinds_are_structured_and_displayed() {
    let id = GpuId::from_parts(0x10de, 0x2684, Some([9; 16]));
    let unknown = VMNLError::new(VMNLErrorKind::UnknownGpuSelection { requested: id });
    assert!(matches!(
        unknown.kind(),
        VMNLErrorKind::UnknownGpuSelection { requested } if *requested == id
    ));
    assert!(unknown.to_string().contains("unknown GPU selection"));

    let incompatible = VMNLError::new(VMNLErrorKind::IncompatibleGpuSelection {
        requested: id,
        missing_features: vec![DeviceFeature::WideLines],
    });
    assert!(
        matches!(incompatible.kind(), VMNLErrorKind::IncompatibleGpuSelection { requested, missing_features }
        if *requested == id && missing_features == &[DeviceFeature::WideLines])
    );
    assert!(incompatible.to_string().contains("incompatible"));

    let family = VMNLError::new(VMNLErrorKind::UnsupportedQueueFamilySelection {
        gpu: id,
        requested_family: 4,
    });
    assert!(
        matches!(family.kind(), VMNLErrorKind::UnsupportedQueueFamilySelection { gpu, requested_family }
        if *gpu == id && *requested_family == 4)
    );
    assert!(family.to_string().contains("queue family 4"));
}
