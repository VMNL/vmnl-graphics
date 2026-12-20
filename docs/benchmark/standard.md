# VMNL Benchmark Report v1

This document defines the report format for VMNL Graphics benchmark records. It standardizes
what a reader must be told; it does not qualify hardware or make unlike measurements comparable.
The format version, workload scenario version, and measured software versions are independent.

## Version the record

Every report identifies all three version axes:

| Axis | Example | Change it when |
| --- | --- | --- |
| Report format | `VMNL Benchmark Report v1` | Required sections, field meanings, status rules, or evidence interpretation change incompatibly. Clarifying wording or adding an optional field does not require a new major format version. |
| Scenario | `rect-grid-v1` | Workload geometry, expected output, measured paths, synchronization rules, sampling procedure, or other scenario contract changes in a way that affects results. |
| Measured software | `VMNL Graphics 0.1.0` | The software under test changes according to its own release/version identity. Comparison libraries are versioned independently too. |

A report keeps the versions and source revisions that were used when it was run. A later format
revision does not silently rewrite historical measurements. If a historical report is migrated,
retain the original artifact and identify the migration and any fields that were unavailable.
JSON `schema_version` values describe their individual data schemas; they are not the report-format
version unless a schema explicitly says so. The current runner and HTML report do not yet serialize
`VMNL Benchmark Report v1` as a machine-readable field.

## Report order and status

Use these sections, in this order:

1. **Status and question** — report-format version, campaign status, scope, and the question being tested.
2. **Environment** — operating system, kernel, CPU, memory, GPU identity, driver, display, compositor, power state, and relevant tools.
3. **Versions and builds** — measured software, immutable revisions, compiler/toolchain, build mode, flags, dependencies, and exact build commands.
4. **Protocol and render paths** — scenario version, scene, resolution, render paths, API calls, synchronization, warm-up, sampling, and instrumentation.
5. **Results and spread** — valid/expected launch counts, named measurements with units, per-launch spread, and invalid attempts.
6. **Render verification and evidence** — expected output, checks performed, image/profile evidence, and missing evidence.
7. **Interpretation and limits** — observations supported by the evidence, limits, and conclusions the data permits.
8. **Reproduction and artifacts** — exact run commands and the location and contents of archived inputs and outputs.

Field requirement levels:

- **Required:** the eight sections; the report, scenario, and measured-software versions; campaign
  start time in UTC; all three statuses; question and scope; declared cases and metrics; environment and build facts relevant
  to the run; exact metric boundaries and units; qualification/comparison limits; commands and
  artifact locations. If a required fact is unknown, write `unavailable` and explain its effect.
- **Conditional:** image proofs when the scenario declares visual output; profile records when the
  scenario requires profiling; human visual review when required by the scenario or when such a
  review is used as evidence; recovery details when attempts were replaced; and any platform field
  that applies only to a specific backend. State `not applicable` with a reason when the condition
  does not apply.
- **Optional:** supplementary plots, extra percentile summaries, screenshots beyond the required
  image proof, and explanatory diagrams. They cannot replace required raw evidence or fields.

Three statuses are reported separately. They answer different questions:

| Dimension | Allowed states | Criteria |
| --- | --- | --- |
| Coverage | `complete`, `partial`, `not-run` | `complete` means every declared case has its expected valid launches. `partial` means some cases ran but the declared matrix is incomplete. `not-run` means no measured case is available. List actual and expected cases and valid launch counts. |
| Qualification | `qualified`, `blocked`, `not-assessed` | `qualified` means every required gate for the stated report scope has evidence. `blocked` means a required gate is missing or failed; name each gate. `not-assessed` means no qualification decision was made. A complete matrix alone does not qualify a campaign. |
| Comparability | `comparable`, `limited`, `not-comparable` | `comparable` means the compared records match on scenario, hardware identity, resolution, renderer/backend, effective presentation, and instrumentation relevant to the named metric. `limited` means a stated subset or metric remains comparable and each limitation is named. `not-comparable` means a required comparison condition differs or is unknown. |

