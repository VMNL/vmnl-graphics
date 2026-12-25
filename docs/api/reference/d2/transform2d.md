# `Transform2D`

## Public path and maturity

Import path: `vmnl_graphics::d2::Transform2D`. Status: accepted for 0.2.0.

## Purpose and use cases

A small, copyable CPU-side 2D affine transform. Build a shape once at a local origin, then
animate it across frames or draw the same geometry at different placements in one frame by
changing the transform — no geometry rebuild, reupload, or pipeline change. Also usable for
checked point mapping, inversion, and composition with a client math library's matrix.

## Public API

`const IDENTITY`, `Default`, `from_translation(Vector2f)`,
`from_trs(translation, rotation_degrees, scale, pivot)`,
`from_affine_rows([[f32; 3]; 2])`, `affine_rows() -> [[f32; 3]; 2]`,
`map_point(Vector2f) -> VMNLResult<Vector2f>`, `inverse() -> VMNLResult<Self>`,
`then(next) -> VMNLResult<Self>`, `is_identity() -> bool`.
Derives `Clone`, `Copy`, `Debug`, `PartialEq` (plus `Pod`/`Zeroable` for the push-constant path).
All constructors return `VMNLResult<Self>`.

## Construction, defaults, and validation

Default/`IDENTITY` is zero translation, zero rotation, unit scale, zero pivot. Every
constructor rejects NaN, infinite, or out-of-`f32`-range coefficients with
`VMNLErrorKind::InvalidState` before any value is stored, so a failed construction never
modifies an existing transform. `from_trs` maps `p` to
`translation + pivot + R(degrees) * (scale ⊙ (p - pivot))`; the pivot maps to
`pivot + translation`. `a.then(b)` means `b(a(p))` and is noncommuting.

## Units, coordinates, and valid ranges

Pixel-like 2D coordinates, X right / Y down; positive degrees rotate visually clockwise.
`from_affine_rows`/`affine_rows` use row-major 2×3 rows `[a, b, tx]` / `[c, d, ty]` mapping
`p` to `M * p + t`; general affine input may contain shear and is not decomposed back to TRS.
All arithmetic uses `f64` intermediates; stored rows and mapped points are `f32`, and results
outside the representable `f32` range are rejected, not wrapped or saturated. Negative scale
mirrors; zero scale is valid forward (collapses triangles) but has no inverse. `inverse` is
exact: any nonzero determinant is accepted, singular or unrepresentable inverses return a
structured error (no blanket epsilon). `is_identity` is exact `f32` row equality.

## Ownership, lifecycle, and threading

A plain `Copy` value with no heap storage, locks, GPU state, or thread affinity; constructible
and usable without a `Context`, window, or backend initialization. Usual Rust borrowing and
external synchronization govern shared mutation.

## Errors, panics, and failure conditions

`VMNLErrorKind::InvalidState` from constructors, `map_point`, `inverse`, and `then` for
non-finite or out-of-range values. No panics from arithmetic; duration-style clamps are not
applied — these are representational limits, not gameplay clamps.

## Allocation, transfers, synchronization, and GPU cost

Pure CPU value: no allocation, no GPU work. At draw time the managed path pushes the 48-byte
block per draw; a transform change never reuploads vertex/index data, rebuilds a pipeline or
descriptor set, or waits on the device.

## Platform, Vulkan, and display constraints

None for CPU use. On the managed window interface the transform is applied in the vertex
stage against the active viewport; effective source accuracy inherits the platform's numeric
limits, and CPU/GPU math is documented with comparison tolerances rather than bitwise equality.

## Example and related types

```rust
# extern crate vmnl_graphics;
use vmnl_graphics::d2::{Transform2D, Vector2f};

# fn main() -> vmnl_graphics::VMNLResult<()> {
let t = Transform2D::from_trs(
    Vector2f { x: 10.0, y: 20.0 },
    90.0,
    Vector2f { x: 2.0, y: 3.0 },
    Vector2f { x: 2.0, y: 1.0 },
)?;
let p = t.map_point(Vector2f { x: 4.0, y: 1.0 })?;
assert!((p.x - 12.0).abs() < 1e-4 && (p.y - 25.0).abs() < 1e-4);
# Ok(())
# }
```

Related: [`Draw2D`](draw2d.md), [`Shape`](shapes/shape.md),
[`RenderItem2D`](render_item_2d.md).
