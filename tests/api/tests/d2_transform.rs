// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Headless public API coverage for `d2::Transform2D` and `d2::Draw2D`.

use vmnl_graphics::d2::{Draw2D, Drawable2D, RenderItem2D, Transform2D, Vector2f};
use vmnl_graphics::{VMNLErrorKind, VMNLResult};

fn point(x: f32, y: f32) -> Vector2f {
    Vector2f { x, y }
}

const EPS: f32 = 1e-4;

fn assert_point_near(actual: Vector2f, expected: Vector2f) {
    assert!(
        (actual.x - expected.x).abs() < EPS && (actual.y - expected.y).abs() < EPS,
        "expected {expected:?}, got {actual:?}"
    );
}

/// Stub drawable with a stored transform; `render_item_2d` is never called by these tests.
struct Stub {
    stored: Transform2D,
}

impl Drawable2D for Stub {
    fn render_item_2d(&self) -> RenderItem2D {
        unreachable!("stub only provides a stored transform")
    }

    fn transform_2d(&self) -> Transform2D {
        self.stored
    }
}

/// Stub drawable relying on the default `transform_2d` implementation.
struct Plain;

impl Drawable2D for Plain {
    fn render_item_2d(&self) -> RenderItem2D {
        unreachable!("stub relies on the default identity transform")
    }
}

#[test]
fn transform2d_identity_is_default() {
    assert!(Transform2D::IDENTITY.is_identity());
    assert_eq!(Transform2D::default(), Transform2D::IDENTITY);
    assert_eq!(
        Transform2D::IDENTITY.map_point(point(3.0, -7.0)).unwrap(),
        point(3.0, -7.0)
    );
}

#[test]
fn transform2d_from_trs_matches_documented_oracle() {
    let t =
        Transform2D::from_trs(point(10.0, 20.0), 90.0, point(2.0, 3.0), point(2.0, 1.0)).unwrap();
    assert_point_near(t.map_point(point(4.0, 1.0)).unwrap(), point(12.0, 25.0));
    // The pivot maps to pivot + translation.
    assert_point_near(t.map_point(point(2.0, 1.0)).unwrap(), point(12.0, 21.0));
}

#[test]
fn transform2d_signed_degrees_rotate_in_opposite_directions() {
    let cw =
        Transform2D::from_trs(point(0.0, 0.0), 90.0, point(1.0, 1.0), point(0.0, 0.0)).unwrap();
    let ccw =
        Transform2D::from_trs(point(0.0, 0.0), -90.0, point(1.0, 1.0), point(0.0, 0.0)).unwrap();
    assert_point_near(cw.map_point(point(1.0, 0.0)).unwrap(), point(0.0, 1.0));
    assert_point_near(ccw.map_point(point(1.0, 0.0)).unwrap(), point(0.0, -1.0));
}

#[test]
fn transform2d_reflection_and_zero_scale_are_distinct_cases() {
    let mirror =
        Transform2D::from_trs(point(0.0, 0.0), 0.0, point(-1.0, 1.0), point(0.0, 0.0)).unwrap();
    assert_eq!(mirror.map_point(point(3.0, 4.0)).unwrap(), point(-3.0, 4.0));
    assert!(mirror.inverse().is_ok());

    let collapse =
        Transform2D::from_trs(point(0.0, 0.0), 0.0, point(0.0, 1.0), point(0.0, 0.0)).unwrap();
    assert_eq!(
        collapse.map_point(point(3.0, 4.0)).unwrap(),
        point(0.0, 4.0)
    );
    let err = collapse.inverse().unwrap_err();
    assert!(matches!(err.kind(), VMNLErrorKind::InvalidState(_)));
}

#[test]
fn transform2d_affine_rows_round_trip_and_support_shear() {
    // A shear matrix that cannot be decomposed into TRS.
    let rows = [[1.0, 0.5, 2.0], [0.0, 1.0, -1.0]];
    let t = Transform2D::from_affine_rows(rows).unwrap();
    assert_eq!(t.affine_rows(), rows);
    assert_eq!(t.map_point(point(2.0, 4.0)).unwrap(), point(6.0, 3.0));
}

