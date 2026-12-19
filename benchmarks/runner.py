#!/usr/bin/env python3
"""Run fresh benchmark client processes from a versioned JSON matrix."""

from __future__ import annotations

import argparse
import csv
from datetime import datetime, timezone
import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

if __package__:
    from .analysis import summarize_launches, verify_ppm, write_report
    from .x11 import activate_window
else:
    from analysis import summarize_launches, verify_ppm, write_report
    from x11 import activate_window


def rotated(items: list[dict[str, Any]], round_index: int) -> list[dict[str, Any]]:
    if not items:
        raise ValueError("at least one client is required")
    offset = round_index % len(items)
    return items[offset:] + items[:offset]


def _stop_process(process: subprocess.Popen[str]) -> None:
    if process.poll() is not None:
        return
    try:
        os.killpg(process.pid, signal.SIGTERM)
        process.wait(timeout=2)
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()


def launch(command: list[str], env: dict[str, str], cwd: Path, timeout: float,
           stdout_path: Path, stderr_path: Path,
           focus_window_title: str | None = None) -> tuple[int | None, bool, float, dict[str, Any] | None]:
    started = time.monotonic_ns()
    timed_out = False
    activation = None
    with stdout_path.open("w", encoding="utf-8") as stdout, stderr_path.open("w", encoding="utf-8") as stderr:
        process = subprocess.Popen(command, cwd=cwd, env=env, stdout=stdout, stderr=stderr,
                                   text=True, start_new_session=True)
        if focus_window_title is not None:
            try:
                activation = activate_window(focus_window_title, process.pid, timeout=3.5)
            except (OSError, RuntimeError, TimeoutError) as error:
                activation = {"status": "failed", "reason": str(error)}
        try:
            status = process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            _stop_process(process)
            status = process.returncode
    return status, timed_out, (time.monotonic_ns() - started) / 1e9, activation


def _validate_result(path: Path, case: dict[str, Any], require_focus_validation: bool = False) -> dict[str, Any]:
    result = json.loads(path.read_text(encoding="utf-8"))
    if result.get("schema_version") != 1:
        raise ValueError("client result schema_version must be 1")
    if result.get("protocol") != "rect-grid-v1" or result.get("n") != case["n"] or result.get("path") != case["path"]:
        raise ValueError("client result does not match requested protocol case")
    for field in ("client", "gpu_name", "renderer", "window_backend", "present_requested", "present_observed"):
        if not isinstance(result.get(field), str) or not result[field]:
            raise ValueError(f"client result requires nonempty string {field}")
    if result.get("framebuffer") != [1280, 720]:
        raise ValueError("client framebuffer must be [1280, 720]")
    if result.get("sample_count") != 600 or len(result.get("samples_ns", [])) != 600:
        raise ValueError("successful client must return 600 samples")
    api_timing = result.get("api_timing_ns")
    api_scope = result.get("api_scope")
    api_fields = ("events", "begin", "clear", "draw", "terminal")
    if not isinstance(api_timing, dict) or not isinstance(api_scope, dict):
        raise ValueError("client result must report API timing arrays and scopes")
    for field in api_fields:
        values = api_timing.get(field)
        if (not isinstance(values, list) or len(values) != 600
                or not all(isinstance(value, int) and value >= 0 for value in values)):
            raise ValueError(f"client result api_timing_ns.{field} must contain 600 durations")
        if not isinstance(api_scope.get(field), str) or not api_scope[field]:
            raise ValueError(f"client result api_scope.{field} must be a nonempty string")
    if result.get("warmup_frames", 0) < 120 or result.get("warmup_ns", 0) < 3_000_000_000:
        raise ValueError("client did not meet both warm-up limits")
    if require_focus_validation and result.get("focus_validated") is not True:
        raise ValueError("client did not validate window focus during preflight and sampling")
    return result


def verify_capture(result: dict[str, Any], case: dict[str, Any], proof_path: Path) -> dict[str, Any]:
    image_path = result.get("image_path")
    if not image_path:
        raise ValueError("image verification requested but client returned no image_path")
    proof = verify_ppm(Path(image_path), case["n"])
    proof_path.write_text(json.dumps(proof, indent=2) + "\n", encoding="utf-8")
    if not proof["valid"]:
        raise ValueError(f"captured image differs at RGB byte {proof['first_mismatched_byte']}")
    return proof


