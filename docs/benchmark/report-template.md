# <Platform> <VMNL version> benchmark

Report format: `VMNL Benchmark Report v1`\
Scenario: `<scenario-id>`\
Measured software: `<name and version>`

## Status and question

- **Coverage:** `<complete | partial | not-run>` — `<executed cases and valid/expected launches>`
- **Qualification:** `<qualified | blocked | not-assessed>` — `<gates passed or missing>`
- **Comparability:** `<comparable | limited | not-comparable>` — `<scope and reasons>`
- **Question:** `<specific question this campaign answers>`
- **Scope:** `<platforms, libraries, workloads, paths, and metrics included>`
- **Run time:** `<start time in UTC from the manifest; include recovery run times when applicable>`

## Environment

| Field | Value |
| --- | --- |
| OS / kernel / architecture | `<value or unavailable>` |
| CPU / memory / power state | `<value or unavailable>` |
| Physical GPU / driver | `<identity and evidence, or unavailable>` |
| Display / compositor / backend | `<value or unavailable>` |
| Tools / versions | `<value or unavailable>` |

## Versions and builds

| Software | Version | Immutable revision | Build mode, flags, toolchain |
| --- | --- | --- | --- |
| `<library>` | `<version>` | `<SHA or not applicable>` | `<details>` |

List dependency revisions and exact build commands. Mark unknown values `unavailable`.

## Protocol and render paths

- **Scenario:** `<id and version>`
- **Framebuffer and parameters:** `<dimensions and graphics settings>`
- **Path definitions:** `<API calls, passes, upload/residency and batching per client>`
- **Presentation:** `<requested and observed settings; explain unknowns>`
- **Timing boundaries / clock:** `<named boundaries, clock, unit, instrumentation>`
- **Sampling:** `<warm-up, launches, samples, client order, percentile rule>`
- **Capture/profile separation:** `<when/how separate runs were made>`

## Results and spread

Name each metric's boundary. Use `not measured` for unavailable metrics.

| Scenario / path | Library / version | Valid / expected launches | CPU loop p50 (ms) | CPU loop p95 (ms) | CPU loop p99 (ms) | Launch median range (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `<case>` | `<library>` | `<n/n>` | `<value>` | `<value>` | `<value>` | `<min–max>` |

List invalid attempts and whether replacement data was selected. Link or point to per-launch
statistics and raw data.

## Render verification and evidence

- **Expected output and check:** `<oracle, dimensions, pixels or other invariant>`
- **Image evidence:** `<artifact and result, or not measured>`
- **Profiling evidence:** `<scope and artifact, or not measured>`
- **Human visual review:** `<operator-reported observation, or not reported>`
- **Missing required evidence:** `<list>`

## Interpretation and limits

State observations supported by the data, limits on comparison, and conclusions this campaign
does and does not support.

## Reproduction and artifacts

```sh
<exact commands to reproduce the build, run, analysis, and archive>
```

| Artifact | Location / URL | Contents or checksum |
| --- | --- | --- |
| Run manifest and raw data | `<path or URL>` | `<details>` |
| Offline report | `<path or URL>` | `<details>` |
| Archive | `<local path or verified permanent URL>` | `SHA-256: <digest>` |
