# `LineJoin`

## Public path and maturity

Import path: `vmnl_graphics::d2::LineJoin`. Status: 0.1.0.

## Purpose and use cases

Selects generated geometry where two adjacent segments of a polyline meet.

## Public API

Variants: `Bevel` (default), `Miter`, and `Round`. The enum derives `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Hash`, and `Default`.

## Construction, defaults, and validation

Every variant is valid. `PolylineBuilder::join` defaults to `Bevel`. `Miter` uses the builder's positive finite miter limit and follows `MiterFallbackPolicy` when its outer corner exceeds that bound: bevel by default, or strict rejection.

## Units, coordinates, and valid ranges

The miter limit is a multiple of half the configured polyline width. `Round` joins default to 12 arc subdivisions and use the independent `PolylineBuilder::round_join_segments` setting. Bevel and miter joins use straight triangle partitions.

## Ownership, lifecycle, and threading

Plain copied builder configuration; no independent resource or lifecycle.

## Errors, panics, and failure conditions

The enum itself has no errors. Invalid miter-limit values are rejected by `PolylineBuilder::build`, including when another join style is selected.

## Allocation, transfers, synchronization, and GPU cost

Round joins use the exact requested arc subdivision count at each non-collinear joined point.
Even counts generate one fan triangle per subdivision. Odd counts split the middle triangle
at the midpoint of its existing outer edge, adding one triangle (three vertices and three indices).
This centers the incoming/outgoing color boundary without changing the sampled outline.
The midpoint is on the existing chord, rather than a new point sampled on the circle.
Bevel and miter joins add two triangles. No runtime synchronization is introduced.

## Platform, Vulkan, and display constraints

Not applicable beyond the polyline's graphics requirements.

## Example and related types

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::d2::LineJoin;

assert_eq!(LineJoin::default(), LineJoin::Bevel);
```

Related: [`PolylineBuilder`](polyline_builder.md).

Miter fallback is independently selected through [MiterFallbackPolicy](miter_fallback_policy.md), with actual changed corners available in [PolylineInfo](polyline_info.md).
