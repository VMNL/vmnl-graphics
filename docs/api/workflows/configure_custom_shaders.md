# Configure custom 2D shaders

Supply `ShaderSource::Src` or `ShaderSource::Path` to `WindowBuilder::vertex_shader` and/or `fragment_shader` before `build`. Window creation reads/compiles them and creates the built-in 2D pipeline contract against those stages.

The custom shaders must preserve VMNL's expected 2D vertex interface, push-constant/window-size contract, entry point, and fragment output. Treat a path as runtime data relative to the process working directory.

```rust,no_run
# extern crate vmnl_graphics;
use vmnl_graphics::{Context, ShaderSource, Window};

fn main() -> vmnl_graphics::VMNLResult<()> {
    let context = Context::new()?;
    let window = Window::builder()
        .vertex_shader(ShaderSource::Path("shaders/color.vert".into()))
        .fragment_shader(ShaderSource::Path("shaders/color.frag".into()))
        .build(&context)?;
    drop(window);
    Ok(())
}
```

Use the canonical [`custom_shaders`](../../../examples/window/custom_shaders/src/main.rs) program and its shader files. See [`ShaderSource`](../reference/common/shader_source.md).

## Vertex shader interfaces

`WindowBuilder::vertex_shader` selects the legacy [`VertexShaderInterface`](../reference/window/vertex_shader_interface.md):
the shader receives only `vec2 window_size`, exactly as in 0.1.0, and no per-draw transform is applied.
A draw with a non-identity [`Transform2D`](../reference/d2/transform2d.md) on such a window fails with a
structured error before submission instead of silently dropping the transform.

`WindowBuilder::vertex_shader_with_transform` selects the managed interface: the shader must declare the
48-byte push block `vec4 row_x` at offset 0, `vec4 row_y` at offset 16 (rows store `[a, b, t, 0]`), and
`vec4 viewport` at offset 32 (`[w, h, 0, 0]`). VMNL pushes the per-draw affine rows plus the active
viewport extent; map pixels to NDC by dividing by the viewport extent. The last vertex shader setter wins,
including its interface selection. Inspect the result with `Window::requested_vertex_shader_interface` and
`Window::effective_vertex_shader_interface`.
