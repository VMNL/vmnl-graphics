# `Shape`

## Public path and maturity

Import path: `vmnl_graphics::d2::Shape`. Status: 0.1.0, operational GPU resource.

## Purpose and use cases

Owns GPU-backed 2D geometry accepted by `FrameRenderer::draw2d`.

## Public API

Builder entry points: `circle(radius)`, `rect(w, h)`, `indexed(vertices, indices)`, `triangle(a, b, c)`, `triangle_from_vertices([Vertex2D; 3])`, `polygon(points)`, `polygon_from_vertices(vertices)`, `line(from, to)`, and `polyline(points)`. Implements `Drawable2D` and `AsRef<Shape>`; fields and direct construction are private.

`indexed_textured(vertices, indices, view)` and
`indexed_textured_from_texture(vertices, indices, texture)` start the
[indexed textured shape builder](../textured_shape.md) for managed texture color.

On a built color-only shape, `set_color_blend(&Window, ColorBlendConfig)` selects an
explicit blend state. Use `color_blend_config()` to inspect the effective state and
`clear_color_blend()` to restore the automatic state.

`circle` returns the inferred [`CircleBuilder`](circle_builder.md), with outlined geometry by default.
Use `.ellipse(radius_y)` for a second radius, `.width(w)` for a ring, and
`.sector(start, sweep).cap(LineCap::...)` for a sector or arc. `Shape::ellipse` and `EllipseBuilder`
have been removed; the replacement builder currently has no public import path.

## Construction, defaults, and validation

Each entry point captures the required CPU data. The color-only builders validate and
allocate on `build(&Context)`. They disable blending when every vertex alpha is 255.
Otherwise the historical blend weights the source RGB and source alpha by the source
alpha and the destination by one minus the source alpha. For shader output alpha `As`
and destination alpha `Ad`, the alpha result is `As * As + Ad * (1 - As)`.
The indexed textured builder uses `build(&Window)` and selects blending from the view's
alpha declaration.

Passing a [`ColorBlendConfig`](../../common/color_blend_config.md) replaces the full
attachment blend state. Choose factors and operations for the RGBA values produced
by the window's fragment shader. The shape's vertex colors and shader inputs are reused.

`Shape::indexed` preserves explicit triangle-list control, including degenerate triangles,
repeated indices, duplicate positions, unused vertices, and either winding; it rejects every
non-finite supplied position after checking indexed structure and bounds. `Shape::triangle`
is a non-indexed primitive builder and additionally requires distinct positions and non-zero
finite signed area. See the [indexed](indexed_shape_builder.md) and
[triangle](triangle_builder.md) builder contracts.

Circle-family width setters preserve filling. `.filled(true)` preserves widths, and the
outer offset still affects the filled boundary. See the [circle builder contract](circle_builder.md)
for defaults, setter order, sector/cap validation, and numeric limitations.

## Units, coordinates, and valid ranges

Shape dimensions, positions, endpoints, widths, origins, and vertices are `f32` pixel-like 2D coordinates; detailed rules are builder-specific.

## Ownership, lifecycle, and threading

Owns shared Vulkan buffer handles associated with its context/device. It is not cloneable. Borrow it through a frame submission; drop releases its ownership shares.
A shape with explicit blending also owns a pipeline for the window supplied at
configuration. Ordinary resize preserves that pipeline. Clearing the override restores
automatic blending with compatible windows on the shape's context.

## Errors, panics, and failure conditions

Builder entry points are infallible. `build` can reject invalid geometry/counts and GPU buffer creation failures.
Setting the blend requires a window from the shape's context and can fail if pipeline
creation fails. The current shape state is preserved on failure. Submitting an explicit
blend pipeline on another window returns `InvalidState` before image acquisition.

## Allocation, transfers, synchronization, and GPU cost

Build allocates and directly uploads vertex data and, when indexed, index data. Drawing reuses these buffers. Exact allocation count/performance is not specified.
Each successful `set_color_blend` creates a pipeline using the window's compiled 2D
shaders and existing layout. It performs no geometry allocation or upload.

## Platform, Vulkan, and display constraints

Build requires a Vulkan context; drawing additionally requires a compatible window/render backend.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::Context;
use vmnl_graphics::d2::Shape;

fn main() -> vmnl_graphics::VMNLResult<()> {
    let context = Context::new()?;
    let rect = Shape::rect(100.0, 50.0).position(20.0, 30.0).build(&context)?;
    drop(rect);
    Ok(())
}
```

Related: [`PolygonBuilder`](polygon_builder.md), [`Drawable2D`](../drawable_2d.md) and the [draw-2D workflow](../../../workflows/draw_2d.md).
