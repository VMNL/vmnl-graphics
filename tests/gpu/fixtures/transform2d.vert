#version 460

// Managed transform interface fixture: 48-byte std430 push block.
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
