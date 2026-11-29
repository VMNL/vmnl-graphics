// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Dynamic 2D transforms: animate one pivoted shape and draw two instances of the
//! same geometry in a single frame, without rebuilding any geometry.

use vmnl_graphics::{
    common::Rgba,
    d2::{Draw2D, Shape, Transform2D, Vector2f},
    time::Clock,
    Context, Key, PresentMode, VMNLResult, Window,
};

fn point(x: f32, y: f32) -> Vector2f {
    Vector2f { x, y }
}

fn main() -> VMNLResult<()> {
    let context = Context::new()?;
    let mut window = Window::builder()
        .title("VMNL dynamic transforms")
        .size(900, 600)
        .set_clear_color(Rgba::rgb(12, 16, 24))
        .present_mode(PresentMode::Auto)
        .build(&context)?;

    let mut rect = Shape::rect(120.0, 60.0)
        .color(Rgba::rgba(50, 170, 255, 255))
        .build(&context)?;
    let mut clock = Clock::new();

    println!("Press Escape to close.");
    let mut dt = clock.restart().as_secs_f32();
    while window.is_open() {
        for _ in window.poll_events() {}
        if window.input().keyboard().is_pressed(Key::Escape) {
            window.close();
        }

        let orbit = point(450.0 + 220.0 * dt.cos(), 300.0 + 120.0 * dt.sin());
        rect.set_transform(Transform2D::from_trs(
            orbit,
            dt * 1.5,
            point(1.0, 1.0),
            point(60.0, 30.0),
        )?);

        // A second instance of the SAME geometry via a per-draw override, built by
        // explicit composition in the shape's LOCAL frame: mirror + shrink around the
        // local pivot, then shift, then the stored placement. `a.then(b)` applies `a`
        // first, so local edits compose BEFORE the stored transform; composing the
        // other way would apply them in pixel space.
        let local_edit =
            Transform2D::from_trs(
                point(0.0, 0.0),
                0.0,
                point(-0.5, 0.5),
                point(60.0, 30.0)
            )?
            .then(Transform2D::from_translation(point(-170.0, 80.0))?
            )?;
        let second = local_edit.then(rect.transform())?;

        window
            .render()
            .draw2d_items([
                Draw2D::new(&rect),
                Draw2D::new(&rect).with_transform(second),
            ])
            .submit()?;
        dt += clock.restart().as_secs_f32();
    }

    Ok(())
}
