// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Per-draw 2D item with an optional transform override.

use super::{Drawable2D, RenderItem2D, Transform2D};

/// One 2D draw request: a drawable reference plus an optional transform override.
///
/// `Draw2D` borrows a [`Drawable2D`] and is queued through
/// [`FrameRenderer::draw2d_items`](crate::window::FrameRenderer::draw2d_items). The effective
/// transform is resolved and captured **by value** into the owned [`RenderItem2D`] at enqueue
/// time, so later mutations of the drawable do not affect the queued draw.
///
/// Resolution order: an explicit [`Draw2D::with_transform`] override (including an explicit
/// [`Transform2D::IDENTITY`], which stays distinguishable from omission) replaces the
/// drawable's stored transform; without an override the drawable's
/// [`Drawable2D::transform_2d`] value is used, which defaults to identity.
///
/// # Example
///
/// ```rust,no_run
/// use vmnl_graphics::{Context, Window};
/// use vmnl_graphics::d2::{Draw2D, Shape, Transform2D, Vector2f};
///
/// # fn main() -> vmnl_graphics::VMNLResult<()> {
/// # let context = Context::new()?;
/// # let mut window = Window::new(&context)?;
/// let rect = Shape::rect(40.0, 20.0).build(&context)?;
/// let right = Transform2D::from_translation(Vector2f { x: 260.0, y: 80.0 })?;
///
/// window.render()
///     .draw2d_items([
///         Draw2D::new(&rect),                       // stored transform (identity here)
///         Draw2D::new(&rect).with_transform(right), // override replaces it
///     ])
///     .submit()?;
/// # Ok(())
/// # }
/// ```
pub struct Draw2D<'g> {
    /// Borrowed drawable that supplies the geometry and the stored default transform.
    drawable: &'g dyn Drawable2D,
    /// Explicit per-draw transform override, if requested.
    requested: Option<Transform2D>,
}

impl<'g> Draw2D<'g> {
    /// Creates a draw request for `drawable` without a transform override.
    ///
    /// The effective transform falls back to [`Drawable2D::transform_2d`] (identity by
    /// default).
    #[must_use]
    pub fn new(drawable: &'g dyn Drawable2D) -> Self {
        Self {
            drawable,
            requested: None,
        }
    }

    /// Sets an explicit transform override for this draw.
    ///
    /// The override **replaces** the drawable's stored transform, including with an explicit
    /// [`Transform2D::IDENTITY`]. Use [`Transform2D::then`] on the stored transform for a
    /// relative (composed) placement instead.
    ///
    /// # Arguments
    ///
    /// - `transform`: Validated transform value; see the [`Transform2D`] constructors.
    #[must_use]
    pub fn with_transform(mut self, transform: Transform2D) -> Self {
        self.requested = Some(transform);
        self
    }

    /// Returns the borrowed drawable.
    #[must_use]
    pub fn drawable(&self) -> &'g dyn Drawable2D {
        self.drawable
    }

    /// Returns the explicit transform override requested for this draw, if any.
    ///
    /// `Some(Transform2D::IDENTITY)` means an explicit identity override was requested and is
    /// distinguishable from `None`.
    #[must_use]
    pub fn requested_transform(&self) -> Option<Transform2D> {
        self.requested
    }

    /// Returns the effective transform of this draw: the override if requested, otherwise the
    /// drawable's stored transform (identity by default).
    #[must_use]
    pub fn effective_transform(&self) -> Transform2D {
        self.requested
            .unwrap_or_else(|| self.drawable.transform_2d())
    }

    /// Resolves the effective transform and captures the draw item by value.
    pub(crate) fn into_item(self) -> RenderItem2D {
        let mut item = self.drawable.render_item_2d();
        item.transform = self.effective_transform();
        item
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

    use super::*;
    use crate::d2::Vector2f;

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

    struct Plain;

    impl Drawable2D for Plain {
        fn render_item_2d(&self) -> RenderItem2D {
            unreachable!("stub uses the default identity transform")
        }
    }

    fn translation(x: f32) -> Transform2D {
        Transform2D::from_translation(Vector2f { x, y: 0.0 }).unwrap()
    }

    #[test]
    fn without_override_effective_transform_is_the_stored_one() {
        let stub = Stub {
            stored: translation(10.0),
        };
        let draw = Draw2D::new(&stub);
        assert_eq!(draw.requested_transform(), None);
        assert_eq!(draw.effective_transform(), translation(10.0));
    }

    #[test]
    fn drawable_without_stored_transform_uses_identity() {
        let plain = Plain;
        let draw = Draw2D::new(&plain);
        assert!(draw.effective_transform().is_identity());
    }

    #[test]
    fn override_replaces_stored_including_explicit_identity() {
        let stub = Stub {
            stored: translation(10.0),
        };
        let replaced = Draw2D::new(&stub).with_transform(translation(40.0));
        assert_eq!(replaced.requested_transform(), Some(translation(40.0)));
        assert_eq!(replaced.effective_transform(), translation(40.0));

        let identity_override = Draw2D::new(&stub).with_transform(Transform2D::IDENTITY);
        assert_eq!(
            identity_override.requested_transform(),
            Some(Transform2D::IDENTITY)
        );
        assert!(identity_override.effective_transform().is_identity());
    }

    #[test]
    fn explicit_composition_differs_from_replacement() {
        let stub = Stub {
            stored: translation(10.0),
        };
        let override_t = translation(40.0);
        // Replacement maps the origin to (40, 0).
        let replaced = Draw2D::new(&stub).with_transform(override_t);
        assert_eq!(
            replaced
                .effective_transform()
                .map_point(Vector2f { x: 0.0, y: 0.0 })
                .unwrap(),
            Vector2f { x: 40.0, y: 0.0 }
        );
        // Composition maps it to (50, 0).
        let composed = stub.transform_2d().then(override_t).unwrap();
        assert_eq!(
            composed.map_point(Vector2f { x: 0.0, y: 0.0 }).unwrap(),
            Vector2f { x: 50.0, y: 0.0 }
        );
    }
}
