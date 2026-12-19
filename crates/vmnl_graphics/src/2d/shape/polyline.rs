// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Builder and configuration types for connected 2D strokes.

use super::{
    stroke::{tessellate_stroke, StrokeColors, StrokeStyle},
    validation::validate_positive_finite,
    Shape, ShapeKind, Vector2f,
};
use crate::{
    common::{BufferMemoryPreference, Rgba},
    d2::IndexedShapeBuilder,
    Context, VMNLError, VMNLErrorKind, VMNLResult,
};

/// Join style used where adjacent polyline segments meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LineJoin {
    /// Clip the outer corner between the adjacent segment edges.
    #[default]
    Bevel,
    /// Extend the outer edges to their intersection, subject to the miter limit and
    /// [`MiterFallbackPolicy`].
    Miter,
    /// Approximate a circular arc around the outer corner.
    Round,
}

/// Selects what happens when a requested miter requires bevel fallback.
///
/// Used only with [`LineJoin::Miter`]. The default preserves the existing limited-miter
/// geometry; strict rejection happens on the CPU before any GPU buffer is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MiterFallbackPolicy {
    /// Uses a bevel when the requested miter cannot be retained.
    #[default]
    Bevel,
    /// Rejects the shape when the requested miter cannot be retained.
    Reject,
}

/// Owns the requested stroke settings and actual bevel-fallback indices of a built polyline.
///
/// Obtained through [`Shape::polyline_info`]. Indices refer to the original input point
/// order, including point zero for closed paths, and are sorted and unique. Open endpoints
/// are never reported. Straight or reversing joins with no corner geometry are not bevel
/// fallbacks. The report owns its indices independently of the input points and remains
/// unchanged for the lifetime of its shape. Reading it allocates nothing and requires no
/// native initialization; building it may allocate CPU storage proportional to fallback count.
/// Requested subdivision counts remain visible even when their cap or join style is inactive.
#[derive(Debug, Clone, PartialEq)]
pub struct PolylineInfo {
    pub(super) cap: super::LineCap,
    pub(super) round_cap_segments: u16,
    pub(super) join: LineJoin,
    pub(super) round_join_segments: u16,
    pub(super) miter_limit: f32,
    pub(super) miter_fallback_policy: MiterFallbackPolicy,
    pub(super) closed: bool,
    pub(super) bevel_fallback_joins: Vec<usize>,
}

impl PolylineInfo {
    /// Returns the requested endpoint cap style, ignored when the path is closed.
    #[must_use]
    pub const fn cap(&self) -> super::LineCap {
        self.cap
    }

    /// Returns the requested subdivisions per round endpoint cap.
    #[must_use]
    pub const fn round_cap_segment_count(&self) -> u16 {
        self.round_cap_segments
    }

    /// Returns the requested corner style.
    #[must_use]
    pub const fn join(&self) -> LineJoin {
        self.join
    }

    /// Returns the requested subdivisions per round corner.
    #[must_use]
    pub const fn round_join_segment_count(&self) -> u16 {
        self.round_join_segments
    }

    /// Returns the requested miter length limit in multiples of half the stroke width.
    #[must_use]
    pub const fn miter_limit(&self) -> f32 {
        self.miter_limit
    }

    /// Returns the requested policy for miter-to-bevel fallback.
    #[must_use]
    pub const fn miter_fallback_policy(&self) -> MiterFallbackPolicy {
        self.miter_fallback_policy
    }

    /// Returns whether the input path was closed.
    #[must_use]
    pub const fn is_closed(&self) -> bool {
        self.closed
    }

    /// Returns the original input-point indices whose miter corners used bevel fallback.
    #[must_use]
    pub fn bevel_fallback_joins(&self) -> &[usize] {
        &self.bevel_fallback_joins
    }
}

#[derive(Clone, Debug, PartialEq)]
enum PolylineColorMode {
    Uniform(Rgba),
    Point(Vec<Rgba>),
    Segment(Vec<Rgba>),
}

struct PolylineOptions {
    points: Vec<Vector2f>,
    width: f32,
    cap: super::LineCap,
    round_cap_segments: u16,
    join: LineJoin,
    round_join_segments: u16,
    miter_limit: f32,
    miter_fallback_policy: MiterFallbackPolicy,
    color_mode: PolylineColorMode,
    closed: bool,
    buffer_memory_preference: BufferMemoryPreference,
}

