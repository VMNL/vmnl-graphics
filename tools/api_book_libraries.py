#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 VMNL contributors
# SPDX-License-Identifier: MIT

"""Stage snippet libraries without exposing old graphics builds or deleting Cargo outputs."""

import json
from pathlib import Path


def current_artifacts(target: Path, library: Path) -> dict[str, Path]:
    """Read the successful build's library artifacts without guessing Cargo's layout."""
    report = target / "api-book-artifacts.json"
    if not report.is_file():
        raise RuntimeError("missing Cargo artifact report; run just docs-api-check")
    artifacts = {library.name: library.resolve()}
    has_current_library = False
    has_successful_build = False
    for line in report.read_text(encoding="utf-8").splitlines():
        message = json.loads(line)
        if message.get("reason") == "build-finished":
            has_successful_build = message.get("success") is True
        if message.get("reason") != "compiler-artifact":
            continue
        crate = message["target"]
        filenames = [Path(filename).resolve() for filename in message["filenames"]]
        if crate["name"] == "vmnl_graphics":
            has_current_library |= library.resolve() in filenames
            continue
        if crate["name"] == "vmnl" or not set(crate["kind"]) & {
            "lib", "rlib", "dylib", "cdylib", "proc-macro",
        }:
            continue
        for artifact in filenames:
            if not artifact.is_file():
                raise RuntimeError(f"missing Cargo library artifact: {artifact}")
            previous = artifacts.get(artifact.name)
            if previous is not None and previous != artifact:
                raise RuntimeError(f"conflicting Cargo artifacts named {artifact.name}")
            artifacts[artifact.name] = artifact
    if not has_current_library or not has_successful_build:
        raise RuntimeError("Cargo artifact report must include a successful current graphics build")
    return artifacts


def stage_libraries(target: Path) -> Path:
    library = target / "debug/libvmnl_graphics.rlib"
    if not library.is_file():
        raise RuntimeError("missing current graphics library; build vmnl_graphics first")
    directory = target / "api-book-libs"
    if directory.is_symlink():
        raise RuntimeError("API-book library directory must not be a symlink")
    directory.mkdir(exist_ok=True)
    # This directory is owned by this staging operation. Only links may be replaced;
    # Cargo's actual build artifacts remain untouched.
    if any(not path.is_symlink() for path in directory.iterdir()):
        raise RuntimeError("unexpected non-symlink file in API-book library directory")
    artifacts = current_artifacts(target, library)
    for path in directory.iterdir():
        path.unlink()
    for name, artifact in artifacts.items():
        (directory / name).symlink_to(artifact)
    return directory


if __name__ == "__main__":
    stage_libraries(Path(__file__).resolve().parents[1] / "target")
