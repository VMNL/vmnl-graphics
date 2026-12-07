// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! CPU-side mapping from local shape positions to texture coordinates.

use super::validation::{validate_finite, validate_positions};
use super::Vector2f;
use crate::texture::{PixelRect, SamplerCoordinateMode};
use crate::{VMNLError, VMNLErrorKind, VMNLResult};

/// Controls how local shape positions produce dimensionless UV coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum UvMapping {
    /// Maps each axis of the local bounds to `[0, 1]`. A zero-size axis maps to `0`.
    #[default]
    Bounds,
}

impl UvMapping {
    /// Computes one UV per position in the original order.
    ///
    /// Pass the local positions before applying any object rotation or translation. Keep
    /// the resulting UV associated with each vertex as the positions change. This builds
    /// a CPU vector and returns an empty vector for an empty slice.
    ///
    /// # Arguments
    ///
    /// - `positions` supplies finite positions in the shape's local coordinate system.
    ///
    /// # Errors
    ///
    /// Returns [`VMNLErrorKind::InvalidState`] for non-finite positions.
    ///
    /// # Example
    ///
    /// ```rust
    /// use vmnl_graphics::d2::{UvMapping, Vector2f};
    ///
    /// let positions = [Vector2f { x: 10.0, y: 20.0 }, Vector2f { x: 30.0, y: 60.0 }];
    /// let uvs = UvMapping::Bounds.map_positions(&positions)?;
    /// assert_eq!(uvs, [[0.0, 0.0], [1.0, 1.0]]);
    /// # Ok::<(), vmnl_graphics::VMNLError>(())
    /// ```
    pub fn map_positions(self, positions: &[Vector2f]) -> VMNLResult<Vec<[f32; 2]>> {
        self.map_position_iter(positions.iter().copied())
    }

    pub(super) fn map_position_iter(
        self,
        positions: impl ExactSizeIterator<Item = Vector2f> + Clone,
    ) -> VMNLResult<Vec<[f32; 2]>> {
        validate_positions(positions.clone(), "UV mapping")?;
        match self {
            Self::Bounds => {
                if positions.len() == 0 {
                    return Ok(Vec::new());
                }
                let (min, max) = positions.clone().fold(
                    ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]),
                    |(min, max), position| {
                        (
                            [min[0].min(position.x), min[1].min(position.y)],
                            [max[0].max(position.x), max[1].max(position.y)],
                        )
                    },
                );
                let min = min.map(f64::from);
                let extent = [f64::from(max[0]) - min[0], f64::from(max[1]) - min[1]];
                Ok(positions
                    .map(|position| {
                        [
                            map_bounds_axis(position.x, min[0], extent[0]),
                            map_bounds_axis(position.y, min[1], extent[1]),
                        ]
                    })
                    .collect())
            }
        }
    }
}

#[allow(clippy::cast_possible_truncation)] // Bounds keep the result in [0, 1].
fn map_bounds_axis(position: f32, min: f64, extent: f64) -> f32 {
    if extent > 0.0 {
        ((f64::from(position) - min) / extent) as f32
    } else {
        0.0
    }
}

/// Scale and offset applied to dimensionless UVs before mapping into a view region.
///
/// The default uses unit scale and zero offset. A negative scale mirrors an axis and
/// a zero scale selects a constant coordinate on that axis.
///
/// # Example
///
/// ```rust
/// use vmnl_graphics::{d2::UvTransform, texture::{PixelRect, SamplerCoordinateMode}};
///
/// let transform = UvTransform::new([0.25, 0.0], [0.5, 1.0])?;
/// assert_eq!(transform.offset(), [0.25, 0.0]);
/// assert_eq!(transform.scale(), [0.5, 1.0]);
/// let region = PixelRect::new(16, 8, 32, 16)?;
/// let uvs = transform.map_to_view(
///     [[0.0, 0.0], [1.0, 1.0]], [64, 32], Some(region), SamplerCoordinateMode::Texel,
/// )?;
/// assert_eq!(uvs, [[24.0, 8.0], [40.0, 24.0]]);
/// # Ok::<(), vmnl_graphics::VMNLError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvTransform {
    offset: [f32; 2],
    scale: [f32; 2],
}

impl Default for UvTransform {
    fn default() -> Self {
        Self {
            offset: [0.0; 2],
            scale: [1.0; 2],
        }
    }
}

