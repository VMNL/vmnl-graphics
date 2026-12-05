# UV mapping

Import `UvMapping` and `UvTransform` from `vmnl_graphics::d2`. These CPU-only tools
take shape positions or explicit local UVs and produce texture view coordinates.

## Map local positions

`UvMapping::Bounds.map_positions(&positions)` computes `(position - min) / (max - min)`
on each axis. A zero-size axis maps to `0`. It returns one UV per input position in
the same order. Use local positions before rotation and translation. For example,
`(10, 20)`, `(30, 20)`, and `(10, 60)` map to `(0, 0)`, `(1, 0)`, and `(0, 1)`.
Keep these UVs associated with their vertices when placing the shape.

## Map into a texture view

`UvTransform::default()` uses unit scale and zero offset. Use `UvTransform::new(offset, scale)`
to set finite values and `offset()` or `scale()` to inspect them. Negative scale mirrors an
axis. Zero scale selects a constant coordinate on that axis.

`map_to_view(uvs, view_extent, region, coordinate_mode)` applies the scale and offset
to each dimensionless UV and calculates `origin + (uv * scale + offset) * region_extent`.
Pass the view's base-mip extent and a checked [`PixelRect`](../texture/descriptors.md#pixelrect)
relative to that view. `None` uses the entire selected view. `Texel` returns these coordinates
in texels. `Normalized` divides by the view extent. Finite coordinates can extend past the
source rectangle and the view. The consumer's sampler determines how those coordinates are
addressed.

## Validation and cost

The mapping methods return `InvalidState` for non-finite input. `map_to_view` also rejects
empty views, out-of-bounds regions, and results outside the finite `f32` range. Each mapping
call returns an owned CPU vector. Both methods can run without a context, window or GPU.