These values are report rules, not claims that the current runner calculates them. The current
manifest has one free-form `qualification` string and the HTML shows case results; neither
automatically establishes the three statuses above.

## Metrics and result table

The main table has one row per library, scenario, and render path. It includes the scenario/path,
library and version, valid/expected launch count, p50, p95, p99 with units, and minimum–maximum
launch medians. State which sample set is summarized. Do not combine incompatible launches into a
single percentile population.

Define every metric by its clock and boundary:

| Metric | Required meaning |
| --- | --- |
| CPU complete loop | Wall-clock host duration for the explicitly listed event, frame-start, clear, draw, and terminal/present calls. Say whether presentation can block inside the measured interval. |
| CPU preparation | Host time for preparing application render data, measured around named calls only. |
| CPU submission | Host time inside the named submission API call. Do not infer hidden driver or GPU work. |
| GPU | Device timestamp duration for named GPU commands, including the timestamp source, queue, valid-bit handling, conversion, and query collection behavior. |
| Presentation wait | Host time around a named presentation call, only when separately measured. Do not infer displayed frame rate from loop duration. |

For each timing, name the clock (`CLOCK_MONOTONIC` or the client's equivalent), the exact start and
end boundary, unit, and whether instrumentation is inside the interval. Mark unavailable metrics
`not measured`; do not estimate them or relabel a combined call as a narrower quantity.

Report application call count, logical pass count, and GPU draw-call count separately. A draw-call
count requires capture or equivalent evidence. Describe uploads, staging, data residency, and
native batching per implementation; the word “batch” does not imply equal work across APIs.

For `rect-grid-v1`, preserve its existing convention: each selected case has five launches of 600
samples. Aggregate percentiles use nearest rank over the 3,000 selected samples (`rank = ceil(p*n)`,
one-based); launch medians are calculated separately and their minimum and maximum are reported.
Invalid launches stay in the record but are excluded from selected statistics. State which
replacement launches were selected. Retain raw per-frame rows and enough per-launch data to
recalculate the reported values. These sample counts and rules belong to `rect-grid-v1`; new
scenarios define their own sampling contract.

For `rect-grid-v1`, warm-up ends only after both 120 frames and 3 seconds. Rotate client order,
preserve invalid attempts and reasons, and run capture/profiling separately from reference CPU
timing. These are scenario-specific requirements, not universal rules for every future workload.

## Conditions for comparison

A comparison names the exact cases and metric and checks:

- identical scenario version and expected image;
- the same identified physical GPU and compatible driver/environment;
- the same framebuffer size and graphics parameters;
- renderer, window backend, compositor path, and requested and observed presentation settings;
- compatible instrumentation and timer boundaries;
- each implementation's API calls, uploads, staging, residency, batching, and capture basis.

Unknown or unverified values are stated explicitly and reduce comparability. Do not treat two
measurements as matched because their requested settings are the same. For `rect-grid-v1`, a delta
over 5% with non-overlapping ranges of launch medians may trigger investigation. This is a
diagnostic signal, not a statistical proof or CI failure threshold.

## Evidence and artifacts

List evidence that exists and evidence that the scenario requires but is missing. Depending on the
scenario, the artifact set includes:

- manifest with environment, versions, requested and observed settings, instrumentation, and commands;
- raw frame data and per-launch statistics, selected-launch summary, and offline HTML report;
- exact client sources/revisions and build settings or a reproducible reference to them;
- image captures and machine-readable verification proofs;
- GPU profile evidence with its exact scope;
- invalid-attempt and recovery records;
- a replayable archive and SHA-256 checksum.

A local `target/` archive is a local artifact, not a permanent published archive. State a permanent
URL only after it exists and has been verified. The current archive tool makes a ZIP and checksum
locally; it does not upload or publish them.

The report and HTML are reader-facing summaries. Existing JSON schemas validate data shapes and
the runner validates a subset of client fields, sample counts, image pixels, launch handling, and
configuration. They do not currently enforce report-section order, status criteria, evidence
completeness, physical GPU identity, effective presentation on every API, human visual review, or
all comparisons described above. State those manually evidenced facts in the report; do not imply
the tools verified them.
