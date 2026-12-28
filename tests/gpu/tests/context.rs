// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! GPU context initialization contract through the public graphics API.

use vmnl_gpu_tests::gpu_test_guard;
use vmnl_graphics::{
    AllocatorConfig, Context, DeviceConfig, DeviceFeature, MemoryBlockSize, VMNLErrorKind,
    VMNLResult, Window,
};

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn allocator_settings_are_shared_and_used_by_rendering() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let requested = AllocatorConfig::default()
        .with_memory_block_size(MemoryBlockSize::Exact(8 * 1024 * 1024))
        .with_primary_buffer_count(2)
        .with_secondary_buffer_count(1)
        .with_descriptor_set_count(2);
    let context = Context::builder().allocators(requested).build()?;
    let clone = context.clone();
    assert_eq!(context.allocator_info(), clone.allocator_info());
    assert_eq!(context.allocator_info().requested(), requested);
    assert_eq!(context.allocator_info().primary_buffer_count(), 2);
    assert_eq!(context.allocator_info().secondary_buffer_count(), 1);
    assert_eq!(context.allocator_info().descriptor_set_count(), 2);
    assert!(context
        .allocator_info()
        .memory_block_sizes()
        .iter()
        .all(|&size| size == 8 * 1024 * 1024));
    drop(context);
    let mut window = Window::new(&clone)?;
    for _ in 0..4 {
        window.render().submit()?;
    }
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn rejected_device_dependent_allocator_request_releases_initialization() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let too_large = u64::MAX / 2;
    let request =
        AllocatorConfig::default().with_memory_block_size(MemoryBlockSize::Exact(too_large));
    let result = Context::builder().allocators(request).build();
    assert!(
        matches!(result, Err(ref error) if matches!(error.kind(), VMNLErrorKind::InvalidAllocatorConfig(_)))
    );
    let context = Context::new()?;
    let mut window = Window::new(&context)?;
    window.render().submit()
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn context_initializes_with_vulkan_and_glfw_support() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let _context = Context::new()?;
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn context_builder_preserves_defaults_and_enables_requested_features() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let defaults = Context::builder().build()?;
    let legacy = Context::new()?;
    let features = [
        DeviceFeature::FillModeNonSolid,
        DeviceFeature::WideLines,
        DeviceFeature::LargePoints,
    ];
    assert!(!defaults.device_name().is_empty());
    assert!(!legacy.device_name().is_empty());
    for feature in features {
        assert!(!defaults.is_device_feature_enabled(feature));
        assert!(!legacy.is_device_feature_enabled(feature));
    }
    let required: Vec<_> = features
        .into_iter()
        .filter(|&feature| defaults.is_device_feature_supported(feature))
        .collect();
    println!(
        "selected GPU: {}; requested features: {required:?}",
        defaults.device_name()
    );
    for &requested in &required {
        let individual = Context::builder()
            .device(DeviceConfig::default().require_feature(requested))
            .build()?;
        for feature in features {
            assert_eq!(
                individual.is_device_feature_enabled(feature),
                feature == requested
            );
        }
    }
    let configured = Context::builder()
        .device(DeviceConfig::default().require_features(required.iter().copied()))
        .build()?;
    let cloned = configured.clone();
    assert_eq!(configured.device_name(), cloned.device_name());
    for feature in features {
        assert_eq!(
            configured.is_device_feature_enabled(feature),
            required.contains(&feature)
        );
        assert_eq!(
            cloned.is_device_feature_enabled(feature),
            configured.is_device_feature_enabled(feature)
        );
        if required.contains(&feature) {
            assert!(configured.is_device_feature_supported(feature));
        }
    }
    let mut window = Window::new(&configured)?;
    window.render().submit()
}
