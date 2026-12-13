# 0007 Indexed geometry preflight before GPU allocation

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted and implemented for the high-level 2D indexed path.

**Context and problem**

2D shapes generate vertex/index data from public parameters. Invalid topology, indices or
non-finite positions should fail predictably before allocating or uploading GPU buffers.

**Options considered**

1. Let buffer creation or backend validation discover invalid geometry.
2. Duplicate all checks in each shape builder.
3. Keep shape-specific validation local and share a final indexed-geometry preflight.

**Option chosen**

Option 3. Validate parameters, generate final geometry, then use
`IndexedShapeBuilder::indexed_shape_with_kind`. Shared preflight checks triangle structure,
index bounds and draw counts before finite final positions, including unused vertices.
Only then does the path convert vertices and create buffers.

**Reason**

Validation order and error behavior stay consistent across high-level shapes, and invalid
CPU data can be tested without a GPU.

**Consequences accepted**

- Shape-specific relations stay local; primitive triangles reject zero area, while explicit
  indexed geometry can contain degenerate triangles.
- The topology-independent raw path retains its own validator.
- Shared tests cover generic truth tables; shape tests cover composition and local invariants.

**Evidence**

[Shape procedure](../INSTRUCTIONS.md#adding-a-2d-shape) and
[`indexed.rs`](../../crates/vmnl_graphics/src/2d/shape/indexed.rs), including its headless tests.
