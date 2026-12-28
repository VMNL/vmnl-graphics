# `ContextBuilder`

## Public path and maturity

Import path: `vmnl_graphics::ContextBuilder`. Status: 0.1.0.

## Purpose and use cases

Prepares graphics-context initialization with explicit device feature requirements while preserving automatic GPU/queue selection.

## Public API

`device(DeviceConfig) -> Self`, `device_config() -> &DeviceConfig`, `allocators(AllocatorConfig) -> Self`, `allocator_config() -> AllocatorConfig`, and `build() -> VMNLResult<Context>`. Implements `Default`; derives `Clone` and `Debug`. `Context::builder()` constructs the default builder.

`texture_defaults(TextureDefaults)` sets the [texture default requests](texture/texture_defaults.md).
`raw_color_blend(ColorBlendOverrides)` sets [raw blend defaults](common/color_blend_overrides.md).
Inspect requests with `texture_defaults_config()` and `raw_color_blend_defaults()`.

## Construction, defaults, and validation

Defaults to `DeviceConfig::default()` with no optional feature request. `device` replaces the entire device configuration. Build requires the baseline device extensions and a graphics queue plus every requested feature on one physical device. Candidates are filtered before the existing type-based ranking; equal ranks remain dependent on backend enumeration order. No requirement is silently discarded.

Texture and blend fields start unset. Context build captures their CPU values. Resource and pipeline
builders validate their resolved configurations at their respective build boundaries.

Allocator configuration starts with the historical policy. Build validates capacities before GLFW initialization, then resolves block targets for the selected GPU before constructing the three allocators.

## Units, coordinates, and valid ranges

Features are discrete capability requirements. Memory block targets are bytes; command-buffer and descriptor-set capacities are counts per pool. Primary and descriptor-set capacities must be positive and fit in `u32`; secondary capacity may be zero. An exact block target must be positive and fit the selected memory heap and backend layout limit.

## Ownership, lifecycle, and threading

Owns CPU configuration; setters and build consume it. Cloning copies the configuration, not GPU objects. Build initializes GLFW on the application's platform thread and creates one complete context. The resulting `Context` retains its single-threaded shared ownership and creates no VMNL worker runtime.

## Errors, panics, and failure conditions

Build returns `DeviceRequirementsNotMet { required_features }` when no baseline-compatible GPU satisfies a nonempty request. The payload lists all requested features in first-request order; it does not claim each feature is individually unsupported everywhere. Empty defaults retain `VulkanUnsupportedFeature` if no compatible GPU exists. GLFW, instance enumeration/creation and device creation keep their existing error categories.

Invalid allocator requests return `InvalidAllocatorConfig`. CPU-representable requests that exceed a selected GPU heap fail after device creation. Temporary initialization objects are released on failure.

## Allocation, transfers, synchronization, and GPU cost

Configuration is CPU-only and may allocate for feature lists. Build initializes GLFW, creates a Vulkan instance, queries devices, creates the logical device/queue and allocators. Capability queries require the instance, so failure may follow instance creation but precede device creation. Temporary objects are released on failure. No initialization latency or allocation-count guarantee is specified.

## Platform, Vulkan, and display constraints

Uses the existing Vulkan/GLFW prerequisites. Requested capabilities must be supported by the chosen physical device. GPU identity and queue selection remain automatic.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::{Context, DeviceConfig, DeviceFeature};

fn main() -> vmnl_graphics::VMNLResult<()> {
    let context = Context::builder()
        .device(DeviceConfig::default().require_feature(DeviceFeature::WideLines))
        .build()?;
    assert!(context.is_device_feature_enabled(DeviceFeature::WideLines));
    Ok(())
}
```

Related: [`Context`](context.md), [`AllocatorConfig`](allocator_config.md), [`DeviceConfig`](device_config.md), and [`DeviceFeature`](device_feature.md).
