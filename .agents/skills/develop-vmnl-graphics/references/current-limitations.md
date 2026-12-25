# Current Graphics Limitations

Treat these as implementation snapshots, not permanent contracts. Verify the referenced code before relying on them and remove or update an entry when the repository resolves it.

## Device and Queue Selection

`Context::new()` ranks compatible physical devices and selects the first graphics queue. Equal-rank devices follow backend enumeration order. `DeviceConfig` can instead request an exact GPU (`GpuSelection::Exact`) and graphics queue family (`QueueFamilySelection::Exact`), revalidated at build time with structured errors and no fallback.

Consequences:

- automatic selection remains the default and is not strictly deterministic across backends or machines when ranks tie;
- new APIs must not describe the automatic path as fully deterministic;
- exact selection is deterministic by identity but still depends on the enumerated device set;
- allocator selection remains automatic;
- preserve the documented automatic default unless a task intentionally changes it.

## GLFW Initialization Lock

`GLFW_INIT_LOCK` is a legacy process-wide synchronization exception. If a task touches it:

- document the local invariant it protects;
- keep it private and limited to external initialization serialization;
- do not let it own GPU resources, cache visible behavior, or influence device selection;
- do not generalize it into application-visible global state.

## GPU Test Routing

`just test-gpu` runs ignored tests only in `vmnl-gpu-tests`. New Vulkan, surface, presentation, or
GPU/display tests under `tests/gpu` must stay ignored because this recipe selects them with
`--ignored`.

GLFW `NoApi` behavior without Vulkan belongs in `tests/platform` and is validated separately with
the applicable platform recipes.
