# SPDX-FileCopyrightText: 2026 VMNL contributors
# SPDX-License-Identifier: MIT

"""Headless checks of GPU workload selection, isolation, and failure reporting."""

from contextlib import redirect_stderr, redirect_stdout
import importlib.util
import io
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location(
    "gpu_test", Path(__file__).parents[1] / "gpu_test.py")
gpu = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(gpu)


class GpuSelectionTests(unittest.TestCase):
    def test_cargo_artifacts_select_only_current_test_executables(self):
        messages = [
            {"reason": "compiler-artifact", "profile": {"test": False},
             "target": {"name": "client"}, "executable": "/target/client"},
            {"reason": "compiler-artifact", "profile": {"test": True},
             "target": {"name": "vmnl_graphics"}, "executable": "/target/build/library/out/tests"},
            {"reason": "compiler-artifact", "profile": {"test": True},
             "target": {"name": "context"}, "executable": "/target/build/context/out/tests"},
            {"reason": "compiler-artifact", "profile": {"test": True},
             "target": {"name": "not_executable"}, "executable": None},
        ]
        messages.append(messages[1])
        self.assertEqual(gpu.parse_executables("\n".join(map(json.dumps, messages))), [
            ("context", Path("/target/build/context/out/tests")),
            ("vmnl_graphics", Path("/target/build/library/out/tests")),
        ])

    def test_previous_native_input_exclusions_keep_substring_semantics(self):
        manual = [
            "vmnl_public_native_keyboard_and_mouse_events_update_input",
            "module::vmnl_public_native_focus_preparation_wayland",
            "module::public_windows_observe_virtual_joystick",
            "public_windows_observe_physical_joystick",
        ]
        names = ["regular_gpu_test", *manual]
        listing = "\n".join(f"{name}: test" for name in names) + "\n0 benchmarks"
        selected, excluded = gpu.selected_tests(listing)
        self.assertEqual(selected, ["regular_gpu_test"])
        self.assertEqual(excluded, sorted(manual))

    def test_empty_selection_cannot_pass(self):
        with patch.object(gpu, "compile_tests", return_value=[]), redirect_stderr(io.StringIO()):
            self.assertEqual(gpu.main([]), 1)

    def test_build_failure_preserves_the_failure_status(self):
        failure = subprocess.CalledProcessError(101, ["cargo", "test"])
        with patch.object(gpu, "compile_tests", side_effect=failure), redirect_stderr(io.StringIO()):
            self.assertEqual(gpu.main([]), 101)

    def test_case_failures_do_not_skip_later_cases_or_get_overwritten(self):
        with (patch.object(gpu, "compile_tests", return_value=[("gpu", Path("tests"))]),
              patch.object(gpu, "list_tests", return_value=(["first", "second"], [])),
              patch.object(gpu, "run_case", side_effect=[False, True]) as run):
            self.assertEqual(gpu.main([]), 1)
            self.assertEqual([call.args[1] for call in run.call_args_list], ["first", "second"])

    def test_timeout_rejects_nonpositive_or_nonfinite_values(self):
        for value in ["0", "-1", "nan", "inf", "wrong"]:
            with self.subTest(value=value), redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as error:
                    gpu.main(["--timeout", value])
                self.assertEqual(error.exception.code, 2)

    def test_timeout_environment_override_is_explicit(self):
        with (patch.dict(os.environ, {"VMNL_GPU_TEST_TIMEOUT": "7.5"}),
              patch.object(gpu, "compile_tests", return_value=[("gpu", Path("tests"))]),
              patch.object(gpu, "list_tests", return_value=(["case"], [])) as listing,
              patch.object(gpu, "run_case", return_value=True) as run):
            self.assertEqual(gpu.main([]), 0)
            self.assertEqual(listing.call_args.args[1], 7.5)
            self.assertEqual(run.call_args.args[2], 7.5)


