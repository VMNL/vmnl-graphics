#!/usr/bin/env python3
"""Fetch pinned graphics libraries and build the issue #125 Linux clients in target/."""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import tarfile
import urllib.request
from pathlib import Path
from typing import Any


REPOSITORY = Path(__file__).resolve().parents[1]
PINNED = {
    "raylib": ("raysan5/raylib", "02566453880e06bec97f5b8160fa6fe1e98397ca"),
    "sfml": ("SFML/SFML", "8835b6b955c96fa1ad1278a8dae6f05c4143effc"),
    "sdl": ("libsdl-org/SDL", "f00dc919ca35b9756316e86c4777392de442f9b2"),
}


def run(command: list[str], *, cwd: Path | None = None) -> None:
    print("+", " ".join(command), flush=True)
    subprocess.run(command, cwd=cwd, check=True)


def source_tree(name: str, source_root: Path, download_root: Path) -> Path:
    repository, revision = PINNED[name]
    destination = source_root / name
    if destination.exists():
        return destination
    download_root.mkdir(parents=True, exist_ok=True)
    archive = download_root / f"{name}-{revision}.tar.gz"
    if not archive.exists():
        url = f"https://codeload.github.com/{repository}/tar.gz/{revision}"
        print(f"Downloading {name} {revision} from {url}", flush=True)
        with urllib.request.urlopen(url, timeout=60) as response, archive.open("wb") as output:
            shutil.copyfileobj(response, output)

    extraction_root = source_root / f".{name}-extract"
    extraction_root.mkdir(parents=True, exist_ok=True)
    with tarfile.open(archive, "r:gz") as bundle:
        root = extraction_root.resolve()
        for member in bundle.getmembers():
            candidate = (extraction_root / member.name).resolve()
            if not candidate.is_relative_to(root):
                raise ValueError(f"unsafe source archive path: {member.name}")
        bundle.extractall(extraction_root)
    extracted = [path for path in extraction_root.iterdir() if path.is_dir()]
    if len(extracted) != 1:
        raise RuntimeError(f"expected one root directory in {archive}")
    source_root.mkdir(parents=True, exist_ok=True)
    extracted[0].rename(destination)
    extraction_root.rmdir()
    return destination


def cmake_build(source: Path, build: Path, prefix: Path, options: list[str], parallel: int) -> dict[str, list[str]]:
    build.parent.mkdir(parents=True, exist_ok=True)
    configure = [
        "cmake", "-S", str(source), "-B", str(build),
        "-DCMAKE_BUILD_TYPE=Release", f"-DCMAKE_INSTALL_PREFIX={prefix}", *options,
    ]
    build_command = ["cmake", "--build", str(build), "--target", "install", "--config", "Release",
                     "--parallel", str(parallel)]
    run(configure)
    run(build_command)
    return {"configure": configure, "build": build_command}


def installed_library(prefix: Path, name: str) -> Path:
    matches = sorted(path for path in prefix.rglob(name) if path.is_file() or path.is_symlink())
    if not matches:
        raise FileNotFoundError(f"installed shared library {name} was not found under {prefix}")
    return matches[0].parent