impl PolylineOptions {
    fn new(points: Vec<Vector2f>) -> Self {
        Self {
            points,
            width: 1.0,
            cap: super::LineCap::Butt,
            round_cap_segments: 12,
            join: LineJoin::Bevel,
            round_join_segments: 12,
            miter_limit: 4.0,
            miter_fallback_policy: MiterFallbackPolicy::default(),
            color_mode: PolylineColorMode::Uniform(Rgba::WHITE),
            closed: false,
            buffer_memory_preference: BufferMemoryPreference::default(),
        }
    }
}

/// Builder for one indexed thick stroke through an ordered list of points.
///
/// Points and width use pixel-like 2D coordinates. Defaults are width `1.0`,
/// butt caps, 12 subdivisions per round endpoint cap and per round join, bevel joins,
/// miter limit `4.0`,
/// opaque white, open path, and `BufferMemoryPreference::Device`.
/// Open paths need at least two points;
/// closed paths need at least three. Adjacent duplicate points, non-finite
/// coordinates, invalid widths or miter limits, and color-count mismatches
/// return `InvalidState` before GPU buffer allocation.
///
/// Building generates CPU geometry and allocates/uploads one vertex buffer
/// and one index buffer. The resulting shape owns those context-associated
/// buffers; changing the path requires building a new shape. Build requires a
/// Vulkan context, and drawing requires a compatible window/render backend.
///
/// # Example
///
/// ```rust,no_run
/// use vmnl_graphics::{Context, common::{BufferMemoryPreference, Rgba}};
/// use vmnl_graphics::d2::{LineCap, LineJoin, Shape, Vector2f};
///
/// # fn main() -> vmnl_graphics::VMNLResult<()> {
/// let context = Context::new()?;
/// let points = [
///     Vector2f { x: 20.0, y: 20.0 },
///     Vector2f { x: 80.0, y: 20.0 },
///     Vector2f { x: 80.0, y: 60.0 },
/// ];
/// let _open = Shape::polyline(points)
///     .width(4.0)
///     .join(LineJoin::Miter)
///     .miter_limit(3.0)
///     .cap(LineCap::Round)
///     .round_cap_segments(24)?
///     .point_colors([Rgba::RED, Rgba::GREEN, Rgba::BLUE])
///     .buffer_memory_preference(BufferMemoryPreference::Host)
///     .build(&context)?;
/// let _closed = Shape::polyline(points).closed()
///     .segment_colors([Rgba::RED, Rgba::GREEN, Rgba::BLUE])
///     .build(&context)?;
/// let _uniform = Shape::polyline(points).color(Rgba::WHITE).build(&context)?;
/// # Ok(())
/// # }
/// ```
pub struct PolylineBuilder {
    options: PolylineOptions,
}

impl PolylineBuilder {
    pub(crate) fn new(points: Vec<Vector2f>) -> Self {
        Self {
            options: PolylineOptions::new(points),
        }
    }

