# 2D API

The 2D path in `0.1.0` is operational. Builders validate CPU geometry, allocate GPU buffers from a `Context`, and produce `Shape` values submitted with `FrameRenderer::draw2d`.

| Item | Role |
|---|---|
| [`Drawable2D`](drawable_2d.md) | Backend conversion contract |
| [`RenderItem2D`](render_item_2d.md) | Opaque backend draw descriptor |
| [`Draw2D`](draw2d.md) | Per-draw item with optional transform override |
| [`Transform2D`](transform2d.md) | Copyable validated 2D affine transform |
| [`Vector2f`](vector_2f.md) | 2D scalar pair |
| [`Vertex2D`](vertex_2d.md) | Public position/color vertex |
| [Indexed textured shapes](textured_shape.md) | Managed texture color and alpha on indexed geometry |
| [Shapes](shapes/README.md) | GPU-backed shape and builders |
