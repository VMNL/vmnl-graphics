# `Draw2D`

## Public path and maturity

Import path: `vmnl_graphics::d2::Draw2D<'g>`. Status: accepted for 0.2.0.

## Purpose and use cases

One 2D draw request: a borrowed `&dyn Drawable2D` plus an optional per-draw transform
override, queued through `FrameRenderer::draw2d_items`. Lets one submission mix drawable
types and draw the same geometry at multiple placements.

## Public API

`Draw2D::new(&'g dyn Drawable2D)`, `with_transform(Transform2D) -> Self`,
`drawable() -> &'g dyn Drawable2D`, `requested_transform() -> Option<Transform2D>`,
`effective_transform() -> Transform2D`.

## Construction, defaults, and validation

`new` requests no override. `with_transform` **replaces** the drawable's stored transform,
including with an explicit `Transform2D::IDENTITY`, which stays distinguishable from omission
via `requested_transform()`. Transform values are already validated by their constructors, so
`with_transform` is infallible and never leaves a prior transform half-applied.

## Resolution and snapshot semantics

`effective_transform()` is the override if requested, else the drawable's
`Drawable2D::transform_2d` (identity by default). At enqueue, `draw2d_items` captures the
effective transform **by value** into the owned `RenderItem2D`; later mutations of the drawable
do not affect queued draws, and Rust borrowing prevents mutation between queue and submit.

## Units, coordinates, and valid ranges

Same coordinate system as [`Transform2D`](transform2d.md); local coordinates are the ones
emitted by the shape builder, including any baked position/anchor/rotation.

## Ownership, lifecycle, and threading

Borrows the drawable for `'g`; the queued item owns only cloned buffer handles and the
by-value transform.

## Errors, panics, and failure conditions

Construction is infallible. Submission can reject a non-identity transform on a window with
the legacy vertex shader interface (structured `InvalidState` error before submission).

## Allocation, transfers, synchronization, and GPU cost

No allocation at enqueue beyond the pass vector. Each draw records one push of the 48-byte
managed block (or the legacy `vec2 window_size`) plus its draw command; no geometry reupload.

## Platform, Vulkan, and display constraints

Requires a window render backend. Managed transforms need `VertexShaderInterface::Managed`
(the default); legacy custom vertex shaders keep their 0.1.0 contract.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
# use vmnl_graphics::{Context, Window};
# use vmnl_graphics::d2::{Draw2D, Shape, Transform2D, Vector2f};
# fn main() -> vmnl_graphics::VMNLResult<()> {
# let context = Context::new()?;
# let mut window = Window::new(&context)?;
let rect = Shape::rect(40.0, 20.0).build(&context)?;
let right = Transform2D::from_translation(Vector2f { x: 260.0, y: 80.0 })?;
window.render()
    .draw2d_items([
        Draw2D::new(&rect),
        Draw2D::new(&rect).with_transform(right),
    ])
    .submit()?;
# Ok(())
# }
```

Related: [`Transform2D`](transform2d.md), [`Drawable2D`](drawable_2d.md),
[`RenderItem2D`](render_item_2d.md).
