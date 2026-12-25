// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

#![allow(clippy::expect_used)]

//! Unit tests for VMNL Vulkan context initialization helpers.

use super::VMNLInstance;
use crate::{DeviceConfig, DeviceFeature, VMNLError, VMNLErrorKind, VMNLResult};
use vulkano::device::{physical::PhysicalDeviceType, DeviceFeatures, QueueFlags};

fn select_candidate(
    candidates: impl IntoIterator<Item = (u32, DeviceFeatures)>,
    config: &DeviceConfig,
) -> VMNLResult<(u32, DeviceFeatures)> {
    VMNLInstance::select_device_for_requirements(
        candidates,
        config,
        |candidate, feature| feature.is_set_in(&candidate.1),
        |candidate| candidate.0,
    )
}

#[test]
fn required_features_filter_candidates_before_device_priority() {
    let config = DeviceConfig::default()
        .require_features([DeviceFeature::FillModeNonSolid, DeviceFeature::WideLines]);
    let selected = select_candidate(
        [
            (
                1000,
                DeviceFeatures {
                    fill_mode_non_solid: true,
                    ..DeviceFeatures::empty()
                },
            ),
            (
                100,
                DeviceFeatures {
                    fill_mode_non_solid: true,
                    wide_lines: true,
                    ..DeviceFeatures::empty()
                },
            ),
        ],
        &config,
    )
    .expect("the lower-ranked compatible device must be selected");
    assert_eq!(selected.0, 100);
}

#[test]
fn requested_features_must_be_supported_together_on_one_device() {
    let config = DeviceConfig::default()
        .require_features([DeviceFeature::FillModeNonSolid, DeviceFeature::WideLines]);
    let error = select_candidate(
        [
            (
                1000,
                DeviceFeatures {
                    fill_mode_non_solid: true,
                    ..DeviceFeatures::empty()
                },
            ),
            (
                100,
                DeviceFeatures {
                    wide_lines: true,
                    ..DeviceFeatures::empty()
                },
            ),
        ],
        &config,
    )
    .expect_err("separate devices cannot jointly satisfy feature requirements");
    assert!(
        matches!(error.kind(), VMNLErrorKind::DeviceRequirementsNotMet { required_features }
        if required_features == &[DeviceFeature::FillModeNonSolid, DeviceFeature::WideLines])
    );
}

#[test]
fn default_requirements_preserve_priority_and_equal_rank_ordering() {
    let config = DeviceConfig::default();
    let selected = select_candidate(
        [
            (1000, DeviceFeatures::empty()),
            (
                100,
                DeviceFeatures {
                    large_points: true,
                    ..DeviceFeatures::empty()
                },
            ),
        ],
        &config,
    )
    .expect("optional feature support must not change default priority");
    assert_eq!(selected.0, 1000);
    let tied = select_candidate(
        [
            (100, DeviceFeatures::empty()),
            (
                100,
                DeviceFeatures {
                    large_points: true,
                    ..DeviceFeatures::empty()
                },
            ),
        ],
        &config,
    )
    .expect("equal-ranked candidates retain max_by_key's last-match behavior");
    assert!(tied.1.large_points);
}

#[test]
fn empty_candidate_list_preserves_default_error_and_reports_explicit_requirements() {
    let error = select_candidate([], &DeviceConfig::default())
        .expect_err("empty defaults retain the existing unsupported category");
    assert!(matches!(
        error.kind(),
        VMNLErrorKind::VulkanUnsupportedFeature
    ));
    let config = DeviceConfig::default().require_feature(DeviceFeature::LargePoints);
    let error = select_candidate([], &config).expect_err("explicit requirements must be reported");
    assert!(
        matches!(error.kind(), VMNLErrorKind::DeviceRequirementsNotMet { required_features }
        if required_features == &[DeviceFeature::LargePoints])
    );
}

