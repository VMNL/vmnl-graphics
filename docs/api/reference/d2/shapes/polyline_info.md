# `PolylineInfo`

## Public path and ownership

Import path: `vmnl_graphics::d2::PolylineInfo`. `Shape::polyline_info()` returns
`Option<&PolylineInfo>`: `Some` for built polylines and `None` for other shape builders.
The immutable report belongs to the built shape, not the input points or consumed builder.
It derives `Debug`, `Clone`, and `PartialEq`; cloning may allocate for copied indices.
It has no native thread affinity or GPU handles. The shape retains its existing resource
ownership and rendering requirements.

## Requested configuration

`cap()`, `round_cap_segment_count()`, `join()`, `round_join_segment_count()`,
`miter_limit()`, `miter_fallback_policy()`, and `is_closed()` read the exact stored
request, including inactive cap/join settings. Miter length is measured in multiples
of half the stroke width. Counts are subdivisions per round endpoint or corner.

## Resolved fallback

`bevel_fallback_joins()` borrows a sorted, unique slice of original zero-based input
point indices whose requested miters actually used bevel geometry. Unchanged corners,
straight/reversing points with no join geometry, and open endpoints are absent.
Closed paths use the original input ordering, including index zero. Strict rejection
produces no built shape/report; its structured error identifies the first rejected corner.

Reading the report or slice performs no allocation, synchronization, or GPU work. Building
the report may allocate CPU storage proportional to fallback count. Its indices survive
changes to or destruction of the original point vector. It adds no graphics implementation;
the shared stroke tessellator resolves joins before the existing indexed preflight/upload.

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::d2::Shape;
fn changed_corners(shape: &Shape) -> &[usize] {
    shape.polyline_info().map_or(&[], |info| info.bevel_fallback_joins())
}
```

Related: [PolylineBuilder](polyline_builder.md), [MiterFallbackPolicy](miter_fallback_policy.md).
