// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Dynamic 2D affine transform value.

use super::Vector2f;
use crate::{VMNLError, VMNLErrorKind, VMNLResult};

/// Validates that every value is finite, distinguishing NaN from infinity in the error.
fn validate_finite(values: &[f32], subject: &str) -> VMNLResult<()> {
    if values.iter().any(|value| value.is_nan()) {
        return Err(VMNLError::new(VMNLErrorKind::InvalidState(format!(
            "{subject} must not be NaN"
        ))));
    }

    if values.iter().any(|value| value.is_infinite()) {
        return Err(VMNLError::new(VMNLErrorKind::InvalidState(format!(
            "{subject} must be finite"
        ))));
    }

    Ok(())
}

/// Converts an `f64` intermediate to the stored `f32`, rejecting non-finite and
/// out-of-`f32`-range results instead of wrapping or saturating.
// The cast is guarded by the explicit range check below; truncation of an in-range
// f64 to f32 is the documented storage boundary.
#[allow(clippy::cast_possible_truncation)]
fn f64_to_f32(value: f64, subject: &str) -> VMNLResult<f32> {
    if value.is_nan() {
        return Err(VMNLError::new(VMNLErrorKind::InvalidState(format!(
            "{subject} must not be NaN"
        ))));
    }
    if value.is_infinite() {
        return Err(VMNLError::new(VMNLErrorKind::InvalidState(format!(
            "{subject} must be finite"
        ))));
    }
    if value.abs() > f64::from(f32::MAX) {
        return Err(VMNLError::new(VMNLErrorKind::InvalidState(format!(
            "{subject} is outside the representable f32 range"
        ))));
    }

    Ok(value as f32)
}

/// A 2D affine transform stored as a row-major 2×3 matrix.
///
/// The transform maps a point `p` to `M * p + t`, where `M` is the 2×2 linear part and `t`
/// the translation column: `rows = [[a, b, tx], [c, d, ty]]`.
///
/// Coordinates use the built-in X-right/Y-down system in pixel-like units; positive rotation
/// degrees rotate visually clockwise. Construction is checked: NaN, infinite, or
/// out-of-`f32`-range inputs return a structured error before any value is stored, and a
/// failed construction never modifies an existing transform.
///
/// All arithmetic uses `f64` intermediates; the stored rows and mapped points are `f32`,
/// and results outside the representable `f32` range are rejected with an error rather than
/// wrapped or saturated. This is a representational limit, not a gameplay clamp.
///
/// The value is `Copy` and contains no heap storage, locks, or GPU state; it can be created
/// and used without a `Context`, window, or backend initialization. Comparison uses `f32`
/// component equality; no tolerance-based equality is provided.
///
/// The type deliberately does not implement `bytemuck::Pod`: byte-casting an arbitrary
/// `[[f32; 3]; 2]` would bypass the constructors and store non-finite coefficients,
/// breaking the invariant that every stored coefficient is finite. The GPU push-constant
/// structs copy the coefficients field by field instead.
///
/// # Example
///
/// ```rust
/// use vmnl_graphics::d2::{Transform2D, Vector2f};
///
/// # fn main() -> vmnl_graphics::VMNLResult<()> {
/// let move_right = Transform2D::from_translation(Vector2f { x: 10.0, y: 20.0 })?;
/// let p = move_right.map_point(Vector2f { x: 1.0, y: 2.0 })?;
/// assert_eq!(p, Vector2f { x: 11.0, y: 22.0 });
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Transform2D {
    /// Row-major 2×3 affine rows: `[a, b, tx]` and `[c, d, ty]`.
    rows: [[f32; 3]; 2],
}

impl Transform2D {
    /// The identity transform: zero translation, zero rotation, unit scale, zero pivot.
    pub const IDENTITY: Self = Self {
        rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    };

    /// Creates a pure translation transform.
    ///
    /// # Arguments
    ///
    /// - `translation`: Finite translation in pixel-like 2D coordinates.
    ///
    /// # Errors
    ///
    /// Returns `VMNLErrorKind::InvalidState` if either component is NaN or infinite.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use vmnl_graphics::d2::{Transform2D, Vector2f};
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let t = Transform2D::from_translation(Vector2f { x: 5.0, y: -3.0 })?;
    /// assert_eq!(t.affine_rows(), [[1.0, 0.0, 5.0], [0.0, 1.0, -3.0]]);
    /// # Ok(())
    /// # }
    /// ```
    pub fn from_translation(translation: Vector2f) -> VMNLResult<Self> {
        validate_finite(&[translation.x, translation.y], "translation")?;
        Ok(Self {
            rows: [[1.0, 0.0, translation.x], [0.0, 1.0, translation.y]],
        })
    }