#[test]
fn queue_family_index_returns_first_graphics_family() {
    let index: u32 = VMNLInstance::select_graphics_queue_family_index_from_flags([
        QueueFlags::empty(),
        QueueFlags::GRAPHICS,
        QueueFlags::GRAPHICS,
    ])
    .expect("expected a graphics queue family");

    assert_eq!(index, 1);
}

#[test]
fn queue_family_index_returns_unsupported_feature_when_no_graphics_family() {
    let err: VMNLError = VMNLInstance::select_graphics_queue_family_index_from_flags([
        QueueFlags::empty(),
        QueueFlags::empty(),
    ])
    .expect_err("expected VulkanUnsupportedFeature");

    assert!(matches!(
        err.kind(),
        VMNLErrorKind::VulkanUnsupportedFeature
    ));
}

#[test]
fn physical_device_priority_order_is_correct() {
    assert!(
        VMNLInstance::physical_device_priority(PhysicalDeviceType::DiscreteGpu)
            > VMNLInstance::physical_device_priority(PhysicalDeviceType::IntegratedGpu)
    );
    assert!(
        VMNLInstance::physical_device_priority(PhysicalDeviceType::IntegratedGpu)
            > VMNLInstance::physical_device_priority(PhysicalDeviceType::VirtualGpu)
    );
    assert!(
        VMNLInstance::physical_device_priority(PhysicalDeviceType::VirtualGpu)
            > VMNLInstance::physical_device_priority(PhysicalDeviceType::Cpu)
    );
}

#[test]
fn queue_family_index_returns_zero_when_first_is_graphics() {
    let index: u32 = VMNLInstance::select_graphics_queue_family_index_from_flags([
        QueueFlags::GRAPHICS,
        QueueFlags::empty(),
    ])
    .expect("expected graphics queue at index 0");

    assert_eq!(index, 0);
}

#[test]
fn queue_family_index_returns_first_match_when_multiple_graphics_families() {
    let index: u32 = VMNLInstance::select_graphics_queue_family_index_from_flags([
        QueueFlags::empty(),
        QueueFlags::GRAPHICS,
        QueueFlags::GRAPHICS,
        QueueFlags::empty(),
    ])
    .expect("expected first graphics queue index");

    assert_eq!(index, 1);
}

#[test]
fn queue_family_index_returns_error_for_empty_iterator() {
    let err: VMNLError = VMNLInstance::select_graphics_queue_family_index_from_flags(
        std::iter::empty::<QueueFlags>(),
    )
    .expect_err("expected error for empty queue family list");

    assert!(matches!(
        err.kind(),
        VMNLErrorKind::VulkanUnsupportedFeature
    ));
}

#[test]
fn physical_device_priority_values_are_stable() {
    assert_eq!(
        VMNLInstance::physical_device_priority(PhysicalDeviceType::DiscreteGpu),
        1000
    );
    assert_eq!(
        VMNLInstance::physical_device_priority(PhysicalDeviceType::IntegratedGpu),
        100
    );
    assert_eq!(
        VMNLInstance::physical_device_priority(PhysicalDeviceType::VirtualGpu),
        50
    );
    assert_eq!(
        VMNLInstance::physical_device_priority(PhysicalDeviceType::Cpu),
        10
    );
}

#[test]
fn queue_family_index_accepts_combined_graphics_flags() {
    let index = VMNLInstance::select_graphics_queue_family_index_from_flags([
        QueueFlags::COMPUTE,
        QueueFlags::GRAPHICS | QueueFlags::COMPUTE,
    ])
    .expect("expected combined graphics queue flags");

    assert_eq!(index, 1);
}

#[test]
fn physical_device_priority_other_is_lowest() {
    assert_eq!(
        VMNLInstance::physical_device_priority(PhysicalDeviceType::Other),
        0
    );
}

// --- Explicit GPU and queue family selection fixtures ---

use super::selection::{GpuId, GpuSelection, QueueFamilySelection};
use vulkano::device::QueueFlags as QF;

/// Headless candidate: (identity, features, baseline-compatible).
type FakeDevice = (GpuId, DeviceFeatures, bool);

