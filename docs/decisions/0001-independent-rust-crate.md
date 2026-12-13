# 0001 Independent Rust graphics crate

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted; current Rust dependency boundary implemented.

**Context and problem**

Graphics must be usable directly in an engine or application without taking ownership of audio
or networking. Procedural derives must also work for an external consumer.

**Options considered**

1. One aggregate VMNL facade with graphics, audio and network features.
2. An independent public graphics crate with internal macro support.

**Option chosen**

Option 2. Applications depend on and import `vmnl_graphics`. `vmnl_macros` supplies internal
derives re-exported through `raw`; expansions also support a renamed graphics dependency.

**Reason**

The dependency boundary matches domain ownership. A graphics client need not coordinate other
VMNL domains or add implementation dependencies just to use derives.

**Consequences accepted**

- Rendering, windowing, input and GPU resources belong to this repository.
- The macros package is a separate distribution dependency, pinned to the matching version.
- C ABI and C++ wrappers remain release milestones, not an already available interface.

**Evidence**

[Architecture](../architecture.md#domain-scope), [graphics manifest](../../crates/vmnl_graphics/Cargo.toml),
[macro manifest](../../crates/vmnl_macros/Cargo.toml) and the external/renamed consumer checks in
[`check_graphics_consumer.py`](../../tools/check_graphics_consumer.py).
