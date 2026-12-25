// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! GPU-backed checks comparing requested identities with the created device
//! and queue. These run only through `just test-gpu` on a Vulkan-capable
//! machine with a display server.

use vmnl_gpu_tests::gpu_test_guard;
use vmnl_graphics::{
    Context, DeviceConfig, GpuSelection, QueueFamilySelection, VMNLErrorKind, VMNLResult,
};

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn enumeration_lists_at_least_one_graphics_capable_candidate() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let candidates = Context::enumerate_gpu_candidates()?;
    assert!(!candidates.is_empty(), "expected at least one physical GPU");
    for candidate in &candidates {
        assert!(
            candidate
                .queue_families()
                .iter()
                .any(|family| family.supports_graphics()),
            "candidate {} has no graphics queue family",
            candidate.name()
        );
        assert!(
            candidate
                .queue_family(candidate.queue_families()[0].index())
                .is_some(),
            "queue_family lookup must round-trip"
        );
    }
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn exact_gpu_request_is_honored_and_inspectable() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let candidates = Context::enumerate_gpu_candidates()?;
    let id = candidates[0].id();
    let context = Context::builder()
        .device(DeviceConfig::default().with_gpu_selection(GpuSelection::Exact(id)))
        .build()?;
    assert_eq!(context.device_id(), id);
    assert_eq!(context.device_name(), candidates[0].name());
    let family = context.queue_family_info();
    assert_eq!(family.index(), context.queue_family_index());
    assert!(family.supports_graphics());
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn exact_queue_family_request_is_honored() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let candidates = Context::enumerate_gpu_candidates()?;
    let candidate = &candidates[0];
    let Some(family) = candidate
        .queue_families()
        .iter()
        .find(|family| family.supports_graphics())
    else {
        return Ok(());
    };
    let index = family.index();
    let context = Context::builder()
        .device(
            DeviceConfig::default()
                .with_gpu_selection(GpuSelection::Exact(candidate.id()))
                .with_queue_selection(QueueFamilySelection::Exact(index)),
        )
        .build()?;
    assert_eq!(context.device_id(), candidate.id());
    assert_eq!(context.queue_family_index(), index);
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn unknown_gpu_request_fails_with_structured_error() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let mut bogus = vmnl_graphics::GpuId::from_parts(0xffff, 0xffff, Some([0xff; 16]));
    for candidate in Context::enumerate_gpu_candidates()? {
        if candidate.id() != bogus {
            break;
        }
        bogus = vmnl_graphics::GpuId::from_parts(0xfffe, 0xfffe, Some([0xfe; 16]));
    }
    let error = Context::builder()
        .device(DeviceConfig::default().with_gpu_selection(GpuSelection::Exact(bogus)))
        .build()
        .map(|_| ())
        .expect_err("an unknown GPU identity must fail");
    assert!(matches!(
        error.kind(),
        VMNLErrorKind::UnknownGpuSelection { requested } if *requested == bogus
    ));
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn unsupported_queue_family_request_fails_with_structured_error() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let candidates = Context::enumerate_gpu_candidates()?;
    let candidate = &candidates[0];
    let bogus_family = candidate.queue_families().len() as u32 + 10;
    let error = Context::builder()
        .device(
            DeviceConfig::default()
                .with_gpu_selection(GpuSelection::Exact(candidate.id()))
                .with_queue_selection(QueueFamilySelection::Exact(bogus_family)),
        )
        .build()
        .map(|_| ())
        .expect_err("an absent queue family must fail");
    assert!(matches!(
        error.kind(),
        VMNLErrorKind::UnsupportedQueueFamilySelection { requested_family, .. }
        if *requested_family == bogus_family
    ));
    Ok(())
}
