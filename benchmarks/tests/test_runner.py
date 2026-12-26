"""Tests for the benchmark process runner's deterministic contracts."""

import json
import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path

from benchmarks.runner import _validate_result, launch, rotated, run, verify_capture
from benchmarks.x11 import activate_window
from benchmarks.analysis import expected_rgb


class RunnerTests(unittest.TestCase):
    def test_client_order_rotates_each_round(self):
        clients = [{"id": name} for name in ("a", "b", "c")]
        self.assertEqual([client["id"] for client in rotated(clients, 0)], ["a", "b", "c"])
        self.assertEqual([client["id"] for client in rotated(clients, 1)], ["b", "c", "a"])
        self.assertEqual([client["id"] for client in rotated(clients, 2)], ["c", "a", "b"])

    def test_client_result_must_match_complete_case(self):
        with tempfile.TemporaryDirectory() as directory:
            result_path = Path(directory) / "result.json"
            data = {"schema_version": 1, "protocol": "rect-grid-v1", "n": 1,
                    "path": "object", "sample_count": 600, "samples_ns": [10] * 600,
                    "warmup_frames": 120, "warmup_ns": 3_000_000_000,
                    "client": "test", "gpu_name": "test GPU", "renderer": "OpenGL",
                    "window_backend": "X11", "framebuffer": [1280, 720],
                    "present_requested": "vsync-1", "present_observed": "unverified",
                    "api_timing_ns": {name: [1] * 600 for name in ("events", "begin", "clear", "draw", "terminal")},
                    "api_scope": {name: "test" for name in ("events", "begin", "clear", "draw", "terminal")}}
            result_path.write_text(json.dumps(data))
            self.assertEqual(_validate_result(result_path, {"n": 1, "path": "object"}), data)
            with self.assertRaisesRegex(ValueError, "did not validate window focus"):
                _validate_result(result_path, {"n": 1, "path": "object"}, require_focus_validation=True)
            data["focus_validated"] = True
            result_path.write_text(json.dumps(data))
            self.assertEqual(
                _validate_result(result_path, {"n": 1, "path": "object"}, require_focus_validation=True),
                data,
            )
            data.pop("focus_validated")
            data["warmup_frames"] = 119
            result_path.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                _validate_result(result_path, {"n": 1, "path": "object"})

    def test_timeout_terminates_the_owned_process_group_and_keeps_logs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            status, timed_out, _, activation = launch(
                ["python3", "-c", "import time; print('started', flush=True); time.sleep(5)"],
                {}, root, 0.1, root / "out", root / "err")
            self.assertTrue(timed_out)
            self.assertIsNone(activation)
            self.assertNotEqual(status, 0)
            self.assertIn("started", (root / "out").read_text())

    def test_window_activation_rejects_invalid_identity_before_opening_display(self):
        with self.assertRaisesRegex(ValueError, "window title"):
            activate_window("", 1)

    def test_focus_invalidation_is_retained_for_all_failed_launches(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            config = {
                "schema_version": 1,
                "protocol": "rect-grid-v1",
                "launches_per_case": 5,
                "timeout_seconds": 5,
                "cwd": str(root),
                "clients": [{
                    "id": "focus-fixture",
                    "command": [sys.executable, "-c",
                                "import sys; print('invalid launch: focus lost', file=sys.stderr); sys.exit(3)"],
                }],
                "cases": [{"n": 1, "path": "object"}],
            }
            config_path = root / "config.json"
            config_path.write_text(json.dumps(config))
            output = root / "run"
            with contextlib.redirect_stdout(io.StringIO()):
                status = run(config_path, output)
            self.assertEqual(status, 1)
            summary = json.loads((output / "summary.json").read_text())
            client = summary["cases"][0]["clients"]["focus-fixture"]
            self.assertEqual(client, {"status": "incomplete", "successful_launches": 0})
            attempts = summary["cases"][0]["attempts"]
            self.assertEqual(len(attempts), 5)
            self.assertTrue(all("focus lost" in attempt["reason"] for attempt in attempts))
            self.assertTrue(all((output / "n1-object" / f"round-{i}-focus-fixture" / "stderr.log").is_file()
                                for i in range(1, 6)))

    def test_capture_is_verified_against_exact_protocol_image(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            image = root / "image.ppm"
            proof_path = root / "image-proof.json"
            image.write_bytes(b"P6\n1280 720\n255\n" + expected_rgb(1))
            proof = verify_capture({"image_path": str(image)}, {"n": 1}, proof_path)
            self.assertTrue(proof["valid"])
            self.assertTrue(proof_path.exists())
            damaged = bytearray(image.read_bytes())
            damaged[-1] = 1
            image.write_bytes(damaged)
            with self.assertRaisesRegex(ValueError, "differs"):
                verify_capture({"image_path": str(image)}, {"n": 1}, proof_path)


if __name__ == "__main__":
    unittest.main()
