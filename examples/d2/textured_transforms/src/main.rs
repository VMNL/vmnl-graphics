// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Textured dynamic transforms: one textured quad is built once at a local origin and
//! drawn twice per frame — an orbiting, spinning instance driven by the stored
//! transform and a mirrored, scaled instance via a per-draw `Draw2D` override.
//! No geometry is rebuilt or reuploaded.

use vmnl_graphics::{
    common::Rgba,
    d2::{Draw2D, Shape, TexturedVertex2D, Transform2D, Vector2f},
    texture::{
        AlphaMode, ColorEncoding, PixelSource, Sampler, SamplerConfig, Texture2D, TextureFormat,
    },
    time::Clock,
    Context, Key, PresentMode, VMNLResult, Window,
};

fn point(x: f32, y: f32) -> Vector2f {
    Vector2f { x, y }
}

fn main() -> VMNLResult<()> {
    let context = Context::new()?;
    let mut window = Window::builder()
        .title("VMNL textured dynamic transforms")
        .size(900, 600)
        .set_clear_color(Rgba::rgb(12, 16, 24))
        .present_mode(PresentMode::Auto)
        .build(&context)?;

    // 2x2 checkerboard texture.
    let pixels = [
        255, 0, 220, 255, 0, 220, 255, 255, 0, 220, 255, 255, 255, 0, 220, 255,
    ];
    let source = PixelSource::new(2, 2, TextureFormat::Rgba8Unorm, &pixels)?
        .with_encoding(ColorEncoding::Linear)
        .with_alpha_mode(AlphaMode::Straight);
    let texture = Texture2D::from_pixels(&context, source).build()?;
    let sampler = Sampler::builder(&context)
        .config(SamplerConfig::nearest())
        .build()?;

    // Build once at a local origin: the quad spans (0,0)..(96,96), pivot at its center.
    let vertex = |x: f32, y: f32, uv: [f32; 2]| TexturedVertex2D {
        position: point(x, y),
        color: Rgba::WHITE,
        uv,
    };
    let mut quad = Shape::indexed_textured(
        [
            vertex(0.0, 0.0, [0.0, 0.0]),
            vertex(96.0, 0.0, [1.0, 0.0]),
            vertex(0.0, 96.0, [0.0, 1.0]),
            vertex(96.0, 96.0, [1.0, 1.0]),
        ],
        [0, 1, 2, 2, 1, 3],
        &texture.view(),
    )
    .sampler(&sampler)
    .build(&window)?;

    let mut clock = Clock::new();
    let mut t = clock.restart().as_secs_f32();

    println!("Press Escape to close.");
    while window.is_open() {
        for _ in window.poll_events() {}
        if window.input().keyboard().is_pressed(Key::Escape) {
            window.close();
        }

        // Stored transform: orbit the window center, spinning around the local pivot.
        let orbit = point(450.0 + 240.0 * t.cos(), 300.0 + 140.0 * t.sin());
        quad.set_transform(Transform2D::from_trs(
            orbit,
            t * 45.0,
            point(1.0, 1.0),
            point(48.0, 48.0),
        )?);

        // Second instance of the SAME geometry: mirror + shrink in the LOCAL frame,
        // then shift, then place — `a.then(b)` applies `a` first.
        let local_edit =
            Transform2D::from_trs(point(0.0, 0.0), 0.0, point(-0.6, 0.6), point(48.0, 48.0))?
                .then(Transform2D::from_translation(point(-150.0, 120.0))?)?;
        let second = local_edit.then(quad.transform())?;

        window
            .render()
            .draw2d_items([
                Draw2D::new(&quad),
                Draw2D::new(&quad).with_transform(second),
            ])
            .submit()?;
        t += clock.restart().as_secs_f32();
    }

    Ok(())
}
