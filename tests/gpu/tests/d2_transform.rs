// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! GPU contracts for dynamic 2D transforms without rebuilding geometry.

use std::path::PathBuf;

use vmnl_gpu_tests::gpu_test_guard;
use vmnl_graphics::{
    common::Rgba,
    d2::{Draw2D, Drawable2D, Shape, TexturedVertex2D, Transform2D, Vector2f},
    texture::{PixelSource, Texture2D, TextureFormat},
    Context, ShaderSource, VMNLErrorKind, VMNLResult, VertexShaderInterface, Window,
};

const LEGACY_VERT: &str = include_str!("../fixtures/color2d.vert");
const MANAGED_VERT: &str = include_str!("../fixtures/transform2d.vert");
const FRAG: &str = include_str!("../fixtures/color2d.frag");

fn point(x: f32, y: f32) -> Vector2f {
    Vector2f { x, y }
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name)
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn vertex_shader_interface_inspection_and_last_setter_wins() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;

    let window = Window::builder().build(&context)?;
    assert_eq!(
        window.requested_vertex_shader_interface(),
        VertexShaderInterface::Managed
    );
    assert_eq!(
        window.effective_vertex_shader_interface(),
        VertexShaderInterface::Managed
    );

    let window = Window::builder()
        .vertex_shader(ShaderSource::Path(fixture("color2d.vert")))
        .build(&context)?;
    assert_eq!(
        window.effective_vertex_shader_interface(),
        VertexShaderInterface::Legacy
    );

    let window = Window::builder()
        .vertex_shader(ShaderSource::Path(fixture("color2d.vert")))
        .vertex_shader_with_transform(ShaderSource::Path(fixture("transform2d.vert")))
        .build(&context)?;
    assert_eq!(
        window.effective_vertex_shader_interface(),
        VertexShaderInterface::Managed
    );

    let window = Window::builder()
        .vertex_shader_with_transform(ShaderSource::Path(fixture("transform2d.vert")))
        .vertex_shader(ShaderSource::Path(fixture("color2d.vert")))
        .build(&context)?;
    assert_eq!(
        window.effective_vertex_shader_interface(),
        VertexShaderInterface::Legacy
    );
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn stored_transform_and_overrides_draw_one_mesh_twice_in_one_submission() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::new(&context)?;

    // Indexed geometry built once at a local origin; placement is runtime state.
    let mut rect = Shape::rect(40.0, 20.0).build(&context)?;
    assert!(rect.transform().is_identity());
    rect.set_transform(Transform2D::from_trs(
        point(120.0, 80.0),
        30.0,
        point(1.0, 1.0),
        point(20.0, 10.0),
    )?);
    assert!(!rect.transform().is_identity());

    // The render item captures the stored transform by value.
    let item = rect.render_item_2d();
    assert_eq!(item.transform(), rect.transform());

    // Non-indexed geometry with alpha blending in the same pass.
    let triangle = Shape::triangle(point(0.0, 0.0), point(50.0, 0.0), point(25.0, 40.0))
        .color(Rgba::rgba(255, 0, 0, 128))
        .build(&context)?;

    let right = Transform2D::from_trs(
        point(260.0, 80.0),
        -30.0,
        point(2.0, 1.0),
        point(20.0, 10.0),
    )?;
    window
        .render()
        .draw2d_items([
            Draw2D::new(&rect),
            Draw2D::new(&rect).with_transform(right),
            Draw2D::new(&triangle)
                .with_transform(Transform2D::from_translation(point(400.0, 300.0))?),
        ])
        .submit()?;

    // The legacy draw2d path uses the stored transform unchanged.
    window.render().draw2d([&rect]).submit()?;

    // Explicit composition is a distinct placement from replacement.
    let composed = rect
        .transform()
        .then(Transform2D::from_translation(point(32.0, 0.0))?)?;
    window
        .render()
        .draw2d_items([Draw2D::new(&rect).with_transform(composed)])
        .submit()?;
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn legacy_interface_rejects_non_identity_transform_before_submission() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::builder()
        .vertex_shader(ShaderSource::Src(LEGACY_VERT.into()))
        .fragment_shader(ShaderSource::Src(FRAG.into()))
        .build(&context)?;
    assert_eq!(
        window.effective_vertex_shader_interface(),
        VertexShaderInterface::Legacy
    );

    let mut rect = Shape::rect(40.0, 20.0).build(&context)?;
    rect.set_transform(Transform2D::from_translation(point(120.0, 80.0))?);

    let err = window.render().draw2d([&rect]).submit().unwrap_err();
    assert!(matches!(err.kind(), VMNLErrorKind::InvalidState(_)));

    // An identity transform still submits on the legacy interface.
    let plain = Shape::rect(40.0, 20.0).build(&context)?;
    window.render().draw2d([&plain]).submit()?;
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn managed_custom_vertex_shader_opt_in_applies_transforms() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::builder()
        .vertex_shader_with_transform(ShaderSource::Src(MANAGED_VERT.into()))
        .fragment_shader(ShaderSource::Src(FRAG.into()))
        .build(&context)?;
    assert_eq!(
        window.effective_vertex_shader_interface(),
        VertexShaderInterface::Managed
    );

    let mut rect = Shape::rect(40.0, 20.0).build(&context)?;
    rect.set_transform(Transform2D::from_trs(
        point(120.0, 80.0),
        90.0,
        point(1.5, 1.5),
        point(20.0, 10.0),
    )?);
    let moved = Transform2D::from_translation(point(300.0, 200.0))?;
    window
        .render()
        .draw2d_items([Draw2D::new(&rect), Draw2D::new(&rect).with_transform(moved)])
        .submit()?;
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn transform_animation_across_frames_reuses_geometry() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::new(&context)?;

    let mut rect = Shape::rect(40.0, 20.0).build(&context)?;
    for frame in 0..8 {
        let angle = frame as f32 * 15.0;
        rect.set_transform(Transform2D::from_trs(
            point(120.0 + frame as f32 * 8.0, 80.0),
            angle,
            point(1.0, 1.0),
            point(20.0, 10.0),
        )?);
        window.render().draw2d([&rect]).submit()?;
    }
    Ok(())
}

