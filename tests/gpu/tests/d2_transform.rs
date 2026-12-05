// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! GPU contracts for dynamic 2D transforms without rebuilding geometry.

use std::path::PathBuf;

use vmnl_gpu_tests::gpu_test_guard;
use vmnl_graphics::{
    common::Rgba,
    d2::{Draw2D, Drawable2D, Shape, Transform2D, Vector2f},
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

// Silence unused-import warning when Drawable2D is only referenced in doc builds.
#[allow(unused)]
fn _trait_object_reference(drawable: &dyn Drawable2D) {
    let _ = drawable.transform_2d();
}
