// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Shared CPU tessellation for thick line and polyline strokes.

use super::{
    line::LineCap,
    polyline::{LineJoin, MiterFallbackPolicy},
    Vector2f, Vertex2D,
};
use crate::{common::Rgba, VMNLError, VMNLErrorKind, VMNLResult};
use std::ops::Range;

#[cfg(test)]
const ROUND_SEGMENTS: u16 = 12;
const STRAIGHT_TURN_EPSILON: f64 = 1.0e-10;

#[derive(Clone, Copy)]
pub(super) enum StrokeColors<'a> {
    Uniform(Rgba),
    Point(&'a [Rgba]),
    Segment(&'a [Rgba]),
}

impl StrokeColors<'_> {
    fn at_segment_start(&self, point_index: usize, segment_index: usize) -> Rgba {
        match self {
            Self::Uniform(color) => *color,
            Self::Point(colors) => colors[point_index],
            Self::Segment(colors) => colors[segment_index],
        }
    }

    fn at_segment_end(&self, point_index: usize, segment_index: usize) -> Rgba {
        match self {
            Self::Uniform(color) => *color,
            Self::Point(colors) => colors[point_index],
            Self::Segment(colors) => colors[segment_index],
        }
    }

    fn at_join(
        &self,
        point_index: usize,
        incoming_segment: usize,
        outgoing_segment: usize,
    ) -> (Rgba, Rgba) {
        match self {
            Self::Uniform(color) => (*color, *color),
            Self::Point(colors) => (colors[point_index], colors[point_index]),
            Self::Segment(colors) => (colors[incoming_segment], colors[outgoing_segment]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

impl Point {
    fn from_vector(vector: Vector2f) -> Self {
        Self {
            x: f64::from(vector.x),
            y: f64::from(vector.y),
        }
    }

    #[allow(clippy::cast_possible_truncation)] // GPU vertices are f32; range checks reject overflow before intentional precision narrowing.
    fn to_vector(self) -> VMNLResult<Vector2f> {
        let f32_min: f64 = f64::from(f32::MIN);
        let f32_max: f64 = f64::from(f32::MAX);
        if !self.x.is_finite()
            || !self.y.is_finite()
            || self.x < f32_min
            || self.x > f32_max
            || self.y < f32_min
            || self.y > f32_max
        {
            return Err(invalid_state("stroke geometry coordinates must be finite"));
        }
        let x: f32 = self.x as f32;
        let y: f32 = self.y as f32;
        Ok(Vector2f { x, y })
    }

    fn add(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }

    fn subtract(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }

    fn scale(self, scalar: f64) -> Self {
        Self {
            x: self.x * scalar,
            y: self.y * scalar,
        }
    }

    fn length(self) -> f64 {
        self.x.hypot(self.y)
    }
}

#[derive(Clone, Copy)]
struct Segment {
    direction: Point,
    normal: Point,
}

#[derive(Clone, Copy)]
struct Section {
    left: Point,
    right: Point,
}

#[derive(Clone, Copy)]
enum JoinFill {
    None,
    Bevel {
        inner: Point,
        outer_before: Point,
        outer_after: Point,
    },
    Miter {
        inner: Point,
        outer_before: Point,
        outer_after: Point,
        miter: Point,
    },
    Round {
        center: Point,
        inner: Point,
        outer_before: Point,
        outer_after: Point,
        turn: f64,
    },
}

#[derive(Clone, Copy)]
struct Joint {
    before: Section,
    after: Section,
    fill: JoinFill,
}

#[derive(Clone, Copy)]
struct StrokeConfig<'a> {
    points: &'a [Vector2f],
    half_width: f64,
    cap: LineCap,
    round_cap_segments: u16,
    join: LineJoin,
    round_join_segments: u16,
    miter_limit: f64,
    closed: bool,
    colors: StrokeColors<'a>,
}

/// Requested stroke policies shared by line and polyline CPU tessellation.
#[derive(Clone, Copy)]
pub(super) struct StrokeStyle {
    pub cap: LineCap,
    pub round_cap_segments: u16,
    pub join: LineJoin,
    pub round_join_segments: u16,
    pub miter_limit: f32,
    pub miter_fallback_policy: MiterFallbackPolicy,
    pub closed: bool,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            cap: LineCap::Butt,
            round_cap_segments: 12,
            join: LineJoin::Bevel,
            round_join_segments: 12,
            miter_limit: 4.0,
            miter_fallback_policy: MiterFallbackPolicy::Bevel,
            closed: false,
        }
    }
}

/// CPU geometry and owned input-point indices of actual miter-to-bevel fallbacks.
pub(super) struct StrokeMesh {
    pub vertices: Vec<Vertex2D>,
    pub indices: Vec<u32>,
    pub bevel_fallback_joins: Vec<usize>,
}

/// Produces indexed stroke geometry for the supplied centerline.
///
/// The caller validates shape-specific parameters and supplies colors in the selected point or
/// segment order. This stage constructs CPU geometry before buffer creation.
pub(super) fn tessellate_stroke(
    points: &[Vector2f],
    width: f32,
    style: StrokeStyle,
    colors: StrokeColors<'_>,
) -> VMNLResult<StrokeMesh> {
    let config: StrokeConfig<'_> = StrokeConfig {
        points,
        half_width: f64::from(width) / 2.0,
        cap: style.cap,
        round_cap_segments: style.round_cap_segments,
        join: style.join,
        round_join_segments: style.round_join_segments,
        miter_limit: f64::from(style.miter_limit),
        closed: style.closed,
        colors,
    };
    let segment_count: usize = if config.closed {
        points.len()
    } else {
        points.len().saturating_sub(1)
    };
    let joint_count: usize = if config.closed {
        points.len()
    } else {
        points.len().saturating_sub(2)
    };
    let round_cap_count: usize = if !config.closed && config.cap == LineCap::Round {
        2
    } else {
        0
    };
    if round_cap_count > 0 && config.round_cap_segments < 2 {
        return Err(invalid_state("round cap segments must be at least 2"));
    }

    if joint_count > 0 && config.join == LineJoin::Round && config.round_join_segments == 0 {
        return Err(invalid_state(
            "round join segments must be strictly positive",
        ));
    }

    let segments: Vec<Segment> = build_segments(&config, segment_count)?;
    let joints: Vec<Joint> = build_joints(&config, &segments)?;

    let (vertex_capacity, index_capacity) = geometry_capacity(
        segment_count,
        &joints,
        round_cap_count,
        config.round_cap_segments,
        config.round_join_segments,
    )?;

    let bevel_fallback_joins = resolve_miter_fallback(&joints, style)?;

    let mut vertices: Vec<Vertex2D> = Vec::new();
    vertices
        .try_reserve_exact(vertex_capacity)
        .map_err(|_| invalid_state("stroke geometry exceeds available memory"))?;
    let mut indices: Vec<u32> = Vec::new();
    indices
        .try_reserve_exact(index_capacity)
        .map_err(|_| invalid_state("stroke geometry exceeds available memory"))?;

    let mut segment_ranges: Vec<Range<usize>> = Vec::new();
    segment_ranges
        .try_reserve_exact(segment_count)
        .map_err(|_| invalid_state("stroke geometry exceeds available memory"))?;
    append_segments(
        &config,
        &segments,
        &joints,
        &mut vertices,
        &mut indices,
        &mut segment_ranges,
    )?;
    let mut join_ranges: Vec<Option<Range<usize>>> = Vec::new();
    join_ranges
        .try_reserve_exact(joint_count)
        .map_err(|_| invalid_state("stroke geometry exceeds available memory"))?;
    append_joins(
        &config,
        &segments,
        &joints,
        &mut vertices,
        &mut indices,
        &mut join_ranges,
    )?;
    let cap_index_start: usize = indices.len();
    if round_cap_count > 0 {
        append_round_caps(&config, &segments, &mut vertices, &mut indices)?;
    }

    let cap_index_end: usize = indices.len();
    if has_inner_extension(&config, &segments, &joints) {
        remove_adjacent_overdraw(
            &mut vertices,
            &mut indices,
            &segment_ranges,
            &join_ranges,
            cap_index_start..cap_index_end,
            config.closed,
        )?;
    }

    Ok(StrokeMesh {
        vertices,
        indices,
        bevel_fallback_joins,
    })
}

/// Resolves the named fallback policy against actual joint geometry before GPU allocation.
///
/// # Errors
///
/// Returns a structured first-corner rejection for strict miters or `InvalidState` if
/// allocating the owned fallback-index report fails.
fn resolve_miter_fallback(joints: &[Joint], style: StrokeStyle) -> VMNLResult<Vec<usize>> {
    let mut bevel_fallback_joins = Vec::new();
    if style.join == LineJoin::Miter {
        for (point_index, joint) in joints.iter().enumerate() {
            if matches!(joint.fill, JoinFill::Bevel { .. }) {
                if style.miter_fallback_policy == MiterFallbackPolicy::Reject {
                    return Err(VMNLError::new(VMNLErrorKind::MiterFallbackRequired {
                        point_index,
                    }));
                }
                bevel_fallback_joins.try_reserve(1).map_err(|_| {
                    invalid_state("stroke fallback report exceeds available memory")
                })?;
                bevel_fallback_joins.push(point_index);
            }
        }
    }

    Ok(bevel_fallback_joins)
}

