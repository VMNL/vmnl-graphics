# SPDX-FileCopyrightText: 2026 Naouel Bouhali
# SPDX-License-Identifier: MIT
"""Portable checks for Windows Vulkan setup, preflight and input-launch gating."""

import hashlib
import importlib.util
import io
import json
import subprocess
import sys
import tempfile
import unittest
import urllib.error
from contextlib import ExitStack
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

SPEC = importlib.util.spec_from_file_location("windows_vulkan", Path(__file__).parents[1] / "windows_vulkan.py")
assert SPEC is not None and SPEC.loader is not None
vulkan = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(vulkan)

SUMMARY = """Instance Extensions:
    VK_KHR_surface : extension revision = 25
    VK_KHR_win32_surface : extension revision = 6
Devices:
GPU0:
    deviceType = PHYSICAL_DEVICE_TYPE_CPU
    deviceName = llvmpipe (LLVM 21.1.7, 256 bits)
    driverName = llvmpipe
"""


class WindowsVulkanTests(unittest.TestCase):
    def test_digest_must_match_the_download_before_it_can_be_used(self) -> None:
        component = {"url": "https://example.invalid/component", "sha256": hashlib.sha256(b"expected").hexdigest()}
        for payload in [b"expected", b"changed"]:
            with self.subTest(payload=payload), tempfile.TemporaryDirectory() as directory:
                with patch.object(vulkan.urllib.request, "urlopen", return_value=io.BytesIO(payload)) as download:
                    destination = Path(directory) / "archive"
                    if payload == b"expected":
                        vulkan.download_verified(component, destination)
                        self.assertEqual(destination.read_bytes(), payload)
                    else:
                        with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                            vulkan.download_verified(component, destination)
                    request = download.call_args.args[0]
                    self.assertEqual(request.full_url, component["url"])
                    self.assertIn("vmnl-graphics-ci/", request.get_header("User-agent"))
                    self.assertIn("https://github.com/VMNL/vmnl-graphics", request.get_header("User-agent"))

    def test_download_failure_identifies_the_source_and_preserves_the_cause(self) -> None:
        url = "https://example.invalid/runtime.zip"
        failure = urllib.error.HTTPError(url, 403, "Forbidden", None, None)
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(vulkan.urllib.request, "urlopen", side_effect=failure),
        ):
            destination = Path(directory) / "runtime.zip"
            with self.assertRaises(OSError) as raised:
                vulkan.download_verified({"url": url, "sha256": "unused"}, destination)
            self.assertIn(url, str(raised.exception))
            self.assertIn("403", str(raised.exception))
            self.assertIs(raised.exception.__cause__, failure)
            self.assertFalse(destination.exists())

    def test_no_archive_is_extracted_if_either_pinned_digest_fails(self) -> None:
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(vulkan.platform, "system", return_value="Windows"),
            patch.object(vulkan.platform, "machine", return_value="AMD64"),
            patch.object(vulkan.shutil, "which", return_value="7z.exe"),
            patch.object(vulkan, "download_verified", side_effect=[None, ValueError("SHA-256 mismatch")]),
            patch.object(vulkan.zipfile, "ZipFile") as extract,
            patch.object(vulkan.subprocess, "run") as run,
        ):
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                vulkan.prepare(Path(directory) / "fresh")
            extract.assert_not_called()
            run.assert_not_called()

    def test_setup_rejects_other_hosts_and_stale_directories_before_downloading(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            with patch.object(vulkan.platform, "system", return_value="Linux"), patch.object(vulkan, "download_verified") as download:
                with self.assertRaisesRegex(ValueError, "native Windows x64"):
                    vulkan.prepare(Path(directory))
                download.assert_not_called()
            with (
                patch.object(vulkan.platform, "system", return_value="Windows"),
                patch.object(vulkan.platform, "machine", return_value="AMD64"),
                patch.object(vulkan.shutil, "which", return_value="7z.exe"),
                patch.object(vulkan, "download_verified") as download,
            ):
                with self.assertRaises(FileExistsError):
                    vulkan.prepare(Path(directory))
                download.assert_not_called()

    def test_environment_is_child_scoped_and_requires_loader_tools_and_icd(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            runtime = root / "runtime" / vulkan.RUNTIME_NAME / "x64"
            mesa = root / "mesa" / "x64"
            for path in [runtime / "vulkaninfo.exe", runtime / "vulkan-1.dll",
                         mesa / "lvp_icd.x86_64.json", mesa / "vulkan_lvp.dll"]:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch()
            inherited = {"VK_ICD_FILENAMES": "old-driver.json", "VK_LOADER_DRIVERS_SELECT": "hardware*"}
            with patch.dict(vulkan.os.environ, inherited):
                environment, info = vulkan.runtime_environment(root)
                self.assertEqual(info, runtime / "vulkaninfo.exe")
                self.assertEqual(environment["VK_DRIVER_FILES"], str(mesa / "lvp_icd.x86_64.json"))
                self.assertEqual(environment["VMNL_VULKAN_PROFILE"], "windows-lavapipe")
                self.assertNotIn("VK_ICD_FILENAMES", environment)
                self.assertNotIn("VK_LOADER_DRIVERS_SELECT", environment)
                self.assertEqual(vulkan.os.environ["VK_ICD_FILENAMES"], "old-driver.json")
            (runtime / "vulkan-1.dll").unlink()
            with self.assertRaisesRegex(ValueError, "component is missing"):
                vulkan.runtime_environment(root)

    def test_preflight_requires_surface_extensions_and_exactly_one_mesa_cpu_device(self) -> None:
        vulkan.validate_summary(SUMMARY)
        invalid = [
            SUMMARY.replace("VK_KHR_surface", "VK_KHR_other"),
            SUMMARY.replace("VK_KHR_win32_surface", "VK_KHR_other"),
            SUMMARY + "\nGPU1:\n deviceType = PHYSICAL_DEVICE_TYPE_CPU\n",
            SUMMARY.replace("PHYSICAL_DEVICE_TYPE_CPU", "PHYSICAL_DEVICE_TYPE_DISCRETE_GPU"),
            SUMMARY.replace("llvmpipe", "hardware-driver"),
        ]
        for summary in invalid:
            with self.subTest(summary=summary), self.assertRaises(ValueError):
                vulkan.validate_summary(summary)

    def test_valid_preflight_preserves_the_input_failure_and_software_evidence(self) -> None:
        environment = {"VK_DRIVER_FILES": "mesa/lvp_icd.x86_64.json"}
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(vulkan, "prepare", return_value=(environment, Path("vulkaninfo.exe"))),
            patch.object(vulkan.subprocess, "run", side_effect=[
                SimpleNamespace(returncode=0, stdout=SUMMARY, stderr="diagnostic"),
                SimpleNamespace(returncode=101),
            ]) as run,
            patch.object(vulkan, "temporary_driver_registration") as registration,
            patch("builtins.print"),
        ):
            output = Path(directory) / "evidence"
            self.assertEqual(vulkan.run(Path(directory) / "setup", output, ["python3", "input_test.py"]), 101)
            report = json.loads((output / "vulkan-preflight.json").read_text())
            self.assertEqual(report["status"], "PASS")
            self.assertEqual(report["input_exit_code"], 101)
            self.assertIs(report["qualified"], False)
            self.assertEqual(report["profile"], "windows-lavapipe")
            self.assertIn("diagnostic", (output / "vulkaninfo-summary.log").read_text())
            self.assertEqual(run.call_count, 2)
            self.assertIs(run.call_args.kwargs["env"], environment)
            registration.assert_not_called()

    def test_failure_at_each_preflight_stage_blocks_input_and_preserves_evidence(self) -> None:
        cases = [
            ("prepare", ValueError("missing component"), "missing component"),
            ("probe exit", SimpleNamespace(returncode=1, stdout="partial", stderr="driver error"), "exit code 1"),
            ("probe extensions", SimpleNamespace(returncode=0, stdout="no Vulkan extensions", stderr=""), "VK_KHR_surface"),
            ("probe timeout", subprocess.TimeoutExpired("vulkaninfo", 60, output=b"partial", stderr=b"driver error"), "timed out"),
        ]
        for stage, failure, reason in cases:
            setup_failed = stage == "prepare"
            with (
                self.subTest(stage=stage),
                tempfile.TemporaryDirectory() as directory,
                patch.object(vulkan, "prepare", side_effect=failure if setup_failed else None,
                             return_value=({"VK_DRIVER_FILES": "fixture"}, Path("vulkaninfo.exe"))) as prepare,
                patch.object(vulkan.subprocess, "run", side_effect=[failure]) as run,
                patch("builtins.print"),
            ):
                output = Path(directory) / "evidence"
                self.assertEqual(vulkan.run(Path(directory) / "setup", output, ["input"]), 2)
                evidence = output / "vulkan-preflight.json"
                report = json.loads(evidence.read_text())
                self.assertEqual(report["status"], "FAIL")
                self.assertIn(reason, report["reason"])
                self.assertIs(report["qualified"], False)
                self.assertNotIn("input_exit_code", report)
                summary = output / "vulkaninfo-summary.log"
                self.assertEqual(summary.is_file(), not setup_failed)
                if stage in ("probe exit", "probe timeout"):
                    self.assertIn("partial", summary.read_text())
                    self.assertIn("driver error", summary.read_text())
                previous_evidence = evidence.read_bytes()
                with self.assertRaisesRegex(ValueError, "already exists"):
                    vulkan.run(Path(directory) / "setup", output, ["input"])
                prepare.assert_called_once()
                self.assertEqual(run.call_count, 0 if setup_failed else 1)
                self.assertEqual(evidence.read_bytes(), previous_evidence)


class WindowsVulkanRegistrationTests(unittest.TestCase):
    def setUp(self) -> None:
        contexts = ExitStack()
        self.addCleanup(contexts.close)
        self.root = Path(contexts.enter_context(tempfile.TemporaryDirectory())).resolve()
        self.icd = self.root / "lvp_icd.x86_64.json"
        self.icd.write_text("{}")
        self.values = {"another-driver.json": (1, 4)}
        self.registry = MagicMock(
            HKEY_LOCAL_MACHINE="HKLM", KEY_QUERY_VALUE=1, KEY_SET_VALUE=2,
            KEY_WOW64_64KEY=256, REG_DWORD=4,
        )

        def query_value(key, name):
            if name not in self.values:
                raise FileNotFoundError(name)
            return self.values[name]

        self.registry.QueryValueEx.side_effect = query_value
        self.registry.SetValueEx.side_effect = lambda key, name, reserved, kind, value: self.values.__setitem__(name, (value, kind))
        self.registry.DeleteValue.side_effect = lambda key, name: self.values.pop(name)
        for context in (
            patch.dict(sys.modules, {"winreg": self.registry}),
            patch.object(vulkan.platform, "system", return_value="Windows"),
            patch.object(vulkan.platform, "machine", return_value="AMD64"),
            patch.dict(vulkan.os.environ, {"GITHUB_ACTIONS": "true", "RUNNER_ENVIRONMENT": "github-hosted"}),
            patch.object(vulkan, "prepare", return_value=({"VK_DRIVER_FILES": str(self.icd)}, Path("vulkaninfo.exe"))),
            patch("builtins.print"),
        ):
            contexts.enter_context(context)

    def test_registration_rejects_other_hosts_and_missing_manifests_before_registry_access(self) -> None:
        cases = [("Linux", "AMD64", "true", "github-hosted"),
                 ("Windows", "ARM64", "true", "github-hosted"),
                 ("Windows", "AMD64", "false", "github-hosted"),
                 ("Windows", "AMD64", "true", "self-hosted")]
        for system, machine, actions, runner in cases:
            with (
                self.subTest(system=system, machine=machine, actions=actions, runner=runner),
                patch.object(vulkan.platform, "system", return_value=system),
                patch.object(vulkan.platform, "machine", return_value=machine),
                patch.dict(vulkan.os.environ, {"GITHUB_ACTIONS": actions, "RUNNER_ENVIRONMENT": runner}),
                self.assertRaisesRegex(ValueError, "disposable GitHub-hosted Windows x64"),
            ):
                with vulkan.temporary_driver_registration(self.icd, {}):
                    self.fail("unsupported registration was allowed")
        self.icd.unlink()
        with self.assertRaisesRegex(ValueError, "existing absolute manifest"):
            with vulkan.temporary_driver_registration(self.icd, {}):
                self.fail("missing manifest was allowed")
        self.registry.CreateKeyEx.assert_not_called()

    def test_each_pipeline_exit_removes_only_its_registration(self) -> None:
        good_probe = SimpleNamespace(returncode=0, stdout=SUMMARY, stderr="")
        cases = [
            ("probe exit", SimpleNamespace(returncode=1, stdout="", stderr="no drivers"), None, 2),
            ("probe timeout", subprocess.TimeoutExpired("vulkaninfo", 60), None, 2),
            ("input success", good_probe, SimpleNamespace(returncode=0), 0),
            ("input failure", good_probe, SimpleNamespace(returncode=101), 101),
            ("input launch error", good_probe, FileNotFoundError("client missing"), 2),
        ]
        for stage, probe, child, expected_code in cases:
            outcomes = iter([probe, child])

            def execute(*args, **kwargs):
                self.assertEqual(self.values[str(self.icd)], (0, 4))
                outcome = next(outcomes)
                if isinstance(outcome, BaseException):
                    raise outcome
                return outcome

            with self.subTest(stage=stage), patch.object(vulkan.subprocess, "run", side_effect=execute) as run:
                output = self.root / stage
                self.assertEqual(vulkan.run(self.root, output, ["input"], register_driver=True), expected_code)
                report = json.loads((output / "vulkan-preflight.json").read_text())
                self.assertEqual(report["status"], "FAIL" if child is None else "PASS")
                self.assertEqual(report["driver_registration"]["status"], "REMOVED")
                self.assertEqual(report["driver_registration"]["manifest"], str(self.icd))
                self.assertEqual(self.values, {"another-driver.json": (1, 4)})
                self.assertEqual(run.call_count, 1 if child is None else 2)
        self.registry.CreateKeyEx.assert_called_with("HKLM", r"SOFTWARE\Khronos\Vulkan\Drivers", 0, 259)

    def test_existing_registration_is_preserved_and_prevents_execution(self) -> None:
        self.values[str(self.icd)] = (1, 4)
        with patch.object(vulkan.subprocess, "run") as run:
            self.assertEqual(vulkan.run(self.root, self.root / "report", ["input"], register_driver=True), 2)
        run.assert_not_called()
        self.registry.SetValueEx.assert_not_called()
        self.registry.DeleteValue.assert_not_called()
        self.assertEqual(self.values[str(self.icd)], (1, 4))

    def test_cleanup_failure_is_recorded_and_cannot_turn_into_success(self) -> None:
        self.registry.DeleteValue.side_effect = PermissionError("cleanup denied")
        with patch.object(vulkan.subprocess, "run", side_effect=[
            SimpleNamespace(returncode=0, stdout=SUMMARY, stderr=""), SimpleNamespace(returncode=0),
        ]):
            output = self.root / "report"
            self.assertEqual(vulkan.run(self.root, output, ["input"], register_driver=True), 2)
        report = json.loads((output / "vulkan-preflight.json").read_text())
        self.assertEqual(report["status"], "PASS")
        self.assertEqual(report["driver_registration"]["status"], "CLEANUP FAILED")
        self.assertIn("cleanup denied", report["cleanup_error"])


if __name__ == "__main__":
    unittest.main()
