// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Shape utilities for the VMNL library.

mod circle;
mod indexed;
mod line;
mod polygon;
mod polyline;
mod rect;
mod stroke;
mod textured;
mod triangle;
mod uv;
mod validation;

use super::render_item::{ColorDraw, Draw2D};
use super::{Drawable2D, GpuVertex2D, RenderItem2D, Vector2f, Vertex2D};
use crate::{
    common::{
        BlendMode, ColorBlendConfig, GpuGeometry, GraphicsResourceFactory, MaterialKey, PipelineKey,
    },
    d2::shape::circle::CircleBuilder,
    VMNLError, VMNLErrorKind, VMNLResult, Window,
};
pub use indexed::IndexedShapeBuilder;
pub use line::{LineBuilder, LineCap};
pub use polygon::PolygonBuilder;
pub use polyline::{LineJoin, PolylineBuilder};
pub use rect::{Anchor, CornerRadii, RectBuilder};
use std::sync::Arc;
pub(crate) use textured::{GpuTexturedVertex2D, TexturedDraw};
pub use textured::{TexturedShape, TexturedShapeBuilder, TexturedVertex2D};
pub use triangle::TriangleBuilder;
pub use uv::{UvMapping, UvTransform};
use vulkano::{device::DeviceOwned, pipeline::GraphicsPipeline};

/// Types of shape data that can be rendered in VMNL.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum ShapeKind {
    /// Circle-like shape.
    Circle,
    /// Raw vertex data without indices.
    RawVertices,
    /// Indexed geometry using vertex and index buffers.
    IndexedGeometry,
    /// Axis-aligned rectangle shape.
    Rectangle,
    /// Line shape defined by two vertices.
    Line,
    /// Filled polygon shape.
    Polygon,
    /// Connected thick stroke built from an ordered point path.
    Polyline,
}

/// One sample along an elliptical arc in the built-in X-right/Y-down coordinate system.
struct ArcSample {
    /// Absolute position of the sampled arc point.
    position: Vector2f,
    /// Sine of the sampled angle.
    sin: f32,
    /// Cosine of the sampled angle.
    cos: f32,
}

/// Sample `segment` of `segments` along an elliptical arc centered on `center`.
///
/// `segment` ranges from `0` to `segments`, inclusive, so a full sweep includes both arc
/// endpoints. The sampled angle is `start_radians + sweep_radians * segment / segments`.
/// Shared by every built-in circular arc boundary; do not duplicate the trigonometric loop.
fn arc_sample(
    center: Vector2f,
    radii: Vector2f,
    start_radians: f32,
    sweep_radians: f32,
    segment: u16,
    segments: u16,
) -> ArcSample {
    let t = f32::from(segment) / f32::from(segments);
    let angle = start_radians + sweep_radians * t;
    let (sin, cos) = angle.sin_cos();

    ArcSample {
        position: Vector2f {
            x: center.x + radii.x * cos,
            y: center.y + radii.y * sin,
        },
        sin,
        cos,
    }
}

/// Shape resource container holding vertex/index buffers and counts.
pub struct Shape {
    /// Type of graphics data.
    pub(crate) kind: ShapeKind,
    /// Color blending policy selected from the CPU-side vertex alpha values.
    pub(crate) blend_mode: BlendMode,
    /// Explicit blend pipeline and its configuration, when selected.
    blend_override: Option<(ColorBlendConfig, Arc<GraphicsPipeline>)>,
    /// GPU geometry used by the 2D backend.
    pub(crate) geometry: GpuGeometry<GpuVertex2D>,
}

impl AsRef<Self> for Shape {
    /// Allows treating a `Shape` reference as a reference to itself, enabling flexible API usage.
    fn as_ref(&self) -> &Self {
        self
    }
}

impl Drawable2D for Shape {
    /// Convert the shape into a 2D backend draw item.
    fn render_item_2d(&self) -> RenderItem2D {
        RenderItem2D {
            draw: Draw2D::Color(ColorDraw {
                pipeline_key: PipelineKey::Color2D,
                material_key: MaterialKey::VertexColor,
                blend_mode: self.blend_mode,
                blend_pipeline: self
                    .blend_override
                    .as_ref()
                    .map(|(_, pipeline)| pipeline.clone()),
                vertex_buffer: self.geometry.vertex_buffer.clone(),
                index_buffer: self.geometry.index_buffer.clone(),
                vertex_count: self.geometry.vertex_count,
                index_count: self.geometry.index_count,
            }),
        }
    }
}

impl GraphicsResourceFactory for Shape {}