fn build_segments(config: &StrokeConfig<'_>, segment_count: usize) -> VMNLResult<Vec<Segment>> {
    let mut segments: Vec<Segment> = Vec::new();
    segments
        .try_reserve_exact(segment_count)
        .map_err(|_| invalid_state("stroke geometry exceeds available memory"))?;
    for segment_index in 0..segment_count {
        let start_index: usize = segment_index;
        let end_index: usize = (segment_index + 1) % config.points.len();
        let start: Point = Point::from_vector(config.points[start_index]);
        let end: Point = Point::from_vector(config.points[end_index]);
        let delta: Point = end.subtract(start);
        let direction: Point = delta.scale(1.0 / delta.length());
        segments.push(Segment {
            direction,
            normal: Point {
                x: -direction.y,
                y: direction.x,
            },
        });
    }
    Ok(segments)
}

fn has_inner_extension(config: &StrokeConfig<'_>, segments: &[Segment], joints: &[Joint]) -> bool {
    let first_joint: usize = usize::from(!config.closed);
    let end_joint: usize = if config.closed {
        config.points.len()
    } else {
        config.points.len().saturating_sub(1)
    };
    for (point_index, joint) in joints
        .iter()
        .copied()
        .enumerate()
        .skip(first_joint)
        .take(end_joint.saturating_sub(first_joint))
    {
        let Some(inner) = joint_inner(joint.fill) else {
            continue;
        };
        let center: Point = Point::from_vector(config.points[point_index]);
        let incoming_index: usize = (point_index + segments.len() - 1) % segments.len();
        let outgoing_index: usize = point_index % segments.len();
        let incoming_length: f64 = Point::from_vector(config.points[incoming_index])
            .subtract(center)
            .length();
        let outgoing_length: f64 =
            Point::from_vector(config.points[(point_index + 1) % config.points.len()])
                .subtract(center)
                .length();
        let offset: Point = inner.subtract(center);
        if dot(offset, segments[incoming_index].direction) < -incoming_length
            || dot(offset, segments[outgoing_index].direction) > outgoing_length
        {
            return true;
        }
    }
    false
}

fn joint_inner(fill: JoinFill) -> Option<Point> {
    match fill {
        JoinFill::None => None,
        JoinFill::Bevel { inner, .. }
        | JoinFill::Miter { inner, .. }
        | JoinFill::Round { inner, .. } => Some(inner),
    }
}

fn build_joints(config: &StrokeConfig<'_>, segments: &[Segment]) -> VMNLResult<Vec<Joint>> {
    let mut joints: Vec<Joint> = Vec::new();
    joints
        .try_reserve_exact(config.points.len())
        .map_err(|_| invalid_state("stroke geometry exceeds available memory"))?;
    for point_index in 0..config.points.len() {
        let center: Point = Point::from_vector(config.points[point_index]);
        if !config.closed && point_index == 0 {
            let section: Section = section(center, segments[0].normal, config.half_width);
            joints.push(Joint {
                before: section,
                after: section,
                fill: JoinFill::None,
            });
        } else if !config.closed && point_index + 1 == config.points.len() {
            let section: Section = section(
                center,
                segments[segments.len() - 1].normal,
                config.half_width,
            );
            joints.push(Joint {
                before: section,
                after: section,
                fill: JoinFill::None,
            });
        } else {
            let incoming_index: usize = (point_index + segments.len() - 1) % segments.len();
            let outgoing_index: usize = point_index % segments.len();
            joints.push(make_joint(
                center,
                segments[incoming_index],
                segments[outgoing_index],
                config.half_width,
                config.join,
                config.miter_limit,
            ));
        }
    }
    Ok(joints)
}

fn append_segments(
    config: &StrokeConfig<'_>,
    segments: &[Segment],
    joints: &[Joint],
    vertices: &mut Vec<Vertex2D>,
    indices: &mut Vec<u32>,
    ranges: &mut Vec<Range<usize>>,
) -> VMNLResult<()> {
    for (segment_index, segment) in segments.iter().copied().enumerate() {
        let start_index: usize = segment_index;
        let end_index: usize = (segment_index + 1) % config.points.len();
        let mut start_section: Section = joints[start_index].after;
        let mut end_section: Section = joints[end_index].before;

        if !config.closed && config.cap == LineCap::Square && segment_index == 0 {
            let extension: Point = segment.direction.scale(-config.half_width);
            start_section.left = start_section.left.add(extension);
            start_section.right = start_section.right.add(extension);
        }
        if !config.closed && config.cap == LineCap::Square && segment_index + 1 == segments.len() {
            let extension: Point = segment.direction.scale(config.half_width);
            end_section.left = end_section.left.add(extension);
            end_section.right = end_section.right.add(extension);
        }

        let first_index: usize = indices.len();
        append_quad(
            vertices,
            indices,
            start_section,
            end_section,
            config.colors.at_segment_start(start_index, segment_index),
            config.colors.at_segment_end(end_index, segment_index),
        )?;
        ranges.push(first_index..indices.len());
    }
    Ok(())
}

fn append_joins(
    config: &StrokeConfig<'_>,
    segments: &[Segment],
    joints: &[Joint],
    vertices: &mut Vec<Vertex2D>,
    indices: &mut Vec<u32>,
    ranges: &mut Vec<Option<Range<usize>>>,
) -> VMNLResult<()> {
    for (point_index, joint) in joints.iter().copied().enumerate() {
        if matches!(joint.fill, JoinFill::None) {
            ranges.push(None);
            continue;
        }
        let incoming_index: usize = (point_index + segments.len() - 1) % segments.len();
        let outgoing_index: usize = point_index % segments.len();
        let (incoming_color, outgoing_color) =
            config
                .colors
                .at_join(point_index, incoming_index, outgoing_index);
        let first_index: usize = indices.len();
        append_join(
            vertices,
            indices,
            joint.fill,
            incoming_color,
            outgoing_color,
            config.round_join_segments,
        )?;
        ranges.push(Some(first_index..indices.len()));
    }
    Ok(())
}

fn append_round_caps(
    config: &StrokeConfig<'_>,
    segments: &[Segment],
    vertices: &mut Vec<Vertex2D>,
    indices: &mut Vec<u32>,
) -> VMNLResult<()> {
    let last_segment: usize = segments.len() - 1;
    append_round_cap(
        vertices,
        indices,
        Point::from_vector(config.points[0]),
        segments[0],
        config.colors.at_segment_start(0, 0),
        true,
        config,
    )?;
    append_round_cap(
        vertices,
        indices,
        Point::from_vector(config.points[config.points.len() - 1]),
        segments[last_segment],
        config
            .colors
            .at_segment_end(config.points.len() - 1, last_segment),
        false,
        config,
    )
}

fn geometry_capacity(
    segment_count: usize,
    joints: &[Joint],
    round_cap_count: usize,
    round_cap_segments: u16,
    round_join_segments: u16,
) -> VMNLResult<(usize, usize)> {
    let mut total_join_vertices: usize = 0;
    for joint in joints {
        let vertices_for_joint = match joint.fill {
            JoinFill::None => 0,
            JoinFill::Bevel { .. } | JoinFill::Miter { .. } => 6,
            // Widen before adding the extra triangle for an odd subdivision count.
            JoinFill::Round { .. } => {
                (usize::from(round_join_segments) + usize::from(round_join_segments % 2)) * 3
            }
        };
        total_join_vertices = total_join_vertices
            .checked_add(vertices_for_joint)
            .ok_or_else(|| invalid_state("stroke join geometry count out of bounds"))?;
    }
    let cap_vertices: usize = usize::from(round_cap_segments) + 2;
    let vertices: usize = segment_count
        .checked_mul(4)
        .and_then(|count| count.checked_add(total_join_vertices))
        .and_then(|count| count.checked_add(round_cap_count.checked_mul(cap_vertices)?))
        .ok_or_else(|| invalid_state("stroke vertex count out of bounds"))?;
    let indices: usize = segment_count
        .checked_mul(6)
        // Join triangles use one distinct vertex per index.
        .and_then(|count| count.checked_add(total_join_vertices))
        .and_then(|count| {
            count.checked_add(round_cap_count.checked_mul(usize::from(round_cap_segments) * 3)?)
        })
        .ok_or_else(|| invalid_state("stroke index count out of bounds"))?;
    if u32::try_from(vertices).is_err() || u32::try_from(indices).is_err() {
        return Err(invalid_state("stroke vertex or index count out of bounds"));
    }
    Ok((vertices, indices))
}

#[derive(Clone, Copy, PartialEq)]
struct ClipVertex {
    position: Point,
    color: Rgba,
}

type MeshTriangle = [ClipVertex; 3];
type ConvexPolygon = Vec<ClipVertex>;

