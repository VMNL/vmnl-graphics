"""Tests for deterministic benchmark protocol helpers."""

import json
import tempfile
import unittest
from pathlib import Path

from benchmarks.analysis import (
    compare_manifests,
    expected_rgb,
    percentile,
    performance_delta,
    rect_grid,
    summarize_launches,
    verify_ppm,
    write_report,
)


class AnalysisTests(unittest.TestCase):
    def test_grid_geometry_and_pixel_count(self):
        self.assertEqual(rect_grid(1), [(16, 16, 8, 8)])
        self.assertEqual(rect_grid(256)[-1], (646, 46, 8, 8))
        self.assertEqual(rect_grid(4096)[-1], (646, 646, 8, 8))
        image = expected_rgb(256)
        self.assertEqual(sum(image[i:i + 3] == b"\xff\xff\xff" for i in range(0, len(image), 3)), 64 * 256)

    def test_ppm_verification_checks_exact_pixels(self):
        with tempfile.TemporaryDirectory() as directory:
            image = Path(directory) / "image.ppm"
            image.write_bytes(b"P6\n1280 720\n255\n" + expected_rgb(1))
            self.assertTrue(verify_ppm(image, 1)["valid"])
            pixels = bytearray(expected_rgb(1))
            pixels[0] = 1
            image.write_bytes(b"P6\n1280 720\n255\n" + pixels)
            result = verify_ppm(image, 1)
            self.assertFalse(result["valid"])
            self.assertEqual(result["first_mismatched_byte"], 0)

    def test_nearest_rank_percentile_and_complete_case(self):
        self.assertEqual(percentile([3, 1, 2, 4], 0.5), 2)
        summary = summarize_launches([[float(i)] * 600 for i in range(1, 6)])
        self.assertEqual(summary["sample_count"], 3000)
        self.assertEqual(summary["launch_median_range"], [1.0, 5.0])
        with self.assertRaises(ValueError):
            summarize_launches([[1.0]])

    def test_manifest_compatibility_reports_differences(self):
        a = {key: "same" for key in ("protocol", "gpu_identity", "window_backend", "renderer", "framebuffer", "present_mode", "instrumentation")}
        b = dict(a, gpu_identity="different")
        self.assertEqual(compare_manifests(a, b), ["gpu_identity: 'same' != 'different'"])

    def test_future_delta_signal_requires_over_five_percent_and_nonoverlap(self):
        baseline = {"p50": 10.0, "launch_median_range": [9.8, 10.2]}
        candidate = {"p50": 10.6, "launch_median_range": [10.4, 10.8]}
        self.assertTrue(performance_delta(baseline, candidate)["signal"])
        candidate["launch_median_range"] = [10.1, 10.9]
        self.assertFalse(performance_delta(baseline, candidate)["signal"])
        candidate["p50"] = 10.4
        candidate["launch_median_range"] = [10.4, 10.8]
        self.assertFalse(performance_delta(baseline, candidate)["signal"])

    def test_offline_report_has_table_and_no_remote_assets(self):
        with tempfile.TemporaryDirectory() as directory:
            summary = Path(directory) / "summary.json"
            report = Path(directory) / "report.html"
            summary.write_text(json.dumps({"cases": [{"client": "VMNL", "path": "batch", "n": 1, "p50": 1, "p95": 2, "p99": 3}]}))
            write_report(summary, report)
            contents = report.read_text()
            self.assertIn("VMNL", contents)
            self.assertIn("<table>", contents)
            self.assertNotIn("https://", contents)

    def test_schema_files_are_versioned_json(self):
        root = Path(__file__).resolve().parents[1] / "schemas"
        for name in ("runner-config.schema.json", "client-result.schema.json", "summary.schema.json",
                     "image-proof.schema.json", "manifest.schema.json", "profile-proof.schema.json"):
            with self.subTest(schema=name):
                data = json.loads((root / name).read_text())
                self.assertEqual(data["$schema"], "https://json-schema.org/draft/2020-12/schema")
                self.assertIn("properties", data)
        frames = json.loads((root / "frames.csv.schema.json").read_text())
        self.assertEqual(frames["format"], "CSV")
        self.assertEqual(frames["schema_version"], 1)
        self.assertEqual(frames["columns"][-1]["name"], "terminal_ns")


if __name__ == "__main__":
    unittest.main()
