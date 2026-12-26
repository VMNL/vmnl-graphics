# Benchmark protocol

For a fresh checkout, start with [the Linux build and run procedure](../docs/benchmark/running.md).
It builds the four client executables before running a review campaign.

Campaign records follow [`VMNL Benchmark Report v1`](../docs/benchmark/standard.md). Its report
format version is separate from each scenario version (such as `rect-grid-v1`) and the versions of
the software being measured. The current runner's `schema_version` is a data-schema version, not
the report-format version.

This protocol tracks [issue #125](https://github.com/VMNL/vmnl-graphics/issues/125). Version 1
targets Linux x86-64 and compares VMNL Graphics 0.1.0, raylib 6.2, SFML 3.1.0 and SDL 3.4.20.
raylib and SFML use OpenGL; SDL must report its Vulkan renderer. Source revisions, commands,
toolchains, resolved dependencies, renderer and environment are recorded in every run manifest.
Pin source by immutable commit SHA. Build the VMNL client against an isolated checkout of tag
`0.1.0`, never the current workspace revision, with the original release profile, manifests and
lockfile intact. The expected client package is `raw_d2_composition`; place any benchmark binary
under its `src/bin/` so the tag's manifests remain unchanged.

## Feasibility gate

Before collecting performance samples, demonstrate how the pinned VMNL build can identify its
physical GPU, actual presentation mode and window backend, detect invalidated frames, provide a
raw image for pixel verification, and expose live Vulkan timestamps without adding a wait to each
frame. Record the proof and instrumentation overhead. Do not patch the measured library and call
the result an unmodified 0.1.0 baseline. A RenderDoc replay is a separate measurement and is not
a replacement for live Vulkan timestamps.

## `rect-grid-v1`

The framebuffer is 1280 by 720 pixels with opaque black clear. Rectangles are opaque white 8 by 8
pixel squares. Pixel origin is the top-left; the first square occupies the half-open rectangle
`[16,24) × [16,24)`. For rectangle index `i`, `column = i % 64`, `row = i // 64`, and top-left is
`(16 + 10*column, 16 + 10*row)`. Workloads use N = 0, 1, 256, 4096. Thus no squares overlap and
the expected white mask has exactly `64*N` pixels. Verify the full image, including positions,
colors and black background, outside the timed interval.

Each API has two paths: ordinary per-object API calls and an explicitly prepared triangle lot.
The triangle lot uses two triangles per square, positions in pixel coordinates, no MSAA, depth,
blending or textures. N=0 performs only clear and presentation. Do not call a batch API once per
rectangle merely to defeat native batching. Report application calls, logical passes and GPU draw
calls as separate quantities. Document each library's uploads, staging, buffer residency and
native batching; these costs are not assumed equal.

The client implementations should use these candidate routes and report any deviation:

| Library | Per-object path | Prepared triangle path |
| --- | --- | --- |
| VMNL | `Shape::rect` objects in one 2D pass | One `raw::Geometry`, explicit pipeline, one raw pass |
| raylib | `DrawRectangle` | Prepared `rlgl` vertex/index data; document implicit white texture behavior |
| SFML | `RectangleShape` | Prepared triangle vertices; declare CPU-array or `VertexBuffer` route |
| SDL3 | `SDL_RenderFillRect` | `SDL_RenderGeometry` with null texture |

`RenderMode::Batched` in VMNL 0.1.0 currently follows the per-object implementation; it is not
the prepared geometry path.

The Linux clients are `clients/vmnl_bench.rs`, `clients/raylib_62.cpp`,
`clients/sfml_310.cpp`, and `clients/sdl_3420.cpp`. The external comparison client sources are
pinned to raylib `02566453880e06bec97f5b8160fa6fe1e98397ca`, SFML
`8835b6b955c96fa1ad1278a8dae6f05c4143effc`, and SDL
`f00dc919ca35b9756316e86c4777392de442f9b2`. The raylib batch prepares six CPU vertices per
rectangle, then feeds them to rlgl's per-frame dynamic batch; rlgl's default one-pixel white
texture remains bound through its default shader. Its two triangles use the same front-face winding
as raylib's rectangle implementation. SFML uses a CPU-resident `VertexArray` uploaded
by `draw()` each frame. SDL prepares CPU `SDL_Vertex` values and calls `SDL_RenderGeometry` with a
null texture; SDL owns backend uploads. These routes do not imply equal GPU residency or draw-call
behavior. The number of API calls and GPU draws still require separate capture evidence.

All three comparison clients request synchronized presentation. SDL queries the effective
interval and rejects a run unless it reads as 1. raylib and SFML have no portable query in these
clients, so their effective interval is recorded as unverified. raylib reports the active GL
vendor and renderer; SFML does likewise; SDL obtains the physical Vulkan device name and
vendor/device IDs from the renderer's Vulkan properties. Archive those values alongside system
GPU and driver evidence.

The three comparison clients accept `--capture FILE`. They render one extra frame after collecting
samples, read it back outside the timed loop, and save binary P6 PPM as tightly packed RGB8 with a
top-left origin. Their capture paths are testable with `benchmarks/analysis.py verify-image N FILE`.
Set `verify_images` to `true` in a runner matrix and pass `--capture {attempt_dir}/image.ppm` to
each client to make the runner compare every saved pixel against `rect-grid-v1`. VMNL 0.1.0 still
has no readback route in the baseline client; that proof remains an explicit qualification blocker.

The host loop is sampled as `samples_ns`. `api_timing_ns` records the separately exposed
`events`, `begin`, `clear`, `draw` and `terminal` boundaries in matching arrays; `api_scope`
describes exactly which API each boundary includes. A zero entry means the library has no separate
call at that boundary, not a fabricated internal estimate. The terminal scope for VMNL is
`FrameRenderer::submit()`, which combines command submission and presentation. raylib's
`EndDrawing()` also combines batch flushing, swap, pacing and internal event polling.

Build the three pinned native clients and their Release dependencies locally with
`python3 benchmarks/build_linux_clients.py --parallel 4`. It downloads immutable source revisions
and places source trees, build directories, installed libraries and executables under `target/`;
it does not install host packages. The same command runs in hosted CI to verify client builds.

## `raw-d2-uniform-v1`

VMNL only: render 256 shapes and a separate raw triangle, changing one `FrameUniform` every frame.
Use two specified uniform values and verify each against an independently defined expected image.
Record context/window startup, pipeline and resource creation separately from frame timings.

## Window and presentation controls

Use a visible desktop session. For each comparison, every client must use the same physical GPU
and window backend. Record the compositor and distinguish X11 from Xwayland inside a Wayland
session. The pinned SFML Linux backend uses X11, so a shared X11 backend is the preferred matched
configuration. Record logical window size and actual framebuffer size. Verify focus and treat any
focus loss, resize, out-of-date/suboptimal swapchain event, timeout or renderer/GPU mismatch as an
invalid launch with a retained reason.

Use strict FIFO for VMNL and swap interval 1 for OpenGL/SDL, verifying resolved settings. Do not
compare unsynchronized presentation unless every client supports and reports it. Record requested
and observed values independently. The present call can include vsync blocking; do not label host
loop throughput as display FPS.

## Sampling

Each case has five fresh process launches, with clients rotated between repetitions. Warm-up ends
only after both 120 frames and 3 seconds have elapsed. Then collect 600 iterations using monotonic
clocks. Keep samples in memory and write them after the timed loop. Measure the complete host loop
and actual host call boundaries; do not invent internal timings hidden by calls such as VMNL
`submit()` or raylib `EndDrawing()`.

Report p50, p95, p99 per launch and the range of launch medians. Define the percentile convention
in the machine-readable protocol version. Preserve failed launch records and reasons. Image
readback, capture and profiler runs are separate from reference CPU timing.

## GPU profiling

Profile only empty and 4096-rectangle scenes on both draw paths in separate runs. Use live Vulkan
timestamps for VMNL, OpenGL timer queries for raylib/SFML and RenderDoc captures for SDL/Vulkan.
Record draw calls, transfers and the exact profiler scope. Raylib's GPU scope includes flushing
its pending batch before swap. Vulkan measurements check timestamp support and valid bits on the
actual queue, convert using `timestampPeriod`, account for counter wrap, and poll retired results
without adding waits to the measured loop. RenderDoc replay timings stay labeled separately.

## Run data and comparisons

Every configuration archive contains `manifest.json`, `frames.csv`, `summary.json`, image proof,
profiling evidence, exact commands, client sources/revisions, a standalone offline `report.html`
and a checksum file. All structured outputs carry explicit schema versions. Reports regenerate
from archived inputs without a network connection.

Comparison rejects mismatched protocol, GPU identity, renderer/backend, presentation, resolution,
or instrumentation and explains each mismatch. For future VMNL versions alternate baseline and
candidate on matched settings. Flag a delta over 5% only when launch-median ranges do not overlap;
this is diagnostic, not a release gate.

Hosted CI builds clients and tests geometry, image masks, statistics, schemas, failure handling,
comparison rejection, launch rotation and offline reports. CI has no performance threshold and
does not count as hardware qualification. Windows/macOS measurements are tracked separately and
do not block this Linux issue.
The deterministic geometry, image, statistics and offline report commands are in `analysis.py`.
`runner.py` consumes a JSON run matrix, rotates client order between five fresh launches, enforces
the 600-sample and warm-up contract, retains stdout/stderr and failure records, validates the
reported client fields and API timing arrays, writes per-case `frames.csv` and `summary.json`, and
generates the offline report. With `verify_images`, it also checks every PPM pixel against the
independent workload oracle. Client-reported GPU, backend and presentation values still need system
or API evidence; the runner cannot establish those facts by itself. Use `analysis.py compare` to
reject manifest mismatches and `analysis.py delta` for the future >5% non-overlapping-range signal.
For visible X11/Xwayland runs, a client's optional `focus_window_title` makes the runner locate the
new window by both title and process ID and request activation through the window manager's EWMH
interface before measurement. The client still checks and rejects lost focus during warm-up and
sampling; the activation request and its result are retained in the attempt record.

The visible Intel/Xwayland `N=1/object` five-launch probe matrix is in
[`config/linux-intel-xwayland-n1-object.json`](config/linux-intel-xwayland-n1-object.json). It is
an example for this host, not a portable display configuration.

Package a runner output directory locally with `python3 benchmarks/archive.py RUN_DIRECTORY
--output ARCHIVE.zip`. The ZIP contains raw run output, manifest, report, image proofs, benchmark
client sources, protocol/tool schemas, its replay matrix, and a `.sha256` sidecar. This command
does not upload or publish the archive.

If a case has an invalid launch, retain it and run a focused replacement matrix. Once the replacement
matrix contains five valid launches and is compatible with the original configuration,
`python3 benchmarks/merge_recovery.py PRIMARY_RUN RECOVERY_RUN` selects the replacement client's
five-launch statistics, merges its frame rows, retains both attempt sets, and regenerates the report.
The original case summary and CSV remain alongside the selected merged outputs.

Example runner matrix shape:

```json
{
  "schema_version": 1,
  "protocol": "rect-grid-v1",
  "launches_per_case": 5,
  "timeout_seconds": 900,
  "cwd": ".",
  "environment_remove": ["WAYLAND_DISPLAY"],
  "environment": {"GLFW_PLATFORM": "x11"},
  "clients": [{"id": "vmnl-0.1.0", "command": ["/path/to/vmnl_bench", "--n", "{n}", "--path", "{path}"]}],
  "cases": [{"n": 1, "path": "object"}]
}
```

Run it with `python3 benchmarks/runner.py matrix.json --output run-directory`. Each configured
client must print one versioned JSON result to stdout after measuring and return nonzero on a failed
launch. The runner keeps failed attempts and exits nonzero if any attempt fails or any client case
is incomplete. It does not declare hardware qualification.
