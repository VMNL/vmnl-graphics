// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Shader definitions and default GLSL sources for the VMNL window pipeline.

use crate::common::ShaderSource;

/// Vertex shader interface selected for a window's managed 2D pipelines.
///
/// The interface decides which push-constant block the 2D vertex stage expects and how a
/// draw's effective [`Transform2D`](crate::d2::Transform2D) is delivered to the shader.
///
/// - [`VertexShaderInterface::Managed`] (the default) uses the managed 48-byte push block:
///   `vec4 row_x` at offset 0, `vec4 row_y` at offset 16 (rows store `[a, b, t, 0]`), and
///   `vec4 viewport` at offset 32 (`[w, h, 0, 0]`). The default managed vertex shader applies
///   the affine rows to the vertex position in pixel coordinates relative to the active
///   viewport origin, then divides by the viewport extent to produce NDC, preserving Z/depth
///   and forwarding color. A custom vertex shader can opt into the same block with
///   [`WindowBuilder::vertex_shader_with_transform`](crate::WindowBuilder::vertex_shader_with_transform).
/// - [`VertexShaderInterface::Legacy`] keeps the 0.1.0 custom-shader contract:
///   [`WindowBuilder::vertex_shader`](crate::WindowBuilder::vertex_shader) receives only
///   `vec2 window_size` and no per-draw transform is applied. A draw with a non-identity
///   effective transform on a legacy-interface window fails with a structured error before
///   submission instead of silently dropping the transform.
///
/// The last vertex shader setter wins, including its interface selection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum VertexShaderInterface {
    /// Managed interface with the 48-byte affine + viewport push block.
    #[default]
    Managed,
    /// Legacy `vec2 window_size` interface without per-draw transforms.
    Legacy,
}

/// Struct to hold shader inputs for a window, allowing for dynamic shader management.
#[derive(Debug, Clone)]
pub(crate) struct WindowShaders {
    /// Optional vertex shader input.
    pub vertex: Option<ShaderSource>,
    /// Optional fragment shader input.
    pub fragment: Option<ShaderSource>,
    /// Vertex shader interface selected by the last vertex shader setter.
    pub vertex_interface: VertexShaderInterface,
}

pub(crate) const DEFAULT_VERTEX_SHADER: &str = r"
    #version 460

    layout(push_constant) uniform PushConstants {
        vec2 window_size;
    } pc;

    layout(location = 0) in vec2 position;
    layout(location = 1) in vec4 color;
    layout(location = 0) out vec4 out_color;

    void main() {
        vec2 ndc = vec2(
            (2.0 * position.x / pc.window_size.x) - 1.0,
            (2.0 * position.y / pc.window_size.y) - 1.0
        );

        gl_Position = vec4(ndc, 0.0, 1.0);
        out_color = color;
    }
";

/// Managed default vertex shader: applies the per-draw affine rows in pixel coordinates
/// relative to the active viewport origin, then maps to NDC using the viewport extent.
///
/// Push block (std430, 48 bytes): `row_x` at 0 and `row_y` at 16 store `[a, b, t, 0]` /
/// `[c, d, t, 0]`; `viewport` at 32 stores `[w, h, 0, 0]`.
pub(crate) const DEFAULT_TRANSFORM_VERTEX_SHADER: &str = r"
    #version 460

    layout(push_constant) uniform PushConstants {
        vec4 row_x;
        vec4 row_y;
        vec4 viewport;
    } pc;

    layout(location = 0) in vec2 position;
    layout(location = 1) in vec4 color;
    layout(location = 0) out vec4 out_color;

    void main() {
        vec2 pixel = vec2(
            pc.row_x.x * position.x + pc.row_x.y * position.y + pc.row_x.z,
            pc.row_y.x * position.x + pc.row_y.y * position.y + pc.row_y.z
        );
        vec2 ndc = vec2(
            (2.0 * pixel.x / pc.viewport.x) - 1.0,
            (2.0 * pixel.y / pc.viewport.y) - 1.0
        );

        gl_Position = vec4(ndc, 0.0, 1.0);
        out_color = color;
    }
";

pub(crate) const DEFAULT_FRAGMENT_SHADER: &str = r"
    #version 460

    layout(location = 0) in vec4 in_color;
    layout(location = 0) out vec4 f_color;

    void main() {
        f_color = in_color;
    }
";

/// Managed textured vertex shader: 64-byte std430 push block shared with the fragment
/// stage — `row_x` @0, `row_y` @16 (`[a, b, t, 0]`), `viewport` @32 (`[w, h, 0, 0]`),
/// `alpha_mode` @48. Applies the per-draw affine rows in pixel coordinates relative to the
/// active viewport origin, then maps to NDC using the viewport extent.
pub(crate) const TEXTURED_TRANSFORM_VERTEX_SHADER: &str = r"
    #version 460

    layout(push_constant) uniform TexturedDraw {
        vec4 row_x;
        vec4 row_y;
        vec4 viewport;
        uint alpha_mode;
    } draw;

    layout(location = 0) in vec2 position;
    layout(location = 1) in vec4 modulation;
    layout(location = 2) in vec2 uv;
    layout(location = 0) out vec4 out_modulation;
    layout(location = 1) out vec2 out_uv;

    void main() {
        vec2 pixel = vec2(
            draw.row_x.x * position.x + draw.row_x.y * position.y + draw.row_x.z,
            draw.row_y.x * position.x + draw.row_y.y * position.y + draw.row_y.z
        );
        vec2 ndc = vec2(
            (2.0 * pixel.x / draw.viewport.x) - 1.0,
            (2.0 * pixel.y / draw.viewport.y) - 1.0
        );
        gl_Position = vec4(ndc, 0.0, 1.0);
        out_modulation = modulation;
        out_uv = uv;
    }
";

/// Managed textured fragment shader matching [`TEXTURED_TRANSFORM_VERTEX_SHADER`]'s push
/// block; only `alpha_mode` is consumed here.
pub(crate) const TEXTURED_TRANSFORM_FRAGMENT_SHADER: &str = r"
    #version 460

    layout(push_constant) uniform TexturedDraw {
        vec4 row_x;
        vec4 row_y;
        vec4 viewport;
        uint alpha_mode;
    } draw;

    layout(set = 0, binding = 0) uniform sampler2D source_texture;
    layout(location = 0) in vec4 modulation;
    layout(location = 1) in vec2 uv;
    layout(location = 0) out vec4 color;

    void main() {
        vec4 sample_color = texture(source_texture, uv);
        // 0 is straight, 1 is premultiplied, 2 is opaque.
        vec3 rgb = sample_color.rgb * modulation.rgb;
        if (draw.alpha_mode == 1) {
            rgb *= modulation.a;
        }
        float source_alpha = draw.alpha_mode == 2 ? 1.0 : sample_color.a;
        color = vec4(rgb, source_alpha * modulation.a);
    }
";
