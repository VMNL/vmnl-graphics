# 0004 Progressive and explicit client control

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted architecture target; current gaps are tracked in Architecture.

**Context and problem**

Simple graphics applications need useful defaults. More specialized clients need to customize
policies without replacing their entire rendering model or losing control of the application loop.

**Options considered**

1. Fixed high-level policies and a library-owned loop.
2. Only a low-level explicit API.
3. Defaults, partial/full configuration and a lower-level VMNL `raw` API in one control model.

**Option chosen**

Option 3. Every observable default must be documented, inspectable and replaceable. An exact
request must be honored or rejected with a structured error. Fallback is an explicitly selected
policy. The application can drive subsystems directly, without a hidden VMNL worker runtime.

**Reason**

Clients can start with defaults and make deliberate changes to output, cost, lifetime and
synchronization as their needs grow.

**Consequences accepted**

- Builders and inspection APIs must distinguish requested settings from resolved settings.
- Silent policy substitutions are contract violations, even when they make an operation succeed.
- Automatic GPU identity, queue and allocator selection still need explicit configuration;
  backend-coupled raw traits still need isolation before entering the stable baseline.
- Determinism is limited to decisions and inputs VMNL controls; platform ordering is separate.

**Evidence**

[Explicit client control](../architecture.md#explicit-client-control),
[current boundaries](../architecture.md#current-implementation-boundaries) and
[context configuration](../../crates/vmnl_graphics/src/vmnl_instance/config.rs).
