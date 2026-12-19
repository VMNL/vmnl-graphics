# `PolylineBuilder`

## Public path and maturity

Import path: `vmnl_graphics::d2::PolylineBuilder`; created by `Shape::polyline(points)`. Status: 0.1.0, operational GPU resource.

## Purpose and use cases

Builds one indexed thick stroke from an ordered point path. It avoids submitting one completed `Shape::line` per segment, so adjacent segments share a single join mesh and GPU buffer pair.

## Public API

`width(width)`, `cap(LineCap)`, `join(LineJoin)`, `miter_limit(limit)`, `miter_fallback_policy(policy)`, `selected_miter_fallback_policy()`, `round_cap_segments(count)`, `round_cap_segment_count()`, `round_join_segments(count)`, `round_join_segment_count()`, `color(color)`, `point_colors(colors)`, `segment_colors(colors)`, `closed()`, `buffer_memory_preference(preference)`, and `build(&Context)`.

Only one color mode is active. Calling `color`, `point_colors`, or `segment_colors` replaces the prior mode. Uniform color defaults to opaque white.

## Construction, defaults, and validation

Defaults: width `1.0`, butt cap, bevel join, 12 subdivisions per round cap and per round join, miter limit `4.0`, `MiterFallbackPolicy::Bevel`, open path, opaque white, and `BufferMemoryPreference::Device`. An open path requires at least two points and has `points.len() - 1` segments. A closed path requires at least three points, adds the last-to-first segment, has `points.len()` segments, uses a join at every point, and has no caps.

Every coordinate, width, and miter limit must be finite; width and miter limit must be strictly positive. Consecutive duplicate points are rejected. A closed path must not repeat its first point as its last point. Non-consecutive repeated points and self-intersections are accepted; self-intersections have no special single-coverage guarantee.

Point colors require exactly one color per point. The built-in Color2D shader interpolates color components along each segment, and join vertices use the color at their shared point. For closed paths, the final segment interpolates from the last point color to the first.

Segment colors require one color per segment: `points.len() - 1` when open and `points.len()` when closed. Every segment is flat-colored. Adjacent colors are divided at the join along a shared edge, creating a hard transition without join gaps or duplicate coverage. If any active vertex color has alpha below 255, the shape uses the existing alpha blend mode. Custom shaders must honor VMNL's Color2D vertex-color contract.

For round joins with an odd subdivision count, the middle triangle is split at the midpoint
of its existing outer edge. The two halves get the incoming and outgoing colors. Arc sample
positions and the sampled outline are unchanged; the midpoint is on the chord, not on the circle.
Even counts already have a middle arc vertex and need no additional triangle.

## Units, coordinates, and valid ranges

Points and width use `f32` pixel-like 2D coordinates. Miter limit is a ratio of maximum miter length to half the stroke width. A miter longer than that ratio (or without a usable intersection) follows the selected `MiterFallbackPolicy`: `Bevel` preserves compatibility; `Reject` returns `MiterFallbackRequired { point_index }`. Equality with the limit retains the miter. Straight/reversing points that generate no corner are not bevel fallbacks. Round cap and join counts are independent and default to 12. `round_cap_segments(count)` returns `VMNLResult<Self>` and immediately rejects 0 and 1 with `InvalidState`, including for butt/square caps and closed paths. Valid cap counts are in `2..=65535` and affect geometry only for active round endpoint caps. Round joins accept `1..=65535` when active; zero is rejected during build. Inactive join settings are retained and ignored.

## Ownership, lifecycle, and threading

The CPU builder is consumed by `build`. The resulting shape owns context-associated vertex and index buffers and is immutable. Changing any path or style input requires rebuilding and uploading a new shape. `Shape::polyline_info()` borrows a `PolylineInfo` snapshot containing requested cap/join quality, styles, miter limit/policy, closure, and owned original point indices for actual bevel fallbacks. Open endpoints and unchanged corners are absent; closed point zero can be reported. Indices are sorted and unique and do not borrow the input path. No worker thread is created.