    /// Sets the uniform stroke width in pixel-like 2D units.
    ///
    /// Defaults to `1.0`; the value must be finite and strictly positive.
    ///
    /// # Arguments
    ///
    /// - `width` supplies the positive finite stroke width in pixel-like 2D units.
    ///
    /// # Example
    ///
    /// See [`width` in the shared example](Self#example).
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.options.width = width;
        self
    }

    /// Sets the cap style at the first and last points of an open path.
    ///
    /// Defaults to `LineCap::Butt`. Closed paths have no endpoint caps.
    ///
    /// # Arguments
    ///
    /// - `cap` selects the end treatment for an open path from the [`LineCap`](super::LineCap)
    ///   variants. Closing the path disables end caps.
    ///
    /// # Example
    ///
    /// See [`cap` in the shared example](Self#example).
    #[must_use]
    pub fn cap(mut self, cap: super::LineCap) -> Self {
        self.options.cap = cap;
        self
    }

    /// Sets the number of subdivisions per round endpoint cap.
    ///
    /// Defaults to `12`. Applies only to open paths with [`LineCap::Round`](super::LineCap::Round);
    /// closed paths have no endpoint caps. Changing this count preserves the cap and join
    /// styles and does not change round-join subdivision.
    ///
    /// Consumes the builder and returns `Ok(builder)` with the exact stored count replaced.
    /// Validates immediately, including for closed paths and inactive round caps. The setter
    /// only changes CPU configuration, without native initialization, geometry generation,
    /// GPU allocation or upload. Higher counts generate more cap vertices and triangles
    /// during [`Self::build`], increasing CPU geometry and GPU buffer storage.
    ///
    /// # Arguments
    ///
    /// - `segments` supplies subdivisions per semicircular cap, in `2..=u16::MAX`.
    ///
    /// # Errors
    ///
    /// Returns [`VMNLErrorKind::InvalidState`] if `segments` is `0` or `1`, regardless of
    /// cap style or path closure. The count is never clamped; the consumed builder is not
    /// returned on failure. Propagate the error with `?` or handle the returned `Result`.
    ///
    /// # Example
    ///
    /// See [`round_cap_segments` in the shared example](Self#example).
    pub fn round_cap_segments(mut self, segments: u16) -> VMNLResult<Self> {
        if segments < 2 {
            return Err(VMNLError::new(VMNLErrorKind::InvalidState(
                "round cap segments must be at least 2".to_string(),
            )));
        }

        self.options.round_cap_segments = segments;
        Ok(self)
    }

    /// Returns the configured subdivisions per round endpoint cap.
    #[must_use]
    pub const fn round_cap_segment_count(&self) -> u16 {
        self.options.round_cap_segments
    }

    /// Sets the join style at each intermediate point, or every point when closed.
    ///
    /// Defaults to `LineJoin::Bevel`. Miter joins longer than `miter_limit`
    /// times half the stroke width use [`Self::miter_fallback_policy`]: bevel by
    /// default, or strict rejection. [`Shape::polyline_info`] reports actual fallback.
    ///
    /// # Arguments
    ///
    /// - `join` selects how adjacent segments meet at a corner from the [`LineJoin`] variants.
    ///
    /// # Example
    ///
    /// See [`join` in the shared example](Self#example).
    #[must_use]
    pub fn join(mut self, join: LineJoin) -> Self {
        self.options.join = join;
        self
    }

    /// Sets the requested number of subdivisions per round join.
    ///
    /// Defaults to `12`. Consumes the builder and returns it with the stored count
    /// replaced. Only changes CPU configuration, preserving cap subdivisions, join
    /// style, and path closure.
    /// Higher counts generate more join vertices and triangles during [`Self::build`],
    /// increasing CPU geometry and GPU buffer storage.
    /// For an odd count, the middle fan triangle is split at its outer-edge midpoint
    /// to center the incoming/outgoing color boundary. This adds one triangle (three
    /// vertices and three indices) per round corner, without changing the arc samples
    /// or sampled outline. Even counts use the existing middle arc vertex.
    ///
    /// # Arguments
    ///
    /// - `segments` supplies subdivisions per round join, from `1` through `u16::MAX`.
    ///   [`Self::build`] rejects zero before geometry allocation when [`LineJoin::Round`]
    ///   is selected and the path has join positions. Other join styles and two-point
    ///   open paths ignore the count. Closed paths retain their joins.
    ///
    /// # Example
    ///
    /// ```
    /// use vmnl_graphics::d2::{LineJoin, Shape, Vector2f};
    ///
    /// let builder = Shape::polyline([
    ///     Vector2f { x: 0.0, y: 0.0 },
    ///     Vector2f { x: 4.0, y: 0.0 },
    ///     Vector2f { x: 4.0, y: 4.0 },
    /// ])
    /// .join(LineJoin::Round)
    /// .round_join_segments(8);
    /// ```
    #[must_use]
    pub fn round_join_segments(mut self, segments: u16) -> Self {
        self.options.round_join_segments = segments;
        self
    }

    /// Returns the configured subdivisions per round join.
    #[must_use]
    pub const fn round_join_segment_count(&self) -> u16 {
        self.options.round_join_segments
    }

    /// Selects whether a miter requiring bevel fallback is rendered or rejected.
    ///
    /// Defaults to [`MiterFallbackPolicy::Bevel`]. Only affects [`LineJoin::Miter`];
    /// it preserves the requested join style, quality, miter limit, and path closure.
    /// [`Self::build`] checks strict requests before creating GPU buffers and reports
    /// the first rejected input point as [`VMNLErrorKind::MiterFallbackRequired`].
    ///
    /// # Arguments
    ///
    /// - `policy` selects compatibility bevel fallback or strict rejection.
    ///
    /// # Example
    ///
    /// ```
    /// use vmnl_graphics::d2::{Shape, Vector2f, LineJoin, MiterFallbackPolicy};
    /// let builder = Shape::polyline([
    ///     Vector2f { x: 0.0, y: 0.0 }, Vector2f { x: 4.0, y: 0.0 },
    ///     Vector2f { x: 4.0, y: 4.0 },
    /// ]).join(LineJoin::Miter).miter_fallback_policy(MiterFallbackPolicy::Reject);
    /// assert_eq!(builder.selected_miter_fallback_policy(), MiterFallbackPolicy::Reject);
    /// ```
    #[must_use]
    pub fn miter_fallback_policy(mut self, policy: MiterFallbackPolicy) -> Self {
        self.options.miter_fallback_policy = policy;
        self
    }

    /// Returns the requested miter fallback policy, including when the join style is inactive.
    #[must_use]
    pub const fn selected_miter_fallback_policy(&self) -> MiterFallbackPolicy {
        self.options.miter_fallback_policy
    }

    /// Sets the maximum miter length as a multiple of half the stroke width.
    ///
    /// Defaults to `4.0`. The value must be finite and strictly positive;
    /// it affects only `LineJoin::Miter`.
    ///
    /// # Arguments
    ///
    /// - `limit` supplies the miter length limit in multiples of half the stroke width.
    ///
    /// # Example
    ///
    /// See [`miter_limit` in the shared example](Self#example).
    #[must_use]
    pub fn miter_limit(mut self, limit: f32) -> Self {
        self.options.miter_limit = limit;
        self
    }

    /// Sets one color for the complete stroke.
    ///
    /// Calling this method selects uniform color and replaces any prior point
    /// or segment color mode. If the color alpha is below 255, the shape uses
    /// the existing alpha blend mode.
    ///
    /// # Arguments
    ///
    /// - `color` supplies the stroke color as an [`Rgba`] value or an RGB/RGBA byte array.
    ///
    /// # Example
    ///
    /// See [`color` in the shared example](Self#example).
    #[must_use]
    pub fn color<C>(mut self, color: C) -> Self
    where
        C: Into<Rgba>,
    {
        self.options.color_mode = PolylineColorMode::Uniform(color.into());
        self
    }

    /// Sets one color for each input point.
    ///
    /// Colors interpolate component-wise along each segment. Join vertices
    /// use the color at their shared point, including the last-to-first segment
    /// of a closed path. The slice must contain exactly one color per point.
    /// Calling this method replaces the selected uniform or segment color mode.
    ///
    /// # Arguments
    ///
    /// - `colors` supplies one color per source point in path order, as an array or vector.
    ///
    /// # Example
    ///
    /// See [`point_colors` in the shared example](Self#example).
    #[must_use]
    pub fn point_colors<C>(mut self, colors: C) -> Self
    where
        C: Into<Vec<Rgba>>,
    {
        self.options.color_mode = PolylineColorMode::Point(colors.into());
        self
    }

    /// Sets one flat color for each path segment.
    ///
    /// Open paths need `points.len() - 1` colors. Paths made closed by [`Self::closed`]
    /// need one color per point, including the closing segment. [`Self::build`] checks the
    /// count. Adjacent segments with different colors meet at a hard transition through
    /// the join. This call replaces the selected uniform or point color mode.
    ///
    /// # Arguments
    ///
    /// - `colors` supplies one [`Rgba`] per path segment, in traversal order. Pass an array or
    ///   vector of colors.
    ///
    /// # Example
    ///
    /// See [`segment_colors` in the shared example](Self#example).
    #[must_use]
    pub fn segment_colors<C>(mut self, colors: C) -> Self
    where
        C: Into<Vec<Rgba>>,
    {
        self.options.color_mode = PolylineColorMode::Segment(colors.into());
        self
    }

    /// Closes the path with an implicit segment from the last point to the first.
    ///
    /// Closed paths need at least three points, use one join per point, and
    /// have no endpoint caps.
    ///
    /// # Example
    ///
    /// See [`closed` in the shared example](Self#example).
    #[must_use]
    pub fn closed(mut self) -> Self {
        self.options.closed = true;
        self
    }

    /// Sets the preferred memory placement for the vertex and index buffers.
    ///
    /// Defaults to `BufferMemoryPreference::Device`. This is a preference,
    /// not a guarantee.
    ///
    /// # Arguments
    ///
    /// - `preference` selects preferred host or device placement for the vertex and index buffers. See
    ///   [`BufferMemoryPreference`].
    ///
    /// # Example
    ///
    /// See [`buffer_memory_preference` in the shared example](Self#example).
    #[must_use]
    pub fn buffer_memory_preference(mut self, preference: BufferMemoryPreference) -> Self {
        self.options.buffer_memory_preference = preference;
        self
    }

    /// Generates and upload one indexed polyline shape.
    ///
    /// Invalid points, dimensions, miter limits, color counts, or backend count
    /// conversions return `InvalidState` before GPU buffer allocation.
    ///
    /// # Arguments
    ///
    /// - `context` supplies the device and allocator. Reuse the context of the window that will
    ///   render the stroke.
    ///
    /// # Errors
    ///
    /// Returns `InvalidState` for invalid stroke input, zero subdivisions for active round
    /// joins, unrepresentable geometry, or failed temporary storage reservation. Round-cap
    /// counts are already validated by [`Self::round_cap_segments`].
    /// Returns [`VMNLErrorKind::MiterFallbackRequired`] with the first input corner index
    /// when strict miter handling would require bevel fallback. No GPU buffer is created
    /// on this rejection. Successful shapes expose immutable settings and fallback indices
    /// through [`Shape::polyline_info`].
    /// Returns `VulkanVertexBufferCreationFailed`
    /// or `VulkanIndexBufferCreationFailed` if the corresponding GPU buffer cannot be created.
    ///
    /// # Example
    ///
    /// See [`build` in the shared example](Self#example).
    pub fn build(self, context: &Context) -> VMNLResult<Shape> {
        validate_parameters(&self.options)?;
        let colors: StrokeColors<'_> = match &self.options.color_mode {
            PolylineColorMode::Uniform(color) => StrokeColors::Uniform(*color),
            PolylineColorMode::Point(colors) => StrokeColors::Point(colors),
            PolylineColorMode::Segment(colors) => StrokeColors::Segment(colors),
        };
        let mesh = tessellate_stroke(
            &self.options.points,
            self.options.width,
            StrokeStyle {
                cap: self.options.cap,
                round_cap_segments: self.options.round_cap_segments,
                join: self.options.join,
                round_join_segments: self.options.round_join_segments,
                miter_limit: self.options.miter_limit,
                closed: self.options.closed,
                miter_fallback_policy: self.options.miter_fallback_policy,
            },
            colors,
        )?;
        let mut shape = IndexedShapeBuilder::indexed_shape_with_kind(
            context,
            &mesh.vertices,
            &mesh.indices,
            self.options.buffer_memory_preference,
            ShapeKind::Polyline,
            "polyline",
        )?;
        shape.polyline_info = Some(PolylineInfo {
            cap: self.options.cap,
            round_cap_segments: self.options.round_cap_segments,
            join: self.options.join,
            round_join_segments: self.options.round_join_segments,
            miter_limit: self.options.miter_limit,
            miter_fallback_policy: self.options.miter_fallback_policy,
            closed: self.options.closed,
            bevel_fallback_joins: mesh.bevel_fallback_joins,
        });
        Ok(shape)
    }
}