impl Shape {
    /// Sets an explicit blend configuration for drawing this shape on a window.
    ///
    /// Creates a pipeline with the window's compiled 2D shaders and the supplied blend
    /// state. The pipeline is reused for later draws, including ordinary resize. Geometry
    /// buffers and vertex colors are reused. Supply factors that match the fragment
    /// shader's color and alpha output.
    ///
    /// # Arguments
    ///
    /// - `window` supplies the render target and 2D shaders. Draw the configured shape
    ///   on this window.
    /// - `blend` supplies the complete color attachment blend state.
    ///
    /// # Errors
    ///
    /// Returns `InvalidState` for a window from a different context, or a Vulkan pipeline
    /// error if the target cannot use the configuration. Failure preserves the current state.
    ///
    /// # Example
    ///
    /// <a id="example-color-blend"></a>
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::{Context, VMNLResult, Window};
    /// use vmnl_graphics::common::ColorBlendConfig;
    /// use vmnl_graphics::d2::Shape;
    ///
    /// fn draw(context: &Context, window: &mut Window) -> VMNLResult<()> {
    ///     let mut shape = Shape::rect(80.0, 40.0)
    ///         .color([255, 0, 0, 128])
    ///         .build(context)?;
    ///     shape.set_color_blend(window, ColorBlendConfig::straight_alpha())?;
    ///     assert_eq!(shape.color_blend_config(), ColorBlendConfig::straight_alpha());
    ///     window.render().draw2d([&shape]).submit()?;
    ///     shape.clear_color_blend();
    ///     Ok(())
    /// }
    /// ```
    pub fn set_color_blend(&mut self, window: &Window, blend: ColorBlendConfig) -> VMNLResult<()> {
        if !Arc::ptr_eq(
            self.geometry.vertex_buffer.as_subbuffer().device(),
            &window.device(),
        ) {
            return Err(VMNLError::new(VMNLErrorKind::InvalidState(
                "shape and blend window must belong to the same context".into(),
            )));
        }

        let pipeline = window.create_color_2d_blend_pipeline(blend)?;
        self.blend_override = Some((blend, pipeline));
        Ok(())
    }

    /// Restores the automatic blend configuration selected from the vertex alpha values.
    ///
    /// # Example
    ///
    /// See [the shared example](Self#example-color-blend).
    pub fn clear_color_blend(&mut self) {
        self.blend_override = None;
    }

    /// Returns the effective color blend configuration.
    ///
    /// With automatic blending, fully opaque vertices disable blending. Otherwise,
    /// the legacy blend weights the source RGB and alpha by the source alpha.
    ///
    /// # Example
    ///
    /// See [the shared example](Self#example-color-blend).
    #[must_use]
    pub fn color_blend_config(&self) -> ColorBlendConfig {
        match &self.blend_override {
            Some((config, _)) => *config,
            None => match self.blend_mode {
                BlendMode::Opaque => ColorBlendConfig::opaque(),
                BlendMode::Alpha => ColorBlendConfig::legacy_alpha(),
            },
        }
    }