## Errors, panics, and failure conditions

`round_cap_segments(count)` consumes the builder and returns `VMNLResult<Self>`.
For `2..=65535`, it returns `Ok(builder)` with the exact requested count. For 0 or 1,
it immediately returns a `VMNLError` with `VMNLErrorKind::InvalidState`, even for a
closed path or inactive round caps. It never clamps the count or returns the consumed
builder on error. Use `.round_cap_segments(count)?` to propagate the error, or match
the `Result` to handle it. This setter generates no geometry and performs no native
initialization, GPU allocation or upload.

Existing builder chains must now handle the setter's result before calling the next
method: replace `.round_cap_segments(count).round_join_segments(joins)` with
`.round_cap_segments(count)?.round_join_segments(joins)` inside a function returning `VMNLResult`.

Invalid point counts, non-finite coordinates, consecutive duplicates, repeated closed endpoints, non-positive or non-finite width/miter limit, color-count mismatches, generated coordinates outside `f32`, or unrepresentable backend counts return `InvalidState` before GPU buffer allocation. Strict miter fallback returns the structured `MiterFallbackRequired { point_index }` before GPU allocation. Buffer allocation/upload failures are returned from `build`.

## Allocation, transfers, synchronization, and GPU cost

`build` tessellates on the CPU, then allocates/uploads one vertex buffer and one index buffer. Round joins and caps add geometry according to the explicitly requested counts. Fallback reports may allocate CPU storage proportional to the number of changed corners. Reading settings or the report requires no GPU work or allocation. Drawing reuses these buffers; costs beyond this structure are unspecified.

Before overlap clipping, each round corner uses one triangle per arc subdivision, plus one
extra triangle when that count is odd. The split adds three vertices and three indices;
buffer-capacity checks include them. Overlap clipping can change the final triangle count.

Capacity is computed after resolving each input join, before reserving the vertex and index
vectors. A straight or reversing point whose resolved fill is `None` contributes no join
geometry. Bevel and miter fills each contribute six vertices and six indices; round fills
use the triangle counts above. Counts are added with overflow checks and must fit the
backend's `u32` representation. For example, an open straight path of 22,000 points uses
87,996 vertices and 131,994 indices with butt caps, even when the stored round-join quality
is 65,535: no round corners need tessellation. The requested quality is never reduced.

During overlap cleanup, a linear check can certify connected triangle fans with a common
apex and consistently ordered outer rays within one open half-plane. Those fans need no
pairwise comparison between their own triangles. The check uses the stored, rounded mesh
positions and includes the odd-count color split. Ambiguous numeric signs, folded fans or
wider angular ranges keep the existing pairwise cleanup. Clipping against neighboring
segments and joins still runs; this does not make the whole clipping algorithm linear.

## Platform, Vulkan, and display constraints

Building requires a Vulkan context. Drawing requires a compatible window/render backend. GPU behavior depends on the available Vulkan implementation and display environment.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::common::Rgba;
use vmnl_graphics::d2::{LineCap, LineJoin, Shape, Vector2f};
use vmnl_graphics::Context;

fn main() -> vmnl_graphics::VMNLResult<()> {
    let context = Context::new()?;
    let path = Shape::polyline([
        Vector2f { x: 100.0, y: 100.0 },
        Vector2f { x: 220.0, y: 160.0 },
        Vector2f { x: 340.0, y: 100.0 },
    ])
    .width(8.0)
    .cap(LineCap::Round)
    .round_cap_segments(24)?
    .join(LineJoin::Round)
    .round_join_segments(8)
    .point_colors([Rgba::RED, Rgba::YELLOW, Rgba::BLUE])
    .build(&context)?;
    drop(path);
    Ok(())
}
```

Related: [`Shape`](shape.md), [`LineCap`](line_cap.md), and [`LineJoin`](line_join.md).

See [miter fallback policy](miter_fallback_policy.md) and [built polyline reports](polyline_info.md).