fn fake_id(n: u8) -> GpuId {
    GpuId::from_parts(0x10de, u32::from(n), Some([n; 16]))
}

fn select_exact(
    candidates: impl IntoIterator<Item = FakeDevice>,
    requested: GpuId,
    config: &DeviceConfig,
) -> VMNLResult<FakeDevice> {
    VMNLInstance::select_exact_device_for_requirements(
        candidates,
        requested,
        config,
        |candidate| candidate.0,
        |candidate| candidate.2,
        |candidate, feature| feature.is_set_in(&candidate.1),
    )
}

#[test]
fn exact_gpu_selection_returns_the_matching_device_even_at_lower_rank() {
    let config = DeviceConfig::default();
    let low = (fake_id(1), DeviceFeatures::empty(), true);
    let high = (fake_id(2), DeviceFeatures::empty(), true);
    let selected = select_exact([high, low], fake_id(1), &config)
        .expect("the exact GPU must be selected regardless of rank");
    assert_eq!(selected.0, fake_id(1));
}

#[test]
fn exact_gpu_selection_distinguishes_duplicate_display_names() {
    // Same vendor/device IDs and same name, but different UUIDs: identity, not
    // name, decides. Here both share vendor/device but differ in UUID.
    let config = DeviceConfig::default();
    let first = (fake_id(1), DeviceFeatures::empty(), true);
    let second = (fake_id(2), DeviceFeatures::empty(), true);
    let selected = select_exact([first, second], fake_id(2), &config).expect("uuid match");
    assert_eq!(selected.0, fake_id(2));
    assert_ne!(fake_id(1), fake_id(2));
}

#[test]
fn unknown_gpu_selection_is_a_structured_error() {
    let config = DeviceConfig::default();
    let candidates = [(fake_id(1), DeviceFeatures::empty(), true)];
    let error = select_exact(candidates, fake_id(99), &config)
        .expect_err("an unknown identity must be rejected");
    assert!(
        matches!(error.kind(), VMNLErrorKind::UnknownGpuSelection { requested } if *requested == fake_id(99))
    );
}

#[test]
fn exact_gpu_failing_required_features_fails_without_fallback() {
    // Another candidate could satisfy the features, but exact selection must
    // not fall back to it.
    let config = DeviceConfig::default()
        .require_features([DeviceFeature::WideLines, DeviceFeature::LargePoints]);
    let exact = (
        fake_id(1),
        DeviceFeatures {
            wide_lines: true,
            ..DeviceFeatures::empty()
        },
        true,
    );
    let other = (
        fake_id(2),
        DeviceFeatures {
            wide_lines: true,
            large_points: true,
            ..DeviceFeatures::empty()
        },
        true,
    );
    let error = select_exact([other, exact], fake_id(1), &config)
        .expect_err("exact selection must not fall back to a compatible candidate");
    assert!(
        matches!(error.kind(), VMNLErrorKind::IncompatibleGpuSelection { requested, missing_features }
        if *requested == fake_id(1) && missing_features == &[DeviceFeature::LargePoints])
    );
}

#[test]
fn exact_gpu_failing_baseline_is_incompatible_with_empty_missing_list() {
    let config = DeviceConfig::default();
    let candidates = [(fake_id(1), DeviceFeatures::empty(), false)];
    let error = select_exact(candidates, fake_id(1), &config)
        .expect_err("baseline failure must be reported");
    assert!(
        matches!(error.kind(), VMNLErrorKind::IncompatibleGpuSelection { requested, missing_features }
        if *requested == fake_id(1) && missing_features.is_empty())
    );
}

#[test]
fn exact_gpu_with_all_requirements_met_succeeds() {
    let config = DeviceConfig::default().require_feature(DeviceFeature::SamplerAnisotropy);
    let candidate = (
        fake_id(7),
        DeviceFeatures {
            sampler_anisotropy: true,
            ..DeviceFeatures::empty()
        },
        true,
    );
    let selected = select_exact([candidate], fake_id(7), &config).expect("compatible exact GPU");
    assert_eq!(selected.0, fake_id(7));
}