    /// Creates a circle builder with a required radius.
    ///
    /// The circle center defaults to `(0, 0)` and its color defaults to white.
    /// The returned builder is currently usable through type inference and has no public
    /// import path. Setters configure CPU data; `build(&Context)` consumes the builder
    /// and allocates/uploads context-associated vertex and index buffers.
    ///
    /// Defaults: unfilled, 32 segments, equal radii, inner/outer offsets of `0.5`, no sector
    /// or cap, and device memory preference. The outer offset applies even when filled,
    /// so the default boundary radius is `radius + 0.5`.
    ///
    /// Configure an ellipse with `.ellipse(radius_y)`. `.width(w)` sets both offsets to
    /// `w / 2`; `.inner(w)` and `.outer(w)` change one offset. Width setters preserve
    /// filling. `.filled(true)` preserves offsets and ignores only the inner boundary.
    /// Inspect these values using `.is_filled()`, `.inner_width()`, and `.outer_width()`;
    /// getters return stored CPU configuration before build validation.
    /// `.segments(n)` sets subdivisions across the complete shape or requested sweep.
    ///
    /// `.sector(start, sweep)` uses degrees, zero at the top, positive clockwise in the
    /// built-in X-right/Y-down coordinates. Every sector requires `.cap(LineCap::...)`,
    /// even when filled or covering a full turn. Caps affect only unfilled sectors;
    /// a cap without a sector is rejected. Round caps use 32 fixed subdivisions per end.
    ///
    /// `build` rejects non-finite centers, non-positive/non-finite radii, zero segments,
    /// starts outside `0..=360`, zero or over-360-degree absolute sweeps, unmatched
    /// sector/cap pairs, and non-finite generated vertex positions with `InvalidState`.
    /// Unfilled shapes additionally require finite, strictly positive inner and outer offsets.
    /// Final positions are checked before GPU allocation, including for filled shapes whose
    /// stored outer offset is not parameter-validated. Finite degenerate or self-intersecting
    /// geometry is not rejected. GPU allocation/upload errors are propagated.
    ///
    /// # Arguments
    ///
    /// - `radius`: Finite, strictly positive reference radius in pixel-like 2D coordinates.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # use vmnl_graphics::Context;
    /// # use vmnl_graphics::d2::Shape;
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// # let context = Context::new()?;
    /// let circle = Shape::circle(50.0).position(100.0, 120.0).build(&context)?;
    /// # drop(circle);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// <a id="example-circle-sector"></a>
    ///
    /// Configure an outlined sector with independent inward and outward offsets.
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::{Context, common::{BufferMemoryPreference, Rgba}};
    /// use vmnl_graphics::d2::{LineCap, Shape};
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let context = Context::new()?;
    /// let sector = Shape::circle(24.0)
    ///     .position(60.0, 60.0)
    ///     .ellipse(16.0)
    ///     .filled(false)
    ///     .width(4.0)
    ///     .inner(2.0)
    ///     .outer(3.0)
    ///     .sector(0.0, std::f32::consts::FRAC_PI_2)
    ///     .cap(LineCap::Butt)
    ///     .segments(32)
    ///     .color(Rgba::WHITE)
    ///     .buffer_memory_preference(BufferMemoryPreference::Host);
    /// assert!(!sector.is_filled());
    /// assert_eq!(sector.inner_width(), 2.0);
    /// assert_eq!(sector.outer_width(), 3.0);
    /// let _shape = sector.build(&context)?;
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn circle(radius: f32) -> CircleBuilder {
        CircleBuilder::new(radius)
    }

    pub(crate) fn blend_mode_from_vertices(vertices: &[Vertex2D]) -> BlendMode {
        if vertices.iter().all(|vertex| vertex.color.a == 255) {
            BlendMode::Opaque
        } else {
            BlendMode::Alpha
        }
    }

    /// Creates a rectangle builder with a required size.
    ///
    /// `position` defaults to `(0, 0)` and `color` defaults to white.
    /// Corners are sharp by default; use [`RectBuilder::corner_radius`] or
    /// [`RectBuilder::corner_radii`] to round them.
    ///
    /// # Arguments
    ///
    /// - `w`: Rectangle width in pixels.
    /// - `h`: Rectangle height in pixels.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # use vmnl_graphics::Context;
    /// # use vmnl_graphics::common::Rgba;
    /// # use vmnl_graphics::d2::Shape;
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// # let context = Context::new()?;
    /// let rectangle = Shape::rect(200.0, 100.0)
    ///     .position(100.0, 150.0)
    ///     .color(Rgba::new(255, 0, 0, 255))
    ///     .build(&context)?;
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn rect(w: f32, h: f32) -> RectBuilder {
        RectBuilder::new(Vector2f { x: w, y: h })
    }

    /// Creates an indexed shape builder from required vertex and index data.
    ///
    /// `build` requires triangle-list indices, in-bounds references, representable counts,
    /// and finite positions for every supplied vertex. Structural/count/index errors take
    /// precedence over position errors; NaN positions take precedence over infinities.
    /// Repeated indices, unused vertices, duplicate positions, either winding, and degenerate
    /// triangles remain accepted so callers retain explicit triangle-list control.
    ///
    /// # Arguments
    ///
    /// - `vertices`: Vertex list containing 2D positions and colors.
    /// - `indices`: Triangle index list referencing `vertices`.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # use vmnl_graphics::Context;
    /// # use vmnl_graphics::common::Rgba;
    /// # use vmnl_graphics::d2::{Shape, Vector2f, Vertex2D};
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// # let context = Context::new()?;
    /// let vertices = [
    ///     Vertex2D { position: Vector2f { x: 100.0, y: 100.0 }, color: Rgba::new(255, 0, 0, 255) },
    ///     Vertex2D { position: Vector2f { x: 300.0, y: 100.0 }, color: Rgba::new(0, 255, 0, 255) },
    ///     Vertex2D { position: Vector2f { x: 200.0, y: 300.0 }, color: Rgba::new(0, 0, 255, 255) },
    /// ];
    /// let indices = [0, 1, 2];
    ///
    /// let indexed_shape = Shape::indexed(vertices, indices)
    ///     .build(&context)?;
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn indexed<V, I>(vertices: V, indices: I) -> IndexedShapeBuilder
    where
        V: Into<Vec<Vertex2D>>,
        I: Into<Vec<u32>>,
    {
        IndexedShapeBuilder::new(vertices.into(), indices.into())
    }

