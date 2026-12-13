# 0002 Vulkan backend

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted direction; backend independence of raw traits remains incomplete.

**Context and problem**

The library needs explicit GPU resources, pipelines and synchronization while keeping its
stable public contract independent of implementation types.

**Options considered**

1. A multiple-backend rendering abstraction.
2. Vulkan with every operation implemented directly through native bindings.
3. Vulkan through Vulkano, with private native calls for contracts Vulkano cannot satisfy.

**Option chosen**

Option 3. The manifest aliases `vmnl_vulkano` as `vulkano` and also includes `ash`. Use Vulkano
when its APIs satisfy the contract; native interoperability stays private and follows the
repository's ownership and synchronization rules.

**Reason**

This retains Vulkan's explicit model and reuses Rust resource abstractions while leaving a
bounded path for backend gaps. Supporting other rendering backends is outside the project scope.

**Consequences accepted**

- Builds and native runs require the documented Vulkan/shader toolchain and runtime environment.
- The maintained Vulkano package carries the backports recorded in deployment documentation.
- Backend-coupled raw traits are explicitly unstable; the stable isolation target is not yet
  fully implemented. No comparative performance claim follows from the backend choice.

**Evidence**

[Architecture](../architecture.md#stable-contract-requirements),
[manifest](../../crates/vmnl_graphics/Cargo.toml),
[backend resources](../../crates/vmnl_graphics/src/vmnl_instance/mod.rs),
[deployment dependency record](../deployment.md#publication-status-and-prerequisites) and
[technical sources](../references.md#vulkan-synchronization-and-presentation).
