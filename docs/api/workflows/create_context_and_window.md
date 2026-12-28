# Create a context and window

1. Create one `Context` for the related graphics resources.
2. Configure a `WindowBuilder`; keep dimensions at least 64 pixels.
3. Build the window from that context.
4. Treat creation as GPU/display-dependent and propagate `VMNLResult`.

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::{Context, PresentMode, Window};

fn main() -> vmnl_graphics::VMNLResult<()> {
    let context = Context::new()?;
    let window = Window::builder()
        .title("VMNL")
        .size(1280, 720)
        .preferred_present_mode(PresentMode::Mailbox)
        .build(&context)?;
    drop(window);
    Ok(())
}
```

`Context` chooses the device automatically; equal-ranked selection is not deterministic. See [`Context`](../reference/context.md), [`WindowBuilder`](../reference/window/window_builder.md), and [`PresentMode`](../reference/window/present_mode.md).

## Configure context allocator pools

Build an `AllocatorConfig` on the CPU, then pass it to `ContextBuilder::allocators`. Inspect the request before build and the resolved settings after the GPU is selected. Pool capacities count objects per pool and can grow when a pool fills.

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::{AllocatorConfig, Context, MemoryBlockSize};
# fn main() -> vmnl_graphics::VMNLResult<()> {
let config = AllocatorConfig::default()
    .with_memory_block_size(MemoryBlockSize::Exact(8 * 1024 * 1024))
    .with_primary_buffer_count(8);
let builder = Context::builder().allocators(config);
assert_eq!(builder.allocator_config(), config);
let context = builder.build()?;
assert_eq!(context.allocator_info().requested(), config);
# Ok(())
# }
```

## Optional depth attachment

Pass a reusable `RenderTargetConfig` directly to `WindowBuilder::render_target`. The default stays color-only. Select an explicit depth-only format; unsupported requests fail rather than substituting a format or selecting another GPU.

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::{Context, DepthFormat, RenderTargetConfig, Window};
fn main() -> vmnl_graphics::VMNLResult<()> {
    let context = Context::new()?;
    let target = RenderTargetConfig::default()
        .depth(DepthFormat::D32Sfloat).clear_depth(1.0);
    target.validate()?; // Numeric validation; device support is checked at build.
    let window = Window::builder().render_target(target).build(&context)?;
    assert_eq!(window.render_target_config(), target);
    Ok(())
}
```

Each swapchain image receives a separate depth image/view, recreated at its actual framebuffer extent on resize. The depth attachment is cleared each frame and discarded afterwards; format and clear value stay fixed. This adds allocation cost at build/resize, with device memory preferred. High-level 2D always disables depth testing/writes; raw pipelines can opt in through `PipelineSpec::depth`. Reusing an image's depth attachment waits on its prior frame fence and may block the caller; no device-wide wait is added. See [`RenderTargetConfig`](../reference/window/render_target_config.md) for errors and lifecycle.

## Require optional device features

Pass a CPU-side `DeviceConfig` to `Context::builder().device(config)`. Configuration can be cloned for reuse; passing another config replaces the previous one. Without a config, `Context::builder().build()` preserves `Context::new()` defaults.

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::{Context, DeviceConfig, DeviceFeature};

fn main() -> vmnl_graphics::VMNLResult<()> {
    let context = Context::builder()
        .device(DeviceConfig::default().require_features([
            DeviceFeature::FillModeNonSolid,
            DeviceFeature::WideLines,
        ]))
        .build()?;
    println!("GPU: {}", context.device_name());
    assert!(context.is_device_feature_enabled(DeviceFeature::WideLines));
    Ok(())
}
```

Requirements filter GPUs before ranking and are mandatory together on one device. A lower-ranked compatible GPU can replace a higher-ranked incompatible candidate. No compatible device yields `DeviceRequirementsNotMet`; the caller must explicitly change requirements or the environment. Support reported by `is_device_feature_supported` is distinct from activation reported by `is_device_feature_enabled`; unrequested capabilities can be supported but disabled. Device limits still apply.

Run `just run raw_point_size` for a window that requires `LargePoints`. Verify that the three
points appear larger than a pixel on the selected device. Use the [pipeline scenarios](create_raw_pipeline.md#inspect-pipeline-state)
to check topology, culling and the other device feature requirements independently.