#[cfg(test)]
std::thread_local! {
    static PAIRWISE_NORMALIZATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn rebuilt_geometry_count(triangle_count: usize) -> VMNLResult<usize> {
    let vertex_count: usize = triangle_count
        .checked_mul(3)
        .ok_or_else(|| invalid_state("stroke vertex count out of bounds"))?;
    if u32::try_from(vertex_count).is_err() {
        return Err(invalid_state("stroke vertex or index count out of bounds"));
    }
    Ok(vertex_count)
}

fn remove_adjacent_overdraw(
    vertices: &mut Vec<Vertex2D>,
    indices: &mut Vec<u32>,
    segment_ranges: &[Range<usize>],
    join_ranges: &[Option<Range<usize>>],
    cap_range: Range<usize>,
    closed: bool,
) -> VMNLResult<()> {
    if join_ranges.iter().all(Option::is_none) {
        return Ok(());
    }

    let mut segments: Vec<Vec<MeshTriangle>> = segment_ranges
        .iter()
        .map(|range| read_triangles(vertices, indices, range.clone()))
        .collect();
    let mut joins: Vec<Vec<MeshTriangle>> = join_ranges
        .iter()
        .map(|range| {
            range.as_ref().map_or_else(Vec::new, |range| {
                read_triangles(vertices, indices, range.clone())
            })
        })
        .collect();
    let caps: Vec<MeshTriangle> = read_triangles(vertices, indices, cap_range);
    let segment_count: usize = segments.len();
    let mut changed: bool = false;
    for group in &mut segments {
        changed |= normalize_group(group);
    }
    for group in &mut joins {
        changed |= normalize_group(group);
    }

    let first_joint: usize = usize::from(!closed);
    let end_joint: usize = if closed {
        join_ranges.len()
    } else {
        join_ranges.len().saturating_sub(1)
    };
    for point_index in first_joint..end_joint {
        let incoming_index: usize = (point_index + segment_count - 1) % segment_count;
        let outgoing_index: usize = point_index % segment_count;
        let incoming_triangles: Vec<MeshTriangle> = segments[incoming_index].clone();
        changed |= subtract_group(&mut segments[outgoing_index], &incoming_triangles);

        if joins[point_index].is_empty() {
            continue;
        }
        let mut obstacles: Vec<MeshTriangle> = Vec::new();
        obstacles.extend_from_slice(&segments[incoming_index]);
        obstacles.extend_from_slice(&segments[outgoing_index]);
        if point_index > 0 {
            obstacles.extend_from_slice(&joins[point_index - 1]);
        } else if closed {
            // The closing seam is handled after the linear pass.
        }
        changed |= subtract_group(&mut joins[point_index], &obstacles);
    }

    if closed && joins.len() > 1 {
        let last_index: usize = joins.len() - 1;
        let last_join: Vec<MeshTriangle> = joins[last_index].clone();
        changed |= subtract_group(&mut joins[0], &last_join);
    }
    if !changed {
        return Ok(());
    }

    let mut triangle_count: usize = caps.len();
    for group in &segments {
        triangle_count = triangle_count
            .checked_add(group.len())
            .ok_or_else(|| invalid_state("stroke triangle count out of bounds"))?;
    }
    for group in &joins {
        triangle_count = triangle_count
            .checked_add(group.len())
            .ok_or_else(|| invalid_state("stroke triangle count out of bounds"))?;
    }
    rebuilt_geometry_count(triangle_count)?;

    vertices.clear();
    indices.clear();
    for group in &segments {
        append_mesh_triangles(vertices, indices, group)?;
    }
    for group in &joins {
        append_mesh_triangles(vertices, indices, group)?;
    }
    append_mesh_triangles(vertices, indices, &caps)?;
    Ok(())
}

fn read_triangles(
    vertices: &[Vertex2D],
    indices: &[u32],
    range: Range<usize>,
) -> Vec<MeshTriangle> {
    indices[range]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|triangle| {
            [triangle[0], triangle[1], triangle[2]].map(|index| {
                let vertex: Vertex2D = vertices[index as usize];
                ClipVertex {
                    position: Point::from_vector(vertex.position),
                    color: vertex.color,
                }
            })
        })
        .collect()
}

/// Certifies a connected fan whose outer rays are ordered within one open half-plane.
///
/// Its triangles occupy disjoint angular intervals around their common apex. Uncertain
/// orientation signs or a wider angular range fall back to pairwise clipping. This examines
/// the stored mesh positions, including f32 rounding and the odd-count color split.
/// Called before clipping on finite f32 positions widened to f64: their differences and
/// products do not underflow/overflow f64. The rounding margins conservatively cover the
/// subtraction and product/sum steps; signs near cancellation are never certified.
fn is_non_overlapping_fan(group: &[MeshTriangle]) -> bool {
    let Some(first) = group.first() else {
        return true;
    };
    let apex = first[0].position;
    if !apex.x.is_finite() || !apex.y.is_finite() {
        return false;
    }
    let mut previous_end = first[1].position;
    let mut first_ray = None;
    let mut last_ray: Option<Point> = None;
    let mut last_point = None;
    let mut winding = None;
    for triangle in group {
        if triangle[0].position != apex || triangle[1].position != previous_end {
            return false;
        }
        for vertex in &triangle[1..] {
            let point = vertex.position;
            if point == apex || Some(point) == last_point {
                continue;
            }
            let ray = point.subtract(apex);
            if !ray.x.is_finite() || !ray.y.is_finite() {
                return false;
            }
            if let Some(previous) = last_ray {
                let positive = previous.x * ray.y;
                let negative = previous.y * ray.x;
                let determinant = positive - negative;
                // Do not certify a sign near cancellation; retain the existing slow path.
                let uncertainty = 16.0 * f64::EPSILON * (positive.abs() + negative.abs());
                if !determinant.is_finite() || determinant.abs() <= uncertainty {
                    return false;
                }
                let direction = determinant > 0.0;
                if winding.is_some_and(|expected| expected != direction) {
                    return false;
                }
                winding = Some(direction);
            } else {
                first_ray = Some(ray);
            }
            last_ray = Some(ray);
            last_point = Some(point);
        }
        previous_end = triangle[2].position;
    }
    if winding.is_none() {
        // Only the apex and at most one distinct outer point: every triangle is degenerate.
        return true;
    }
    let (Some(first), Some(last)) = (first_ray, last_ray) else {
        return false;
    };
    let axis = first.add(last);
    for triangle in group {
        for vertex in &triangle[1..] {
            if vertex.position == apex {
                continue;
            }
            let ray = vertex.position.subtract(apex);
            let horizontal = axis.x * ray.x;
            let vertical = axis.y * ray.y;
            let projection = horizontal + vertical;
            let uncertainty = 16.0 * f64::EPSILON * (horizontal.abs() + vertical.abs());
            if !projection.is_finite() || projection <= uncertainty {
                return false;
            }
        }
    }
    true
}

fn normalize_group(group: &mut Vec<MeshTriangle>) -> bool {
    if is_non_overlapping_fan(group) {
        return false;
    }
    #[cfg(test)]
    PAIRWISE_NORMALIZATIONS.with(|count| count.set(count.get() + 1));

    let source: Vec<MeshTriangle> = group.clone();
    let mut normalized: Vec<MeshTriangle> = Vec::new();
    let mut changed: bool = false;
    for triangle in source {
        let mut candidate: Vec<MeshTriangle> = vec![triangle];
        changed |= subtract_group(&mut candidate, &normalized);
        normalized.extend(candidate);
    }
    *group = normalized;
    changed
}

fn subtract_group(group: &mut Vec<MeshTriangle>, obstacles: &[MeshTriangle]) -> bool {
    if obstacles.is_empty() || group.is_empty() {
        return false;
    }

    let mut result: Vec<MeshTriangle> = Vec::new();
    let mut changed: bool = false;
    for triangle in group.iter().copied() {
        let source_area: f64 = triangle_area(&triangle);
        let mut polygons: Vec<ConvexPolygon> = vec![triangle.to_vec()];
        for obstacle in obstacles {
            let clipper: [Point; 3] = obstacle.map(|vertex| vertex.position);
            if triangle_area_points(clipper) == 0.0 {
                continue;
            }
            let mut remaining: Vec<ConvexPolygon> = Vec::new();
            for polygon in polygons {
                remaining.extend(subtract_triangle(&polygon, clipper));
            }
            polygons = remaining;
            if polygons.is_empty() {
                break;
            }
        }
        let remaining_area: f64 = polygons.iter().map(|polygon| polygon_area(polygon)).sum();
        if remaining_area < source_area {
            changed = true;
            for polygon in polygons {
                triangulate_polygon(&polygon, &mut result);
            }
        } else {
            result.push(triangle);
        }
    }
    *group = result;
    changed
}

