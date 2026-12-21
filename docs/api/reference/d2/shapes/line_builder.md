# `LineBuilder`

## Public path and maturity

Import path: `vmnl_graphics::d2::LineBuilder`; created by `Shape::line`. Status: 0.1.0, operational.

## Purpose and use cases

Generates indexed thick-line geometry with butt, square, or approximated round caps.

## Public API

`width(width)`, `cap(LineCap)`, `round_cap_segments(count)`, `round_cap_segment_count()`, `color(color)`, `buffer_memory_preference(preference)`, and `build(&Context)`.

## Construction, defaults, and validation

Endpoints are required. Defaults: width `1.0`, `LineCap::Butt`, opaque white, and `Device` preference. Endpoints must be distinct, finite, and not NaN; width must be finite and strictly positive.

## Units, coordinates, and valid ranges

Endpoints and width use 2D pixel-like units. Round caps default to 12 subdivisions per endpoint. `round_cap_segments` selects an exact count in `2..=65535`; `round_cap_segment_count` reads the stored request without native initialization. `round_cap_segments(count)` returns `VMNLResult<Self>` and immediately returns `InvalidState` for 0 or 1, even for butt or square caps. Valid stored counts affect geometry only for round caps. Explicit quality is never silently reduced.

## Ownership, lifecycle, and threading

CPU builder consumed by build; resulting shape owns context-associated vertex/index buffers.

## Errors, panics, and failure conditions

`round_cap_segments(count)` consumes the builder and returns `VMNLResult<Self>`:

- Counts in `2..=65535` return `Ok(builder)` with the exact requested count.
- Counts 0 and 1 immediately return a `VMNLError` with `VMNLErrorKind::InvalidState`,
  even for butt or square caps. An error does not return the consumed builder.

Handle the result or use `.round_cap_segments(count)?` in a function returning `VMNLResult`.
The setter performs no native initialization, geometry generation, GPU allocation or upload.
Invalid geometry is still checked during `build`, which can also fail during count validation
or buffer allocation/upload.

Existing builder chains must now handle the setter's result before calling the next
method: replace `.round_cap_segments(count).color(color)` with
`.round_cap_segments(count)?.color(color)` inside a function returning `VMNLResult`.

## Allocation, transfers, synchronization, and GPU cost

Build generates CPU vertices/indices then allocates/uploads two buffers. Round caps generate more geometry than butt/square caps; exact performance is unspecified.

## Platform, Vulkan, and display constraints

Requires Vulkan for build and compatible display/window for drawing.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::Context;
use vmnl_graphics::d2::{LineCap, Shape, Vector2f};

fn main() -> vmnl_graphics::VMNLResult<()> {
    let context = Context::new()?;
    let line = Shape::line(
        Vector2f { x: 0.0, y: 0.0 },
        Vector2f { x: 100.0, y: 0.0 },
    ).width(4.0).cap(LineCap::Round).round_cap_segments(2)?.build(&context)?;
    drop(line);
    Ok(())
}
```

Related: [`LineCap`](line_cap.md), [`Shape`](shape.md), and [`Vector2f`](../vector_2f.md).