impl UvTransform {
    /// Creates a transform from finite offset and scale values.
    ///
    /// # Arguments
    ///
    /// - `offset` supplies the U and V offsets in region-local units.
    /// - `scale` supplies the independent U and V multipliers.
    ///
    /// # Errors
    ///
    /// Returns [`VMNLErrorKind::InvalidState`] for non-finite offsets or scales.
    ///
    /// # Example
    ///
    /// See [`new` in the shared example](Self#example).
    pub fn new(offset: [f32; 2], scale: [f32; 2]) -> VMNLResult<Self> {
        validate_finite(&offset, "UV offset")?;
        validate_finite(&scale, "UV scale")?;
        Ok(Self { offset, scale })
    }

    /// Returns the region-local U and V offsets.
    ///
    /// # Example
    ///
    /// See [`offset` in the shared example](Self#example).
    #[must_use]
    pub const fn offset(self) -> [f32; 2] {
        self.offset
    }

    /// Returns the U and V multipliers.
    ///
    /// # Example
    ///
    /// See [`scale` in the shared example](Self#example).
    #[must_use]
    pub const fn scale(self) -> [f32; 2] {
        self.scale
    }

    /// Maps region-local UVs into a texture view using the requested coordinate units.
    ///
    /// Applies `origin + (uv * scale + offset) * region_extent` per axis. Normalized
    /// coordinates divide that result by the view extent. Coordinates may extend past
    /// the region and the view. This builds a CPU vector in input order and leaves sampler
    /// compatibility to the consumer.
    ///
    /// # Arguments
    ///
    /// - `uvs` supplies finite dimensionless region-local coordinates.
    /// - `view_extent` supplies the view's width and height in base-mip texels.
    /// - `region` selects a `PixelRect` relative to the view. `None` uses the whole view.
    /// - `coordinate_mode` selects normalized view coordinates or view texel coordinates.
    ///
    /// # Errors
    ///
    /// Returns [`VMNLErrorKind::InvalidState`] for an empty view, an out-of-bounds region,
    /// non-finite input UVs, or results outside the finite `f32` range.
    ///
    /// # Example
    ///
    /// See [`map_to_view` in the shared example](Self#example).
    pub fn map_to_view(
        self,
        uvs: impl IntoIterator<Item = [f32; 2]>,
        view_extent: [u32; 2],
        region: Option<PixelRect>,
        coordinate_mode: SamplerCoordinateMode,
    ) -> VMNLResult<Vec<[f32; 2]>> {
        let (_, mapped_uvs) = self.map_with_region(uvs, view_extent, region, coordinate_mode)?;
        Ok(mapped_uvs)
    }

    #[allow(clippy::cast_possible_truncation)] // Sampling coordinates are narrowed after the range check.
    pub(super) fn map_with_region(
        self,
        uvs: impl IntoIterator<Item = [f32; 2]>,
        view_extent: [u32; 2],
        region: Option<PixelRect>,
        coordinate_mode: SamplerCoordinateMode,
    ) -> VMNLResult<(PixelRect, Vec<[f32; 2]>)> {
        let [width, height] = view_extent;
        let region = match region {
            Some(region) => {
                region.validate_within(width, height)?;
                region
            }
            None => PixelRect::new(0, 0, width, height)?,
        };
        let origin = [region.x(), region.y()].map(f64::from);
        let extent = [region.width(), region.height()].map(f64::from);
        let scale = self.scale.map(f64::from);
        let offset = self.offset.map(f64::from);
        let divisor = match coordinate_mode {
            SamplerCoordinateMode::Normalized => view_extent.map(f64::from),
            SamplerCoordinateMode::Texel => [1.0; 2],
        };

        let mapped_uvs = uvs
            .into_iter()
            .map(|uv| {
                validate_finite(&uv, "local UV coordinates")?;
                let mapped = [0, 1].map(|axis| {
                    let local = f64::from(uv[axis]) * scale[axis] + offset[axis];
                    (origin[axis] + local * extent[axis]) / divisor[axis]
                });
                if mapped.iter().any(|value| value.abs() > f64::from(f32::MAX)) {
                    return Err(VMNLError::new(VMNLErrorKind::InvalidState(
                        "mapped UV coordinates exceed the finite f32 range".into(),
                    )));
                }
                Ok(mapped.map(|value| value as f32))
            })
            .collect::<VMNLResult<_>>()?;
        Ok((region, mapped_uvs))
    }
}
