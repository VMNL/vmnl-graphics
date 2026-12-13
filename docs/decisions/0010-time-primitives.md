# 0010 Independent clocks and caller-advanced timers

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted for 0.2.0 and implemented on the current branch.

**Context and problem**

Applications need both measured elapsed time and timers driven by a chosen simulation delta.
Those operations should not initialize GLFW/Vulkan or implicitly advance rendering and input.

**Options considered**

1. A global backend clock that also drives timers automatically.
2. Owned elapsed-time clocks and separate timers advanced explicitly by the caller.

**Option chosen**

Option 2. `Clock` measures active elapsed time using `std::time::Instant`; `Timer` accumulates
caller-provided durations with integer arithmetic for one-shot/repeating behavior. `Duration`
is re-exported unchanged from the standard library.

**Reason**

Each client controls pause/resume and time progression. Supplied delta sequences permit
deterministic timer tests without sleep or a display.

**Consequences accepted**

- Polling events and rendering do not advance timers; applications supply their own deltas.
- Elapsed clock observations retain the platform limits of `Instant`; deterministic timer
  arithmetic does not make the operating-system clock deterministic.
- Time values do not require a graphics context and remain independent between instances.

**Evidence**

[`time` module](../../crates/vmnl_graphics/src/time/mod.rs),
[architecture maturity](../architecture.md#public-api-maturity) and
[standard-library references](../references.md#elapsed-time-and-duration).
