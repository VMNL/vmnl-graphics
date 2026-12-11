#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 VMNL contributors
# SPDX-License-Identifier: MIT

"""Run the existing ignored GPU workload in one fresh process per test case."""

import argparse
import json
import math
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
EXCLUDED_TESTS = (
    "vmnl_public_native_keyboard_and_mouse_events_update_input",
    "vmnl_public_native_focus_preparation",
    "public_windows_observe_virtual_joystick",
    "public_windows_observe_physical_joystick",
)
RESULT = re.compile(r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;.*")


def parse_executables(messages: str) -> list[tuple[str, Path]]:
    """Select actual test executables from Cargo's current build, independent of layout."""
    executables = {}
    for line in messages.splitlines():
        message = json.loads(line)
        if message.get("reason") == "compiler-message":
            print(message["message"].get("rendered") or "", end="")
        if (message.get("reason") == "compiler-artifact"
                and message.get("profile", {}).get("test") is True
                and message.get("executable")):
            executables[Path(message["executable"])] = message["target"]["name"]
    return sorted((name, path) for path, name in executables.items())


def compile_tests(color: str) -> list[tuple[str, Path]]:
    command = ["cargo", "--color", color, "test", "-p", "vmnl_graphics", "-p",
               "vmnl-gpu-tests", "--no-run", "--message-format=json"]
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, text=True, check=False)
    executables = parse_executables(result.stdout)
    if result.returncode:
        raise subprocess.CalledProcessError(result.returncode, command)
    if not executables:
        raise RuntimeError("Cargo reported no GPU test executables")
    return executables


def stop_process(process: subprocess.Popen) -> None:
    """Terminate this runner's timed-out/interrupted process and its descendants."""
    if os.name == "posix":
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            pass
        # The parent may exit on TERM while a descendant ignores it.
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    elif os.name == "nt":
        try:
            subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
        finally:
            if process.poll() is None:
                process.kill()
    else:
        process.kill()
    process.wait()


def run_process(command: list[str], timeout: float, output) -> tuple[int, bool]:
    """Return status/timeout while cleaning up the owned process on timeout or interrupt."""
    with subprocess.Popen(command, cwd=ROOT, stdout=output, stderr=subprocess.STDOUT,
                          start_new_session=os.name == "posix") as process:
        try:
            return process.wait(timeout=timeout), False
        except subprocess.TimeoutExpired:
            stop_process(process)
            return 124, True
        except KeyboardInterrupt:
            stop_process(process)
            raise


def selected_tests(listing: str) -> tuple[list[str], list[str]]:
    """Preserve the previous libtest substring exclusions for explicit native-input work."""
    selected = []
    excluded = []
    for line in listing.splitlines():
        if line.endswith(": test"):
            name = line[:-len(": test")]
            destination = excluded if any(pattern in name for pattern in EXCLUDED_TESTS) else selected
            destination.append(name)
    return sorted(selected), sorted(excluded)


def list_tests(executable: Path, timeout: float) -> tuple[list[str], list[str]]:
    with tempfile.TemporaryFile(mode="w+", encoding="utf-8") as output:
        status, is_timed_out = run_process(
            [str(executable), "--ignored", "--list", "--format=terse"], timeout, output)
        output.seek(0)
        listing = output.read()
    if status or is_timed_out:
        raise RuntimeError(f"GPU test discovery failed for {executable.name} (exit {status})\n{listing}")
    return selected_tests(listing)


def run_case(executable: Path, name: str, timeout: float) -> bool:
    print(f"Running isolated GPU test: {executable.name}::{name}", flush=True)
    with tempfile.TemporaryFile(mode="w+", encoding="utf-8") as output:
        status, is_timed_out = run_process(
            [str(executable), "--ignored", "--exact", name, "--color", "never"], timeout, output)
        output.seek(0)
        summaries = []
        for line in output:
            summary = RESULT.fullmatch(line.strip())
            if summary:
                summaries.append(tuple(int(value) for value in summary.groups()))
            else:
                print(line, end="")
    is_successful = status == 0 and not is_timed_out and summaries == [(1, 0, 0)]
    if is_timed_out:
        print(f"GPU test timed out after {timeout:g}s: {name}")
    elif status:
        print(f"GPU test process failed (exit {status}): {name}")
    elif not is_successful:
        print(f"GPU test must report exactly one executed passing test: {name}")
    # Emit one canonical result, including for crashes/timeouts without a libtest summary.
    # The existing Justfile summary consumes these without double-counting child output.
    if is_successful:
        print("\ntest result: ok. 1 passed; 0 failed; 0 ignored;", flush=True)
    else:
        print("\ntest result: FAILED. 0 passed; 1 failed; 0 ignored;", flush=True)
    return is_successful


def positive_timeout(value: str) -> float:
    try:
        timeout = float(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError("timeout must be positive finite seconds") from error
    if not math.isfinite(timeout) or timeout <= 0:
        raise argparse.ArgumentTypeError("timeout must be positive finite seconds")
    return timeout


def main(arguments: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--color", choices=("auto", "always", "never"), default="auto")
    parser.add_argument("--timeout", type=positive_timeout,
                        default=os.environ.get("VMNL_GPU_TEST_TIMEOUT", "120"),
                        help="positive seconds per test/discovery process (default: 120)")
    args = parser.parse_args(arguments)
    try:
        cases = []
        for label, executable in compile_tests(args.color):
            selected, excluded = list_tests(executable, args.timeout)
            for name in excluded:
                print(f"Excluded dedicated native-input test: {label}::{name}")
            cases.extend((executable, name) for name in selected)
        if not cases:
            raise RuntimeError("no eligible ignored GPU tests were discovered")
        status = 0
        for executable, name in cases:
            if not run_case(executable, name, args.timeout):
                status = 1
        return status
    except subprocess.CalledProcessError as error:
        print(f"GPU test compilation failed (exit {error.returncode})", file=sys.stderr)
        return error.returncode if error.returncode > 0 else 1
    except (OSError, ValueError, RuntimeError) as error:
        print(f"GPU runner: {error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        print("GPU tests interrupted", file=sys.stderr)
        return 130


if __name__ == "__main__":
    sys.exit(main())
