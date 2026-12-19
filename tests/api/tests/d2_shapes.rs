// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Headless public API coverage for 2D shape builders.

use vmnl_graphics::{
    common::{BufferMemoryPreference, Rgba},
    d2::{
        Anchor, CornerRadii, IndexedShapeBuilder, LineCap, LineJoin, MiterFallbackPolicy,
        PolylineBuilder, PolylineInfo, RectBuilder, Shape, Vector2f, Vertex2D,
    },
    Context, VMNLResult,
};

fn point(x: f32, y: f32) -> Vector2f {
    Vector2f { x, y }
}

fn build_polyline(builder: PolylineBuilder, context: &Context) -> VMNLResult<Shape> {
    builder.build(context)
}

fn build_indexed_shape(builder: IndexedShapeBuilder, context: &Context) -> VMNLResult<Shape> {
    builder.build(context)
}

#[test]
fn round_cap_setters_reject_counts_below_two_immediately_without_a_context() {
    let points = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
    for segments in [0, 1] {
        let results = [
            Shape::line(points[0], points[1])
                .round_cap_segments(segments)
                .map(|_| ()),
            Shape::line(points[0], points[1])
                .cap(LineCap::Round)
                .round_cap_segments(segments)
                .map(|_| ()),
            Shape::line(points[0], points[1])
                .cap(LineCap::Square)
                .round_cap_segments(segments)
                .map(|_| ()),
            Shape::polyline(points)
                .round_cap_segments(segments)
                .map(|_| ()),
            Shape::polyline(points)
                .cap(LineCap::Round)
                .round_cap_segments(segments)
                .map(|_| ()),
            Shape::polyline(points)
                .closed()
                .round_cap_segments(segments)
                .map(|_| ()),
            Shape::circle(10.0).round_cap_segments(segments).map(|_| ()),
            Shape::circle(10.0)
                .filled(true)
                .round_cap_segments(segments)
                .map(|_| ()),
            Shape::circle(10.0)
                .ellipse(6.0)
                .sector(0.0, 90.0)
                .cap(LineCap::Round)
                .round_cap_segments(segments)
                .map(|_| ()),
        ];
        for result in results {
            assert!(matches!(result, Err(error) if matches!(
                error.kind(), vmnl_graphics::VMNLErrorKind::InvalidState(message)
                    if message == "round cap segments must be at least 2"
            )));
        }
    }
}

#[test]
fn round_cap_setters_preserve_exact_valid_boundary_counts_without_a_context() -> VMNLResult<()> {
    for segments in [2, u16::MAX] {
        let line = Shape::line(point(0.0, 0.0), point(4.0, 0.0)).round_cap_segments(segments)?;
        let polyline =
            Shape::polyline([point(0.0, 0.0), point(4.0, 0.0)]).round_cap_segments(segments)?;
        let circle = Shape::circle(10.0).round_cap_segments(segments)?;
        assert_eq!(line.round_cap_segment_count(), segments);
        assert_eq!(polyline.round_cap_segment_count(), segments);
        assert_eq!(circle.round_cap_segment_count(), segments);
    }
    Ok(())
}

#[test]
fn miter_fallback_policy_is_additive_inspectable_and_headless() -> VMNLResult<()> {
    assert_eq!(MiterFallbackPolicy::default(), MiterFallbackPolicy::Bevel);
    let points = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
    let builder = Shape::polyline(points);
    assert_eq!(
        builder.selected_miter_fallback_policy(),
        MiterFallbackPolicy::Bevel
    );
    let builder = builder
        .round_cap_segments(24)?
        .round_join_segments(8)
        .join(LineJoin::Miter)
        .miter_fallback_policy(MiterFallbackPolicy::Reject);
    assert_eq!(
        builder.selected_miter_fallback_policy(),
        MiterFallbackPolicy::Reject
    );
    assert_eq!(builder.round_cap_segment_count(), 24);
    assert_eq!(builder.round_join_segment_count(), 8);
    let _: fn(&Shape) -> Option<&PolylineInfo> = Shape::polyline_info;
    let error =
        vmnl_graphics::VMNLError::new(vmnl_graphics::VMNLErrorKind::MiterFallbackRequired {
            point_index: 2,
        });
    assert_eq!(
        error.to_string(),
        "miter requires bevel fallback at input point 2"
    );
    Ok(())
}

#[test]
fn line_round_cap_quality_is_inspectable_without_a_context() -> VMNLResult<()> {
    let builder = Shape::line(point(0.0, 0.0), point(4.0, 0.0));
    assert_eq!(builder.round_cap_segment_count(), 12);

    let builder = builder.round_cap_segments(24)?.cap(LineCap::Round);
    assert_eq!(builder.round_cap_segment_count(), 24);
    Ok(())
}

#[test]
fn polyline_round_cap_and_join_quality_are_independently_inspectable() -> VMNLResult<()> {
    let points = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
    let defaults = Shape::polyline(points);
    assert_eq!(defaults.round_cap_segment_count(), 12);
    assert_eq!(defaults.round_join_segment_count(), 12);

    let builders = [
        Shape::polyline(points)
            .round_cap_segments(24)?
            .round_join_segments(8),
        Shape::polyline(points)
            .round_join_segments(8)
            .round_cap_segments(24)?,
    ];
    for builder in builders {
        assert_eq!(builder.round_cap_segment_count(), 24);
        assert_eq!(builder.round_join_segment_count(), 8);
        let builder = builder
            .closed()
            .round_cap_segments(2)?
            .round_join_segments(u16::MAX);
        assert_eq!(builder.round_cap_segment_count(), 2);
        assert_eq!(builder.round_join_segment_count(), u16::MAX);
    }
    Ok(())
}