fn validate_parameters(options: &PolylineOptions) -> VMNLResult<()> {
    let minimum_point_count: usize = if options.closed { 3 } else { 2 };
    if options.points.len() < minimum_point_count {
        let message: &str = if options.closed {
            "closed polyline requires at least three points"
        } else {
            "open polyline requires at least two points"
        };
        return Err(invalid_state(message));
    }

    if options
        .points
        .iter()
        .any(|point| point.x.is_nan() || point.y.is_nan())
    {
        return Err(invalid_state("polyline points must not be NaN"));
    }
    if options
        .points
        .iter()
        .any(|point| !point.x.is_finite() || !point.y.is_finite())
    {
        return Err(invalid_state("polyline points must be finite"));
    }
    for pair in options.points.windows(2) {
        if pair[0] == pair[1] {
            return Err(invalid_state(
                "consecutive polyline points must be distinct",
            ));
        }
    }
    if options.closed && options.points.first() == options.points.last() {
        return Err(invalid_state(
            "closed polyline must not repeat its first point",
        ));
    }

    validate_positive_finite(&[options.width], "polyline width")?;
    validate_positive_finite(&[options.miter_limit], "polyline miter limit")?;

    let expected_segment_colors: usize = segment_count(options.points.len(), options.closed);
    match &options.color_mode {
        PolylineColorMode::Uniform(_) => {}
        PolylineColorMode::Point(colors) if colors.len() == options.points.len() => {}
        PolylineColorMode::Point(_) => {
            return Err(invalid_state(
                "polyline point colors must match point count",
            ));
        }
        PolylineColorMode::Segment(colors) if colors.len() == expected_segment_colors => {}
        PolylineColorMode::Segment(_) => {
            return Err(invalid_state(
                "polyline segment colors must match segment count",
            ));
        }
    }
    Ok(())
}

