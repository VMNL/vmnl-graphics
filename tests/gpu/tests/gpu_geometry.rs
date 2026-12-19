// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! GPU integration coverage for 2D geometry and Vulkan resources.

use vmnl_gpu_tests::gpu_test_guard;
use vmnl_graphics::{
    common::{BufferMemoryPreference, Rgba},
    d2::{Anchor, CornerRadii, LineCap, LineJoin, MiterFallbackPolicy, Shape, Vector2f, Vertex2D},
    raw, Context, PresentMode, RenderMode, VMNLError, VMNLErrorKind, VMNLResult, Window,
};

#[repr(C)]
#[derive(Clone, Copy, raw::Pod, raw::Zeroable)]
struct RawValidationVertex {
    position: [f32; 2],
}

const COMPOSITION_VERT: &str = r#"
#version 460

layout(location = 0) in vec2 position;
layout(location = 1) in vec4 color;

layout(location = 0) out vec4 out_color;

void main() {
    gl_Position = vec4(position, 0.0, 1.0);
    out_color = color;
}
"#;

const COMPOSITION_FRAG: &str = r#"
#version 460

layout(location = 0) in vec4 in_color;
layout(location = 0) out vec4 out_color;

void main() {
    out_color = in_color;
}
"#;

#[repr(C)]
#[derive(Clone, Copy, raw::Vertex, raw::Pod, raw::Zeroable)]
struct RawCompositionVertex {
    #[format(R32G32_SFLOAT)]
    position: [f32; 2],
    #[format(R32G32B32A32_SFLOAT)]
    color: [f32; 4],
}

fn v2(x: f32, y: f32) -> Vector2f {
    Vector2f { x, y }
}

fn vertex2(x: f32, y: f32, color: Rgba) -> Vertex2D {
    Vertex2D {
        position: v2(x, y),
        color,
    }
}