#[test]
fn circle_body_and_round_cap_quality_are_independently_inspectable() -> VMNLResult<()> {
    let defaults = Shape::circle(10.0);
    assert_eq!(defaults.segment_count(), 32);
    assert_eq!(defaults.round_cap_segment_count(), 32);

    let builders = [
        Shape::circle(10.0).segments(8).round_cap_segments(24)?,
        Shape::circle(10.0).round_cap_segments(24)?.segments(8),
    ];
    for builder in builders {
        assert_eq!(builder.segment_count(), 8);
        assert_eq!(builder.round_cap_segment_count(), 24);
        let builder = builder
            .filled(true)
            .round_cap_segments(2)?
            .segments(u16::MAX);
        assert_eq!(builder.round_cap_segment_count(), 2);
        assert_eq!(builder.segment_count(), u16::MAX);
    }
    Ok(())
}

#[test]
fn circle_builder_exposes_defaults_and_independent_fill_and_widths() {
    let defaults = Shape::circle(10.0);
    assert!(!defaults.is_filled());
    assert_eq!(defaults.inner_width().to_bits(), 0.5_f32.to_bits());
    assert_eq!(defaults.outer_width().to_bits(), 0.5_f32.to_bits());

    for filled in [false, true] {
        let cases = [
            (
                Shape::circle(10.0).filled(filled).inner(2.0),
                Shape::circle(10.0).inner(2.0).filled(filled),
                2.0_f32,
                0.5_f32,
            ),
            (
                Shape::circle(10.0).filled(filled).outer(3.0),
                Shape::circle(10.0).outer(3.0).filled(filled),
                0.5,
                3.0,
            ),
            (
                Shape::circle(10.0).filled(filled).width(8.0),
                Shape::circle(10.0).width(8.0).filled(filled),
                4.0,
                4.0,
            ),
        ];
        for (fill_first, width_first, inner, outer) in cases {
            for builder in [fill_first, width_first] {
                assert_eq!(builder.is_filled(), filled);
                assert_eq!(builder.inner_width().to_bits(), inner.to_bits());
                assert_eq!(builder.outer_width().to_bits(), outer.to_bits());
            }
        }
    }
}

#[test]
fn circle_width_getters_preserve_values_before_build_validation() {
    let builder = Shape::circle(10.0).inner(f32::NAN).outer(f32::INFINITY);
    assert!(builder.inner_width().is_nan());
    assert_eq!(builder.outer_width(), f32::INFINITY);
    assert!(!builder.is_filled());
}

#[test]
fn polyline_builder_and_line_join_are_exported_by_the_facade() {
    assert_eq!(LineJoin::default(), LineJoin::Bevel);

    let open: PolylineBuilder =
        Shape::polyline([point(0.0, 0.0), point(10.0, 5.0), point(20.0, 0.0)])
            .width(4.0)
            .cap(LineCap::Round)
            .join(LineJoin::Miter)
            .miter_limit(3.0)
            .segment_colors([Rgba::RED, Rgba::BLUE])
            .buffer_memory_preference(BufferMemoryPreference::Host);

    let closed_gradient: PolylineBuilder =
        Shape::polyline(vec![point(0.0, 0.0), point(10.0, 0.0), point(5.0, 10.0)])
            .join(LineJoin::Round)
            .point_colors([Rgba::RED, Rgba::YELLOW, Rgba::BLUE])
            .closed()
            .color(Rgba::CYAN);

    let _build: fn(PolylineBuilder, &Context) -> VMNLResult<Shape> = build_polyline;
    let _ = (open, closed_gradient);
}

#[test]
fn indexed_shape_builder_accepts_public_array_and_vector_inputs() {
    let vertices = [
        Vertex2D {
            position: point(0.0, 0.0),
            color: Rgba::RED,
        },
        Vertex2D {
            position: point(10.0, 0.0),
            color: Rgba::GREEN,
        },
        Vertex2D {
            position: point(0.0, 10.0),
            color: Rgba::BLUE,
        },
    ];

    let from_arrays: IndexedShapeBuilder =
        Shape::indexed(vertices, [0, 1, 2]).buffer_memory_preference(BufferMemoryPreference::Host);
    let from_vectors: IndexedShapeBuilder = Shape::indexed(vertices.to_vec(), vec![0, 1, 2])
        .buffer_memory_preference(BufferMemoryPreference::Host);

    let _build_signature: fn(IndexedShapeBuilder, &Context) -> VMNLResult<Shape> =
        build_indexed_shape;
    let _ = (from_arrays, from_vectors);
}

#[test]
fn corner_radii_and_rect_builder_corner_methods_are_exported_by_the_facade() {
    assert_eq!(CornerRadii::default(), CornerRadii::all(0.0));
    assert_eq!(CornerRadii::all(4.0), CornerRadii::new(4.0, 4.0, 4.0, 4.0));

    let uniform: RectBuilder = Shape::rect(240.0, 120.0)
        .position(100.0, 80.0)
        .corner_radius(16.0)
        .corner_segments(8)
        .color(Rgba::CYAN)
        .anchor(Anchor::Center)
        .rotation(20.0)
        .buffer_memory_preference(BufferMemoryPreference::Host);

    let independent: RectBuilder =
        Shape::rect(240.0, 120.0).corner_radii(CornerRadii::new(24.0, 8.0, 32.0, 0.0));

    let _: fn(RectBuilder, &Context) -> VMNLResult<Shape> = RectBuilder::build;
    let _ = (uniform, independent);
}