fn segment_count(point_count: usize, closed: bool) -> usize {
    if closed {
        point_count
    } else {
        point_count.saturating_sub(1)
    }
}

fn invalid_state(message: &str) -> VMNLError {
    VMNLError::new(VMNLErrorKind::InvalidState(message.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::BufferMemoryPreference;
    use crate::d2::Vertex2D;

    fn point(x: f32, y: f32) -> Vector2f {
        Vector2f { x, y }
    }

    fn options(points: Vec<Vector2f>) -> PolylineOptions {
        PolylineOptions::new(points)
    }

    fn valid_mesh(result: VMNLResult<(Vec<Vertex2D>, Vec<u32>)>) -> (Vec<Vertex2D>, Vec<u32>) {
        assert!(result.is_ok());
        result.unwrap_or_default()
    }

    fn assert_invalid(options: &PolylineOptions, expected: &str) {
        assert!(matches!(
            validate_parameters(options),
            Err(error)
                if matches!(
                    error.kind(),
                    VMNLErrorKind::InvalidState(message) if message == expected
                )
        ));
    }

    #[test]
    fn defaults_and_color_mode_precedence_match_the_builder_contract() {
        let base: PolylineBuilder = PolylineBuilder::new(vec![point(0.0, 0.0), point(1.0, 0.0)]);
        assert_eq!(base.options.width.to_bits(), 1.0_f32.to_bits());
        assert_eq!(base.options.cap, super::super::LineCap::Butt);
        assert_eq!(base.options.join, LineJoin::Bevel);
        assert_eq!(base.options.miter_limit.to_bits(), 4.0_f32.to_bits());
        assert_eq!(
            base.options.color_mode,
            PolylineColorMode::Uniform(Rgba::WHITE)
        );
        assert!(!base.options.closed);
        assert_eq!(
            base.options.buffer_memory_preference,
            BufferMemoryPreference::Device
        );

        let replaced: PolylineBuilder = base
            .point_colors([Rgba::RED, Rgba::BLUE])
            .segment_colors([Rgba::GREEN])
            .color(Rgba::CYAN);
        assert_eq!(
            replaced.options.color_mode,
            PolylineColorMode::Uniform(Rgba::CYAN)
        );
    }

    #[test]
    fn round_cap_segments_defaults_and_override_preserve_other_settings() -> VMNLResult<()> {
        let builder = PolylineBuilder::new(vec![point(0.0, 0.0), point(4.0, 0.0)]);
        assert_eq!(builder.options.round_cap_segments, 12);
        assert_eq!(builder.options.round_join_segments, 12);

        let builder = builder
            .width(3.0)
            .cap(super::super::LineCap::Round)
            .join(LineJoin::Miter)
            .miter_limit(2.0)
            .color(Rgba::BLUE)
            .round_cap_segments(24)?
            .round_join_segments(8);

        assert_eq!(builder.round_cap_segment_count(), 24);
        assert_eq!(builder.round_join_segment_count(), 8);

        assert_eq!(builder.options.round_cap_segments, 24);
        assert_eq!(builder.options.round_join_segments, 8);
        assert_eq!(builder.options.width.to_bits(), 3.0_f32.to_bits());
        assert_eq!(builder.options.cap, super::super::LineCap::Round);
        assert_eq!(builder.options.join, LineJoin::Miter);
        assert_eq!(builder.options.miter_limit.to_bits(), 2.0_f32.to_bits());
        assert_eq!(
            builder.options.color_mode,
            PolylineColorMode::Uniform(Rgba::BLUE)
        );
        assert!(!builder.options.closed);

        let builder = builder.closed().round_cap_segments(4)?;
        assert!(builder.options.closed);
        assert_eq!(builder.options.round_cap_segments, 4);
        assert_eq!(builder.options.round_join_segments, 8);
        Ok(())
    }

    #[test]
    fn explicit_cap_quality_preserves_round_join_geometry() -> VMNLResult<()> {
        let points = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
        // Two quads and one 12-triangle round join contribute 44 vertices and 48 indices.
        // Two caps add 2 * (n + 2) vertices and 6 * n indices independently of the join.
        for (segments, expected_vertices, expected_indices) in [(4, 56, 72), (24, 96, 192)] {
            let (vertices, indices) = tessellate_stroke(
                &points,
                2.0,
                StrokeStyle {
                    cap: super::super::LineCap::Round,
                    round_cap_segments: segments,
                    join: LineJoin::Round,
                    round_join_segments: 12,
                    miter_limit: 4.0,
                    closed: false,
                    miter_fallback_policy: MiterFallbackPolicy::Bevel,
                },
                StrokeColors::Uniform(Rgba::WHITE),
            )
            .map(|mesh| (mesh.vertices, mesh.indices))?;
            assert_eq!(vertices.len(), expected_vertices);
            assert_eq!(indices.len(), expected_indices);
        }
        Ok(())
    }

    #[test]
    fn cap_quality_below_two_is_rejected_only_when_polyline_caps_are_active() -> VMNLResult<()> {
        let points = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
        for (cap, closed) in [
            (super::super::LineCap::Round, false),
            (super::super::LineCap::Butt, false),
            (super::super::LineCap::Round, true),
        ] {
            let mesh = |segments| {
                tessellate_stroke(
                    &points,
                    2.0,
                    StrokeStyle {
                        cap,
                        round_cap_segments: segments,
                        join: LineJoin::Round,
                        round_join_segments: 12,
                        miter_limit: 4.0,
                        closed,
                        miter_fallback_policy: MiterFallbackPolicy::Bevel,
                    },
                    StrokeColors::Uniform(Rgba::WHITE),
                )
                .map(|mesh| (mesh.vertices, mesh.indices))
            };
            for segments in [1, 0] {
                if cap == super::super::LineCap::Round && !closed {
                    assert!(matches!(
                        mesh(segments),
                        Err(error) if matches!(
                            error.kind(),
                            VMNLErrorKind::InvalidState(message)
                                if message == "round cap segments must be at least 2"
                        )
                    ));
                } else {
                    // Inactive cap settings below the minimum must leave the complete mesh unchanged.
                    assert_eq!(mesh(segments)?, mesh(24)?);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn open_and_closed_segment_counts_follow_the_point_order() {
        assert_eq!(segment_count(4, false), 3);
        assert_eq!(segment_count(4, true), 4);
    }

    #[test]
    fn validation_rejects_too_few_points_and_non_finite_coordinates() {
        assert_invalid(
            &options(Vec::new()),
            "open polyline requires at least two points",
        );
        let mut one_point: PolylineOptions = options(vec![point(0.0, 0.0)]);
        assert_invalid(&one_point, "open polyline requires at least two points");
        one_point.closed = true;
        assert_invalid(&one_point, "closed polyline requires at least three points");
        let mut two_point_closed: PolylineOptions = options(vec![point(0.0, 0.0), point(1.0, 0.0)]);
        two_point_closed.closed = true;
        assert_invalid(
            &two_point_closed,
            "closed polyline requires at least three points",
        );

        let mut nan: PolylineOptions =
            options(vec![point(0.0, f32::INFINITY), point(f32::NAN, 1.0)]);
        assert_invalid(&nan, "polyline points must not be NaN");
        nan.points = vec![point(0.0, f32::NEG_INFINITY), point(1.0, 1.0)];
        assert_invalid(&nan, "polyline points must be finite");
    }

    #[test]
    fn validation_rejects_repeated_adjacent_and_closed_endpoint_points() {
        let duplicate: PolylineOptions =
            options(vec![point(0.0, 0.0), point(2.0, 0.0), point(2.0, 0.0)]);
        assert_invalid(&duplicate, "consecutive polyline points must be distinct");

        let mut closed: PolylineOptions = options(vec![
            point(0.0, 0.0),
            point(2.0, 0.0),
            point(1.0, 2.0),
            point(0.0, 0.0),
        ]);
        closed.closed = true;
        assert_invalid(&closed, "closed polyline must not repeat its first point");

        let non_consecutive_repeat: PolylineOptions = options(vec![
            point(0.0, 0.0),
            point(2.0, 0.0),
            point(1.0, 2.0),
            point(0.0, 0.0),
        ]);
        assert!(validate_parameters(&non_consecutive_repeat).is_ok());
    }

    #[test]
    fn validation_rejects_non_positive_or_non_finite_dimensions() {
        let base: Vec<Vector2f> = vec![point(0.0, 0.0), point(1.0, 0.0)];
        for width in [0.0, -1.0] {
            let mut candidate: PolylineOptions = options(base.clone());
            candidate.width = width;
            assert_invalid(&candidate, "polyline width must be strictly positive");
        }
        for width in [f32::NAN, f32::INFINITY] {
            let mut candidate: PolylineOptions = options(base.clone());
            candidate.width = width;
            let expected: &str = if width.is_nan() {
                "polyline width must not be NaN"
            } else {
                "polyline width must be finite"
            };
            assert_invalid(&candidate, expected);
        }
        for limit in [0.0, -1.0] {
            let mut candidate: PolylineOptions = options(base.clone());
            candidate.miter_limit = limit;
            assert_invalid(&candidate, "polyline miter limit must be strictly positive");
        }
        for limit in [f32::NAN, f32::INFINITY] {
            let mut candidate: PolylineOptions = options(base.clone());
            candidate.miter_limit = limit;
            let expected: &str = if limit.is_nan() {
                "polyline miter limit must not be NaN"
            } else {
                "polyline miter limit must be finite"
            };
            assert_invalid(&candidate, expected);
        }
    }

    #[test]
    fn validation_rejects_color_counts_for_the_active_mode_and_closure() {
        let points: Vec<Vector2f> = vec![point(0.0, 0.0), point(2.0, 0.0), point(2.0, 2.0)];
        let mut point_colors: PolylineOptions = options(points.clone());
        point_colors.color_mode = PolylineColorMode::Point(vec![Rgba::RED; 2]);
        assert_invalid(
            &point_colors,
            "polyline point colors must match point count",
        );

        let mut segment_colors: PolylineOptions = options(points.clone());
        segment_colors.color_mode = PolylineColorMode::Segment(vec![Rgba::RED]);
        assert_invalid(
            &segment_colors,
            "polyline segment colors must match segment count",
        );
        segment_colors.closed = true;
        segment_colors.color_mode = PolylineColorMode::Segment(vec![Rgba::RED; 3]);
        assert!(validate_parameters(&segment_colors).is_ok());
    }

    #[test]
    fn point_colors_interpolate_along_segments_and_color_join_vertices() {
        let points: [Vector2f; 3] = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
        let colors: [Rgba; 3] = [Rgba::RED, Rgba::GREEN, Rgba::BLUE];
        let (vertices, _indices): (Vec<Vertex2D>, Vec<u32>) = valid_mesh(
            tessellate_stroke(
                &points,
                2.0,
                StrokeStyle {
                    cap: super::super::LineCap::Butt,
                    round_cap_segments: 12,
                    join: LineJoin::Bevel,
                    round_join_segments: 12,
                    miter_limit: 4.0,
                    closed: false,
                    miter_fallback_policy: MiterFallbackPolicy::Bevel,
                },
                StrokeColors::Point(&colors),
            )
            .map(|mesh| (mesh.vertices, mesh.indices)),
        );

        assert_eq!(vertices[0].color, Rgba::RED);
        assert_eq!(vertices[1].color, Rgba::GREEN);
        assert_eq!(vertices[4].color, Rgba::GREEN);
        assert_eq!(vertices[5].color, Rgba::BLUE);
        assert!(vertices[8..14]
            .iter()
            .all(|vertex| vertex.color == Rgba::GREEN));
        assert_eq!(
            Shape::blend_mode_from_vertices(&vertices),
            crate::common::BlendMode::Opaque
        );
    }

    #[test]
    fn segment_colors_partition_the_join_at_a_shared_edge() {
        let points: [Vector2f; 3] = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
        let colors: [Rgba; 2] = [Rgba::rgba(255, 0, 0, 128), Rgba::rgba(0, 255, 0, 128)];
        let (vertices, _indices): (Vec<Vertex2D>, Vec<u32>) = valid_mesh(
            tessellate_stroke(
                &points,
                2.0,
                StrokeStyle {
                    cap: super::super::LineCap::Butt,
                    round_cap_segments: 12,
                    join: LineJoin::Bevel,
                    round_join_segments: 12,
                    miter_limit: 4.0,
                    closed: false,
                    miter_fallback_policy: MiterFallbackPolicy::Bevel,
                },
                StrokeColors::Segment(&colors),
            )
            .map(|mesh| (mesh.vertices, mesh.indices)),
        );

        assert!(vertices[..4].iter().all(|vertex| vertex.color == colors[0]));
        assert!(vertices[4..8]
            .iter()
            .all(|vertex| vertex.color == colors[1]));
        assert!(vertices[8..11]
            .iter()
            .all(|vertex| vertex.color == colors[0]));
        assert!(vertices[11..14]
            .iter()
            .all(|vertex| vertex.color == colors[1]));
        assert_eq!(
            Shape::blend_mode_from_vertices(&vertices),
            crate::common::BlendMode::Alpha
        );
    }

    #[test]
    fn memory_preference_can_be_overridden() {
        let builder: PolylineBuilder = PolylineBuilder::new(vec![point(0.0, 0.0), point(1.0, 0.0)])
            .buffer_memory_preference(BufferMemoryPreference::Host);
        assert_eq!(
            builder.options.buffer_memory_preference,
            BufferMemoryPreference::Host
        );
    }
}
