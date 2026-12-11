# `MiterFallbackPolicy`

## Public path and maturity

Import path: `vmnl_graphics::d2::MiterFallbackPolicy`. Additive high-level stroke configuration.

## Contract

`Bevel` is the default compatibility policy: an over-limit or unusable miter intersection
uses the existing bevel geometry. `Reject` returns
`VMNLErrorKind::MiterFallbackRequired { point_index }` for the first such input corner,
before any GPU buffer is created. A miter exactly at the length limit is retained.
Straight/reversing points that produce no join mesh are not bevel fallbacks.

The copied enum derives `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Hash`, and `Default`.
It has no allocation, thread affinity, or native initialization requirement. It does not
change `LineJoin`, cap style, subdivision counts, width, colors, or closure. Non-miter
join styles ignore the policy.

## Configuration and inspection

`PolylineBuilder::miter_fallback_policy(policy)` sets the policy;
`selected_miter_fallback_policy()` reads the request without a context. Successful builds
expose both the selected policy and actual changed corners through
[`Shape::polyline_info()`](polyline_info.md). Closed paths can report point zero; open
endpoints are never reported. Rejection returns the first index in input order.

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::d2::{Shape, Vector2f, LineJoin, MiterFallbackPolicy};
let builder = Shape::polyline([
    Vector2f { x: 0.0, y: 0.0 },
    Vector2f { x: 4.0, y: 0.0 },
    Vector2f { x: 4.0, y: 4.0 },
]).join(LineJoin::Miter).miter_fallback_policy(MiterFallbackPolicy::Reject);
assert_eq!(builder.selected_miter_fallback_policy(), MiterFallbackPolicy::Reject);
```

Related: [PolylineBuilder](polyline_builder.md), [LineJoin](line_join.md).
