// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Inspect swapchain policies across resize and optional transparent composition.

use vmnl_graphics::{
    CompositeAlphaMode, CompositeAlphaPolicy, Context, Key, PresentMode, SwapchainConfig,
    SwapchainImageCount, VMNLErrorKind, VMNLResult, Window,
};

fn main() -> VMNLResult<()> {
    let context = Context::new()?;
    let alpha = if std::env::var_os("VMNL_ALPHA_POST_MULTIPLIED").is_some() {
        CompositeAlphaPolicy::Exact(CompositeAlphaMode::PostMultiplied)
    } else {
        CompositeAlphaPolicy::LegacyAuto
    };
    let config = SwapchainConfig::default()
        .image_count(SwapchainImageCount::Minimum(2))
        .composite_alpha(alpha);
    let mut window = Window::builder()
        .size(640, 480)
        .swapchain(config)
        .preferred_present_mode(PresentMode::Mailbox)
        .set_clear_color([30, 60, 100, 128])
        .build(&context)?;
    let mut previous = window.swapchain_info();
    println!("Initial: {previous:?}");
    println!("Resize, minimize and restore the window; press Escape to close.");
    while window.is_open() {
        for _ in window.poll_events() {}
        if window.input().keyboard().is_pressed(Key::Escape) {
            break;
        }
        match window.render().submit() {
            Err(error) if matches!(error.kind(), VMNLErrorKind::VulkanOutOfDate) => continue,
            result => result?,
        }
        let current = window.swapchain_info();
        if current != previous {
            println!("Installed: {current:?}");
            previous = current;
        }
    }
    Ok(())
}