fn subtract_triangle(subject: &[ClipVertex], clipper: [Point; 3]) -> Vec<ConvexPolygon> {
    let signed_area: f64 = triangle_area_signed(clipper);
    if signed_area == 0.0 {
        return vec![subject.to_vec()];
    }
    let orientation: f64 = signed_area.signum();
    let mut remainder: ConvexPolygon = subject.to_vec();
    let mut outside_parts: Vec<ConvexPolygon> = Vec::new();
    for edge_index in 0..3 {
        let first: Point = clipper[edge_index];
        let second: Point = clipper[(edge_index + 1) % 3];
        let outside: ConvexPolygon =
            clip_polygon_side(&remainder, first, second, orientation, false);
        if polygon_area(&outside) > 0.0 {
            outside_parts.push(outside);
        }
        remainder = clip_polygon_side(&remainder, first, second, orientation, true);
        if remainder.is_empty() {
            break;
        }
    }
    outside_parts
}

fn clip_polygon_side(
    polygon: &[ClipVertex],
    edge_start: Point,
    edge_end: Point,
    orientation: f64,
    keep_inside: bool,
) -> ConvexPolygon {
    if polygon.is_empty() {
        return Vec::new();
    }
    let is_inside = |vertex: ClipVertex| {
        let distance: f64 = orientation
            * cross(
                edge_end.subtract(edge_start),
                vertex.position.subtract(edge_start),
            );
        if keep_inside {
            distance >= 0.0
        } else {
            distance < 0.0
        }
    };
    let mut output: ConvexPolygon = Vec::with_capacity(polygon.len() + 1);
    for index in 0..polygon.len() {
        let current: ClipVertex = polygon[index];
        let next: ClipVertex = polygon[(index + 1) % polygon.len()];
        let current_inside: bool = is_inside(current);
        let next_inside: bool = is_inside(next);
        if current_inside && next_inside {
            output.push(next);
        } else if current_inside && !next_inside {
            output.push(intersection(
                current,
                next,
                edge_start,
                edge_end,
                orientation,
            ));
        } else if !current_inside && next_inside {
            output.push(intersection(
                current,
                next,
                edge_start,
                edge_end,
                orientation,
            ));
            output.push(next);
        }
    }
    output
}