fn textured_quad(
    context: &Context,
    window: &Window,
) -> VMNLResult<vmnl_graphics::d2::TexturedShape> {
    let pixels = [
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let source = PixelSource::new(2, 2, TextureFormat::Rgba8Unorm, &pixels)?;
    let texture = Texture2D::from_pixels(context, source).build()?;
    let vertex = |x: f32, y: f32, uv: [f32; 2]| TexturedVertex2D {
        position: point(x, y),
        color: Rgba::WHITE,
        uv,
    };
    // Local geometry (0,0)..(80,80); placement is runtime state.
    Shape::indexed_textured(
        [
            vertex(0.0, 0.0, [0.0, 0.0]),
            vertex(80.0, 0.0, [1.0, 0.0]),
            vertex(0.0, 80.0, [0.0, 1.0]),
            vertex(80.0, 80.0, [1.0, 1.0]),
        ],
        [0, 1, 2, 2, 1, 3],
        &texture.view(),
    )
    .build(window)
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn textured_shape_drawn_twice_with_different_transforms_in_one_submission() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::new(&context)?;

    let mut quad = textured_quad(&context, &window)?;
    assert!(quad.transform().is_identity());
    quad.set_transform(Transform2D::from_trs(
        point(120.0, 120.0),
        15.0,
        point(1.0, 1.0),
        point(40.0, 40.0),
    )?);
    assert_eq!(quad.render_item_2d().transform(), quad.transform());

    let scaled = Transform2D::from_trs(
        point(500.0, 300.0),
        -25.0,
        point(0.5, 1.5),
        point(40.0, 40.0),
    )?;
    window
        .render()
        .draw2d_items([
            Draw2D::new(&quad),
            Draw2D::new(&quad).with_transform(scaled),
        ])
        .submit()?;
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn textured_shape_transform_rejected_on_legacy_interface_window() -> VMNLResult<()> {
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::builder()
        .vertex_shader(ShaderSource::Src(LEGACY_VERT.into()))
        .fragment_shader(ShaderSource::Src(FRAG.into()))
        .build(&context)?;

    let mut quad = textured_quad(&context, &window)?;
    quad.set_transform(Transform2D::from_translation(point(120.0, 120.0))?);

    let err = window.render().draw2d([&quad]).submit().unwrap_err();
    assert!(matches!(err.kind(), VMNLErrorKind::InvalidState(_)));
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn wrapper_default_transform_applies_identically_through_draw2d_and_draw2d_items() -> VMNLResult<()>
{
    // Review regression: a wrapper delegating render_item_2d to an inner shape must
    // resolve the same stored transform through both entry points. On a legacy window,
    // both must reject the non-identity default with InvalidState.
    use vmnl_graphics::d2::RenderItem2D;

    struct MovedShape {
        shape: Shape,
        transform: Transform2D,
    }
    impl Drawable2D for MovedShape {
        fn render_item_2d(&self) -> RenderItem2D {
            self.shape.render_item_2d()
        }
        fn transform_2d(&self) -> Transform2D {
            self.transform
        }
    }

    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::builder()
        .vertex_shader(ShaderSource::Src(LEGACY_VERT.into()))
        .fragment_shader(ShaderSource::Src(FRAG.into()))
        .build(&context)?;

    let moved = MovedShape {
        shape: Shape::rect(40.0, 20.0).build(&context)?,
        transform: Transform2D::from_translation(point(12.0, 0.0))?,
    };
    assert_eq!(
        Draw2D::new(&moved).effective_transform(),
        Transform2D::from_translation(point(12.0, 0.0))?
    );

    let err = window.render().draw2d([&moved]).submit().unwrap_err();
    assert!(matches!(err.kind(), VMNLErrorKind::InvalidState(_)));
    let err = window
        .render()
        .draw2d_items([Draw2D::new(&moved)])
        .submit()
        .unwrap_err();
    assert!(matches!(err.kind(), VMNLErrorKind::InvalidState(_)));
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn overflowing_transform_is_rejected_before_submission() -> VMNLResult<()> {
    // Review regression (#122 preflight): scaling a vertex at x=2 by f32::MAX must fail
    // with InvalidState, not submit Ok.
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let mut window = Window::new(&context)?;

    let mut rect = Shape::rect(4.0, 4.0).position(2.0, 0.0).build(&context)?;
    rect.set_transform(Transform2D::from_trs(
        point(0.0, 0.0),
        0.0,
        point(f32::MAX, 1.0),
        point(0.0, 0.0),
    )?);
    let err = window.render().draw2d([&rect]).submit().unwrap_err();
    assert!(matches!(err.kind(), VMNLErrorKind::InvalidState(_)));

    // A finite draw far outside the viewport still succeeds and clips normally.
    let mut far = Shape::rect(40.0, 20.0).build(&context)?;
    far.set_transform(Transform2D::from_translation(point(1e9, -1e9))?);
    assert_eq!(far.local_bounds()[0], point(0.0, 0.0));
    window.render().draw2d([&far]).submit()?;
    Ok(())
}

#[test]
#[ignore = "Requires Vulkan + GLFW display."]
fn managed_interface_rejects_wrong_sized_custom_vertex_shader_at_build() -> VMNLResult<()> {
    // Review regression: vertex_shader_with_transform must reject a shader whose push
    // block is not exactly 48 bytes, at window creation.
    let _guard = gpu_test_guard();
    let context = Context::new()?;
    let result = Window::builder()
        .vertex_shader_with_transform(ShaderSource::Src(LEGACY_VERT.into()))
        .fragment_shader(ShaderSource::Src(FRAG.into()))
        .build(&context);
    let err = match result {
        Err(err) => err,
        Ok(_) => {
            panic!("window creation must reject an 8-byte push block on the managed interface")
        }
    };
    assert!(matches!(err.kind(), VMNLErrorKind::InvalidState(_)));

    // The correct 48-byte managed block is accepted.
    let window = Window::builder()
        .vertex_shader_with_transform(ShaderSource::Src(MANAGED_VERT.into()))
        .fragment_shader(ShaderSource::Src(FRAG.into()))
        .build(&context)?;
    assert_eq!(
        window.effective_vertex_shader_interface(),
        VertexShaderInterface::Managed
    );
    Ok(())
}

// Silence unused-import warning when Drawable2D is only referenced in doc builds.
#[allow(unused)]
fn _trait_object_reference(drawable: &dyn Drawable2D) {
    let _ = drawable.transform_2d();
}