    /// Creates a triangle builder from exactly three required positions.
    ///
    /// `color` defaults to white. Use `vertex_colors` for per-vertex colors.
    ///
    /// # Arguments
    ///
    /// - `a`: First triangle position.
    /// - `b`: Second triangle position.
    /// - `c`: Third triangle position.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # use vmnl_graphics::Context;
    /// # use vmnl_graphics::common::Rgba;
    /// # use vmnl_graphics::d2::{Shape, Vector2f};
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// # let context = Context::new()?;
    /// let triangle = Shape::triangle(
    ///     Vector2f { x: 100.0, y: 150.0 },
    ///     Vector2f { x: 300.0, y: 150.0 },
    ///     Vector2f { x: 200.0, y: 300.0 },
    /// )
    ///     .color(Rgba::new(255, 0, 0, 255))
    ///     .build(&context)?;
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn triangle(a: Vector2f, b: Vector2f, c: Vector2f) -> TriangleBuilder {
        TriangleBuilder::new(a, b, c)
    }
    /// Creates a triangle builder from exactly three required vertices.
    ///
    /// # Arguments
    ///
    /// - `vertices`: Three vertices containing triangle positions and colors.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # use vmnl_graphics::Context;
    /// # use vmnl_graphics::common::Rgba;
    /// # use vmnl_graphics::d2::{Shape, Vector2f, Vertex2D};
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// # let context = Context::new()?;
    /// let vertex1 = Vertex2D {
    ///     position: Vector2f { x: 100.0, y: 150.0 },
    ///     color: Rgba::new(255, 0, 0, 255),
    /// };
    /// let vertex2 = Vertex2D {
    ///     position: Vector2f { x: 300.0, y: 150.0 },
    ///     color: Rgba::new(0, 255, 0, 255),
    /// };
    /// let vertex3 = Vertex2D {
    ///     position: Vector2f { x: 200.0, y: 300.0 },
    ///     color: Rgba::new(0, 0, 255, 255),
    /// };
    /// let triangle = Shape::triangle_from_vertices([vertex1, vertex2, vertex3])
    ///     .build(&context)?;
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn triangle_from_vertices(vertices: [Vertex2D; 3]) -> TriangleBuilder {
        TriangleBuilder::from_vertices(vertices)
    }

    /// Creates a line builder from required endpoints.
    ///
    /// `width` defaults to `1.0`, `cap` defaults to `Butt`, and `color` defaults to white.
    ///
    /// # Arguments
    ///
    /// - `from`: Start point of the line.
    /// - `to`: End point of the line.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # use vmnl_graphics::Context;
    /// # use vmnl_graphics::common::Rgba;
    /// # use vmnl_graphics::d2::{LineCap, Shape, Vector2f};
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// # let context = Context::new()?;
    /// let line = Shape::line(Vector2f { x: 100.0, y: 150.0 }, Vector2f { x: 300.0, y: 150.0 })
    ///     .width(5.0)
    ///     .cap(LineCap::Round)
    ///     .color(Rgba::new(0, 0, 255, 255))
    ///     .build(&context)?;
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn line(from: Vector2f, to: Vector2f) -> LineBuilder {
        LineBuilder::new(from, to)
    }

    /// Creates a filled polygon builder from ordered boundary points.
    ///
    /// Colors default to opaque white. The boundary is closed implicitly;
    /// do not repeat the first point. Positions use pixel-like 2D coordinates.
    /// Supports simple convex or concave polygons with at least three points.
    /// Construction stores CPU data without validating geometry or allocating GPU buffers.
    ///
    /// # Arguments
    ///
    /// - `points` contains the boundary positions in traversal order. Pass an array or vector of 2D
    ///   points.
    ///
    /// # Example
    ///
    /// ```rust
    /// use vmnl_graphics::common::Rgba;
    /// use vmnl_graphics::d2::{Shape, Vector2f};
    ///
    /// let points = [
    ///     Vector2f { x: 0.0, y: 0.0 },
    ///     Vector2f { x: 100.0, y: 0.0 },
    ///     Vector2f { x: 50.0, y: 100.0 },
    /// ];
    /// let builder = Shape::polygon(points).color(Rgba::new(255, 0, 0, 255));
    /// ```
    #[must_use]
    pub fn polygon<P>(points: P) -> PolygonBuilder
    where
        P: Into<Vec<Vector2f>>,
    {
        PolygonBuilder::new(points.into())
    }

