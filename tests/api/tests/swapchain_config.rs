// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Headless public swapchain policy configuration.

use vmnl_graphics::{
    CompositeAlphaMode, CompositeAlphaPolicy, SwapchainConfig, SwapchainImageCount, VMNLErrorKind,
    Window,
};

#[test]
fn builder_exposes_independent_swapchain_policies_without_a_context() {
    let builder = Window::builder();
    assert_eq!(builder.swapchain_value(), SwapchainConfig::default());
    assert_eq!(
        builder.swapchain_value().image_count_value(),
        SwapchainImageCount::LegacyAuto
    );
    assert_eq!(
        builder.swapchain_value().composite_alpha_value(),
        CompositeAlphaPolicy::LegacyAuto
    );

    let config = SwapchainConfig::default()
        .image_count(SwapchainImageCount::Exact(3))
        .composite_alpha(CompositeAlphaPolicy::Exact(CompositeAlphaMode::Opaque));
    let builder = builder.swapchain(config);
    assert_eq!(builder.swapchain_value(), config);
    assert_eq!(
        builder.swapchain_value().image_count_value(),
        SwapchainImageCount::Exact(3)
    );
    assert_eq!(
        builder.swapchain_value().composite_alpha_value(),
        CompositeAlphaPolicy::Exact(CompositeAlphaMode::Opaque)
    );
}

#[test]
fn zero_image_count_has_a_structured_preflight_error() {
    for policy in [
        SwapchainImageCount::Exact(0),
        SwapchainImageCount::Minimum(0),
    ] {
        let result = SwapchainConfig::default().image_count(policy).validate();
        assert!(
            matches!(result, Err(error) if matches!(error.kind(), VMNLErrorKind::InvalidSwapchainImageCount { requested: 0 }))
        );
    }
}