fn assert_invalid_state<T>(result: VMNLResult<T>, expected: &str) -> VMNLResult<()> {
    match result {
        Err(error) => {
            assert!(
                matches!(
                    error.kind(),
                    VMNLErrorKind::InvalidState(message) if message == expected
                ),
                "expected InvalidState({expected:?}), got {:?}",
                error.kind()
            );
            Ok(())
        }
        Ok(_) => Err(VMNLError::new(VMNLErrorKind::InvalidState(format!(
            "expected invalid state: {expected}"
        )))),
    }
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn polyline_build_preserves_quality_and_fallback_snapshot() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut points = vec![v2(0.0, 0.0), v2(4.0, 0.0), v2(4.0, 4.0)];
    let shape = Shape::polyline(points.clone())
        .cap(LineCap::Round)
        .round_cap_segments(4)?
        .round_join_segments(8)
        .join(LineJoin::Miter)
        .miter_limit(1.0)
        .miter_fallback_policy(MiterFallbackPolicy::Bevel)
        .build(&context)?;
    points.clear();
    let info = shape.polyline_info().ok_or_else(|| {
        VMNLError::new(VMNLErrorKind::InvalidState(
            "missing polyline build report".to_string(),
        ))
    })?;
    assert_eq!(info.cap(), LineCap::Round);
    assert_eq!(info.join(), LineJoin::Miter);
    assert_eq!(info.round_cap_segment_count(), 4);
    assert_eq!(info.round_join_segment_count(), 8);
    assert_eq!(info.miter_limit(), 1.0);
    assert_eq!(info.miter_fallback_policy(), MiterFallbackPolicy::Bevel);
    assert!(!info.is_closed());
    assert_eq!(info.bevel_fallback_joins(), &[1]);
    let rect = Shape::rect(1.0, 1.0).build(&context)?;
    assert!(rect.polyline_info().is_none());
    assert!(matches!(
        Shape::polyline([v2(0.0, 0.0), v2(4.0, 0.0), v2(4.0, 4.0)])
            .join(LineJoin::Miter).miter_limit(1.0)
            .miter_fallback_policy(MiterFallbackPolicy::Reject).build(&context),
        Err(error) if matches!(error.kind(), VMNLErrorKind::MiterFallbackRequired { point_index: 1 })
    ));
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn d2_d3_and_raw_builders_create_valid_gpu_resources() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;

    let _rect = Shape::rect(100.0, 80.0)
        .position(10.0, 20.0)
        .color(Rgba::RED)
        .buffer_memory_preference(BufferMemoryPreference::Host)
        .build(&context)?;
    let _triangle = Shape::triangle(v2(0.0, 0.0), v2(100.0, 0.0), v2(0.0, 100.0))
        .vertex_colors(Rgba::RED, Rgba::GREEN, Rgba::BLUE)
        .build(&context)?;
    let _indexed = Shape::indexed(
        [
            vertex2(0.0, 0.0, Rgba::RED),
            vertex2(1.0, 0.0, Rgba::GREEN),
            vertex2(0.0, 1.0, Rgba::BLUE),
        ],
        [0, 1, 2],
    )
    .build(&context)?;
    let _degenerate_indexed = Shape::indexed(
        [
            vertex2(0.0, 0.0, Rgba::RED),
            vertex2(1.0, 1.0, Rgba::GREEN),
            vertex2(2.0, 2.0, Rgba::BLUE),
        ],
        [0, 1, 2],
    )
    .build(&context)?;
    let _line = Shape::line(v2(0.0, 0.0), v2(100.0, 100.0))
        .width(4.0)
        .cap(LineCap::Round)
        .build(&context)?;
    let _raw = raw::Geometry::builder([
        RawValidationVertex {
            position: [0.0, 0.0],
        },
        RawValidationVertex {
            position: [1.0, 0.0],
        },
        RawValidationVertex {
            position: [0.0, 1.0],
        },
    ])
    .indices([0, 1, 2])
    .build(&context)?;

    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn short_round_join_high_quality_submits_after_overlap_cleanup() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let paths = [
        [v2(80.0, 100.0), v2(105.0, 100.0), v2(105.0, 300.0)],
        [v2(400.0, 340.0), v2(425.0, 340.0), v2(425.0, 140.0)],
    ];
    let shapes = paths.map(|path| {
        Shape::polyline(path)
            .width(100.0)
            .join(LineJoin::Round)
            .round_join_segments(4096)
            .segment_colors([Rgba::rgba(255, 0, 0, 128), Rgba::rgba(0, 255, 0, 128)])
            .build(&context)
    });
    let shapes = shapes.into_iter().collect::<VMNLResult<Vec<_>>>()?;
    let mut window = Window::builder().size(640, 480).build(&context)?;
    for mode in [RenderMode::PerObject, RenderMode::Batched] {
        window
            .render()
            .mode(mode)
            .draw2d([&shapes[0], &shapes[1]])
            .submit()?;
    }
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn collinear_polylines_accept_maximum_round_join_quality() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let build = |y, segments| {
        Shape::polyline(
            (0_u16..22_000)
                .map(|index| v2(40.0 + f32::from(index) * 0.025, y))
                .collect::<Vec<_>>(),
        )
        .width(8.0)
        .join(LineJoin::Round)
        .round_join_segments(segments)
        .color(Rgba::CYAN)
        .build(&context)
    };
    let default_quality = build(90.0, 12)?;
    let maximum_quality = build(150.0, u16::MAX)?;
    let info = maximum_quality.polyline_info().ok_or_else(|| {
        VMNLError::new(VMNLErrorKind::InvalidState(
            "missing polyline build report".into(),
        ))
    })?;
    assert_eq!(info.round_join_segment_count(), u16::MAX);
    let mut window = Window::builder().size(640, 260).build(&context)?;
    window
        .render()
        .draw2d([&default_quality, &maximum_quality])
        .submit()?;
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn polylines_submit_opaque_and_translucent_shapes_in_both_render_modes() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::builder()
        .title("VMNL GPU polyline geometry")
        .size(640, 480)
        .present_mode(PresentMode::Auto)
        .build(&context)?;
    let opaque = Shape::polyline([v2(80.0, 120.0), v2(300.0, 180.0), v2(500.0, 100.0)])
        .width(16.0)
        .join(LineJoin::Miter)
        .color(Rgba::CYAN)
        .build(&context)?;
    for segments in [1, 3, 4, 5, 12] {
        let translucent = Shape::polyline([v2(80.0, 260.0), v2(300.0, 320.0), v2(500.0, 240.0)])
            .width(20.0)
            .cap(LineCap::Round)
            .join(LineJoin::Round)
            .round_join_segments(segments)
            .segment_colors([Rgba::rgba(255, 0, 0, 128), Rgba::rgba(0, 255, 255, 128)])
            .build(&context)?;

        for mode in [RenderMode::PerObject, RenderMode::Batched] {
            window
                .render()
                .mode(mode)
                .draw2d([&opaque, &translucent])
                .submit()?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn rounded_rectangles_submit_opaque_and_translucent_shapes_in_both_render_modes() -> VMNLResult<()>
{
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::builder()
        .title("VMNL GPU rounded rectangle geometry")
        .size(640, 480)
        .present_mode(PresentMode::Auto)
        .build(&context)?;
    let opaque = Shape::rect(220.0, 120.0)
        .position(60.0, 80.0)
        .corner_radius(24.0)
        .corner_segments(12)
        .color(Rgba::CYAN)
        .buffer_memory_preference(BufferMemoryPreference::Host)
        .build(&context)?;
    let translucent = Shape::rect(220.0, 120.0)
        .position(320.0, 260.0)
        .corner_radii(CornerRadii::new(30.0, 10.0, 30.0, 0.0))
        .corner_segments(8)
        .anchor(Anchor::Center)
        .rotation(15.0)
        .color(Rgba::rgba(255, 90, 90, 180))
        .build(&context)?;

    for mode in [RenderMode::PerObject, RenderMode::Batched] {
        window
            .render()
            .mode(mode)
            .draw2d([&opaque, &translucent])
            .submit()?;
    }
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn d2_then_raw_passes_submit() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::builder()
        .title("VMNL gpu D2/raw composition")
        .size(800, 600)
        .present_mode(PresentMode::Auto)
        .build(&context)?;
    let rectangle = Shape::rect(300.0, 220.0)
        .position(250.0, 180.0)
        .color(Rgba::BLUE)
        .build(&context)?;
    let pipeline = raw::Pipeline::<RawCompositionVertex>::builder()
        .vertex_shader(raw::ShaderSource::Src(COMPOSITION_VERT.into()))
        .fragment_shader(raw::ShaderSource::Src(COMPOSITION_FRAG.into()))
        .topology(raw::PrimitiveTopology::TriangleList)
        .blend_mode(raw::BlendMode::Alpha)
        .build(&window)?;
    let triangle = raw::Geometry::builder([
        RawCompositionVertex {
            position: [-0.5, -0.5],
            color: [1.0, 0.0, 0.0, 0.65],
        },
        RawCompositionVertex {
            position: [0.5, -0.5],
            color: [0.0, 1.0, 0.0, 0.65],
        },
        RawCompositionVertex {
            position: [0.0, 0.5],
            color: [0.0, 0.0, 1.0, 0.65],
        },
    ])
    .build(&context)?;

    window
        .render()
        .draw2d([&rectangle])
        .draw_raw_2d(&pipeline, [&triangle])
        .submit()
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn gpu_resource_builders_report_expected_invalid_states() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;

    assert_invalid_state(
        Shape::triangle(v2(0.0, 0.0), v2(0.0, 0.0), v2(1.0, 0.0)).build(&context),
        "triangle vertices must have unique positions",
    )?;
    assert_invalid_state(
        Shape::indexed(
            [
                vertex2(0.0, 0.0, Rgba::WHITE),
                vertex2(1.0, 0.0, Rgba::WHITE),
                vertex2(0.0, 1.0, Rgba::WHITE),
            ],
            [0, 1],
        )
        .build(&context),
        "indexed shape requires a non-empty triangle index list",
    )?;
    assert_invalid_state(
        Shape::indexed(
            [
                vertex2(f32::NAN, 0.0, Rgba::WHITE),
                vertex2(1.0, 0.0, Rgba::WHITE),
                vertex2(0.0, 1.0, Rgba::WHITE),
            ],
            [0, 1, 2],
        )
        .build(&context),
        "indexed shape vertex positions must not be NaN",
    )?;
    assert_invalid_state(
        Shape::indexed(
            [
                vertex2(0.0, f32::INFINITY, Rgba::WHITE),
                vertex2(1.0, 0.0, Rgba::WHITE),
                vertex2(0.0, 1.0, Rgba::WHITE),
            ],
            [0, 1, 2],
        )
        .build(&context),
        "indexed shape vertex positions must be finite",
    )?;
    assert_invalid_state(
        Shape::triangle(v2(0.0, 0.0), v2(1.0, 1.0), v2(2.0, 2.0)).build(&context),
        "triangle vertices must define finite, non-zero area",
    )?;
    assert_invalid_state(
        Shape::line(v2(0.0, 0.0), v2(0.0, 0.0)).build(&context),
        "line endpoints must be distinct",
    )?;
    assert_invalid_state(
        Shape::rect(100.0, 50.0)
            .corner_radii(CornerRadii::all(60.0))
            .build(&context),
        "rectangle corner radii must not overlap",
    )?;
    assert_invalid_state(
        Shape::rect(3.0e38, 3.0e38)
            .position(0.0, 0.0)
            .anchor(Anchor::TopLeft)
            .rotation(45.0)
            .build(&context),
        "rectangle vertex positions must be finite",
    )?;
    assert_invalid_state(
        Shape::circle(f32::MAX)
            .ellipse(1.0)
            .position(f32::MAX, 0.0)
            .build(&context),
        "circle vertex positions must not be NaN",
    )?;
    assert_invalid_state(
        raw::Geometry::<RawValidationVertex>::builder(Vec::<RawValidationVertex>::new())
            .build(&context),
        "raw geometry requires at least one vertex",
    )?;

    Ok(())
}