fn intersection(
    first: ClipVertex,
    second: ClipVertex,
    edge_start: Point,
    edge_end: Point,
    orientation: f64,
) -> ClipVertex {
    let edge: Point = edge_end.subtract(edge_start);
    let first_distance: f64 = orientation * cross(edge, first.position.subtract(edge_start));
    let second_distance: f64 = orientation * cross(edge, second.position.subtract(edge_start));
    let amount: f64 = first_distance / (first_distance - second_distance);
    let position: Point = first
        .position
        .add(second.position.subtract(first.position).scale(amount));
    let color: Rgba = interpolate_color(first.color, second.color, amount);
    ClipVertex { position, color }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn interpolate_color(first: Rgba, second: Rgba, amount: f64) -> Rgba {
    let channel = |start: u8, end: u8| {
        (f64::from(start) + (f64::from(end) - f64::from(start)) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgba::new(
        channel(first.r, second.r),
        channel(first.g, second.g),
        channel(first.b, second.b),
        channel(first.a, second.a),
    )
}

fn triangulate_polygon(polygon: &[ClipVertex], output: &mut Vec<MeshTriangle>) {
    if polygon.len() < 3 {
        return;
    }
    for index in 1..polygon.len() - 1 {
        let triangle: MeshTriangle = [polygon[0], polygon[index], polygon[index + 1]];
        if triangle_area(&triangle) > 0.0 {
            output.push(triangle);
        }
    }
}

fn triangle_area(triangle: &MeshTriangle) -> f64 {
    triangle_area_signed(triangle.map(|vertex| vertex.position)).abs()
}

fn triangle_area_points(triangle: [Point; 3]) -> f64 {
    triangle_area_signed(triangle).abs()
}

fn triangle_area_signed(triangle: [Point; 3]) -> f64 {
    cross(
        triangle[1].subtract(triangle[0]),
        triangle[2].subtract(triangle[0]),
    ) / 2.0
}

fn polygon_area(polygon: &[ClipVertex]) -> f64 {
    if polygon.len() < 3 {
        return 0.0;
    }
    (0..polygon.len())
        .map(|index| {
            cross(
                polygon[index].position,
                polygon[(index + 1) % polygon.len()].position,
            )
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

fn append_mesh_triangles(
    vertices: &mut Vec<Vertex2D>,
    indices: &mut Vec<u32>,
    triangles: &[MeshTriangle],
) -> VMNLResult<()> {
    for triangle in triangles {
        if vertices.capacity() - vertices.len() < 3 {
            vertices
                .try_reserve(3)
                .map_err(|_| invalid_state("stroke geometry exceeds available memory"))?;
        }
        if indices.capacity() - indices.len() < 3 {
            indices
                .try_reserve(3)
                .map_err(|_| invalid_state("stroke geometry exceeds available memory"))?;
        }
        let first_index: u32 = u32::try_from(vertices.len())
            .map_err(|_| invalid_state("stroke vertex count out of bounds"))?;
        for vertex in triangle {
            vertices.push(Vertex2D {
                position: vertex.position.to_vector()?,
                color: vertex.color,
            });
        }
        indices.extend_from_slice(&[first_index, first_index + 1, first_index + 2]);
    }
    Ok(())
}

fn section(center: Point, normal: Point, half_width: f64) -> Section {
    let offset: Point = normal.scale(half_width);
    Section {
        left: center.add(offset),
        right: center.subtract(offset),
    }
}

fn make_joint(
    center: Point,
    incoming: Segment,
    outgoing: Segment,
    half_width: f64,
    join: LineJoin,
    miter_limit: f64,
) -> Joint {
    let turn_cross: f64 = cross(incoming.direction, outgoing.direction);
    let turn_dot: f64 = dot(incoming.direction, outgoing.direction);
    if turn_cross.abs() <= STRAIGHT_TURN_EPSILON {
        let straight_section: Section = section(center, incoming.normal, half_width);
        return Joint {
            before: straight_section,
            after: straight_section,
            fill: JoinFill::None,
        };
    }

    let inner_side: f64 = if turn_cross > 0.0 { 1.0 } else { -1.0 };
    let outer_side: f64 = -inner_side;
    let inner_before: Point = center.add(incoming.normal.scale(inner_side * half_width));
    let inner_after: Point = center.add(outgoing.normal.scale(inner_side * half_width));
    let inner: Point = line_intersection(
        inner_before,
        incoming.direction,
        inner_after,
        outgoing.direction,
    )
    .unwrap_or_else(|| center.add(incoming.normal.scale(inner_side * half_width)));
    let outer_before: Point = center.add(incoming.normal.scale(outer_side * half_width));
    let outer_after: Point = center.add(outgoing.normal.scale(outer_side * half_width));

    let before: Section = if inner_side > 0.0 {
        Section {
            left: inner,
            right: outer_before,
        }
    } else {
        Section {
            left: outer_before,
            right: inner,
        }
    };
    let after: Section = if inner_side > 0.0 {
        Section {
            left: inner,
            right: outer_after,
        }
    } else {
        Section {
            left: outer_after,
            right: inner,
        }
    };

    let bevel: JoinFill = JoinFill::Bevel {
        inner,
        outer_before,
        outer_after,
    };
    let fill: JoinFill = match join {
        LineJoin::Bevel => bevel,
        LineJoin::Miter => {
            let miter: Option<Point> = line_intersection(
                outer_before,
                incoming.direction,
                outer_after,
                outgoing.direction,
            );
            match miter {
                Some(miter) if miter.subtract(center).length() / half_width <= miter_limit => {
                    JoinFill::Miter {
                        inner,
                        outer_before,
                        outer_after,
                        miter,
                    }
                }
                _ => bevel,
            }
        }
        LineJoin::Round => JoinFill::Round {
            center,
            inner,
            outer_before,
            outer_after,
            turn: turn_cross.atan2(turn_dot),
        },
    };

    Joint {
        before,
        after,
        fill,
    }
}

fn line_intersection(
    first_origin: Point,
    first_direction: Point,
    second_origin: Point,
    second_direction: Point,
) -> Option<Point> {
    let denominator: f64 = cross(first_direction, second_direction);
    if denominator == 0.0 {
        return None;
    }
    let distance: f64 = cross(second_origin.subtract(first_origin), second_direction) / denominator;
    Some(first_origin.add(first_direction.scale(distance)))
}

fn append_quad(
    vertices: &mut Vec<Vertex2D>,
    indices: &mut Vec<u32>,
    start: Section,
    end: Section,
    start_color: Rgba,
    end_color: Rgba,
) -> VMNLResult<()> {
    let first_index: u32 = u32::try_from(vertices.len())
        .map_err(|_| invalid_state("stroke vertex count out of bounds"))?;
    vertices.push(vertex(start.left, start_color)?);
    vertices.push(vertex(end.left, end_color)?);
    vertices.push(vertex(end.right, end_color)?);
    vertices.push(vertex(start.right, start_color)?);
    indices.extend_from_slice(&[
        first_index,
        first_index + 1,
        first_index + 2,
        first_index + 2,
        first_index + 3,
        first_index,
    ]);
    Ok(())
}

fn append_join(
    vertices: &mut Vec<Vertex2D>,
    indices: &mut Vec<u32>,
    fill: JoinFill,
    incoming_color: Rgba,
    outgoing_color: Rgba,
    round_join_segments: u16,
) -> VMNLResult<()> {
    match fill {
        JoinFill::None => {}
        JoinFill::Bevel {
            inner,
            outer_before,
            outer_after,
        } => {
            let middle: Point = outer_before.add(outer_after).scale(0.5);
            append_triangle(
                vertices,
                indices,
                outer_before,
                middle,
                inner,
                incoming_color,
            )?;
            append_triangle(
                vertices,
                indices,
                middle,
                outer_after,
                inner,
                outgoing_color,
            )?;
        }
        JoinFill::Miter {
            inner,
            outer_before,
            outer_after,
            miter,
        } => {
            append_triangle(
                vertices,
                indices,
                outer_before,
                miter,
                inner,
                incoming_color,
            )?;
            append_triangle(vertices, indices, miter, outer_after, inner, outgoing_color)?;
        }
        JoinFill::Round {
            center,
            inner,
            outer_before,
            outer_after,
            turn,
        } => {
            let start_angle: f64 = (outer_before.y - center.y).atan2(outer_before.x - center.x);
            let radius: f64 = outer_before.subtract(center).length();
            let middle: u16 = round_join_segments / 2;
            for segment in 0..round_join_segments {
                let first: Point = if segment == 0 {
                    outer_before
                } else {
                    arc_point(
                        center,
                        radius,
                        start_angle,
                        turn,
                        segment,
                        round_join_segments,
                    )
                };
                let second: Point = if segment + 1 == round_join_segments {
                    outer_after
                } else {
                    arc_point(
                        center,
                        radius,
                        start_angle,
                        turn,
                        segment + 1,
                        round_join_segments,
                    )
                };
                if !round_join_segments.is_multiple_of(2) && segment == middle {
                    // Keep the sampled outline edge. A new arc sample would move it outward.
                    let split = first.add(second).scale(0.5);
                    append_triangle(vertices, indices, inner, first, split, incoming_color)?;
                    append_triangle(vertices, indices, inner, split, second, outgoing_color)?;
                } else {
                    let color = if segment < middle {
                        incoming_color
                    } else {
                        outgoing_color
                    };
                    append_triangle(vertices, indices, inner, first, second, color)?;
                }
            }
        }
    }
    Ok(())
}

fn arc_point(
    center: Point,
    radius: f64,
    start_angle: f64,
    turn: f64,
    segment: u16,
    round_join_segments: u16,
) -> Point {
    let t: f64 = f64::from(segment) / f64::from(round_join_segments);
    let angle: f64 = start_angle + turn * t;
    center.add(Point {
        x: angle.cos() * radius,
        y: angle.sin() * radius,
    })
}

fn append_round_cap(
    vertices: &mut Vec<Vertex2D>,
    indices: &mut Vec<u32>,
    center: Point,
    segment: Segment,
    color: Rgba,
    at_start: bool,
    config: &StrokeConfig<'_>,
) -> VMNLResult<()> {
    let radius = config.half_width;
    let round_cap_segments = config.round_cap_segments;
    let first_index: u32 = u32::try_from(vertices.len())
        .map_err(|_| invalid_state("stroke vertex count out of bounds"))?;
    vertices.push(vertex(center, color)?);
    let axis: Point = segment.direction.scale(if at_start { -1.0 } else { 1.0 });
    let normal: Point = segment.normal;
    for arc_segment in 0..=round_cap_segments {
        let t: f64 = f64::from(arc_segment) / f64::from(round_cap_segments);
        let angle: f64 = -std::f64::consts::FRAC_PI_2 + t * std::f64::consts::PI;
        let point: Point = center
            .add(axis.scale(angle.cos() * radius))
            .add(normal.scale(angle.sin() * radius));
        vertices.push(vertex(point, color)?);
    }
    for arc_segment in 0..round_cap_segments {
        let arc_start: u32 = first_index + u32::from(arc_segment) + 1;
        indices.extend_from_slice(&[first_index, arc_start, arc_start + 1]);
    }
    Ok(())
}

fn append_triangle(
    vertices: &mut Vec<Vertex2D>,
    indices: &mut Vec<u32>,
    first: Point,
    second: Point,
    third: Point,
    color: Rgba,
) -> VMNLResult<()> {
    let first_index: u32 = u32::try_from(vertices.len())
        .map_err(|_| invalid_state("stroke vertex count out of bounds"))?;
    vertices.push(vertex(first, color)?);
    vertices.push(vertex(second, color)?);
    vertices.push(vertex(third, color)?);
    indices.extend_from_slice(&[first_index, first_index + 1, first_index + 2]);
    Ok(())
}

fn vertex(position: Point, color: Rgba) -> VMNLResult<Vertex2D> {
    Ok(Vertex2D {
        position: position.to_vector()?,
        color,
    })
}

fn cross(first: Point, second: Point) -> f64 {
    first.x * second.y - first.y * second.x
}

fn dot(first: Point, second: Point) -> f64 {
    first.x * second.x + first.y * second.y
}

fn invalid_state(message: &str) -> VMNLError {
    VMNLError::new(VMNLErrorKind::InvalidState(message.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, y: f32) -> Vector2f {
        Vector2f { x, y }
    }

    fn geometry(
        points: &[Vector2f],
        cap: LineCap,
        join: LineJoin,
        miter_limit: f32,
        closed: bool,
    ) -> (Vec<Vertex2D>, Vec<u32>) {
        let result: VMNLResult<(Vec<Vertex2D>, Vec<u32>)> = tessellate_stroke(
            points,
            2.0,
            StrokeStyle {
                cap,
                round_cap_segments: 12,
                join,
                round_join_segments: 12,
                miter_limit,
                closed,
                miter_fallback_policy: MiterFallbackPolicy::Bevel,
            },
            StrokeColors::Uniform(Rgba::WHITE),
        )
        .map(|mesh| (mesh.vertices, mesh.indices));
        assert!(result.is_ok(), "finite test geometry: {result:?}");
        result.unwrap_or_default()
    }

    fn triangle_area(vertices: &[Vertex2D], indices: &[u32]) -> f64 {
        indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|triangle| {
                let a: Vector2f = vertices[triangle[0] as usize].position;
                let b: Vector2f = vertices[triangle[1] as usize].position;
                let c: Vector2f = vertices[triangle[2] as usize].position;
                (f64::from(b.x - a.x) * f64::from(c.y - a.y)
                    - f64::from(b.y - a.y) * f64::from(c.x - a.x))
                .abs()
                    / 2.0
            })
            .sum()
    }

    #[test]
    fn miter_boundary_retains_equality_and_falls_back_below_the_limit() {
        let incoming = Segment {
            direction: point64(1.0, 0.0),
            normal: point64(0.0, 1.0),
        };
        let outgoing = Segment {
            direction: point64(0.0, 1.0),
            normal: point64(-1.0, 0.0),
        };
        let threshold = std::f64::consts::SQRT_2;
        let retained = make_joint(
            point64(0.0, 0.0),
            incoming,
            outgoing,
            1.0,
            LineJoin::Miter,
            threshold,
        );
        assert!(matches!(retained.fill, JoinFill::Miter { .. }));
        let below = f64::from_bits(threshold.to_bits() - 1);
        let fallback = make_joint(
            point64(0.0, 0.0),
            incoming,
            outgoing,
            1.0,
            LineJoin::Miter,
            below,
        );
        assert!(matches!(fallback.fill, JoinFill::Bevel { .. }));
    }

    #[test]
    fn miter_policy_reports_only_changed_input_corners_and_strictly_rejects() -> VMNLResult<()> {
        let points = [
            point(0.0, 0.0),
            point(4.0, 0.0),
            point(4.0, 4.0),
            point(8.0, 4.0),
            point(12.0, 4.0),
        ];
        let style = StrokeStyle {
            join: LineJoin::Miter,
            miter_limit: 1.0,
            ..Default::default()
        };
        let mesh = tessellate_stroke(&points, 2.0, style, StrokeColors::Uniform(Rgba::WHITE))?;
        assert_eq!(mesh.bevel_fallback_joins, [1, 2]);
        let bevel = tessellate_stroke(
            &points,
            2.0,
            StrokeStyle {
                join: LineJoin::Bevel,
                ..style
            },
            StrokeColors::Uniform(Rgba::WHITE),
        )?;
        assert_eq!(mesh.vertices, bevel.vertices);
        assert_eq!(mesh.indices, bevel.indices);
        assert_eq!(bevel.bevel_fallback_joins, [] as [usize; 0]);
        let retained = tessellate_stroke(
            &points,
            2.0,
            StrokeStyle {
                miter_limit: 2.0,
                miter_fallback_policy: MiterFallbackPolicy::Reject,
                ..style
            },
            StrokeColors::Uniform(Rgba::WHITE),
        )?;
        assert_eq!(retained.bevel_fallback_joins, [] as [usize; 0]);
        assert!(matches!(
            tessellate_stroke(&points, 2.0, StrokeStyle { miter_fallback_policy: MiterFallbackPolicy::Reject, ..style }, StrokeColors::Uniform(Rgba::WHITE)),
            Err(error) if matches!(error.kind(), VMNLErrorKind::MiterFallbackRequired { point_index: 1 })
        ));
        Ok(())
    }

    #[test]
    fn closed_miter_reports_include_point_zero_and_own_their_indices() -> VMNLResult<()> {
        let mut points = vec![point(0.0, 0.0), point(8.0, 0.0), point(4.0, 8.0)];
        let style = StrokeStyle {
            join: LineJoin::Miter,
            miter_limit: 1.0,
            closed: true,
            ..Default::default()
        };
        let mesh = tessellate_stroke(&points, 2.0, style, StrokeColors::Uniform(Rgba::WHITE))?;
        assert_eq!(mesh.bevel_fallback_joins, [0, 1, 2]);
        assert!(matches!(
            tessellate_stroke(&points, 2.0, StrokeStyle { miter_fallback_policy: MiterFallbackPolicy::Reject, ..style }, StrokeColors::Uniform(Rgba::WHITE)),
            Err(error) if matches!(error.kind(), VMNLErrorKind::MiterFallbackRequired { point_index: 0 })
        ));
        points.clear();
        assert_eq!(mesh.bevel_fallback_joins, [0, 1, 2]);
        Ok(())
    }

    fn point64(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    fn joint_with_fill(fill: JoinFill) -> Joint {
        let edge = Section {
            left: point64(0.0, 0.0),
            right: point64(0.0, 0.0),
        };
        Joint {
            before: edge,
            after: edge,
            fill,
        }
    }

    #[test]
    fn round_join_color_boundary_splits_the_existing_middle_edge() -> VMNLResult<()> {
        for direction in [-1.0, 1.0] {
            // Quarter-circle samples are fixed by the requested subdivision count.
            // Literal seam coordinates are chord midpoints for odd counts, and an arc
            // vertex for even counts. The chord midpoint lies inside the circle.
            for (segments, triangle_count, seam_x) in [
                (1, 2, 0.5),
                (3, 4, (1.0 + 3.0_f64.sqrt()) / 4.0),
                (5, 6, 0.698_401_123_333_710_3),
                (4, 4, std::f64::consts::FRAC_1_SQRT_2),
            ] {
                let mut vertices = Vec::new();
                let mut indices = Vec::new();
                append_join(
                    &mut vertices,
                    &mut indices,
                    JoinFill::Round {
                        center: point64(0.0, 0.0),
                        inner: point64(-1.0, direction),
                        outer_before: point64(0.0, -direction),
                        outer_after: point64(1.0, 0.0),
                        turn: direction * std::f64::consts::FRAC_PI_2,
                    },
                    Rgba::rgba(255, 0, 0, 128),
                    Rgba::rgba(0, 0, 255, 128),
                    segments,
                )?;
                assert_eq!(vertices.len(), triangle_count * 3);
                assert_eq!(indices.len(), triangle_count * 3);
                let incoming_end = triangle_count / 2 * 3;
                assert!(vertices[..incoming_end]
                    .iter()
                    .all(|vertex| vertex.color == Rgba::rgba(255, 0, 0, 128)));
                assert!(vertices[incoming_end..]
                    .iter()
                    .all(|vertex| vertex.color == Rgba::rgba(0, 0, 255, 128)));
                let incoming_seam = vertices[incoming_end - 1].position;
                let outgoing_seam = vertices[incoming_end + 1].position;
                assert_eq!(incoming_seam, outgoing_seam);
                assert!((f64::from(incoming_seam.x) - seam_x).abs() < 1.0e-6);
                assert!((f64::from(incoming_seam.y) + direction * seam_x).abs() < 1.0e-6);

                let incoming_area = triangle_area(&vertices, &indices[..incoming_end]);
                let outgoing_area = triangle_area(&vertices, &indices[incoming_end..]);
                assert!((incoming_area - outgoing_area).abs() < 1.0e-6);
                if segments == 3 {
                    // Splitting the edge must retain the 30-degree arc sample.
                    assert!((vertices[2].position.x - 0.5).abs() < 1.0e-6);
                    assert!(
                        (f64::from(vertices[2].position.y) + direction * 3.0_f64.sqrt() / 2.0)
                            .abs()
                            < 1.0e-6
                    );
                    // This is the unsplit quarter-circle fan area, using the same literal samples.
                    let expected_area = 1.75;
                    assert!((incoming_area + outgoing_area - expected_area).abs() < 1.0e-6);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn maximum_round_join_quality_keeps_the_exact_request_without_overflow() -> VMNLResult<()> {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let fill = JoinFill::Round {
            center: point64(0.0, 0.0),
            inner: point64(-1.0, 1.0),
            outer_before: point64(0.0, -1.0),
            outer_after: point64(1.0, 0.0),
            turn: std::f64::consts::FRAC_PI_2,
        };
        append_join(
            &mut vertices,
            &mut indices,
            fill,
            Rgba::RED,
            Rgba::BLUE,
            u16::MAX,
        )?;
        assert_eq!(vertices.len(), 196_608);
        assert_eq!(indices.len(), 196_608);
        assert!(vertices
            .iter()
            .all(|vertex| vertex.position.x.is_finite() && vertex.position.y.is_finite()));
        assert!(indices
            .iter()
            .all(|index| (*index as usize) < vertices.len()));
        assert_eq!(
            geometry_capacity(2, &[joint_with_fill(fill)], 0, 12, u16::MAX)?,
            (196_616, 196_620)
        );
        Ok(())
    }

    #[test]
    fn cap_and_join_subdivisions_generate_independent_geometry() -> VMNLResult<()> {
        let points = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
        // Two quads, one join fan with three vertices per triangle, and two endpoint fans.
        for (caps, joins, vertex_count, index_count) in [
            (4, 1, 26, 42),
            (4, 3, 32, 48),
            (24, 3, 72, 168),
            (4, 8, 44, 60),
            (24, 8, 84, 180),
            (4, 24, 92, 108),
        ] {
            let (vertices, indices) = tessellate_stroke(
                &points,
                2.0,
                StrokeStyle {
                    cap: LineCap::Round,
                    round_cap_segments: caps,
                    join: LineJoin::Round,
                    round_join_segments: joins,
                    miter_limit: 4.0,
                    closed: false,
                    miter_fallback_policy: MiterFallbackPolicy::Bevel,
                },
                StrokeColors::Uniform(Rgba::WHITE),
            )
            .map(|mesh| (mesh.vertices, mesh.indices))?;
            assert_eq!(vertices.len(), vertex_count);
            assert_eq!(indices.len(), index_count);
            assert!(vertices
                .iter()
                .all(|vertex| { vertex.position.x.is_finite() && vertex.position.y.is_finite() }));
            assert!(indices
                .iter()
                .all(|index| (*index as usize) < vertices.len()));
            if joins == 3 {
                // The first interior sample is 30 degrees into this quarter-circle:
                // center (4, 0), radius 1, angle -60 degrees.
                let sample = vertices[10].position;
                assert!((sample.x - 4.5).abs() < 1.0e-6);
                assert!((sample.y + 3.0_f32.sqrt() / 2.0).abs() < 1.0e-6);
            }
        }
        Ok(())
    }

    #[test]
    fn zero_join_subdivisions_are_rejected_only_for_active_round_joins() -> VMNLResult<()> {
        let points = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
        for (point_count, join, closed, is_active) in [
            (3, LineJoin::Round, false, true),
            (3, LineJoin::Round, true, true),
            (3, LineJoin::Bevel, false, false),
            (3, LineJoin::Miter, false, false),
            (2, LineJoin::Round, false, false),
        ] {
            let mesh = |subdivisions| {
                tessellate_stroke(
                    &points[..point_count],
                    2.0,
                    StrokeStyle {
                        cap: LineCap::Butt,
                        round_cap_segments: 12,
                        join,
                        round_join_segments: subdivisions,
                        miter_limit: 4.0,
                        closed,
                        miter_fallback_policy: MiterFallbackPolicy::Bevel,
                    },
                    StrokeColors::Uniform(Rgba::WHITE),
                )
                .map(|mesh| (mesh.vertices, mesh.indices))
            };
            if is_active {
                assert!(matches!(
                    mesh(0),
                    Err(error) if matches!(
                        error.kind(),
                        VMNLErrorKind::InvalidState(message)
                            if message == "round join segments must be strictly positive"
                    )
                ));
            } else {
                assert_eq!(mesh(0)?, mesh(24)?);
            }
        }
        Ok(())
    }

    #[test]
    fn straight_polyline_does_not_budget_round_corners() -> VMNLResult<()> {
        let points: Vec<_> = (0_u16..22_000)
            .map(|index| point(40.0 + f32::from(index) * 0.025, 90.0))
            .collect();
        for round_join_segments in [12, u16::MAX] {
            let mesh = tessellate_stroke(
                &points,
                8.0,
                StrokeStyle {
                    join: LineJoin::Round,
                    round_join_segments,
                    ..StrokeStyle::default()
                },
                StrokeColors::Uniform(Rgba::CYAN),
            )?;
            // 21,999 independent segment quads, with no corner geometry.
            assert_eq!(mesh.vertices.len(), 87_996);
            assert_eq!(mesh.indices.len(), 131_994);
        }
        Ok(())
    }

    #[test]
    fn geometry_capacity_checks_arithmetic_and_backend_counts() {
        assert!(geometry_capacity(usize::MAX, &[], 0, 12, 12).is_err());
        assert!(geometry_capacity(u32::MAX as usize, &[], 0, 12, 12).is_err());
        assert!(geometry_capacity(0, &[], usize::MAX, u16::MAX, 12).is_err());
    }

    #[test]
    fn rebuilt_geometry_count_accepts_empty_and_small_meshes() -> VMNLResult<()> {
        assert_eq!(rebuilt_geometry_count(0)?, 0);
        assert_eq!(rebuilt_geometry_count(1)?, 3);
        assert_eq!(rebuilt_geometry_count(2)?, 6);
        Ok(())
    }

    #[test]
    fn rebuilt_geometry_count_checks_backend_boundary() -> VMNLResult<()> {
        // u32::MAX is divisible by three: the last complete triangle fits exactly.
        let maximum_triangles: usize = u32::MAX as usize / 3;
        assert_eq!(
            rebuilt_geometry_count(maximum_triangles)?,
            u32::MAX as usize
        );
        assert!(matches!(
            rebuilt_geometry_count(maximum_triangles + 1),
            Err(error) if matches!(error.kind(), VMNLErrorKind::InvalidState(_))
        ));
        Ok(())
    }

    #[test]
    fn rebuilt_geometry_count_rejects_multiplication_overflow() {
        assert!(matches!(
            rebuilt_geometry_count(usize::MAX),
            Err(error) if matches!(
                error.kind(),
                VMNLErrorKind::InvalidState(message)
                    if message == "stroke vertex count out of bounds"
            )
        ));
    }

    #[test]
    fn geometry_capacity_sums_resolved_fills_and_round_caps() -> VMNLResult<()> {
        let origin = point64(0.0, 0.0);
        let joints = [
            JoinFill::None,
            JoinFill::Bevel {
                inner: origin,
                outer_before: origin,
                outer_after: origin,
            },
            JoinFill::Miter {
                inner: origin,
                outer_before: origin,
                outer_after: origin,
                miter: origin,
            },
            JoinFill::Round {
                center: origin,
                inner: origin,
                outer_before: origin,
                outer_after: origin,
                turn: 1.0,
            },
        ]
        .map(joint_with_fill);
        // Four quads, one bevel, one miter, one round corner, two 2-subdivision caps.
        assert_eq!(geometry_capacity(4, &joints, 2, 2, 2)?, (42, 54));
        assert_eq!(geometry_capacity(4, &joints, 2, 2, 3)?, (48, 60));
        assert_eq!(
            geometry_capacity(2, &[joint_with_fill(JoinFill::None); 3], 0, 12, u16::MAX)?,
            (8, 12)
        );
        Ok(())
    }

    #[test]
    fn geometry_capacity_rejects_overflow_from_actual_round_corners() {
        let origin = point64(0.0, 0.0);
        let joints = vec![
            joint_with_fill(JoinFill::Round {
                center: origin,
                inner: origin,
                outer_before: origin,
                outer_after: origin,
                turn: 1.0,
            });
            22_000
        ];
        assert!(
            matches!(geometry_capacity(22_000, &joints, 0, 12, u16::MAX),
            Err(error) if matches!(error.kind(), VMNLErrorKind::InvalidState(_)))
        );
    }

    #[test]
    fn two_point_stroke_preserves_butt_and_square_line_vertices() {
        let butt: (Vec<Vertex2D>, Vec<u32>) = geometry(
            &[point(0.0, 0.0), point(4.0, 0.0)],
            LineCap::Butt,
            LineJoin::Bevel,
            4.0,
            false,
        );
        assert_eq!(
            butt.0
                .iter()
                .map(|vertex| vertex.position)
                .collect::<Vec<_>>(),
            vec![
                point(0.0, 1.0),
                point(4.0, 1.0),
                point(4.0, -1.0),
                point(0.0, -1.0)
            ]
        );
        assert_eq!(butt.1, vec![0, 1, 2, 2, 3, 0]);

        let square: (Vec<Vertex2D>, Vec<u32>) = geometry(
            &[point(0.0, 0.0), point(4.0, 0.0)],
            LineCap::Square,
            LineJoin::Bevel,
            4.0,
            false,
        );
        assert_eq!(
            square
                .0
                .iter()
                .map(|vertex| vertex.position)
                .collect::<Vec<_>>(),
            vec![
                point(-1.0, 1.0),
                point(5.0, 1.0),
                point(5.0, -1.0),
                point(-1.0, -1.0)
            ]
        );
    }

    #[test]
    fn round_caps_add_one_semicircle_at_each_open_endpoint() {
        let (vertices, indices): (Vec<Vertex2D>, Vec<u32>) = geometry(
            &[point(0.0, 0.0), point(4.0, 0.0)],
            LineCap::Round,
            LineJoin::Bevel,
            4.0,
            false,
        );
        assert_eq!(vertices.len(), 4 + (usize::from(ROUND_SEGMENTS) + 2) * 2);
        assert_eq!(indices.len(), 6 + usize::from(ROUND_SEGMENTS) * 3 * 2);
    }

    #[test]
    fn round_caps_are_added_only_at_the_open_path_endpoints() {
        let points: [Vector2f; 3] = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
        let butt: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Butt, LineJoin::Bevel, 4.0, false);
        let round: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Round, LineJoin::Bevel, 4.0, false);

        assert_eq!(
            round.0.len() - butt.0.len(),
            2 * (usize::from(ROUND_SEGMENTS) + 2)
        );
        assert_eq!(
            round.1.len() - butt.1.len(),
            2 * usize::from(ROUND_SEGMENTS) * 3
        );
    }

    #[test]
    fn straight_and_reversing_directions_remain_finite_without_extra_joins() {
        for points in [
            [point(0.0, 0.0), point(2.0, 0.0), point(4.0, 0.0)],
            [point(0.0, 0.0), point(2.0, 0.0), point(0.0, 0.0)],
        ] {
            let (vertices, indices): (Vec<Vertex2D>, Vec<u32>) =
                geometry(&points, LineCap::Butt, LineJoin::Miter, 4.0, false);
            assert_eq!(vertices.len(), 8);
            assert_eq!(indices.len(), 12);
            assert!(vertices
                .iter()
                .all(|vertex| { vertex.position.x.is_finite() && vertex.position.y.is_finite() }));
        }
    }

    #[test]
    fn ordered_round_fans_skip_pairwise_normalization() -> VMNLResult<()> {
        for direction in [-1.0, 1.0] {
            for segments in [1, 3, 4, 12, 4096] {
                let mut vertices = Vec::new();
                let mut indices = Vec::new();
                append_join(
                    &mut vertices,
                    &mut indices,
                    JoinFill::Round {
                        center: point64(0.5, 0.0),
                        inner: point64(-0.5, direction),
                        outer_before: point64(0.5, -direction),
                        outer_after: point64(1.5, 0.0),
                        turn: direction * std::f64::consts::FRAC_PI_2,
                    },
                    Rgba::rgba(255, 0, 0, 128),
                    Rgba::rgba(0, 255, 0, 128),
                    segments,
                )?;
                let mut group = read_triangles(&vertices, &indices, 0..indices.len());
                let original = group.clone();
                PAIRWISE_NORMALIZATIONS.with(|count| count.set(0));
                assert!(is_non_overlapping_fan(&group));
                assert!(!normalize_group(&mut group));
                assert!(group == original, "normalization changed a disjoint fan");
                PAIRWISE_NORMALIZATIONS.with(|count| assert_eq!(count.get(), 0));
            }
        }
        Ok(())
    }

    #[test]
    fn folded_or_wrapped_fans_keep_pairwise_overlap_cleanup() {
        let apex = point64(0.0, 0.0);
        let vertex = |position| ClipVertex {
            position,
            color: Rgba::rgba(255, 0, 0, 128),
        };
        let fan = |outer: &[Point]| -> Vec<MeshTriangle> {
            outer
                .windows(2)
                .map(|edge| [vertex(apex), vertex(edge[0]), vertex(edge[1])])
                .collect()
        };
        let mut folded = fan(&[point64(1.0, 0.0), point64(0.0, 1.0), point64(1.0, 1.0)]);
        let mut wrapped = fan(&[
            point64(1.0, 0.0),
            point64(0.0, 1.0),
            point64(-1.0, 0.0),
            point64(0.0, -1.0),
            point64(1.0, 0.0),
            point64(0.0, 1.0),
        ]);
        for (group, expected_area) in [(&mut folded, 0.75), (&mut wrapped, 2.0)] {
            assert!(!is_non_overlapping_fan(group));
            PAIRWISE_NORMALIZATIONS.with(|count| count.set(0));
            assert!(normalize_group(group));
            let area: f64 = group.iter().map(super::triangle_area).sum();
            assert!((area - expected_area).abs() < 1.0e-10);
            PAIRWISE_NORMALIZATIONS.with(|count| assert_eq!(count.get(), 1));
        }
        // Degenerate edges must not conceal an angular reversal between nonzero rays.
        let with_apex_gaps = fan(&[
            point64(1.0, 0.0),
            apex,
            point64(1.0, 1.0),
            point64(0.0, 1.0),
            apex,
            point64(1.0, 0.25),
            point64(0.25, 1.0),
        ]);
        assert!(!is_non_overlapping_fan(&with_apex_gaps));
        let uncertain = fan(&[point64(1.0, 1.0), point64(1.0, 1.0 + f64::EPSILON)]);
        assert!(!is_non_overlapping_fan(&uncertain));
    }

    #[test]
    fn short_round_join_cleanup_4096_preserves_area_and_colors() -> VMNLResult<()> {
        let colors = [Rgba::rgba(255, 0, 0, 128), Rgba::rgba(0, 255, 0, 128)];
        let mesh = tessellate_stroke(
            &[point(0.0, 0.0), point(0.5, 0.0), point(0.5, 4.0)],
            2.0,
            StrokeStyle {
                join: LineJoin::Round,
                round_join_segments: 4096,
                ..StrokeStyle::default()
            },
            StrokeColors::Segment(&colors),
        )?;
        // The bevel union has area 8.75. Replace its outer half-unit triangle with
        // the 4096-triangle approximation of a quarter-circle of radius one.
        let expected_area = 8.25 + 2048.0 * (std::f64::consts::FRAC_PI_2 / 4096.0).sin();
        assert!((triangle_area(&mesh.vertices, &mesh.indices) - expected_area).abs() < 1.0e-4);
        assert!(mesh
            .vertices
            .iter()
            .all(|vertex| colors.contains(&vertex.color)));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == colors[0]));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == colors[1]));
        assert!(mesh
            .indices
            .iter()
            .all(|index| (*index as usize) < mesh.vertices.len()));
        Ok(())
    }

    #[test]
    fn short_round_join_clipping_can_exceed_initial_index_budget() -> VMNLResult<()> {
        let mesh = tessellate_stroke(
            &[point(0.0, 0.0), point(0.5, 0.0), point(0.5, 4.0)],
            2.0,
            StrokeStyle {
                join: LineJoin::Round,
                round_join_segments: 1024,
                ..StrokeStyle::default()
            },
            StrokeColors::Uniform(Rgba::WHITE),
        )?;
        // Two quads and 1024 fan triangles initially need 12 + 3072 indices.
        // Clipping subdivides triangles, so the rebuilt mesh exceeds that budget.
        assert!(mesh.indices.len() > 3084);
        assert_eq!(mesh.vertices.len(), mesh.indices.len());
        assert_eq!(mesh.indices.len() % 3, 0);
        assert!(mesh
            .indices
            .iter()
            .all(|index| (*index as usize) < mesh.vertices.len()));
        let expected_area = 8.25 + 512.0 * (std::f64::consts::FRAC_PI_2 / 1024.0).sin();
        assert!((triangle_area(&mesh.vertices, &mesh.indices) - expected_area).abs() < 1.0e-4);
        Ok(())
    }

    #[test]
    fn short_adjacent_segments_do_not_double_blend_the_join() {
        let points: [Vector2f; 3] = [point(0.0, 0.0), point(0.5, 0.0), point(0.5, 4.0)];
        let colors: [Rgba; 2] = [Rgba::rgba(255, 0, 0, 128), Rgba::rgba(0, 255, 0, 128)];
        let (vertices, indices): (Vec<Vertex2D>, Vec<u32>) = tessellate_stroke(
            &points,
            2.0,
            StrokeStyle {
                cap: LineCap::Butt,
                round_cap_segments: 12,
                join: LineJoin::Bevel,
                round_join_segments: 12,
                miter_limit: 4.0,
                closed: false,
                miter_fallback_policy: MiterFallbackPolicy::Bevel,
            },
            StrokeColors::Segment(&colors),
        )
        .map(|mesh| (mesh.vertices, mesh.indices))
        .unwrap_or_default();

        let area: f64 = triangle_area(&vertices, &indices);
        assert!((area - 8.75).abs() < 1.0e-5, "mesh area: {area}");
        assert!(vertices.iter().any(|vertex| vertex.color == colors[0]));
        assert!(vertices.iter().any(|vertex| vertex.color == colors[1]));
        assert_eq!(
            crate::d2::Shape::blend_mode_from_vertices(&vertices),
            crate::common::BlendMode::Alpha
        );
    }

    #[test]
    fn bevel_and_miter_joins_fill_the_shared_corner_once() {
        let points: [Vector2f; 3] = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
        let bevel: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Butt, LineJoin::Bevel, 4.0, false);
        assert_eq!(bevel.0.len(), 14);
        assert_eq!(bevel.1.len(), 18);
        assert_eq!(bevel.0[8].position, point(4.0, -1.0));
        assert_eq!(bevel.0[9].position, point(4.5, -0.5));
        assert_eq!(bevel.0[10].position, point(3.0, 1.0));
        assert!((triangle_area(&bevel.0, &bevel.1) - 15.5).abs() < 1.0e-5);

        let miter: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Butt, LineJoin::Miter, 4.0, false);
        assert_eq!(miter.0.len(), 14);
        assert_eq!(miter.1.len(), 18);
        assert_eq!(miter.0[9].position, point(5.0, -1.0));
        assert!((triangle_area(&miter.0, &miter.1) - 16.0).abs() < 1.0e-5);
    }

    #[test]
    fn miter_limit_falls_back_to_bevel_and_round_joins_are_bounded() {
        let points: [Vector2f; 3] = [point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)];
        let bevel: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Butt, LineJoin::Bevel, 4.0, false);
        let fallback: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Butt, LineJoin::Miter, 1.0, false);
        assert_eq!(fallback, bevel);

        let round: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Butt, LineJoin::Round, 4.0, false);
        assert_eq!(round.0.len(), 8 + usize::from(ROUND_SEGMENTS) * 3);
        assert_eq!(round.1.len(), 12 + usize::from(ROUND_SEGMENTS) * 3);
        let expected_area: f64 = 15.5 + std::f64::consts::PI / 4.0 - 0.5;
        assert!((triangle_area(&round.0, &round.1) - expected_area).abs() < 0.01);
    }

    #[test]
    fn acute_obtuse_and_reversing_joins_generate_finite_indices() {
        for points in [
            [point(0.0, 0.0), point(2.0, 0.0), point(3.0, 2.0)],
            [point(0.0, 0.0), point(2.0, 0.0), point(1.0, 1.0)],
            [point(0.0, 0.0), point(2.0, 0.0), point(0.0, 0.0)],
        ] {
            let (vertices, indices): (Vec<Vertex2D>, Vec<u32>) =
                geometry(&points, LineCap::Butt, LineJoin::Round, 4.0, false);
            assert!(vertices
                .iter()
                .all(|vertex| vertex.position.x.is_finite() && vertex.position.y.is_finite()));
            assert!(indices
                .iter()
                .all(|index| (*index as usize) < vertices.len()));
            assert_eq!(indices.len() % 3, 0);
        }
    }

    #[test]
    fn closed_paths_join_every_point_and_ignore_endpoint_caps() {
        let points: [Vector2f; 3] = [point(0.0, 0.0), point(4.0, 0.0), point(2.0, 4.0)];
        let butt: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Butt, LineJoin::Round, 4.0, true);
        let round: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Round, LineJoin::Round, 4.0, true);
        let square: (Vec<Vertex2D>, Vec<u32>) =
            geometry(&points, LineCap::Square, LineJoin::Round, 4.0, true);
        assert_eq!(butt, round);
        assert_eq!(butt, square);
        assert_eq!(butt.0.len(), 3 * 4 + 3 * usize::from(ROUND_SEGMENTS) * 3);
    }

    #[test]
    fn generated_coordinates_outside_f32_range_are_rejected() {
        let result: VMNLResult<(Vec<Vertex2D>, Vec<u32>)> = tessellate_stroke(
            &[point(f32::MAX / 2.0, 0.0), point(f32::MAX, 0.0)],
            f32::MAX,
            StrokeStyle {
                cap: LineCap::Square,
                round_cap_segments: 12,
                join: LineJoin::Bevel,
                round_join_segments: 12,
                miter_limit: 4.0,
                closed: false,
                miter_fallback_policy: MiterFallbackPolicy::Bevel,
            },
            StrokeColors::Uniform(Rgba::WHITE),
        )
        .map(|mesh| (mesh.vertices, mesh.indices));
        assert!(matches!(
            result,
            Err(error)
                if matches!(error.kind(), VMNLErrorKind::InvalidState(message)
                    if message == "stroke geometry coordinates must be finite")
        ));
    }
}
