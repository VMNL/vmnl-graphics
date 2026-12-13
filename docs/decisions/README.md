# Architecture decisions

These records explain one graphics architecture choice per file, following the structure of
`vmnl-net/docs/decisions`: context, alternatives, choice, reason and accepted consequences.

The initial records were documented retrospectively on December 13, 2026 from the current
architecture, manifests, implementation and tests. That date is the documentation date, not
an invented original decision date. Alternatives describe design tradeoffs; no historical
evaluation or benchmark is claimed without a recorded source. Accepted direction and current
implementation limits are distinguished in each record.

| Record | Decision |
| --- | --- |
| [0001](0001-independent-rust-crate.md) | An independent public Rust graphics crate |
| [0002](0002-vulkan-backend.md) | Vulkan through Vulkano, with a bounded native escape path |
| [0003](0003-bundled-glfw.md) | Compile the audited bundled GLFW implementation |
| [0004](0004-progressive-control.md) | Progressive configuration and explicit client control |
| [0005](0005-shared-glfw-runtime.md) | Share the GLFW lifecycle across its owners |
| [0006](0006-test-isolation.md) | Separate headless, platform and GPU tests |
| [0007](0007-geometry-preflight.md) | Validate final indexed geometry before GPU allocation |
| [0008](0008-surface-color-pair.md) | Select surface format and presentation color space together |
| [0009](0009-texture-lifecycle.md) | Separate texture preparation, upload and resource lifetime |
| [0010](0010-time-primitives.md) | Separate elapsed clocks from caller-advanced timers |
| [0011](0011-manual-releases.md) | Publish releases manually in dependency order |

For a new record, use the next number and the same fields. Record an actual decision date when
known; otherwise state the evidence and retrospective scope. Keep detailed contracts in
[Architecture](../architecture.md) and Rustdoc, procedures in their canonical guides, and
external material in [References](../references.md). Do not add a fictitious research log.
