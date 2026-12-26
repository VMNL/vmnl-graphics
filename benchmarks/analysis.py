#!/usr/bin/env python3
"""Deterministic image, statistics, compatibility, and offline report helpers."""

from __future__ import annotations

import argparse
import html
import json
import math
from pathlib import Path
from statistics import median
from typing import Any, Iterable


SCHEMA_VERSION = 1
WIDTH = 1280
HEIGHT = 720
BLACK = bytes((0, 0, 0))
WHITE = bytes((255, 255, 255))
COMPATIBILITY_FIELDS = (
    "protocol",
    "gpu_identity",
    "window_backend",
    "renderer",
    "framebuffer",
    "present_mode",
    "instrumentation",
)


def rect_grid(n: int) -> list[tuple[int, int, int, int]]:
    """Return top-left-origin half-open rectangles for rect-grid-v1."""
    if n not in (0, 1, 256, 4096):
        raise ValueError("rect-grid-v1 N must be 0, 1, 256, or 4096")
    return [(16 + 10 * (i % 64), 16 + 10 * (i // 64), 8, 8) for i in range(n)]


def expected_rgb(n: int) -> bytes:
    """Build the exact tightly packed RGB8 reference image."""
    pixels = bytearray(BLACK * (WIDTH * HEIGHT))
    for x, y, w, h in rect_grid(n):
        for row in range(y, y + h):
            start = (row * WIDTH + x) * 3
            pixels[start : start + w * 3] = WHITE * w
    return bytes(pixels)


def read_ppm(path: Path) -> bytes:
    """Read a binary P6 1280x720 image and return tightly packed RGB8 bytes."""
    data = path.read_bytes()
    parts = data.split(b"\n", 3)
    if len(parts) != 4 or parts[0] != b"P6" or parts[1] != b"1280 720" or parts[2] != b"255":
        raise ValueError("expected P6 PPM, 1280 720, max value 255, with LF headers")
    if len(parts[3]) != WIDTH * HEIGHT * 3:
        raise ValueError("PPM pixel payload has the wrong byte length")
    return parts[3]


def verify_ppm(path: Path, n: int) -> dict[str, Any]:
    actual = read_ppm(path)
    expected = expected_rgb(n)
    mismatch = next((i for i, pair in enumerate(zip(actual, expected)) if pair[0] != pair[1]), None)
    return {
        "schema_version": SCHEMA_VERSION,
        "protocol": "rect-grid-v1",
        "n": n,
        "valid": mismatch is None,
        "expected_white_pixels": 64 * n,
        "first_mismatched_byte": mismatch,
        "image": str(path),
        "format": "RGB8",
        "origin": "top-left",
        "dimensions": [WIDTH, HEIGHT],
    }


def percentile(samples: Iterable[float], p: float) -> float:
    """Nearest-rank percentile (rank ceil(p*n)); p is in [0, 1]."""
    ordered = sorted(float(value) for value in samples)
    if not ordered or not 0 <= p <= 1 or not all(math.isfinite(x) for x in ordered):
        raise ValueError("percentile needs finite samples and p in [0, 1]")
    return ordered[max(0, math.ceil(p * len(ordered)) - 1)]


def summarize_launches(launches: list[list[float]]) -> dict[str, Any]:
    if len(launches) != 5 or any(len(run) != 600 for run in launches):
        raise ValueError("a complete case requires five launches of 600 samples")
    if any(not all(math.isfinite(float(value)) and float(value) >= 0 for value in run) for run in launches):
        raise ValueError("samples must be finite nonnegative durations")
    medians = [median(run) for run in launches]
    combined = [float(value) for run in launches for value in run]
    return {
        "schema_version": SCHEMA_VERSION,
        "sample_count": len(combined),
        "percentile_method": "nearest-rank",
        "p50": percentile(combined, 0.50),
        "p95": percentile(combined, 0.95),
        "p99": percentile(combined, 0.99),
        "launch_medians": medians,
        "launch_median_range": [min(medians), max(medians)],
    }


def compare_manifests(left: dict[str, Any], right: dict[str, Any]) -> list[str]:
    mismatches = []
    for field in COMPATIBILITY_FIELDS:
        if field not in left or field not in right:
            mismatches.append(f"{field}: missing from {'left' if field not in left else 'right'} manifest")
        elif left[field] != right[field]:
            mismatches.append(f"{field}: {left[field]!r} != {right[field]!r}")
    return mismatches


def performance_delta(baseline: dict[str, Any], candidate: dict[str, Any]) -> dict[str, Any]:
    """Apply the diagnostic >5% signal only when launch-median ranges do not overlap."""
    base = float(baseline["p50"])
    next_value = float(candidate["p50"])
    base_range = [float(value) for value in baseline["launch_median_range"]]
    candidate_range = [float(value) for value in candidate["launch_median_range"]]
    if not math.isfinite(base) or not math.isfinite(next_value) or base <= 0 or next_value < 0:
        raise ValueError("p50 values must be finite and baseline p50 must be positive")
    if len(base_range) != 2 or len(candidate_range) != 2:
        raise ValueError("launch_median_range must contain [minimum, maximum]")
    delta_pct = 100.0 * (next_value / base - 1.0)
    ranges_overlap = not (candidate_range[0] > base_range[1] or base_range[0] > candidate_range[1])
    return {
        "baseline_p50": base,
        "candidate_p50": next_value,
        "delta_percent": delta_pct,
        "launch_median_ranges_overlap": ranges_overlap,
        "signal": abs(delta_pct) > 5.0 and not ranges_overlap,
        "threshold_percent": 5.0,
        "automatic_release_gate": False,
    }


def write_report(summary_path: Path, output_path: Path) -> None:
    data = json.loads(summary_path.read_text(encoding="utf-8"))
    rows = []
    for case in data.get("cases", []):
        if "clients" in case:
            for client, result in case["clients"].items():
                api = result.get("api_timing_ms", {})
                api_p50 = "; ".join(
                    f"{name} {values.get('p50', '')}"
                    for name, values in api.items()
                )
                values = (client, case["case"].get("path"), case["case"].get("n"),
                          result.get("p50", ""), result.get("p95", ""), result.get("p99", ""),
                          result.get("status", ""), api_p50)
                rows.append("<tr>" + "".join(f"<td>{html.escape(str(value))}</td>" for value in values) + "</tr>")
        else:
            values = (case.get("client"), case.get("path"), case.get("n"),
                      case.get("p50"), case.get("p95"), case.get("p99"), case.get("status"), "")
            rows.append("<tr>" + "".join(f"<td>{html.escape(str(value or ''))}</td>" for value in values) + "</tr>")
    document = """<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width"><title>VMNL benchmark report</title>
<style>body{font:16px system-ui;max-width:72rem;margin:3rem auto;padding:0 1rem}
table{border-collapse:collapse}th,td{border:1px solid #888;padding:.5rem;text-align:left}</style>
<h1>VMNL Graphics benchmark report</h1><p>Source: local summary.json; offline report.</p>
<table><thead><tr><th>Client</th><th>Path</th><th>N</th><th>Host loop p50 ms</th><th>Host loop p95 ms</th><th>Host loop p99 ms</th><th>Status</th><th>API boundary p50 ms</th>
</tr></thead><tbody>""" + "".join(rows) + "</tbody></table></html>"
    output_path.write_text(document, encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    fixture = commands.add_parser("fixture", help="write an expected RGB8 PPM fixture")
    fixture.add_argument("n", type=int, choices=(0, 1, 256, 4096))
    fixture.add_argument("output", type=Path)
    verify = commands.add_parser("verify-image", help="compare a PPM against rect-grid-v1")
    verify.add_argument("n", type=int, choices=(0, 1, 256, 4096))
    verify.add_argument("image", type=Path)
    report = commands.add_parser("report", help="write a standalone HTML report from summary JSON")
    report.add_argument("summary", type=Path)
    report.add_argument("output", type=Path)
    compare = commands.add_parser("compare", help="reject manifests with incompatible settings")
    compare.add_argument("left", type=Path)
    compare.add_argument("right", type=Path)
    delta = commands.add_parser("delta", help="apply the future baseline/candidate diagnostic rule")
    delta.add_argument("baseline", type=Path)
    delta.add_argument("candidate", type=Path)
    args = parser.parse_args()
    if args.command == "fixture":
        args.output.write_bytes(b"P6\n1280 720\n255\n" + expected_rgb(args.n))
        return 0
    if args.command == "verify-image":
        result = verify_ppm(args.image, args.n)
        print(json.dumps(result, indent=2))
        return 0 if result["valid"] else 1
    if args.command == "compare":
        mismatches = compare_manifests(json.loads(args.left.read_text()), json.loads(args.right.read_text()))
        print(json.dumps({"compatible": not mismatches, "mismatches": mismatches}, indent=2))
        return 0 if not mismatches else 1
    if args.command == "delta":
        result = performance_delta(json.loads(args.baseline.read_text()),
                                   json.loads(args.candidate.read_text()))
        print(json.dumps(result, indent=2))
        return 0
    write_report(args.summary, args.output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