@unittest.skipUnless(os.name == "posix", "uses an executable Python fixture")
class GpuProcessTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name)
        self.journal = self.directory / "pids"
        self.executable = self.directory / "fake-libtest"
        self.executable.write_text(f"#!{sys.executable}\n" + '''
import os, sys, time
from pathlib import Path
''' + f"journal = Path({str(self.journal)!r})\n" + '''
if "--list" in sys.argv:
    print("first: test\\nsecond: test")
    sys.exit(0)
if "--exact" not in sys.argv:
    # Model a native registry that cannot be initialized twice in one process.
    registry = set()
    for name in ["first", "second"]:
        if "native_type" in registry:
            sys.exit(17)
        registry.add("native_type")
    sys.exit(0)
name = sys.argv[sys.argv.index("--exact") + 1]
with journal.open("a") as output:
    print(os.getpid(), file=output)
if name == "timeout":
    time.sleep(60)
if name == "crash":
    os._exit(17)
if name == "zero":
    print("test result: ok. 0 passed; 0 failed; 0 ignored;")
elif name == "failure":
    print("test result: FAILED. 0 passed; 1 failed; 0 ignored;")
    sys.exit(101)
else:
    print("test result: ok. 1 passed; 0 failed; 0 ignored;")
''')
        self.executable.chmod(0o755)

    def execute(self, name, timeout=5):
        output = io.StringIO()
        with redirect_stdout(output):
            result = gpu.run_case(self.executable, name, timeout)
        return result, output.getvalue()

    def test_fresh_processes_avoid_cross_case_native_state(self):
        combined = subprocess.run([str(self.executable)], check=False)
        self.assertEqual(combined.returncode, 17)
        for name in ["first", "second"]:
            result, output = self.execute(name)
            self.assertTrue(result)
            self.assertEqual(output.count("test result:"), 1)
        pids = self.journal.read_text().splitlines()
        self.assertEqual(len(pids), 2)
        self.assertEqual(len(set(pids)), 2)

    def test_zero_execution_and_process_crashes_fail(self):
        for name in ["zero", "crash", "failure"]:
            with self.subTest(name=name):
                result, output = self.execute(name)
                self.assertFalse(result)
                self.assertEqual(output.count("test result:"), 1)
                self.assertIn("0 passed; 1 failed;", output)

    def test_timeout_fails_and_reports_one_result(self):
        result, output = self.execute("timeout", timeout=0.2)
        self.assertFalse(result)
        self.assertIn("timed out", output)
        self.assertEqual(output.count("test result:"), 1)
        self.assertIn("0 passed; 1 failed;", output)

    def test_interrupt_cleans_up_the_active_case_and_returns_130(self):
        runner = Path(__file__).parents[1] / "gpu_test.py"
        code = (
            "import importlib.util,sys;from pathlib import Path;"
            f"spec=importlib.util.spec_from_file_location('runner',{str(runner)!r});"
            "runner=importlib.util.module_from_spec(spec);spec.loader.exec_module(runner);"
            f"runner.compile_tests=lambda color:[('fixture',Path({str(self.executable)!r}))];"
            "runner.list_tests=lambda executable,timeout: (['timeout'],[]);"
            "sys.exit(runner.main([]))"
        )
        process = subprocess.Popen([sys.executable, "-c", code], stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL, start_new_session=True)
        try:
            deadline = time.monotonic() + 5
            while not self.journal.exists():
                self.assertIsNone(process.poll(), "runner exited before starting the case")
                self.assertLess(time.monotonic(), deadline, "runner did not start the case")
                time.sleep(0.01)
            child_pid = int(self.journal.read_text().strip())
            process.send_signal(signal.SIGINT)
            self.assertEqual(process.wait(timeout=5), 130)
            with self.assertRaises(ProcessLookupError):
                os.kill(child_pid, 0)
        finally:
            if process.poll() is None:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()
            if self.journal.exists():
                try:
                    os.killpg(int(self.journal.read_text().strip()), signal.SIGKILL)
                except ProcessLookupError:
                    pass

    def test_timeout_terminates_descendants_that_ignore_term(self):
        child_pid = self.directory / "child-pid"
        child_ready = self.directory / "child-ready"
        child = ("import signal,time;from pathlib import Path;"
                 "signal.signal(signal.SIGTERM, signal.SIG_IGN);"
                 f"Path({str(child_ready)!r}).touch();time.sleep(60)")
        parent = ("import subprocess,sys,time;from pathlib import Path;"
                  f"p=subprocess.Popen([sys.executable,'-c',{child!r}]);"
                  f"ready=Path({str(child_ready)!r});"
                  "\nwhile not ready.exists(): time.sleep(0.01)\n"
                  f"Path({str(child_pid)!r}).write_text(str(p.pid));time.sleep(60)")
        try:
            with tempfile.TemporaryFile(mode="w+") as output:
                status, is_timed_out = gpu.run_process([sys.executable, "-c", parent], 2, output)
            self.assertEqual(status, 124)
            self.assertTrue(is_timed_out)
            pid = int(child_pid.read_text())
            deadline = time.monotonic() + 2
            while True:
                state = subprocess.run(["ps", "-p", str(pid), "-o", "stat="],
                                       stdout=subprocess.PIPE, text=True, check=False).stdout.strip()
                if not state or state.startswith("Z"):
                    break
                self.assertLess(time.monotonic(), deadline, "timed-out descendant still runs")
                time.sleep(0.02)
        finally:
            if child_pid.exists():
                try:
                    os.kill(int(child_pid.read_text()), signal.SIGKILL)
                except ProcessLookupError:
                    pass