    /// Creates a filled polygon builder from ordered boundary vertices.
    ///
    /// Preserves supplied colors. The boundary is closed implicitly;
    /// do not repeat the first vertex. Positions use pixel-like 2D coordinates.
    /// Supports simple convex or concave polygons with at least three vertices.
    /// Construction stores CPU data without validating geometry or allocating GPU buffers.
    ///
    /// # Arguments
    ///
    /// - `vertices` contains the boundary positions and colors in traversal order. Pass an array or
    ///   vector of colored 2D vertices.
    ///
    /// # Example
    ///
    /// ```rust
    /// use vmnl_graphics::{common::Rgba, d2::{Shape, Vector2f, Vertex2D}};
    ///
    /// let vertices = [
    ///     Vertex2D { position: Vector2f { x: 0.0, y: 0.0 }, color: Rgba::RED },
    ///     Vertex2D { position: Vector2f { x: 10.0, y: 0.0 }, color: Rgba::GREEN },
    ///     Vertex2D { position: Vector2f { x: 0.0, y: 10.0 }, color: Rgba::BLUE },
    /// ];
    /// let _builder = Shape::polygon_from_vertices(vertices);
    /// ```
    #[must_use]
    pub fn polygon_from_vertices<V>(vertices: V) -> PolygonBuilder
    where
        V: Into<Vec<Vertex2D>>,
    {
        PolygonBuilder::from_vertices(vertices.into())
    }

    /// Creates a polyline builder from an ordered collection of 2D points.
    ///
    /// The path is open by default. Width defaults to `1.0`, cap to `Butt`,
    /// join to `Bevel`, miter limit to `4.0`, color to opaque white, and buffer
    /// memory preference to `Device`. Open paths require at least two points;
    /// closed paths require at least three. Points and width use pixel-like 2D
    /// coordinates. Invalid values and color-count mismatches fail before GPU
    /// buffer allocation. Building generates and uploads one indexed shape.
    ///
    /// # Arguments
    ///
    /// - `points` contains the ordered centerline positions. Pass an array or vector in the order the
    ///   stroke follows the path.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # use vmnl_graphics::common::Rgba;
    /// # use vmnl_graphics::d2::{LineCap, LineJoin, Shape, Vector2f};
    /// # use vmnl_graphics::{Context, VMNLResult};
    /// # fn main() -> VMNLResult<()> {
    /// # let context = Context::new()?;
    /// let polyline = Shape::polyline([
    ///     Vector2f { x: 100.0, y: 100.0 },
    ///     Vector2f { x: 220.0, y: 160.0 },
    ///     Vector2f { x: 340.0, y: 100.0 },
    /// ])
    /// .width(8.0)
    /// .cap(LineCap::Round)
    /// .join(LineJoin::Round)
    /// .point_colors([Rgba::RED, Rgba::YELLOW, Rgba::BLUE])
    /// .build(&context)?;
    /// # drop(polyline);
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn polyline<P>(points: P) -> PolylineBuilder
    where
        P: Into<Vec<Vector2f>>,
    {
        PolylineBuilder::new(points.into())
    }
}

impl Drop for Shape {
    fn drop(&mut self) {
        log::trace!(
            "dropping {:?} shape (vertices={}, indices={})",
            self.kind,
            self.geometry.vertex_count,
            self.geometry.index_count
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::Rgba;

    fn vertex(alpha: u8) -> Vertex2D {
        Vertex2D {
            position: Vector2f { x: 0.0, y: 0.0 },
            color: Rgba::rgba(255, 255, 255, alpha),
        }
    }

    #[test]
    fn blend_mode_from_vertices_is_opaque_when_all_alpha_values_are_255() {
        let vertices = [vertex(255), vertex(255), vertex(255)];

        assert_eq!(
            Shape::blend_mode_from_vertices(&vertices),
            BlendMode::Opaque
        );
    }

    #[test]
    fn blend_mode_from_vertices_is_alpha_when_one_alpha_is_below_255() {
        let vertices = [vertex(255), vertex(254), vertex(255)];

        assert_eq!(Shape::blend_mode_from_vertices(&vertices), BlendMode::Alpha);
    }

    #[test]
    fn blend_mode_from_vertices_is_alpha_when_one_alpha_is_zero() {
        let vertices = [vertex(255), vertex(0), vertex(255)];

        assert_eq!(Shape::blend_mode_from_vertices(&vertices), BlendMode::Alpha);
    }
}
