# 0009 Texture preparation, upload and lifetime

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: implemented on the current branch; textures belong to the 0.2.0 milestone.

**Context and problem**

Pixel validation/conversion, GPU upload, sampling and final resource retirement have different
costs and lifetimes. A texture may be shared across frames and windows before upload completion.

**Options considered**

1. Hide conversion, upload and completion behind a single implicit operation.
2. Expose preparation, upload completion, views, samplers and retirement as distinct concepts.

**Option chosen**

Option 2. Public pixel/preparation types describe source data; GPU textures, views and samplers
have explicit builders. `UploadTicket` exposes completion observation. Context-owned retirement
state preserves resources that must outlive their final public handle until upload completion.

**Reason**

CPU preparation and GPU work can be reasoned about separately, and resource lifetime does not
depend on the caller guessing when a submission has finished.

**Consequences accepted**

- Texture use is constrained by its originating context, usage, view and sampler compatibility.
- Retirement policies can incur waits or deferred collection; their costs must be public.
- Deterministic validation tests and GPU readback/lifetime tests prove different contracts.
  Existing tests do not establish every driver/device-loss failure path.

**Evidence**

[Texture public exports](../../crates/vmnl_graphics/src/texture/mod.rs),
[GPU ownership implementation](../../crates/vmnl_graphics/src/texture/gpu.rs),
[texture tests](../../tests/gpu/tests/texture.rs) and
[test scope](../testing.md#gpu-tests).