#[test]
fn transform2d_rejects_non_finite_inputs_and_outputs() {
    assert!(Transform2D::from_translation(point(f32::NAN, 0.0)).is_err());
    assert!(Transform2D::from_translation(point(0.0, f32::INFINITY)).is_err());
    assert!(
        Transform2D::from_trs(point(0.0, 0.0), f32::NAN, point(1.0, 1.0), point(0.0, 0.0)).is_err()
    );
    assert!(Transform2D::from_affine_rows([[f32::NAN, 0.0, 0.0], [0.0, 1.0, 0.0]]).is_err());
    assert!(Transform2D::IDENTITY
        .map_point(point(f32::NAN, 1.0))
        .is_err());

    // Overflowing mapped output is a structured error, not a wrap or panic.
    let huge = Transform2D::from_affine_rows([[f32::MAX, 0.0, 0.0], [0.0, 1.0, 0.0]]).unwrap();
    let err = huge.map_point(point(2.0, 0.0)).unwrap_err();
    assert!(matches!(err.kind(), VMNLErrorKind::InvalidState(_)));
}

#[test]
fn transform2d_inverse_round_trips_and_rejects_singular() {
    let t =
        Transform2D::from_trs(point(10.0, 20.0), 33.0, point(2.0, 0.5), point(2.0, 1.0)).unwrap();
    let p = point(-7.0, 13.0);
    assert_point_near(
        t.inverse()
            .unwrap()
            .map_point(t.map_point(p).unwrap())
            .unwrap(),
        p,
    );

    let singular = Transform2D::from_affine_rows([[1.0, 1.0, 0.0], [1.0, 1.0, 0.0]]).unwrap();
    assert!(singular.inverse().is_err());
}

#[test]
fn transform2d_then_is_noncommuting_and_checked() {
    let move_x = Transform2D::from_translation(point(10.0, 0.0)).unwrap();
    let rotate =
        Transform2D::from_trs(point(0.0, 0.0), 90.0, point(1.0, 1.0), point(0.0, 0.0)).unwrap();

    let a = move_x.then(rotate).unwrap();
    let b = rotate.then(move_x).unwrap();
    assert_ne!(a, b);
    // a.then(b) applies a first: b(a(p)).
    assert_point_near(a.map_point(point(0.0, 0.0)).unwrap(), point(0.0, 10.0));
    assert_point_near(b.map_point(point(0.0, 0.0)).unwrap(), point(10.0, 0.0));

    // Overflowing composition errors instead of wrapping.
    let huge = Transform2D::from_affine_rows([[f32::MAX, 0.0, 0.0], [0.0, 1.0, 0.0]]).unwrap();
    assert!(huge.then(huge).is_err());
}

#[test]
fn draw2d_without_override_uses_stored_or_identity_transform() {
    let stub = Stub {
        stored: Transform2D::from_translation(point(10.0, 0.0)).unwrap(),
    };
    let draw = Draw2D::new(&stub);
    assert_eq!(draw.requested_transform(), None);
    assert_eq!(
        draw.effective_transform(),
        Transform2D::from_translation(point(10.0, 0.0)).unwrap()
    );

    let plain = Plain;
    assert!(Draw2D::new(&plain).effective_transform().is_identity());
}

#[test]
fn draw2d_override_replaces_stored_and_explicit_identity_is_distinguishable() {
    let stub = Stub {
        stored: Transform2D::from_translation(point(10.0, 0.0)).unwrap(),
    };

    let override_t = Transform2D::from_translation(point(40.0, 0.0)).unwrap();
    let replaced = Draw2D::new(&stub).with_transform(override_t);
    assert_eq!(replaced.requested_transform(), Some(override_t));
    assert_eq!(replaced.effective_transform(), override_t);

    let identity_override = Draw2D::new(&stub).with_transform(Transform2D::IDENTITY);
    assert_eq!(
        identity_override.requested_transform(),
        Some(Transform2D::IDENTITY)
    );
    assert!(identity_override.effective_transform().is_identity());
}

#[test]
fn draw2d_replacement_and_composition_match_documented_oracle() {
    let stub = Stub {
        stored: Transform2D::from_translation(point(10.0, 0.0)).unwrap(),
    };
    let override_t = Transform2D::from_translation(point(40.0, 0.0)).unwrap();

    // Override replaces: origin maps to (40, 0).
    let replaced = Draw2D::new(&stub).with_transform(override_t);
    assert_eq!(
        replaced
            .effective_transform()
            .map_point(point(0.0, 0.0))
            .unwrap(),
        point(40.0, 0.0)
    );

    // Explicit composition: origin maps to (50, 0).
    let composed: VMNLResult<Transform2D> = stub.transform_2d().then(override_t);
    let composed = composed.unwrap();
    assert_eq!(
        composed.map_point(point(0.0, 0.0)).unwrap(),
        point(50.0, 0.0)
    );
}
