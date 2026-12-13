# 0006 Test layers and native process isolation

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted and implemented by the test layout and runners.

**Context and problem**

Public value validation should run without a display. GLFW behavior and Vulkan rendering have
different prerequisites, and native initialization can leave process-global state between cases.

**Options considered**

1. Run all checks in one display/GPU-dependent suite and process.
2. Split suites by contract and environment, isolating native scenarios in fresh processes.

**Option chosen**

Option 2. Unit tests cover private logic, API tests headless client behavior, smoke tests startup,
platform tests GLFW without Vulkan, and GPU tests Vulkan/display behavior. Native platform probes
use `ClientApi::NoApi`. The general GPU runner executes eligible ignored cases sequentially in
fresh processes, with bounded execution and explicit failure reporting.

**Reason**

Routine checks remain display-free and failures can be attributed to a layer. A mutex does not
reset GLFW/GTK/libdecor process-global initialization state between independent cases.

**Consequences accepted**

- `just test` combines unit/API/smoke suites; compiling GPU tests proves no rendered behavior.
- Dedicated native input, virtual joystick and physical-controller scenarios have separate
  launchers and prerequisites; the general GPU runner excludes them.
- Hosted CI qualifies selected platform and software-Vulkan joystick scenarios, not the general
  hardware rendering matrix. Missing runtime prerequisites cannot count as a passed native test.

**Evidence**

[Testing](../testing.md), [GPU runner](../../tools/gpu_test.py),
[test layout](../../tests/README.md) and [CI](../../.github/workflows/ci.yml).
