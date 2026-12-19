# SPDX-FileCopyrightText: 2026 VMNL contributors
# SPDX-License-Identifier: MIT

import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "api_book_libraries", Path(__file__).parents[1] / "api_book_libraries.py")
libraries = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(libraries)


class LibraryStagingTests(unittest.TestCase):
    def write_report(self, target, dependencies, *, is_successful=True):
        messages = [{
            "reason": "compiler-artifact",
            "target": {"name": "vmnl_graphics", "kind": ["lib"]},
            "filenames": [str(target / "debug/libvmnl_graphics.rlib")],
        }]
        messages.extend({
            "reason": "compiler-artifact",
            "target": {"name": name, "kind": [kind]},
            "filenames": [str(path) for path in paths],
        } for name, kind, paths in dependencies)
        messages.append({"reason": "build-finished", "success": is_successful})
        (target / "api-book-artifacts.json").write_text(
            "\n".join(json.dumps(message) for message in messages) + "\n")

    def test_old_builds_are_excluded_and_cargo_outputs_are_preserved(self):
        with tempfile.TemporaryDirectory() as temporary:
            target = Path(temporary)
            deps = target / "debug/deps"
            deps.mkdir(parents=True)
            (target / "debug/libvmnl_graphics.rlib").write_text("current")
            old = deps / "libvmnl_graphics-old.rlib"
            old.write_text("old")
            (deps / "libvmnl_graphics-check.rmeta").write_text("metadata")
            (deps / "libvmnl-old.rlib").write_text("old facade")
            (deps / "libdependency.rlib").write_text("dependency")
            self.write_report(target, [
                ("dependency", "lib", [deps / "libdependency.rlib"]),
                ("vmnl", "lib", [deps / "libvmnl-old.rlib"]),
            ])
            directory = target / "api-book-libs"
            directory.mkdir()
            (directory / old.name).symlink_to(old)
            for _ in range(2):
                libraries.stage_libraries(target)
                self.assertEqual(sorted(path.name for path in directory.iterdir()),
                                 ["libdependency.rlib", "libvmnl_graphics.rlib"])
                self.assertEqual((directory / "libvmnl_graphics.rlib").read_text(), "current")
                self.assertEqual(old.read_text(), "old")

    def test_current_build_graph_supports_per_package_artifact_directories(self):
        with tempfile.TemporaryDirectory() as temporary:
            target = Path(temporary)
            dependency = target / "debug/build/dependency/current/out/libdependency-current.rlib"
            dependency.parent.mkdir(parents=True)
            dependency.write_text("current dependency")
            stale = dependency.with_name("libdependency-stale.rlib")
            stale.write_text("stale dependency")
            macro = target / "debug/build/derive/current/out/libderive-current.so"
            macro.parent.mkdir(parents=True)
            macro.write_text("current procedural macro")
            (target / "debug/libvmnl_graphics.rlib").write_text("current graphics")
            self.write_report(target, [
                ("dependency", "lib", [dependency]),
                ("derive", "proc-macro", [macro]),
                ("build_script_build", "custom-build", [target / "unused-build-script"]),
            ])
            directory = libraries.stage_libraries(target)
            self.assertEqual(sorted(path.name for path in directory.iterdir()), [
                dependency.name, macro.name, "libvmnl_graphics.rlib",
            ])
            self.assertEqual((directory / dependency.name).resolve(), dependency)
            self.assertEqual((directory / macro.name).resolve(), macro)
            self.assertEqual(stale.read_text(), "stale dependency")
            self.assertFalse((target / "debug/deps").exists())

    def test_failed_build_report_preserves_existing_links(self):
        with tempfile.TemporaryDirectory() as temporary:
            target = Path(temporary)
            (target / "debug").mkdir()
            library = target / "debug/libvmnl_graphics.rlib"
            library.write_text("current")
            directory = target / "api-book-libs"
            directory.mkdir()
            link = directory / "previous.rlib"
            link.symlink_to(library)
            self.write_report(target, [], is_successful=False)
            with self.assertRaisesRegex(RuntimeError, "successful current graphics build"):
                libraries.stage_libraries(target)
            self.assertTrue(link.is_symlink())
            self.assertEqual(link.read_text(), "current")

    def test_conflicting_names_are_rejected_before_replacing_links(self):
        with tempfile.TemporaryDirectory() as temporary:
            target = Path(temporary)
            (target / "debug").mkdir()
            library = target / "debug/libvmnl_graphics.rlib"
            library.write_text("current")
            first = target / "one/libdependency.rlib"
            second = target / "two/libdependency.rlib"
            for path in [first, second]:
                path.parent.mkdir()
                path.write_text("dependency")
            self.write_report(target, [("one", "lib", [first]), ("two", "lib", [second])])
            directory = target / "api-book-libs"
            directory.mkdir()
            link = directory / "previous.rlib"
            link.symlink_to(library)
            with self.assertRaisesRegex(RuntimeError, "conflicting Cargo artifacts"):
                libraries.stage_libraries(target)
            self.assertTrue(link.is_symlink())

    def test_unexpected_files_are_preserved(self):
        with tempfile.TemporaryDirectory() as temporary:
            target = Path(temporary)
            (target / "debug").mkdir()
            (target / "debug/libvmnl_graphics.rlib").write_text("current")
            directory = target / "api-book-libs"
            directory.mkdir()
            path = directory / "keep.txt"
            path.write_text("user data")
            with self.assertRaisesRegex(RuntimeError, "non-symlink"):
                libraries.stage_libraries(target)
            self.assertEqual(path.read_text(), "user data")
