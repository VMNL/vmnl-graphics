# `DeviceConfig`

## Public path and maturity

Import path: `vmnl_graphics::DeviceConfig`. Status: 0.1.0.

## Purpose and use cases

Stores reusable CPU-side feature requirements passed to `ContextBuilder::device`.

## Public API

`require_feature(DeviceFeature) -> Self`, `require_features(impl IntoIterator<Item = DeviceFeature>) -> Self`, and `required_features() -> &[DeviceFeature]`. GPU and queue policies: `with_gpu_selection(GpuSelection) -> Self`, `gpu_selection() -> GpuSelection`, `with_queue_selection(QueueFamilySelection) -> Self`, and `queue_selection() -> QueueFamilySelection`. Implements `Default`; derives `Clone` and `Debug`. Fields are private.

## Construction, defaults, and validation

Default requirements are empty and both selection policies are automatic. Feature setters accumulate requirements without duplicates, preserving first-request order. The selection setters are independent: setting one never rewrites the other. They do not probe hardware. Hardware validation and activation occur when the owning `ContextBuilder` builds. Every requested feature is mandatory; a new default config can replace a previous requirement set through `ContextBuilder::device`. An exact GPU or queue family is revalidated at build time and fails with a structured error instead of falling back.

## Units, coordinates, and valid ranges

Discrete `DeviceFeature` values. Requesting a feature does not override numeric limits such as supported line widths or point sizes.

## Ownership, lifecycle, and threading

Owns a feature list without backend handles. Setters consume and return it. Cloning copies CPU configuration for reuse by another builder; it does not acquire a device. The getter borrows an immutable slice.

## Errors, panics, and failure conditions

Configuration itself returns no hardware error. A later build can reject requirements with `DeviceRequirementsNotMet`, reject an exact GPU with `UnknownGpuSelection` or `IncompatibleGpuSelection`, reject an exact queue family with `UnsupportedQueueFamilySelection`, or fail during initialization.

## Allocation, transfers, synchronization, and GPU cost

Adding new features may allocate CPU memory; cloning copies the list. Reads do not allocate. Configuration initializes neither GLFW nor Vulkan and performs no GPU submission or waiting.

## Platform, Vulkan, and display constraints

Configuration is headless. Activation requires an operational graphics context and one physical device supporting the complete requirement set.

## Example and related types

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::{Context, DeviceConfig, DeviceFeature, GpuId, GpuSelection, QueueFamilySelection};

let config = DeviceConfig::default()
    .require_features([DeviceFeature::WideLines, DeviceFeature::LargePoints])
    .require_feature(DeviceFeature::WideLines)
    .with_gpu_selection(GpuSelection::Exact(GpuId::from_parts(0x10de, 0x2684, None)));
assert_eq!(config.required_features(), &[DeviceFeature::WideLines, DeviceFeature::LargePoints]);
assert_eq!(config.queue_selection(), QueueFamilySelection::Automatic);
let builder = Context::builder().device(config);
assert_eq!(builder.device_config().required_features().len(), 2);
```

Related: [`ContextBuilder`](context_builder.md), [`Context`](context.md), [`DeviceFeature`](device_feature.md), [`GpuSelection`](gpu_selection.md), and [`QueueFamilySelection`](queue_family_selection.md).
