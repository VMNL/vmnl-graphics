# 0003 Bundled GLFW implementation

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted and configured in the workspace manifest.

**Context and problem**

Native window/input behavior depends on GLFW and its selected platform backend. An arbitrary
system GLFW library would make the audited implementation differ between development machines.

**Options considered**

1. Discover and link the system's GLFW implementation.
2. Compile the bundled GLFW C sources selected by the pinned Rust dependency.

**Option chosen**

Option 2. Pin Rust `glfw` to `0.63.0`, disable default features and enable `src-build`, Vulkan,
raw-window-handle 0.6, X11 and Wayland support. The bundled C implementation is GLFW 3.4.0.

**Reason**

The implementation under test is controlled by the dependency graph. Installing a different
system GLFW does not silently replace the audited C source.

**Consequences accepted**

- CMake, native compilers and Linux X11/Wayland development headers remain prerequisites.
- A pinned source does not remove backend differences; native qualification remains scoped to
  the tested environment and dependency revision.
- Changes to GLFW calls require the portability inventory and backend contract checks.

**Evidence**

[Workspace dependency](../../Cargo.toml), [build prerequisites](../build.md#glfw-platform-prerequisites)
and [GLFW portability protocol](../api/maintenance/glfw_portability_protocol.md).
