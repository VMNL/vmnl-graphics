"""Tests for local, reproducible run archive contents."""

import json
import tempfile
import unittest
import zipfile
from pathlib import Path

from benchmarks.archive import archive_run


class ArchiveTests(unittest.TestCase):
    def test_archive_contains_run_data_sources_and_checksum(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            repo = root / "repo"
            run = root / "run"
            source = repo / "benchmarks/clients/client.cpp"
            source.parent.mkdir(parents=True)
            source.write_text("// pinned local client source\n")
            (repo / "benchmarks/x11.py").write_text("# local X11 helper\n")
            run.mkdir()
            (run / "summary.json").write_text("{}\n")
            (run / "manifest.json").write_text(json.dumps({
                "configuration": {"clients": [{"source_files": ["benchmarks/clients/client.cpp"]}]}
            }))
            output = root / "campaign.zip"
            archive_run(run, output, repo)
            with zipfile.ZipFile(output) as archive:
                names = archive.namelist()
                self.assertIn("run/summary.json", names)
                self.assertIn("sources/benchmarks/clients/client.cpp", names)
                self.assertIn("sources/benchmarks/x11.py", names)
                self.assertIn("matrix.json", names)
                self.assertIn("REPRODUCE.txt", names)
            self.assertRegex((root / "campaign.zip.sha256").read_text(), r"^[0-9a-f]{64}  campaign\.zip\n$")


if __name__ == "__main__":
    unittest.main()
