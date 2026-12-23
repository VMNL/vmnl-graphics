# Swapchain buffering and composition

## Public path and maturity

`vmnl_graphics::{SwapchainConfig, SwapchainImageCount, SwapchainInfo, CompositeAlphaPolicy, CompositeAlphaMode, PresentModeRequest}`. Status: 0.2.0 development capability.

## Purpose and use cases

Configure presentable image count and surface composition independently of presentation mode. Inspect the last installed swapchain without querying the driver.

## Public API

`SwapchainConfig::default().image_count(policy).composite_alpha(policy)` configures a window through `WindowBuilder::swapchain`. `swapchain_value()` reads the request before build. `Window::swapchain_info()` copies the last installed snapshot. It exposes `requested()`, `creation_minimum()`, `image_count()`, `composite_alpha()`, `present_request()`, `present_mode()`, and `used_present_fallback()`.

`SwapchainImageCount` has `LegacyAuto`, `Minimum(u32)` and `Exact(u32)`. `CompositeAlphaPolicy` has `LegacyAuto` and `Exact(CompositeAlphaMode)`. Modes are `Opaque`, `PreMultiplied`, `PostMultiplied`, and `Inherit`. `PresentModeRequest` reports `Auto`, `Strict(PresentMode)` or `Preferred(PresentMode)` from the existing builder methods.

## Construction, defaults, and validation

The image default starts with a Vulkan creation minimum of 2 and clamps to surface limits. On recreation it starts from the last creation minimum before clamping. `Minimum(n)` accepts a higher surface minimum but rejects a request above the surface maximum. `Exact(n)` must be within reported limits and must match the number actually created by the driver. Both explicit policies reject zero before native window creation. A Vulkan minimum is a lower bound, so `creation_minimum()` and `image_count()` can differ.

The alpha default takes the first supported flag in the backend's historical order. An exact mode must be supported. Composition is independent of the surface format and color space. No pixel conversion occurs: premultiplied pixels must already have color channels multiplied by alpha; postmultiplied pixels are multiplied by the compositor. `Inherit` delegates behavior to native window-system configuration, which VMNL does not set.

Presentation defaults to `PresentMode::Auto`: Mailbox, Immediate, FifoRelaxed, then Fifo. Explicit `present_mode` is strict; `preferred_present_mode` may fall back to the automatic order. The request, selected mode and fallback flag are independently inspectable. Recreation rechecks the original request using a fresh mode query. If Vulkano's cached inventory
rejects a newly supported mode, VMNL retries through its lower-level recreation API only after
all other applicable validation has succeeded; unsupported modes and other validation errors
remain errors.

## Units, coordinates, and valid ranges

Image counts are positive `u32` counts of swapchain images, not frames in flight or a latency guarantee. Surface minimum and optional maximum bound valid creation requests. Composition modes have no numeric unit.

## Ownership, lifecycle, and threading

The builder owns a copied configuration. A window owns its swapchain, framebuffers and optional depth images. `SwapchainInfo` is a copied snapshot of the last completely installed generation. During a pending or failed recreation it may describe the prior generation and does not promise that rendering is possible. Use the window on its platform-compatible thread.

## Errors, panics, and failure conditions

`InvalidSwapchainImageCount` rejects zero. `SwapchainImageCountUnavailable` reports an impossible count against current surface limits. `CompositeAlphaUnavailable` reports unsupported composition. Strict presentation rejection remains `VulkanUnsupportedFeature`. `SwapchainImageCountMismatch` reports an exact request and a different post-creation driver result. On initial creation the candidate is dropped; on recreation, the old swapchain is retired and the window requires rebuilding. A recreation failure before native replacement can be retried when the surface becomes valid again. A native replacement failure after retirement also requires a new window. The `Window` retains in-flight owners through destruction.

## Allocation, transfers, synchronization, and GPU cost

Setters and getters perform no GPU work. Build queries surface capabilities, supported modes and formats, then creates the swapchain and resources per actual image. Exact-count verification occurs after allocation and may discard a newly created swapchain. Resize, out-of-date recovery and restoration may query again and recreate the swapchain, framebuffers and optional depth images. Frame uniforms allocated for an old image count must be rebuilt with their `Resources` after a count change. No performance or latency gain is guaranteed.

## Platform, Vulkan, and display constraints

Counts, alpha modes and presentation modes depend on the surface, GPU, driver and compositor. Transparent composition requires a compatible compositor and application-supplied alpha values. A minimized window with a zero framebuffer extent defers recreation.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::{Context, SwapchainConfig, SwapchainImageCount, Window};

fn main() -> vmnl_graphics::VMNLResult<()> {
    let context = Context::new()?;
    let window = Window::builder()
        .swapchain(SwapchainConfig::default().image_count(SwapchainImageCount::Minimum(2)))
        .build(&context)?;
    let info = window.swapchain_info();
    assert!(info.image_count() >= info.creation_minimum());
    Ok(())
}
```

See [`PresentMode`](present_mode.md), [surface color](surface_color.md), [frame uniforms](../raw/uniforms/frame_uniform.md), and the [`window_swapchain` example](../../../../examples/window/swapchain/src/main.rs).
