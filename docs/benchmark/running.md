# Run the Linux benchmark clients

Run these commands from the root of the benchmark branch. A fresh checkout requires both the
native comparison clients and the VMNL benchmark binary before starting the runner. The runner
launches existing executables. Its `build_command` configuration entries record provenance and
are not executed automatically.

## Prerequisites

Use a visible Linux x86-64 desktop with Vulkan and X11 or Xwayland. The clients require window
focus during warm-up and sampling. Check that `DISPLAY` points to the desktop and that the
intended physical GPU is available. Record the actual GPU, driver, backend and presentation
settings for the review machine before treating results as a qualified comparison.

Use the [build requirements](../build.md), Rust 1.95.0, a C++20 compiler, and CMake 3.28 or newer
(required by the pinned SFML revision). Check the toolchain with `rustup run 1.95.0 rustc --version`.
Install a missing toolchain explicitly before continuing. Downloads of the pinned native sources
require network access.

On Ubuntu 24.04, the CI job uses these system packages. Install missing prerequisites before the
build. Other distributions use their corresponding development packages.

```sh
sudo apt-get update
sudo apt-get install -y \
  libshaderc-dev pkg-config cmake git python3 ninja-build build-essential \
  libvulkan-dev vulkan-tools wayland-protocols \
  libwayland-dev libxkbcommon-dev xorg-dev \
  libfreetype6-dev libharfbuzz-dev libopengl-dev libudev-dev
```

## Build the comparison clients

```sh
python3 benchmarks/build_linux_clients.py --parallel 4
```

This produces these executables and records the build manifest under `target/benchmark-clients/`:

```text
target/benchmark-clients/raylib_62
target/benchmark-clients/sfml_310
target/benchmark-clients/sdl_3420
target/benchmark-clients/build-manifest.json
```

The script builds raylib, SFML and SDL from their pinned revisions. Building the repository's
`rectangle` example produces a different executable and does not prepare these clients.

## Build the VMNL 0.1.0 baseline

Create an isolated checkout at the exact measured revision and copy only the benchmark binary
source into its existing `raw_d2_composition` package. The subshell below stops on the first failed
command. If the worktree path already exists, inspect its revision and contents before reusing it.
The setup intentionally fails on an existing path to preserve existing work and measurements.

```sh
(
  set -eu
  benchmark_root=$(pwd -P)
  baseline_dir="$benchmark_root/target/issue-125-vmnl-0.1.0"
  git worktree add --detach "$baseline_dir" faf1cbae00e91051aec9335025902aff89ef4ba4
  mkdir -p "$baseline_dir/examples/raw/d2_composition/src/bin"
  cp benchmarks/clients/vmnl_bench.rs \
    "$baseline_dir/examples/raw/d2_composition/src/bin/vmnl_bench.rs"
  CARGO_TARGET_DIR="$baseline_dir/target" cargo +1.95.0 build \
    --manifest-path "$baseline_dir/Cargo.toml" \
    --release --locked -p raw_d2_composition --bin vmnl_bench
)
```

The executable must be `target/issue-125-vmnl-0.1.0/target/release/vmnl_bench`, matching the runner
configuration. An inherited `CARGO_TARGET_DIR` can otherwise put the binary somewhere else. Keep
the baseline's library source, manifests, lockfile and release profile intact.

## Check the executables before running

```sh
(
  set -eu
  test -x target/benchmark-clients/raylib_62
  test -x target/benchmark-clients/sfml_310
  test -x target/benchmark-clients/sdl_3420
  test -x target/issue-125-vmnl-0.1.0/target/release/vmnl_bench
  test -f target/benchmark-clients/build-manifest.json
)
```

All paths are relative to the root of the benchmark checkout. If one of these checks fails,
complete that client's build before launching a campaign.

## Prepare a review configuration

The tracked `linux-intel-xwayland-*.json` files describe the original author's machine. Copy a
configuration into `target/` for a review run and replace its environment metadata with facts from
the reviewer's system. The example below starts with the N=1/object case, retaining five launches
of 600 samples for each client. Hardware fields are initially unreported.

```sh
python3 - <<'PY'
import json
from pathlib import Path

config = json.loads(Path("benchmarks/config/linux-intel-xwayland-rect-grid.json").read_text())
metadata = config["environment_metadata"]
for field in ("host", "display", "gpu"):
    metadata.pop(field, None)
metadata["qualification"] = "review replay; environment unreported; unqualified"
config["cases"] = [{"n": 1, "path": "object"}]
destination = Path("target/benchmark-review.json")
if destination.exists():
    raise SystemExit("target/benchmark-review.json already exists; inspect it before editing")
destination.parent.mkdir(parents=True, exist_ok=True)
destination.write_text(json.dumps(config, indent=2) + "\n")
PY
```

Fill in `environment_metadata.host`, `.display` and `.gpu` with the review machine's actual
observations. The runner copies these values into the manifest and does not detect them. To run
the full matrix, replace `cases` with the eight entries from the tracked configuration. Keep the
existing recorded measurements in their original directories.

## Run and inspect the output

Choose a fresh output directory for each run. From the benchmark checkout root, run:

```sh
python3 benchmarks/runner.py target/benchmark-review.json \
  --output target/issue-125-runs/reviewer-n1-object
```

Keep the benchmark window focused. On completion, inspect `summary.json`, `report.html` and the
per-attempt `stdout.json`, `stderr.log` and `attempt.json` beneath that output directory. A failed
launch can make the runner exit nonzero while retaining a summary. A missing executable aborts
before a complete summary is written.

Use `merge_recovery.py` only after a primary run and a compatible replacement campaign have
produced summaries, and the replacement clients have five valid launches. It replaces selected
data and updates the primary report. The original report's recovery commands describe a specific
focus-loss recovery on the author's machine. A successful fresh run needs no recovery merge.

## Missing-file errors

| Error | Action |
| --- | --- |
| `target/benchmark-clients/raylib_62` missing | Build the comparison clients and check that the build completed successfully. |
| `target/issue-125-vmnl-0.1.0/target/release/vmnl_bench` missing | Build the VMNL binary in the isolated baseline with the target directory shown above. |
| recovery `summary.json` missing | Inspect the runner's first error and complete the run before merging. |

If an executable exists but launching still reports `No such file or directory`, inspect its
interpreter or dynamic loader and shared-library dependencies. The native build manifest records
its install prefix and library paths. Collect the failed build output or per-attempt logs when
reporting a remaining failure.
