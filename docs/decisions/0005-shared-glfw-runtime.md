# 0005 Shared GLFW lifecycle

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted and implemented.

**Context and problem**

Contexts, windows, input handles and native cursors depend on GLFW's process-wide initialization.
An input-only client should not need to create a Vulkan instance or window.

**Options considered**

1. Initialize and terminate GLFW independently for each public owner.
2. Keep an application-visible global singleton alive indefinitely.
3. Share a private runtime whose lifetime follows its active owners.

**Option chosen**

Option 3. `InputRuntime` and `Context` acquire the same GLFW runtime. The first active owner
resolves initialization settings. The final context, runtime handle, window or native cursor
owner dropping permits termination. Runtime handles are bound to GLFW's platform thread.

**Reason**

One owner cannot terminate GLFW while another still needs it. Standalone input remains possible
without coupling its lifecycle to GPU initialization.

**Consequences accepted**

- Input-only initialization still needs a usable GLFW backend; it is not universally headless.
- Explicit incompatible initialization settings cannot silently replace active settings.
- A private mutex reserves process-wide lifecycle transitions; it does not lock ordinary GLFW
  calls, callbacks or GPU state. A thread-local weak registry shares an `Rc` owner.
- This choice does not make window operations thread-safe or authorize arbitrary-thread access.

**Evidence**

[`glfw_runtime.rs`](../../crates/vmnl_graphics/src/glfw_runtime.rs),
[architecture lifecycle contract](../architecture.md#stable-contract-requirements) and
[GLFW sources](../references.md#glfw-34).
