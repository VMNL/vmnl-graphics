# `Pipeline<TVertex>`

## Public path and maturity

Import path: `vmnl_graphics::raw::Pipeline<TVertex>`. Status: 0.1.0, operational within raw limits.

## Purpose and use cases

Owns a typed Vulkan graphics pipeline created for one window's device and render pass.

## Public API

`Pipeline::<TVertex>::builder() -> PipelineSpec<TVertex>`, `topology_value() -> PrimitiveTopology`, `cull_mode_value() -> CullMode`, `front_face_value() -> FrontFace`, `polygon_mode_value() -> PolygonMode`, `line_width_value() -> f32`, `viewport_value() -> ViewportPolicy`, `scissor_value() -> ScissorPolicy`, `depth_value() -> DepthState`, `requested_blend_mode() -> Option<BlendMode>`, `color_blend_overrides_value() -> ColorBlendOverrides`, `color_blend_config_value() -> ColorBlendConfig`, `render_target_info() -> RenderTargetInfo`, `validate_target(&Window) -> VMNLResult<()>`. Fields are private; no `Clone`/`Default`.

## Construction, defaults, and validation

Use the spec to provide both shaders and build against a `Window`. `TVertex` must implement `BufferContents + Vertex + 'static` at build.

## Units, coordinates, and valid ranges

Coordinates are defined by the shader and vertex layout. The rasterization getters return the immutable mode and validated width passed at creation. Width is in framebuffer units; the getter reports configuration, not measured pixel coverage or driver rounding. It performs no allocation or GPU operation.

`topology_value()`, `cull_mode_value()` and `front_face_value()` report the exact immutable
creation choices. Winding is in framebuffer coordinates after shader/viewport transformations;
culling does not discard point or line primitives. With no corresponding setter, these values
are `TriangleList`, `None`, and `CounterClockwise` respectively.

The depth getter returns the immutable [`DepthState`](depth_state.md) passed at construction, without GPU access; `Disabled` is the default even on a depth-enabled target.

`color_blend_config_value()` returns the effective immutable blend configuration captured at build, including whether blending is enabled, all RGB/alpha factors and operations, and the RGBA blend constant. It performs no allocation or GPU access. See [`ColorBlendConfig`](../../common/color_blend_config.md) and [`BlendMode`](blend_mode.md) for legacy resolution and GPU prerequisites.

`requested_blend_mode()` preserves the last explicit legacy selection, or `None` if omitted.
A later full or partial color-blend override leaves this legacy request intact, so it can differ
from effective blending. `color_blend_overrides_value()` reports the active local request before
context inheritance, matching the spec at build: legacy selections and full presets supply every
field, while omitted/partial requests preserve unset fields. The effective getter resolves those
fields against the originating context, then VMNL's opaque default. It does not reconstruct the
original request. These getters preserve configuration, not the full setter history.

The viewport/scissor getters return immutable policies. Call `resolve(framebuffer_extent)` to inspect values for a supplied pixel extent; it does not inspect the last submitted image or device limits. Full policies follow the acquired image on each draw; fixed values persist across resize without scaling/clamping. See [`ViewportPolicy`](viewport_policy.md) and [`ScissorPolicy`](scissor_policy.md).

## Ownership, lifecycle, and threading

Owns shared Vulkan pipeline/device/render-pass handles, copied VMNL creation settings and blend requests, and a copied resolved target description. Configuration getters need no window or context access and add no thread-affinity requirement. Extent-only resize leaves these values unchanged. It is tied to the exact window render pass/device used at build and borrowed by raw frame passes. `render_target_info` reports color format, samples and depth without allocation or GPU access. Matching descriptions do not authorize cross-window use, even on the same context.

`validate_target(&window)` checks the same identity predicate as submission before recording a frame. Resize preserves the originating window's render pass and preflight success. The check does not validate geometry, resources, viewport/scissor limits or framebuffer readiness; it does not create or submit work.

## Errors, panics, and failure conditions

`validate_target` returns `InvalidState` for another device or render-pass object, including another window with equal attachment properties. Build a separate pipeline for that window. Errors also occur in `PipelineSpec::build`; combining a pipeline with incompatible geometry/resources or a different target remains rejected at submission, even if preflight was omitted.

## Allocation, transfers, synchronization, and GPU cost

Pipeline build compiles shaders and allocates Vulkan shader modules/layout/pipeline. Reuse the pipeline; exact compilation/cache cost is unspecified.

Configuration/target inspection and successful preflight allocate nothing and perform no GPU query, shader I/O or compilation, or synchronization. Inspection reports stored creation state, not the last draw or measured rasterization. An error message may allocate. Preflight does not rebuild or retarget a pipeline.

## Platform, Vulkan, and display constraints

Requires a built window/render pass and device support for selected shader/layout/topology/blending.

## Example and related types

See the existing [`raw_triangle`](../../../../../examples/raw/triangle/src/main.rs) workflow; the [pipeline workflow](../../../workflows/create_raw_pipeline.md) explains the steps without duplicating it.

Related: [`PipelineSpec`](pipeline_spec.md), [`ColorBlendConfig`](../../common/color_blend_config.md), [`Geometry`](../geometry/geometry.md), and [`FrameRenderer`](../../window/rendering/frame_renderer.md).
