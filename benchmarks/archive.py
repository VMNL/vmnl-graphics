#!/usr/bin/env python3
"""Package one runner output directory with client sources and a SHA-256 sidecar."""

from __future__ import annotations

import argparse
import hashlib
import json
import zipfile
from pathlib import Path
from typing import Any


def archive_run(run_dir: Path, output_zip: Path, repository: Path) -> Path:
    run_dir = run_dir.resolve()
    repository = repository.resolve()
    output_zip = output_zip.resolve()
    manifest_path = run_dir / "manifest.json"
    if not manifest_path.is_file():
        raise FileNotFoundError(f"missing run manifest: {manifest_path}")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    output_zip.parent.mkdir(parents=True, exist_ok=True)
    entries: dict[Path, str] = {}
    for path in sorted(run_dir.rglob("*")):
        if path.is_file() and path.resolve() != output_zip:
            entries[path] = (Path("run") / path.relative_to(run_dir)).as_posix()

    config: dict[str, Any] = manifest.get("configuration", {})
    source_files = {
        source
        for client in config.get("clients", [])
        for source in client.get("source_files", [])
    }
    for source in sorted(source_files):
        path = (repository / source).resolve()
        if not path.is_relative_to(repository) or not path.is_file():
            raise ValueError(f"client source is missing or outside repository: {source}")
        entries[path] = (Path("sources") / path.relative_to(repository)).as_posix()

    build_manifest = config.get("build_manifest")
    if build_manifest:
        path = (repository / build_manifest).resolve()
        if not path.is_relative_to(repository) or not path.is_file():
            raise ValueError(f"build manifest is missing or outside repository: {build_manifest}")
        entries[path] = (Path("build") / path.relative_to(repository)).as_posix()

    for path in (
        repository / "benchmarks" / "analysis.py",
        repository / "benchmarks" / "runner.py",
        repository / "benchmarks" / "x11.py",
        repository / "benchmarks" / "merge_recovery.py",
        repository / "benchmarks" / "build_linux_clients.py",
        repository / "benchmarks" / "archive.py",
        repository / "benchmarks" / "README.md",
        repository / "docs" / "benchmark" / "linux" / "0.1.0.md",
    ):
        if path.is_file():
            entries[path] = (Path("sources") / path.relative_to(repository)).as_posix()
    schema_dir = repository / "benchmarks" / "schemas"
    if schema_dir.is_dir():
        for path in sorted(schema_dir.glob("*.json")):
            entries[path] = (Path("sources") / path.relative_to(repository)).as_posix()
    test_dir = repository / "benchmarks" / "tests"
    if test_dir.is_dir():
        for path in sorted(test_dir.glob("test_*.py")):
            entries[path] = (Path("sources") / path.relative_to(repository)).as_posix()

    build = "python3 benchmarks/build_linux_clients.py --parallel 4"
    run = "python3 benchmarks/runner.py matrix.json --output run-directory"
    reproduction = (
        "VMNL Graphics issue #125 benchmark archive\n\n"
        f"Build command: {build}\n"
        f"Runner command: {run}\n"
        "The exact matrix, client source revisions, commands and environment are in run/manifest.json.\n"
        "Image proofs and raw RGB8 PPM captures are retained per attempt.\n"
    )
    with zipfile.ZipFile(output_zip, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
        for path, arcname in sorted(entries.items(), key=lambda item: item[1]):
            archive.write(path, arcname)
        archive.writestr("matrix.json", json.dumps(config, indent=2) + "\n")
        archive.writestr("REPRODUCE.txt", reproduction)

    hasher = hashlib.sha256()
    with output_zip.open("rb") as stream:
        while chunk := stream.read(1024 * 1024):
            hasher.update(chunk)
    digest = hasher.hexdigest()
    output_zip.with_suffix(output_zip.suffix + ".sha256").write_text(
        f"{digest}  {output_zip.name}\n", encoding="ascii"
    )
    return output_zip


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run_directory", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    archive_run(args.run_directory, args.output, Path(__file__).resolve().parents[1])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
