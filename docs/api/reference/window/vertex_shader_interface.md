# `VertexShaderInterface`

## Public path and maturity

Import path: `vmnl_graphics::VertexShaderInterface`. Status: accepted for 0.2.0.

## Purpose and use cases

Selects which push-constant block a window's managed 2D vertex stage expects, and therefore
whether per-draw `Transform2D` values are applied. Inspected with
`Window::requested_vertex_shader_interface` and `Window::effective_vertex_shader_interface`.

## Public API

Variants: `Managed` (default), `Legacy`. Derives `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`,
`Hash`, `Default`.

## Construction, defaults, and validation

Default is `Managed`. `WindowBuilder::vertex_shader` selects `Legacy`;
`WindowBuilder::vertex_shader_with_transform` selects `Managed`. The last vertex shader
setter wins, including its interface selection. Window creation validates the managed
interface against the device push-constant limit (48-byte block) and fails creation otherwise.

## Managed vs legacy contract

- `Managed`: push block is `vec4 row_x` @0, `vec4 row_y` @16 (rows `[a, b, t, 0]`), and
  `vec4 viewport` @32 (`[w, h, 0, 0]`) — 48 bytes, std430. Rows map the vertex to pixels
  relative to the active viewport origin; the shader divides by the viewport extent for NDC.
- `Legacy`: 0.1.0 contract — `vec2 window_size` only, no per-draw transform. A non-identity
  effective transform on a legacy window fails with a structured error before submission.

## Errors, panics, and failure conditions

Legacy window + non-identity 2D transform: `VMNLErrorKind::InvalidState` at submit preflight.
Device without 48-byte push-constant support: window creation error.

## Example and related types

```rust,no_run
# extern crate vmnl_graphics;
# use vmnl_graphics::{Context, ShaderSource, VertexShaderInterface, Window};
# fn main() -> vmnl_graphics::VMNLResult<()> {
# let context = Context::new()?;
let window = Window::builder()
    .vertex_shader_with_transform(ShaderSource::Src("...".into()))
    .build(&context)?;
assert_eq!(
    window.effective_vertex_shader_interface(),
    VertexShaderInterface::Managed
);
# Ok(())
# }
```

Related: [`WindowBuilder`](window_builder.md), [Configure custom shaders](../../workflows/configure_custom_shaders.md).