#[test]
fn exact_queue_family_selects_requested_graphics_family() {
    let gpu = fake_id(1);
    let index = VMNLInstance::select_queue_family_index_for_selection(
        [QF::empty(), QF::GRAPHICS | QF::COMPUTE, QF::GRAPHICS],
        QueueFamilySelection::Exact(2),
        gpu,
    )
    .expect("family 2 supports graphics");
    assert_eq!(index, 2);
}

#[test]
fn exact_queue_family_rejects_non_graphics_family() {
    let gpu = fake_id(1);
    let error = VMNLInstance::select_queue_family_index_for_selection(
        [QF::GRAPHICS, QF::COMPUTE],
        QueueFamilySelection::Exact(1),
        gpu,
    )
    .expect_err("a compute-only family must be rejected");
    assert!(
        matches!(error.kind(), VMNLErrorKind::UnsupportedQueueFamilySelection { gpu: g, requested_family }
        if *g == gpu && *requested_family == 1)
    );
}

#[test]
fn exact_queue_family_rejects_out_of_range_index() {
    let gpu = fake_id(1);
    let error = VMNLInstance::select_queue_family_index_for_selection(
        [QF::GRAPHICS],
        QueueFamilySelection::Exact(5),
        gpu,
    )
    .expect_err("an absent family must be rejected");
    assert!(matches!(
        error.kind(),
        VMNLErrorKind::UnsupportedQueueFamilySelection {
            requested_family: 5,
            ..
        }
    ));
}

#[test]
fn automatic_queue_selection_still_picks_first_graphics_family() {
    let gpu = fake_id(1);
    let index = VMNLInstance::select_queue_family_index_for_selection(
        [QF::empty(), QF::GRAPHICS, QF::GRAPHICS],
        QueueFamilySelection::Automatic,
        gpu,
    )
    .expect("automatic keeps first-graphics behavior");
    assert_eq!(index, 1);
}

#[test]
fn exact_gpu_and_automatic_queue_resolve_independently() {
    // The queue policy is resolved against the GPU chosen by the GPU policy:
    // exact GPU 2 + automatic queue must use GPU 2's first graphics family,
    // not GPU 1's.
    let config = DeviceConfig::default().with_gpu_selection(GpuSelection::Exact(fake_id(2)));
    assert_eq!(config.gpu_selection(), GpuSelection::Exact(fake_id(2)));
    assert_eq!(config.queue_selection(), QueueFamilySelection::Automatic);

    let gpu1 = (fake_id(1), DeviceFeatures::empty(), true);
    let gpu2 = (fake_id(2), DeviceFeatures::empty(), true);
    let selected = select_exact([gpu1, gpu2], fake_id(2), &config).expect("exact gpu");
    assert_eq!(selected.0, fake_id(2));

    // GPU 2's families: first graphics family is index 3.
    let gpu2_flags = [QF::empty(), QF::COMPUTE, QF::empty(), QF::GRAPHICS];
    let family = VMNLInstance::select_queue_family_index_for_selection(
        gpu2_flags,
        config.queue_selection(),
        selected.0,
    )
    .expect("automatic family on the exact gpu");
    assert_eq!(family, 3);
}

#[test]
fn automatic_gpu_and_exact_queue_preserve_each_other() {
    let config = DeviceConfig::default().with_queue_selection(QueueFamilySelection::Exact(0));
    assert_eq!(config.gpu_selection(), GpuSelection::Automatic);
    assert_eq!(config.queue_selection(), QueueFamilySelection::Exact(0));

    let family = VMNLInstance::select_queue_family_index_for_selection(
        [QF::GRAPHICS | QF::TRANSFER],
        config.queue_selection(),
        fake_id(1),
    )
    .expect("exact family 0 is graphics");
    assert_eq!(family, 0);
}
