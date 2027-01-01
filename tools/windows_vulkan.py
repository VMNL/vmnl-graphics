# SPDX-FileCopyrightText: 2026 Naouel Bouhali
# SPDX-License-Identifier: MIT
"""Prepare a pinned portable lavapipe profile for the disposable Windows CI runner."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import urllib.request
import zipfile
from contextlib import ExitStack, contextmanager
from pathlib import Path
from typing import Iterator

RUNTIME_VERSION = "1.4.370.0"
MESA_VERSION = "26.3.3"
RUNTIME_NAME = f"VulkanRT-X64-{RUNTIME_VERSION}-Components"
COMPONENTS = {
    "runtime": {
        "version": RUNTIME_VERSION,
        "url": f"https://sdk.lunarg.com/sdk/download/{RUNTIME_VERSION}/windows/{RUNTIME_NAME}.zip",
        "sha256": "c6da9e9a9cd77302e93fa4d1c5e1bbe7587abad80108d5dbebebe0d9ee9dd82f",
    },
    "mesa": {
        "version": MESA_VERSION,
        "url": f"https://github.com/pal1000/mesa-dist-win/releases/download/{MESA_VERSION}/mesa3d-{MESA_VERSION}-release-msvc.7z",
        "sha256": "13e1eac06eae95235d9fc539479e76249aae620073db2a9f3724c25a4d92f48c",
    },
}


def download_verified(component: dict[str, str], destination: Path) -> None:
    """Verify pinned bytes before any extraction or execution."""
    request = urllib.request.Request(component["url"], headers={
        "User-Agent": "vmnl-graphics-ci/1.0 (+https://github.com/VMNL/vmnl-graphics)",
    })
    try:
        with urllib.request.urlopen(request, timeout=60) as source:
            with destination.open("wb") as output:
                shutil.copyfileobj(source, output)
    except OSError as error:
        raise OSError(f"download failed for {component['url']}: {error}") from error
    actual = hashlib.sha256(destination.read_bytes()).hexdigest()
    if actual != component["sha256"]:
        raise ValueError(f"SHA-256 mismatch for {destination.name}: {actual}")


def runtime_environment(directory: Path) -> tuple[dict[str, str], Path]:
    """Scope DLL/ICD selection to the preflight and its child command."""
    runtime = directory / "runtime" / RUNTIME_NAME / "x64"
    mesa = directory / "mesa" / "x64"
    info = runtime / "vulkaninfo.exe"
    icd = mesa / "lvp_icd.x86_64.json"
    for path in [info, runtime / "vulkan-1.dll", icd, mesa / "vulkan_lvp.dll"]:
        if not path.is_file():
            raise ValueError(f"required portable Vulkan component is missing: {path}")
    environment = os.environ.copy()
    environment["PATH"] = os.pathsep.join([str(runtime), str(mesa), environment.get("PATH", "")])
    for name in ("VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES", "VK_LOADER_DRIVERS_SELECT",
                 "VK_LOADER_DRIVERS_DISABLE"):
        environment.pop(name, None)
    environment["VK_DRIVER_FILES"] = str(icd)
    environment["VK_LOADER_DEBUG"] = "error,warn"
    environment["VMNL_VULKAN_PROFILE"] = "windows-lavapipe"
    return environment, info


def prepare(directory: Path) -> tuple[dict[str, str], Path]:
    """Unpack into a fresh owned directory; never install or register system drivers."""
    if platform.system() != "Windows" or platform.machine().lower() not in ("amd64", "x86_64"):
        raise ValueError("portable Vulkan preparation requires native Windows x64")
    seven_zip = shutil.which("7z")
    if seven_zip is None:
        candidate = Path(os.environ.get("ProgramFiles", r"C:\Program Files")) / "7-Zip" / "7z.exe"
        if candidate.is_file():
            seven_zip = str(candidate)
    if seven_zip is None:
        raise ValueError("7z is required from the Windows runner image; nothing was installed")
    directory.mkdir(parents=True, exist_ok=False)
    runtime_zip, mesa_archive = directory / "runtime.zip", directory / "mesa.7z"
    download_verified(COMPONENTS["runtime"], runtime_zip)
    download_verified(COMPONENTS["mesa"], mesa_archive)
    # Both archive digests must match before any third-party content is expanded.
    with zipfile.ZipFile(runtime_zip) as archive:
        archive.extractall(directory / "runtime")
    subprocess.run([seven_zip, "x", str(mesa_archive), f"-o{directory / 'mesa'}", "-y"],
                   check=True, timeout=120)
    return runtime_environment(directory)


def validate_summary(summary: str) -> None:
    """Require one Mesa CPU device and advertised Win32 surface extensions."""
    for extension in ("VK_KHR_surface", "VK_KHR_win32_surface"):
        if not re.search(rf"\b{extension}\b", summary):
            raise ValueError(f"Vulkan preflight lacks required instance extension {extension}")
    if len(re.findall(r"^\s*GPU\d+:\s*$", summary, re.MULTILINE)) != 1:
        raise ValueError("Vulkan preflight requires exactly one explicitly selected device")
    if not re.search(r"\b(?:VK_)?PHYSICAL_DEVICE_TYPE_CPU\b", summary) or "llvmpipe" not in summary.lower():
        raise ValueError("Vulkan preflight did not identify the selected Mesa software CPU device")


@contextmanager
def temporary_driver_registration(icd: Path, evidence: dict[str, object]) -> Iterator[None]:
    """Own one registry value on the disposable hosted runner, never overwrite another."""
    if (platform.system() != "Windows" or platform.machine().lower() not in ("amd64", "x86_64")
            or os.environ.get("GITHUB_ACTIONS") != "true"
            or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted"):
        raise ValueError("driver registration requires a disposable GitHub-hosted Windows x64 runner")
    if not icd.is_absolute() or not icd.is_file():
        raise ValueError(f"driver registration requires an existing absolute manifest: {icd}")
    import winreg

    registry_path = r"SOFTWARE\Khronos\Vulkan\Drivers"
    access = winreg.KEY_QUERY_VALUE | winreg.KEY_SET_VALUE | winreg.KEY_WOW64_64KEY
    with winreg.CreateKeyEx(winreg.HKEY_LOCAL_MACHINE, registry_path, 0, access) as key:
        try:
            winreg.QueryValueEx(key, str(icd))
        except FileNotFoundError:
            pass
        else:
            raise ValueError(f"refusing to overwrite an existing Vulkan driver registration: {icd}")
        winreg.SetValueEx(key, str(icd), 0, winreg.REG_DWORD, 0)
        evidence.update(status="REGISTERED", key=registry_path, manifest=str(icd))
        try:
            yield
        finally:
            try:
                winreg.DeleteValue(key, str(icd))
            except OSError as error:
                evidence.update(status="CLEANUP FAILED", reason=str(error))
                raise
            evidence["status"] = "REMOVED"


def run(directory: Path, artifacts: Path, command: list[str], *, register_driver: bool = False) -> int:
    """Persist setup/preflight failure before allowing the input scenario to start."""
    artifacts.mkdir(parents=True, exist_ok=True)
    evidence = artifacts / "vulkan-preflight.json"
    if evidence.exists():
        raise ValueError(f"preflight evidence already exists: {evidence}; use a fresh artifact directory")
    report: dict[str, object] = {
        "schema_version": 1, "profile": "windows-lavapipe", "status": "NOT RUN",
        "qualified": False, "components": COMPONENTS,
        "scope": "portable loader, one Mesa CPU device and advertised Win32 surface extensions; not native input or presentation qualification",
    }
    registrations = ExitStack()
    registration_evidence: dict[str, object] = {"status": "NOT RUN"}
    if register_driver:
        report["driver_registration"] = registration_evidence
    result_code = 2
    try:
        if not command:
            raise ValueError("a child command is required after --")
        environment, info = prepare(directory)
        report["vulkaninfo"] = str(info)
        report["driver_manifest"] = environment["VK_DRIVER_FILES"]
        if register_driver:
            registrations.enter_context(temporary_driver_registration(
                Path(environment["VK_DRIVER_FILES"]), registration_evidence))
        result = subprocess.run([str(info), "--summary"], env=environment, capture_output=True,
                                text=True, encoding="utf-8", errors="replace", check=False, timeout=60)
        (artifacts / "vulkaninfo-summary.log").write_text(
            result.stdout + "\nSTDERR:\n" + result.stderr, encoding="utf-8")
        if result.returncode != 0:
            raise ValueError(f"vulkaninfo --summary failed with exit code {result.returncode}; see vulkaninfo-summary.log")
        validate_summary(result.stdout)
        report["status"] = "PASS"
        evidence.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print("Vulkan preflight passed for the explicit Mesa software profile; starting public input.", flush=True)
    except (OSError, ValueError, subprocess.SubprocessError, zipfile.BadZipFile) as error:
        if isinstance(error, subprocess.TimeoutExpired) and "vulkaninfo" in report:
            partial = [(value.decode("utf-8", errors="replace") if isinstance(value, bytes) else value or "")
                       for value in (error.stdout, error.stderr)]
            (artifacts / "vulkaninfo-summary.log").write_text(
                partial[0] + "\nSTDERR:\n" + partial[1], encoding="utf-8")
        report.update(status="FAIL", reason=str(error))
        evidence.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(f"Vulkan preparation/preflight failed: {error}", flush=True)
    else:
        try:
            child = subprocess.run(command, env=environment, check=False)
            report["input_exit_code"] = child.returncode
            result_code = child.returncode
        except OSError as error:
            report["input_error"] = str(error)
    finally:
        try:
            registrations.close()
        except OSError as error:
            report["cleanup_error"] = str(error)
            print(f"Vulkan driver registration cleanup failed: {error}", flush=True)
            result_code = 2
        evidence.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return result_code


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path, required=True)
    parser.add_argument("--register-driver", action="store_true",
                        help="temporarily register the ICD on a disposable GitHub-hosted Windows runner")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    return run(args.directory.resolve(), args.artifacts.resolve(), command, register_driver=args.register_driver)


if __name__ == "__main__":
    raise SystemExit(main())