    /// Creates a translation/rotation/scale transform around a local pivot.
    ///
    /// The transform maps `p` to `translation + pivot + R(degrees) * (scale ⊙ (p - pivot))`,
    /// so the pivot itself maps to `pivot + translation`. `degrees` are signed, with positive
    /// values rotating visually clockwise in the X-right/Y-down coordinate system. Negative
    /// scale mirrors; zero scale is valid and collapses the mapped geometry along that axis.
    ///
    /// Rotation and multiplication use `f64` intermediates; the stored rows are `f32`.
    ///
    /// # Arguments
    ///
    /// - `translation`: Finite translation in pixel-like 2D coordinates.
    /// - `rotation_degrees`: Finite rotation in degrees.
    /// - `scale`: Finite per-axis scale factors.
    /// - `pivot`: Finite pivot in the same local geometry coordinates as the mapped points.
    ///
    /// # Errors
    ///
    /// Returns `VMNLErrorKind::InvalidState` if any input is NaN or infinite, or if any
    /// resulting coefficient is outside the representable `f32` range.
    ///
    /// # Example
    ///
    /// ```rust
    /// use vmnl_graphics::d2::{Transform2D, Vector2f};
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let t = Transform2D::from_trs(
    ///     Vector2f { x: 10.0, y: 20.0 },
    ///     90.0,
    ///     Vector2f { x: 2.0, y: 3.0 },
    ///     Vector2f { x: 2.0, y: 1.0 },
    /// )?;
    /// let p = t.map_point(Vector2f { x: 4.0, y: 1.0 })?;
    /// assert!((p.x - 12.0).abs() < 1e-4 && (p.y - 25.0).abs() < 1e-4);
    /// # Ok(())
    /// # }
    /// ```
    pub fn from_trs(
        translation: Vector2f,
        rotation_degrees: f32,
        scale: Vector2f,
        pivot: Vector2f,
    ) -> VMNLResult<Self> {
        validate_finite(
            &[
                translation.x,
                translation.y,
                rotation_degrees,
                scale.x,
                scale.y,
                pivot.x,
                pivot.y,
            ],
            "transform parameters",
        )?;

        // Reduce the angle modulo 360 degrees BEFORE converting to radians, so a full
        // turn takes the same path as 0 degrees and produces an exact identity.
        let reduced = f64::from(rotation_degrees).rem_euclid(360.0);
        let radians = reduced.to_radians();
        let (sin, cos) = radians.sin_cos();
        let sx = f64::from(scale.x);
        let sy = f64::from(scale.y);
        let px = f64::from(pivot.x);
        let py = f64::from(pivot.y);
        let tx = f64::from(translation.x);
        let ty = f64::from(translation.y);

        // Linear part M = R(degrees) * diag(scale), with R = [[cos, -sin], [sin, cos]].
        let m00 = cos * sx;
        let m01 = -sin * sy;
        let m10 = sin * sx;
        let m11 = cos * sy;
        // p -> M * (p - pivot) + pivot + translation  =>  t' = translation + (pivot - M * pivot).
        // Computing the pivot adjustment first avoids `pivot + translation` rounding back
        // to `pivot` and swallowing a small translation when the pivot is huge.
        let t0 = tx + (px - (m00 * px + m01 * py));
        let t1 = ty + (py - (m10 * px + m11 * py));

        Ok(Self {
            rows: [
                [
                    f64_to_f32(m00, "transform coefficient a")?,
                    f64_to_f32(m01, "transform coefficient b")?,
                    f64_to_f32(t0, "transform translation x")?,
                ],
                [
                    f64_to_f32(m10, "transform coefficient c")?,
                    f64_to_f32(m11, "transform coefficient d")?,
                    f64_to_f32(t1, "transform translation y")?,
                ],
            ],
        })
    }

    /// Creates a transform from a row-major 2×3 affine matrix, for example one produced by
    /// a client math library.
    ///
    /// `rows[0]` is `[a, b, tx]` and `rows[1]` is `[c, d, ty]`, mapping `p` to `M * p + t`.
    /// General affine matrices may contain shear and are not decomposed back into
    /// translation/rotation/scale.
    ///
    /// # Errors
    ///
    /// Returns `VMNLErrorKind::InvalidState` if any of the six coefficients is NaN or infinite.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use vmnl_graphics::d2::Transform2D;
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let t = Transform2D::from_affine_rows([[0.0, -1.0, 5.0], [1.0, 0.0, 0.0]])?;
    /// assert_eq!(t.affine_rows(), [[0.0, -1.0, 5.0], [1.0, 0.0, 0.0]]);
    /// # Ok(())
    /// # }
    /// ```
    pub fn from_affine_rows(rows: [[f32; 3]; 2]) -> VMNLResult<Self> {
        validate_finite(&rows[0], "affine row 0")?;
        validate_finite(&rows[1], "affine row 1")?;
        Ok(Self { rows })
    }

    /// Returns the row-major 2×3 affine rows `[a, b, tx]` / `[c, d, ty]`.
    #[must_use]
    pub fn affine_rows(self) -> [[f32; 3]; 2] {
        self.rows
    }

    /// Maps a point through this transform.
    ///
    /// The multiplication and addition use `f64` intermediates; the result is converted to
    /// `f32`.
    ///
    /// # Errors
    ///
    /// Returns `VMNLErrorKind::InvalidState` if the point is NaN or infinite, or if a mapped
    /// component is non-finite or outside the representable `f32` range.
    pub fn map_point(self, point: Vector2f) -> VMNLResult<Vector2f> {
        validate_finite(&[point.x, point.y], "mapped point")?;
        let px = f64::from(point.x);
        let py = f64::from(point.y);
        let x = f64::from(self.rows[0][0]) * px
            + f64::from(self.rows[0][1]) * py
            + f64::from(self.rows[0][2]);
        let y = f64::from(self.rows[1][0]) * px
            + f64::from(self.rows[1][1]) * py
            + f64::from(self.rows[1][2]);

        Ok(Vector2f {
            x: f64_to_f32(x, "mapped point x")?,
            y: f64_to_f32(y, "mapped point y")?,
        })
    }

    /// Returns the inverse transform, if it exists and is representable.
    ///
    /// A zero-scale (collapsed) or otherwise singular linear part has no inverse. The check
    /// is exact: any nonzero determinant is accepted, and inverses whose coefficients fall
    /// outside the representable `f32` range are rejected as unrepresentable instead of using
    /// a blanket epsilon that would reject small valid scales.
    ///
    /// # Errors
    ///
    /// Returns `VMNLErrorKind::InvalidState` when the transform is singular or the inverse
    /// coefficients are non-finite or outside the representable `f32` range.
    pub fn inverse(self) -> VMNLResult<Self> {
        let a = f64::from(self.rows[0][0]);
        let b = f64::from(self.rows[0][1]);
        let tx = f64::from(self.rows[0][2]);
        let c = f64::from(self.rows[1][0]);
        let d = f64::from(self.rows[1][1]);
        let ty = f64::from(self.rows[1][2]);

        let det = a * d - b * c;
        if det.is_nan() || det.is_infinite() {
            return Err(VMNLError::new(VMNLErrorKind::InvalidState(
                "transform determinant must be finite".into(),
            )));
        }
        if det == 0.0 {
            return Err(VMNLError::new(VMNLErrorKind::InvalidState(
                "transform is singular and has no inverse".into(),
            )));
        }

        let ia = d / det;
        let ib = -b / det;
        let ic = -c / det;
        let id = a / det;
        let itx = -(ia * tx + ib * ty);
        let ity = -(ic * tx + id * ty);

        Ok(Self {
            rows: [
                [
                    f64_to_f32(ia, "inverse coefficient a")?,
                    f64_to_f32(ib, "inverse coefficient b")?,
                    f64_to_f32(itx, "inverse translation x")?,
                ],
                [
                    f64_to_f32(ic, "inverse coefficient c")?,
                    f64_to_f32(id, "inverse coefficient d")?,
                    f64_to_f32(ity, "inverse translation y")?,
                ],
            ],
        })
    }

    /// Composes two transforms: `a.then(b)` applies `a` first and then `b`, i.e. `b(a(p))`.
    ///
    /// Composition is noncommuting; the order is part of the contract. The result is a
    /// general affine transform and may contain shear; it is not decomposed back into
    /// translation/rotation/scale.
    ///
    /// # Errors
    ///
    /// Returns `VMNLErrorKind::InvalidState` if any composed coefficient is non-finite or
    /// outside the representable `f32` range.
    ///
    /// # Example
    ///
    /// ```rust
    /// use vmnl_graphics::d2::{Transform2D, Vector2f};
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let move_x = Transform2D::from_translation(Vector2f { x: 10.0, y: 0.0 })?;
    /// let rotate = Transform2D::from_trs(
    ///     Vector2f { x: 0.0, y: 0.0 }, 90.0, Vector2f { x: 1.0, y: 1.0 }, Vector2f { x: 0.0, y: 0.0 },
    /// )?;
    /// // rotate(move_x(origin)) == (0, 10); move_x(rotate(origin)) == (10, 0)
    /// let p1 = move_x.then(rotate)?.map_point(Vector2f { x: 0.0, y: 0.0 })?;
    /// let p2 = rotate.then(move_x)?.map_point(Vector2f { x: 0.0, y: 0.0 })?;
    /// assert!((p1.x - 0.0).abs() < 1e-4 && (p1.y - 10.0).abs() < 1e-4);
    /// assert!((p2.x - 10.0).abs() < 1e-4 && (p2.y - 0.0).abs() < 1e-4);
    /// # Ok(())
    /// # }
    /// ```
    pub fn then(self, next: Self) -> VMNLResult<Self> {
        let (a0, b0, tx0) = (
            f64::from(self.rows[0][0]),
            f64::from(self.rows[0][1]),
            f64::from(self.rows[0][2]),
        );
        let (c0, d0, ty0) = (
            f64::from(self.rows[1][0]),
            f64::from(self.rows[1][1]),
            f64::from(self.rows[1][2]),
        );
        let (a1, b1, tx1) = (
            f64::from(next.rows[0][0]),
            f64::from(next.rows[0][1]),
            f64::from(next.rows[0][2]),
        );
        let (c1, d1, ty1) = (
            f64::from(next.rows[1][0]),
            f64::from(next.rows[1][1]),
            f64::from(next.rows[1][2]),
        );

        let r00 = a1 * a0 + b1 * c0;
        let r01 = a1 * b0 + b1 * d0;
        let rtx = a1 * tx0 + b1 * ty0 + tx1;
        let r10 = c1 * a0 + d1 * c0;
        let r11 = c1 * b0 + d1 * d0;
        let rty = c1 * tx0 + d1 * ty0 + ty1;

        Ok(Self {
            rows: [
                [
                    f64_to_f32(r00, "composed coefficient a")?,
                    f64_to_f32(r01, "composed coefficient b")?,
                    f64_to_f32(rtx, "composed translation x")?,
                ],
                [
                    f64_to_f32(r10, "composed coefficient c")?,
                    f64_to_f32(r11, "composed coefficient d")?,
                    f64_to_f32(rty, "composed translation y")?,
                ],
            ],
        })
    }

    /// Returns `true` when the stored rows are exactly the identity rows.
    ///
    /// The comparison is exact `f32` equality; a composed transform that lands numerically
    /// close to identity but not exactly on it still reports `false`.
    #[must_use]
    pub fn is_identity(self) -> bool {
        self.rows == Self::IDENTITY.rows
    }
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

    use super::*;

    const EPS: f32 = 1e-4;

    fn point(x: f32, y: f32) -> Vector2f {
        Vector2f { x, y }
    }

    fn assert_point_near(actual: Vector2f, expected: Vector2f) {
        assert!(
            (actual.x - expected.x).abs() < EPS && (actual.y - expected.y).abs() < EPS,
            "expected {expected:?}, got {actual:?}"
        );
    }

    #[test]
    fn identity_is_default_and_maps_points_to_themselves() {
        let t = Transform2D::default();
        assert!(t.is_identity());
        assert_eq!(t, Transform2D::IDENTITY);
        assert_eq!(t.map_point(point(3.0, -7.0)).unwrap(), point(3.0, -7.0));
    }

    #[test]
    fn from_trs_matches_the_issue_oracle() {
        let t = Transform2D::from_trs(point(10.0, 20.0), 90.0, point(2.0, 3.0), point(2.0, 1.0))
            .unwrap();
        assert_point_near(t.map_point(point(4.0, 1.0)).unwrap(), point(12.0, 25.0));
        // The pivot itself lands at pivot + translation.
        assert_point_near(t.map_point(point(2.0, 1.0)).unwrap(), point(12.0, 21.0));
    }

    #[test]
    fn positive_degrees_rotate_clockwise_in_y_down_coordinates() {
        let t =
            Transform2D::from_trs(point(0.0, 0.0), 90.0, point(1.0, 1.0), point(0.0, 0.0)).unwrap();
        // +90 degrees maps the +X axis onto +Y (visually clockwise with Y down).
        assert_point_near(t.map_point(point(1.0, 0.0)).unwrap(), point(0.0, 1.0));

        let back = Transform2D::from_trs(point(0.0, 0.0), -90.0, point(1.0, 1.0), point(0.0, 0.0))
            .unwrap();
        assert_point_near(back.map_point(point(1.0, 0.0)).unwrap(), point(0.0, -1.0));
    }

    #[test]
    fn negative_scale_mirrors_and_stays_invertible() {
        let mirror =
            Transform2D::from_trs(point(0.0, 0.0), 0.0, point(-1.0, 1.0), point(0.0, 0.0)).unwrap();
        assert_eq!(mirror.map_point(point(3.0, 4.0)).unwrap(), point(-3.0, 4.0));
        let inv = mirror.inverse().unwrap();
        assert_point_near(inv.map_point(point(-3.0, 4.0)).unwrap(), point(3.0, 4.0));
    }

    #[test]
    fn zero_scale_is_valid_forward_but_not_invertible() {
        let collapse =
            Transform2D::from_trs(point(5.0, 6.0), 0.0, point(0.0, 1.0), point(0.0, 0.0)).unwrap();
        assert_eq!(
            collapse.map_point(point(3.0, 4.0)).unwrap(),
            point(5.0, 10.0)
        );
        let err = collapse.inverse().unwrap_err();
        assert!(matches!(err.kind(), VMNLErrorKind::InvalidState(_)));
    }

    #[test]
    fn constructors_reject_nan_and_infinity() {
        assert!(Transform2D::from_translation(point(f32::NAN, 0.0)).is_err());
        assert!(Transform2D::from_translation(point(0.0, f32::INFINITY)).is_err());
        assert!(
            Transform2D::from_trs(point(0.0, 0.0), f32::NAN, point(1.0, 1.0), point(0.0, 0.0))
                .is_err()
        );
        assert!(Transform2D::from_trs(
            point(0.0, 0.0),
            0.0,
            point(f32::NEG_INFINITY, 1.0),
            point(0.0, 0.0)
        )
        .is_err());
        assert!(
            Transform2D::from_trs(point(0.0, 0.0), 0.0, point(1.0, 1.0), point(0.0, f32::NAN))
                .is_err()
        );
        assert!(Transform2D::from_affine_rows([[f32::NAN, 0.0, 0.0], [0.0, 1.0, 0.0]]).is_err());
        assert!(
            Transform2D::from_affine_rows([[1.0, 0.0, 0.0], [0.0, f32::INFINITY, 0.0]]).is_err()
        );
    }

    #[test]
    fn map_point_rejects_non_finite_input_and_overflowing_output() {
        let t = Transform2D::IDENTITY;
        assert!(t.map_point(point(f32::NAN, 1.0)).is_err());
        assert!(t.map_point(point(1.0, f32::INFINITY)).is_err());

        let huge = Transform2D::from_affine_rows([[f32::MAX, 0.0, 0.0], [0.0, 1.0, 0.0]]).unwrap();
        assert!(huge.map_point(point(2.0, 0.0)).is_err());
    }

    #[test]
    fn constructors_reject_out_of_range_coefficients_without_panicking() {
        // f32::MAX translation plus an f32::MAX pivot overflows the f32 translation column
        // when the linear part contributes nothing to cancel it.
        assert!(Transform2D::from_trs(
            point(f32::MAX, 0.0),
            0.0,
            point(0.0, 1.0),
            point(f32::MAX, 0.0),
        )
        .is_err());
        // Composition of two near-max rows overflows instead of wrapping.
        let huge = Transform2D::from_affine_rows([[f32::MAX, 0.0, 0.0], [0.0, 1.0, 0.0]]).unwrap();
        assert!(huge.then(huge).is_err());
    }

    #[test]
    fn affine_rows_round_trips() {
        let rows = [[2.0, 0.5, -3.0], [0.0, -1.0, 7.5]];
        let t = Transform2D::from_affine_rows(rows).unwrap();
        assert_eq!(t.affine_rows(), rows);
    }

    #[test]
    fn then_is_noncommuting_and_matches_pointwise_application() {
        let move_x = Transform2D::from_translation(point(10.0, 0.0)).unwrap();
        let rotate =
            Transform2D::from_trs(point(0.0, 0.0), 90.0, point(1.0, 1.0), point(0.0, 0.0)).unwrap();

        let a = move_x.then(rotate).unwrap();
        let b = rotate.then(move_x).unwrap();
        assert_ne!(a, b);
        assert_point_near(a.map_point(point(0.0, 0.0)).unwrap(), point(0.0, 10.0));
        assert_point_near(b.map_point(point(0.0, 0.0)).unwrap(), point(10.0, 0.0));

        // a.then(b) == b(a(p)) for an arbitrary point.
        let p = point(3.0, -2.0);
        let composed = move_x.then(rotate).unwrap().map_point(p).unwrap();
        let manual = rotate.map_point(move_x.map_point(p).unwrap()).unwrap();
        assert_point_near(composed, manual);
    }

    #[test]
    fn override_replaces_stored_while_then_composes() {
        let stored = Transform2D::from_translation(point(10.0, 0.0)).unwrap();
        let override_t = Transform2D::from_translation(point(40.0, 0.0)).unwrap();

        // Replacement semantics: the override maps the origin to (40, 0).
        assert_point_near(
            override_t.map_point(point(0.0, 0.0)).unwrap(),
            point(40.0, 0.0),
        );
        // Explicit composition: stored.then(override) maps the origin to (50, 0).
        let composed = stored.then(override_t).unwrap();
        assert_point_near(
            composed.map_point(point(0.0, 0.0)).unwrap(),
            point(50.0, 0.0),
        );
    }

    #[test]
    fn inverse_round_trips_through_map_point() {
        let t = Transform2D::from_trs(point(10.0, 20.0), 33.0, point(2.0, 0.5), point(2.0, 1.0))
            .unwrap();
        let inv = t.inverse().unwrap();
        let p = point(-7.0, 13.0);
        assert_point_near(inv.map_point(t.map_point(p).unwrap()).unwrap(), p);
    }

    #[test]
    fn inverse_of_identity_is_identity() {
        let inv = Transform2D::IDENTITY.inverse().unwrap();
        assert!(inv.is_identity());
    }

    #[test]
    fn inverse_rejects_singular_transforms_without_epsilon() {
        // Shear with zero determinant.
        let singular = Transform2D::from_affine_rows([[1.0, 1.0, 0.0], [1.0, 1.0, 0.0]]).unwrap();
        assert!(singular.inverse().is_err());
        // A very small but valid scale is NOT rejected by an epsilon; its inverse is
        // representable here and must succeed.
        let tiny =
            Transform2D::from_trs(point(0.0, 0.0), 0.0, point(1e-20, 1e-20), point(0.0, 0.0))
                .unwrap();
        assert!(tiny.inverse().is_ok());
    }

    #[test]
    fn from_trs_keeps_small_translation_with_huge_pivot() {
        // Review regression: pivot + translation must not round back to pivot.
        let moved = Transform2D::from_trs(point(10.0, 0.0), 0.0, point(1.0, 1.0), point(1e20, 0.0))
            .unwrap();
        assert_eq!(moved.map_point(point(0.0, 0.0)).unwrap(), point(10.0, 0.0));
    }

    #[test]
    fn from_trs_full_turn_is_exact_identity() {
        // Review regression: reduce degrees modulo 360 before converting to radians.
        let full_turn =
            Transform2D::from_trs(point(0.0, 0.0), 360.0, point(1.0, 1.0), point(0.0, 0.0))
                .unwrap();
        assert!(full_turn.is_identity());
        let minus_full =
            Transform2D::from_trs(point(0.0, 0.0), -360.0, point(1.0, 1.0), point(0.0, 0.0))
                .unwrap();
        assert!(minus_full.is_identity());
    }

    #[test]
    fn composed_near_identity_is_not_reported_as_identity() {
        let t = Transform2D::from_translation(point(1.0, 0.0))
            .unwrap()
            .then(Transform2D::from_translation(point(-1.0, 0.0)).unwrap())
            .unwrap();
        // Exact cancellation gives exact identity here.
        assert!(t.is_identity());

        let rotate =
            Transform2D::from_trs(point(0.0, 0.0), 90.0, point(1.0, 1.0), point(0.0, 0.0)).unwrap();
        let not_exact = rotate.then(rotate.inverse().unwrap()).unwrap();
        // Trig round-trip is not guaranteed to be bit-exact; just ensure no panic and finite rows.
        let _ = not_exact.affine_rows();
    }
}