def build_clients(work_root: Path, prefix: Path, output: Path, parallel: int) -> dict[str, Any]:
    source_root = work_root / "sources"
    download_root = work_root / "downloads"
    build_root = work_root / "build"
    raylib = source_tree("raylib", source_root, download_root)
    sfml = source_tree("sfml", source_root, download_root)
    sdl = source_tree("sdl", source_root, download_root)

    dependency_commands = {}
    dependency_commands["raylib"] = cmake_build(raylib, build_root / "raylib", prefix, [
        "-DBUILD_SHARED_LIBS=ON", "-DPLATFORM=Desktop", "-DOPENGL_VERSION=3.3",
        "-DBUILD_EXAMPLES=OFF", "-DSUPPORT_MODULE_RAUDIO=OFF", "-DUSE_EXTERNAL_GLFW=OFF",
        "-DGLFW_BUILD_WAYLAND=OFF", "-DGLFW_BUILD_X11=ON",
    ], parallel)
    dependency_commands["sfml"] = cmake_build(sfml, build_root / "sfml", prefix, [
        "-DBUILD_SHARED_LIBS=ON", "-DSFML_BUILD_AUDIO=OFF", "-DSFML_BUILD_NETWORK=OFF",
        "-DSFML_BUILD_EXAMPLES=OFF", "-DSFML_BUILD_TEST_SUITE=OFF",
        "-DSFML_USE_SYSTEM_DEPS=ON",
    ], parallel)
    dependency_commands["sdl"] = cmake_build(sdl, build_root / "sdl", prefix, [
        "-DSDL_SHARED=ON", "-DSDL_STATIC=OFF", "-DSDL_TESTS=OFF", "-DSDL_AUDIO=OFF",
        "-DSDL_VULKAN=ON", "-DSDL_RENDER_VULKAN=ON", "-DSDL_X11=ON", "-DSDL_WAYLAND=OFF",
        "-DSDL_X11_XSCRNSAVER=OFF", "-DSDL_X11_XTEST=OFF",
    ], parallel)

    raylib_lib = installed_library(prefix, "libraylib.so")
    sfml_lib = installed_library(prefix, "libsfml-graphics.so")
    sdl_lib = installed_library(prefix, "libSDL3.so")
    output.mkdir(parents=True, exist_ok=True)
    cxx = os.environ.get("CXX", "g++")
    cxx_version = subprocess.check_output([cxx, "--version"], text=True).splitlines()[0]
    cmake_version = subprocess.check_output(["cmake", "--version"], text=True).splitlines()[0]
    client_dir = REPOSITORY / "benchmarks" / "clients"
    commands = {
        "raylib-6.2": [cxx, "-O3", "-DNDEBUG", "-Wall", "-Wextra", "-std=c++20",
                       "-I", str(client_dir), "-I", str(prefix / "include"),
                       str(client_dir / "raylib_62.cpp"), "-L", str(raylib_lib),
                       f"-Wl,-rpath,{raylib_lib}", "-lraylib", "-lGL", "-o", str(output / "raylib_62")],
        "sfml-3.1.0": [cxx, "-O3", "-DNDEBUG", "-Wall", "-Wextra", "-std=c++20",
                       "-I", str(client_dir), "-I", str(prefix / "include"),
                       str(client_dir / "sfml_310.cpp"), "-L", str(sfml_lib),
                       f"-Wl,-rpath,{sfml_lib}", "-lsfml-graphics", "-lsfml-window",
                       "-lsfml-system", "-lGL", "-o", str(output / "sfml_310")],
        "sdl-3.4.20": [cxx, "-O3", "-DNDEBUG", "-Wall", "-Wextra", "-std=c++20",
                       "-I", str(client_dir), "-I", str(prefix / "include"),
                       "-I", str(sdl / "src" / "video" / "khronos"),
                       str(client_dir / "sdl_3420.cpp"), "-L", str(sdl_lib),
                       f"-Wl,-rpath,{sdl_lib}", "-lSDL3", "-o", str(output / "sdl_3420")],
    }
    for command in commands.values():
        run(command, cwd=REPOSITORY)
    manifest = {
        "schema_version": 1,
        "protocol": "rect-grid-v1",
        "build_type": "Release",
        "cmake_version": cmake_version,
        "cxx": cxx,
        "cxx_version": cxx_version,
        "dependency_build_commands": dependency_commands,
        "clients": {
            name: {"repository": PINNED[key][0], "source_revision": PINNED[key][1],
                   "command": command}
            for (name, command), key in zip(commands.items(), ("raylib", "sfml", "sdl"), strict=True)
        },
    }
    (output / "build-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return manifest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work-root", type=Path, default=REPOSITORY / "target" / "benchmark-build")
    parser.add_argument("--install-prefix", type=Path)
    parser.add_argument("--output", type=Path, default=REPOSITORY / "target" / "benchmark-clients")
    parser.add_argument("--parallel", type=int, default=max(1, os.cpu_count() or 1))
    args = parser.parse_args()
    if args.parallel < 1:
        parser.error("--parallel must be positive")
    prefix = args.install_prefix or args.work_root / "prefix"
    build_clients(args.work_root.resolve(), prefix.resolve(), args.output.resolve(), args.parallel)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
