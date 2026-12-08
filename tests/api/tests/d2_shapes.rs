// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Headless public API coverage for 2D shapes and UV mapping.

use vmnl_graphics::{
    common::{BufferMemoryPreference, ColorBlendConfig, Rgba},
    d2::{
        Anchor, CornerRadii, IndexedShapeBuilder, LineBuilder, LineCap, LineJoin, PolygonBuilder,
        PolylineBuilder, RectBuilder, Shape, TexturedShapeBuilder, TexturedVertex2D,
        TriangleBuilder, UvMapping, UvTransform, Vector2f, Vertex2D,
    },
    texture::{PixelRect, SamplerCoordinateMode, Texture2D, TextureView2D},
    Context, VMNLErrorKind, VMNLResult, Window,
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

fn assert_invalid_uv_input<T>(result: VMNLResult<T>) {
    assert!(matches!(result, Err(error) if matches!(error.kind(), VMNLErrorKind::InvalidState(_))));
}

#[test]
fn textured_shape_sources_expose_the_same_builder() {
    let _: fn([TexturedVertex2D; 3], [u32; 3], &TextureView2D) -> TexturedShapeBuilder =
        Shape::indexed_textured;
    let _: fn([TexturedVertex2D; 3], [u32; 3], &Texture2D) -> TexturedShapeBuilder =
        Shape::indexed_textured_from_texture;
    let _: fn(RectBuilder, &TextureView2D) -> VMNLResult<TexturedShapeBuilder> =
        RectBuilder::textured;
    let _: fn(RectBuilder, &Texture2D) -> VMNLResult<TexturedShapeBuilder> =
        RectBuilder::textured_from_texture;
    let _: fn(RectBuilder, &Context) -> VMNLResult<Shape> = RectBuilder::build;
    let _: fn(LineBuilder, &TextureView2D) -> VMNLResult<TexturedShapeBuilder> =
        LineBuilder::textured;
    let _: fn(LineBuilder, &Texture2D) -> VMNLResult<TexturedShapeBuilder> =
        LineBuilder::textured_from_texture;
    let _: fn(PolygonBuilder, &TextureView2D) -> VMNLResult<TexturedShapeBuilder> =
        PolygonBuilder::textured;
    let _: fn(PolygonBuilder, &Texture2D) -> VMNLResult<TexturedShapeBuilder> =
        PolygonBuilder::textured_from_texture;
    let _: fn(PolylineBuilder, &TextureView2D) -> VMNLResult<TexturedShapeBuilder> =
        PolylineBuilder::textured;
    let _: fn(PolylineBuilder, &Texture2D) -> VMNLResult<TexturedShapeBuilder> =
        PolylineBuilder::textured_from_texture;
    let _: fn(TriangleBuilder, &TextureView2D) -> VMNLResult<TexturedShapeBuilder> =
        TriangleBuilder::textured;
    let _: fn(TriangleBuilder, &Texture2D) -> VMNLResult<TexturedShapeBuilder> =
        TriangleBuilder::textured_from_texture;
    let _: fn(&TextureView2D) -> VMNLResult<TexturedShapeBuilder> =
        |view| Shape::circle(4.0).textured(view);
    let _: fn(&Texture2D) -> VMNLResult<TexturedShapeBuilder> =
        |texture| Shape::circle(4.0).textured_from_texture(texture);
    let _: fn(TexturedShapeBuilder, PixelRect) -> TexturedShapeBuilder =
        TexturedShapeBuilder::texture_region;
    let _: fn(TexturedShapeBuilder, UvTransform) -> TexturedShapeBuilder =
        TexturedShapeBuilder::uv_transform;
}

#[test]
fn shape_color_blend_api_exposes_shared_configuration() {
    let _: fn(&mut Shape, &Window, ColorBlendConfig) -> VMNLResult<()> = Shape::set_color_blend;
    let _: fn(&Shape) -> ColorBlendConfig = Shape::color_blend_config;
    let _: fn(&mut Shape) = Shape::clear_color_blend;
    let _: fn(TexturedShapeBuilder, ColorBlendConfig) -> TexturedShapeBuilder =
        TexturedShapeBuilder::color_blend;
}

#[test]
fn uv_mapping_uses_local_bounds_before_rotation() -> VMNLResult<()> {
    let positions = [point(10.0, 20.0), point(30.0, 20.0), point(10.0, 60.0)];
    let uvs = UvMapping::default().map_positions(&positions)?;
    let rotated: Vec<_> = positions
        .into_iter()
        .zip(uvs)
        .map(|(position, uv)| (point(-position.y, position.x), uv))
        .collect();
    assert_eq!(
        rotated,
        [
            (point(-20.0, 10.0), [0.0, 0.0]),
            (point(-20.0, 30.0), [1.0, 0.0]),
            (point(-60.0, 10.0), [0.0, 1.0]),
        ]
    );
    Ok(())
}

#[test]
fn uv_mapping_handles_a_zero_size_axis_and_extreme_finite_positions() -> VMNLResult<()> {
    let positions = [point(-f32::MAX, 7.0), point(0.0, 7.0), point(f32::MAX, 7.0)];
    let uvs = UvMapping::Bounds.map_positions(&positions)?;
    assert_eq!(uvs, [[0.0, 0.0], [0.5, 0.0], [1.0, 0.0]]);
    assert!(UvMapping::Bounds.map_positions(&[])?.is_empty());
    for non_finite in [f32::NAN, f32::INFINITY] {
        assert_invalid_uv_input(UvMapping::Bounds.map_positions(&[point(non_finite, 0.0)]));
    }
    Ok(())
}

#[test]
fn uv_transform_resolves_the_same_region_in_texel_and_normalized_units() -> VMNLResult<()> {
    let transform = UvTransform::new([0.25, 0.5], [0.5, -1.0])?;
    let region = PixelRect::new(16, 8, 32, 16)?;
    let uvs = [[0.0, 0.0], [1.0, 1.0], [8.0, -4.0]];
    assert_eq!(transform.offset(), [0.25, 0.5]);
    assert_eq!(transform.scale(), [0.5, -1.0]);
    assert_eq!(
        transform.map_to_view(uvs, [128, 64], Some(region), SamplerCoordinateMode::Texel)?,
        [[24.0, 16.0], [40.0, 0.0], [152.0, 80.0]]
    );
    assert_eq!(
        transform.map_to_view(
            uvs,
            [128, 64],
            Some(region),
            SamplerCoordinateMode::Normalized
        )?,
        [[0.1875, 0.25], [0.3125, 0.0], [1.1875, 1.25]]
    );
    let fixed_u = UvTransform::new([0.25, 0.0], [0.0, 1.0])?;
    assert_eq!(
        fixed_u.map_to_view(
            [[0.0, 0.0], [1.0, 1.0]],
            [128, 64],
            Some(region),
            SamplerCoordinateMode::Texel,
        )?,
        [[24.0, 8.0], [24.0, 24.0]]
    );
    Ok(())
}

#[test]
fn uv_transform_defaults_to_identity_on_the_full_view() -> VMNLResult<()> {
    let uvs = [[0.0, 1.0], [-1.0, 2.0], [f32::MAX, -f32::MAX]];
    assert_eq!(
        UvTransform::default().map_to_view(
            uvs,
            [u32::MAX, 32],
            None,
            SamplerCoordinateMode::Normalized,
        )?,
        uvs
    );
    Ok(())
}

#[test]
fn uv_transform_rejects_invalid_regions_and_coordinates() -> VMNLResult<()> {
    let default = UvTransform::default();
    let mode = SamplerCoordinateMode::Normalized;
    assert_invalid_uv_input(PixelRect::new(u32::MAX, 0, 1, 1));
    assert_invalid_uv_input(PixelRect::new(0, 0, 0, 1));
    let region = PixelRect::new(15, 0, 2, 1)?;
    assert_invalid_uv_input(default.map_to_view([[0.0; 2]], [16, 8], Some(region), mode));
    assert_invalid_uv_input(default.map_to_view([[0.0; 2]], [0, 8], None, mode));
    for non_finite in [f32::NAN, f32::INFINITY] {
        assert_invalid_uv_input(default.map_to_view([[0.0, non_finite]], [16, 8], None, mode));
        assert_invalid_uv_input(UvTransform::new([0.0, non_finite], [1.0; 2]));
        assert_invalid_uv_input(UvTransform::new([0.0; 2], [non_finite, 1.0]));
    }
    let transform = UvTransform::new([0.0; 2], [2.0; 2])?;
    assert_invalid_uv_input(transform.map_to_view([[f32::MAX, 0.0]], [16, 8], None, mode));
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