def run(config_path: Path, output: Path) -> int:
    config = json.loads(config_path.read_text(encoding="utf-8"))
    if config.get("schema_version") != 1 or config.get("protocol") != "rect-grid-v1":
        raise ValueError("unsupported runner config schema/protocol")
    clients = sorted(config["clients"], key=lambda client: client["id"])
    cases = config["cases"]
    if not clients or not cases or config.get("launches_per_case") != 5:
        raise ValueError("config requires clients, cases, and exactly five launches")
    output.mkdir(parents=True, exist_ok=True)
    output = output.resolve()
    timeout = float(config.get("timeout_seconds", 900))
    base_env = os.environ.copy()
    for key in config.get("environment_remove", []):
        base_env.pop(str(key), None)
    base_env.update({str(k): str(v) for k, v in config.get("environment", {}).items()})
    cwd = Path(config.get("cwd", ".")).resolve()
    (output / "manifest.json").write_text(json.dumps({
        "schema_version": 1, "protocol": config["protocol"],
        "qualification": "unqualified_pending_image_gpu_backend_review",
        "created_at_utc": datetime.now(timezone.utc).isoformat(),
        "environment": config.get("environment_metadata", {}),
        "gpu_identity": {
            key: config.get("environment_metadata", {}).get("gpu", {}).get(key)
            for key in ("name", "vendor_id", "device_id")
        },
        "window_backend": config.get("environment_metadata", {}).get("display", {}).get("window_backend", "unreported"),
        "renderer": {client["id"]: client.get("renderer", "unreported") for client in clients},
        "framebuffer": config.get("environment_metadata", {}).get("workload", {}).get("framebuffer"),
        "present_mode": config.get("environment_metadata", {}).get("workload", {}).get("present_mode", "unreported"),
        "instrumentation": config.get("environment_metadata", {}).get("workload", {}).get("instrumentation", "unreported"),
        "configuration": config,
    }, indent=2) + "\n", encoding="utf-8")
    case_summaries: list[dict[str, Any]] = []
    failures = 0

    for case in cases:
        case_dir = output / f"n{case['n']}-{case['path']}"
        case_dir.mkdir(parents=True, exist_ok=True)
        successful: dict[str, list[tuple[int, dict[str, Any]]]] = {client["id"]: [] for client in clients}
        attempts: list[dict[str, Any]] = []
        for round_index in range(5):
            for client in rotated(clients, round_index):
                attempt_dir = case_dir / f"round-{round_index + 1}-{client['id']}"
                attempt_dir.mkdir(parents=True, exist_ok=True)
                command = [str(part).format(n=case["n"], path=case["path"], round=round_index + 1,
                                             attempt_dir=str(attempt_dir.resolve()))
                           for part in client["command"]]
                env = dict(base_env)
                env.update({str(k): str(v) for k, v in client.get("environment", {}).items()})
                focus_window_title = client.get("focus_window_title")
                status, timed_out, elapsed, activation = launch(
                    command, env, cwd, timeout,
                    attempt_dir / "stdout.json", attempt_dir / "stderr.log",
                    focus_window_title=focus_window_title)
                attempt = {"round": round_index + 1, "client": client["id"], "case": case,
                           "command": command, "exit_code": status, "timed_out": timed_out,
                           "elapsed_seconds": elapsed, "status": "failed"}
                if activation is not None:
                    attempt["focus_activation"] = activation
                stderr_text = (attempt_dir / "stderr.log").read_text(encoding="utf-8", errors="replace")
                stderr_tail = "\n".join(stderr_text.splitlines()[-6:]).strip()
                try:
                    if status == 0 and not timed_out:
                        result = _validate_result(attempt_dir / "stdout.json", case,
                                                  require_focus_validation=client.get("require_focus_validation", False))
                        if config.get("verify_images", False) and client.get("verify_images", True):
                            attempt["image_proof"] = verify_capture(result, case, attempt_dir / "image-proof.json")
                        attempt["status"] = "passed"
                        attempt["gpu_name"] = result.get("gpu_name")
                        attempt["framebuffer"] = result.get("framebuffer")
                        attempt["present_requested"] = result.get("present_requested")
                        successful[client["id"]].append((round_index + 1, result))
                    else:
                        reason = "timeout" if timed_out else f"nonzero exit ({status})"
                        attempt["reason"] = f"{reason}: {stderr_tail}" if stderr_tail else reason
                except (OSError, ValueError, json.JSONDecodeError) as error:
                    attempt["reason"] = f"invalid client output: {error}"
                attempts.append(attempt)
                if attempt["status"] != "passed":
                    failures += 1
                (attempt_dir / "attempt.json").write_text(json.dumps(attempt, indent=2) + "\n", encoding="utf-8")
                print(f"N={case['n']} {case['path']} round {round_index + 1}/5 "
                      f"{client['id']}: {attempt['status']}"
                      + (f" ({attempt['reason']})" if attempt.get("reason") else ""), flush=True)

        clients_result = {}
        for client in clients:
            values = successful[client["id"]]
            if len(values) == 5:
                summary = summarize_launches([[float(x) / 1e6 for x in result["samples_ns"]]
                                              for _, result in values])
                api_summary = {
                    field: summarize_launches([
                        [float(x) / 1e6 for x in result["api_timing_ns"][field]]
                        for _, result in values
                    ])
                    for field in ("events", "begin", "clear", "draw", "terminal")
                }
                clients_result[client["id"]] = {
                    "status": "complete", **summary, "api_timing_ms": api_summary,
                    "api_scope": values[0][1]["api_scope"],
                }
            else:
                clients_result[client["id"]] = {"status": "incomplete", "successful_launches": len(values)}
        case_record = {"case": case, "clients": clients_result, "attempts": attempts}
        case_summaries.append(case_record)
        (case_dir / "summary.json").write_text(json.dumps(case_record, indent=2) + "\n", encoding="utf-8")
        with (case_dir / "frames.csv").open("w", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(("client", "launch_round", "frame", "loop_ns", "events_ns",
                             "begin_ns", "clear_ns", "draw_ns", "terminal_ns"))
            for client in clients:
                results = successful[client["id"]]
                for launch_number, result in results:
                    api = result["api_timing_ns"]
                    for frame_number, duration in enumerate(result["samples_ns"], start=1):
                        writer.writerow((client["id"], launch_number, frame_number, duration,
                                         api["events"][frame_number - 1], api["begin"][frame_number - 1],
                                         api["clear"][frame_number - 1], api["draw"][frame_number - 1],
                                         api["terminal"][frame_number - 1]))

    summary_path = output / "summary.json"
    summary_path.write_text(json.dumps({"schema_version": 1, "protocol": "rect-grid-v1",
                                       "cases": case_summaries}, indent=2) + "\n", encoding="utf-8")
    write_report(summary_path, output / "report.html")
    return 1 if failures else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("config", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        return run(args.config, args.output)
    except (OSError, KeyError, TypeError, ValueError, json.JSONDecodeError) as error:
        print(f"benchmark runner: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
