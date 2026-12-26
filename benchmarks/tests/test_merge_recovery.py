"""Tests for selecting complete launches from a compatible recovery run."""

import csv
import json
import tempfile
import unittest
from pathlib import Path

from benchmarks.merge_recovery import merge_recovery


CLIENTS = ["raylib-6.2", "sfml-3.1.0"]
CASE = {"n": 4096, "path": "batch"}


def manifest(clients):
    return {
        "schema_version": 1,
        "protocol": "rect-grid-v1",
        "gpu_identity": {"vendor_id": "0x8086", "device_id": "0x4628"},
        "window_backend": "X11 over Xwayland",
        "renderer": {client: "OpenGL" for client in CLIENTS},
        "framebuffer": [1280, 720],
        "present_mode": "synchronized requested",
        "instrumentation": "host loop and API boundaries",
        "configuration": {"clients": clients},
    }


def client_record(client_id):
    return {
        "id": client_id,
        "version": client_id,
        "source_revision": "abc123",
        "renderer": "OpenGL",
        "window_backend": "X11",
        "build_command": ["build", client_id],
        "source_files": [f"benchmarks/clients/{client_id}.cpp"],
        "command": [client_id, "--n", "{n}", "--path", "{path}", "--capture", "{attempt_dir}/image.ppm"],
    }


def write_frames(path, rows):
    fields = ["client", "launch_round", "frame", "loop_ns", "events_ns", "begin_ns",
              "clear_ns", "draw_ns", "terminal_ns"]
    with path.open("w", newline="", encoding="utf-8") as stream:
        writer = csv.DictWriter(stream, fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)


class MergeRecoveryTests(unittest.TestCase):
    def test_recovery_replaces_incomplete_client_data_and_preserves_failed_attempt(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            primary = root / "primary"
            recovery = root / "recovery"
            case_dir = primary / "n4096-batch"
            recovery_case_dir = recovery / "n4096-batch"
            case_dir.mkdir(parents=True)
            recovery_case_dir.mkdir(parents=True)
            (primary / "manifest.json").write_text(json.dumps(manifest([client_record(c) for c in CLIENTS])))
            (recovery / "manifest.json").write_text(json.dumps(manifest([client_record(CLIENTS[0])])))

            fail = {"client": CLIENTS[0], "round": 5, "status": "failed", "reason": "focus lost"}
            primary_case = {
                "case": CASE,
                "clients": {
                    CLIENTS[0]: {"status": "incomplete", "successful_launches": 4},
                    CLIENTS[1]: {"status": "complete", "sample_count": 3000},
                },
                "attempts": [dict(fail if i == 4 else {"status": "passed", "client": CLIENTS[0], "round": i + 1})
                             for i in range(5)],
            }
            recovered_attempts = [
                {"client": CLIENTS[0], "round": i + 1, "status": "passed"} for i in range(5)
            ]
            recovered_client = {"status": "complete", "sample_count": 3000, "p50": 1.0}
            recovery_case = {
                "case": CASE,
                "clients": {CLIENTS[0]: recovered_client},
                "attempts": recovered_attempts,
            }
            for directory_path, summary in ((primary, {"cases": [primary_case]}),
                                             (recovery, {"cases": [recovery_case]})):
                (directory_path / "summary.json").write_text(json.dumps(summary))
            primary_clients = []
            for client_id, launches in ((CLIENTS[0], 4), (CLIENTS[1], 5)):
                primary_clients.extend({
                    "client": client_id, "launch_round": launch, "frame": frame,
                    "loop_ns": 100, "events_ns": 1, "begin_ns": 1,
                    "clear_ns": 1, "draw_ns": 1, "terminal_ns": 1,
                } for launch in range(launches) for frame in range(1, 601))
            recovered_rows = [{
                "client": CLIENTS[0], "launch_round": launch, "frame": frame,
                "loop_ns": 200, "events_ns": 1, "begin_ns": 1,
                "clear_ns": 1, "draw_ns": 1, "terminal_ns": 1,
            } for launch in range(1, 6) for frame in range(1, 601)]
            write_frames(case_dir / "frames.csv", primary_clients)
            write_frames(recovery_case_dir / "frames.csv", recovered_rows)
            (case_dir / "summary.json").write_text(json.dumps(primary_case))
            (primary / "report.html").write_text("old")

            self.assertEqual(merge_recovery(primary, recovery), [CLIENTS[0]])
            merged = json.loads((primary / "summary.json").read_text())["cases"][0]
            self.assertEqual(merged["clients"][CLIENTS[0]]["status"], "complete")
            self.assertEqual(merged["clients"][CLIENTS[0]]["selected_data_source"], "recovery-run")
            self.assertEqual(len(merged["attempts"]), 10)
            self.assertEqual(merged["attempts"][4]["reason"], "focus lost")
            with (case_dir / "frames.csv").open(newline="", encoding="utf-8") as stream:
                self.assertEqual(len(list(csv.DictReader(stream))), 6000)
            self.assertTrue((case_dir / "primary-summary.json").is_file())
            self.assertTrue((primary / "recovery-run" / "summary.json").is_file())
            self.assertIn("VMNL Graphics benchmark report", (primary / "report.html").read_text())


if __name__ == "__main__":
    unittest.main()
