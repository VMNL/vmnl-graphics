// SPDX-FileCopyrightText: 2026 VMNL contributors
// SPDX-License-Identifier: MIT

//! Compare two round-join subdivision counts on a long straight polyline.

use vmnl_graphics::{
    common::Rgba,
    d2::{LineJoin, Shape, Vector2f},
    Context, VMNLResult, Window,
};

const POINT_COUNT: u16 = 22_000;

fn main() -> VMNLResult<()> {
    let context = Context::new()?;

    let polyline = Shape::polyline(
        (0..POINT_COUNT)
            .map(|index| Vector2f {
                x: 40.0 + f32::from(index) * 0.025,
                y: 90.0,
            })
            .collect::<Vec<_>>(),
    )
    .width(8.0)
    .join(LineJoin::Round)
    .round_join_segments(65_535)
    .color(Rgba::CYAN)
    .build(&context)?;

    println!("Built {POINT_COUNT} collinear points with 65535 subdivisions.");

    let mut window = Window::builder()
        .title("VMNL d2_polyline_join_capacity — 12 top, 65535 bottom")
        .size(640, 260)
        .set_clear_color(Rgba::rgb(12, 16, 24))
        .build(&context)?;

    while window.is_open() {
        for _ in window.poll_events() {}
        if window.is_open() {
            window
                .render()
                .draw2d([&polyline])
                .submit()?;
        }
    }

    Ok(())
}
