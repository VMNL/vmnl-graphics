# 0008 Surface format and presentation color space as one selection

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted and implemented.

**Context and problem**

Rendering attachment format and presentation color space are related surface capabilities.
Choosing them independently or silently replacing an exact pair can change the displayed result.

**Options considered**

1. Select a backend default and hide the resolved values.
2. Treat attachment format and presentation space as unrelated requests.
3. Select and inspect a supported pair through an explicit policy.

**Option chosen**

Option 3. `WindowBuilder::surface_color` requests the pair. The window exposes requested and
resolved settings and preserves the chosen pair across swapchain recreation. An unavailable
exact pair is an error rather than permission to substitute another.

**Reason**

The caller can reason about color output and distinguish an automatic selection from an
exact requirement.

**Consequences accepted**

- Resize/recreation must revalidate the pair and handle unavailable or zero-size surfaces.
- Surface availability and driver behavior need GPU/display tests, beyond headless policy tests.
- Managed textured rendering has target restrictions; incompatible managed color targets return
  a structured error while supported color-only/raw workflows retain their own contracts.

**Evidence**

[Architecture](../architecture.md#current-implementation-boundaries),
[surface color policy](../../crates/vmnl_graphics/src/window/surface_color.rs),
[swapchain code and tests](../../crates/vmnl_graphics/src/window/inner/swapchain.rs) and
[mixed-draw GPU tests](../../tests/gpu/tests/raw_pipeline.rs).
