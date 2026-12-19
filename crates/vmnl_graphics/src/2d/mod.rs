// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! 2D graphics resources and public types.

mod draw;
mod render_item;
mod shape;
mod transform;
mod vector;
mod vertex;

pub(crate) use draw::resolve_drawable_item;
pub use draw::Draw2D;
pub use render_item::{Drawable2D, RenderItem2D};
pub use shape::{
    Anchor, CornerRadii, IndexedShapeBuilder, LineBuilder, LineCap, LineJoin, PolygonBuilder,
    PolylineBuilder, RectBuilder, Shape, TexturedShape, TexturedShapeBuilder, TexturedVertex2D,
    TriangleBuilder,
};
pub use transform::Transform2D;
pub use vector::Vector2f;
pub use vertex::Vertex2D;

pub(crate) use render_item::Draw2DKind;
pub(crate) use shape::{GpuTexturedVertex2D, TexturedDraw};
pub(crate) use vertex::GpuVertex2D;
