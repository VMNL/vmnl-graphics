# SPDX-FileCopyrightText: 2026 VMNL contributors
# SPDX-License-Identifier: MIT

"""Regression coverage for Markdown rules, literal regions, discovery and CLI failures."""

import contextlib
import importlib.util
import io
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "check_markdown", Path(__file__).resolve().parents[1] / "check_markdown.py")
assert SPEC is not None and SPEC.loader is not None
markdown = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(markdown)


class ConventionTests(unittest.TestCase):
    def check(self, text, **options):
        return markdown.check_content(text.encode("utf-8"), **options)

    def test_valid_document_and_aligned_nested_list(self):
        self.assertEqual(self.check(
            "# Guide\n\nÉcriture Unicode.\n\n- Parent\n  continuation.\n  - Child\n"
            "    child continuation.\n\n  parent continuation.\n\n1. First.\n"
            "   continuation.\n2. Second.\n\n| Name | Value |\n| :--- | ---: |\n"
            "| `x` | a \\| b |\n"), [])

    def test_reports_rule_and_exact_line(self):
        self.assertIn((3, "use '- ' for unordered lists"), self.check("# Guide\n\n* Item\n"))

    def test_rejects_invalid_bytes_line_endings_and_final_newline(self):
        for data in (b"\xff", b"# Guide\r\n", b"# Guide", b"# Guide\n\n", b""):
            with self.subTest(data=data):
                self.assertTrue(markdown.check_content(data))

    def test_rejects_spacing_headings_and_list_markers(self):
        for text in ("# Guide\nText\n", "Text\n\n\nText\n",
                     "Title\n=====\n", "Text \n", "Text\t\n", "Text   \n",
                     "+ Item\n", "1) Item\n", "Text\n- Item\n"):
            with self.subTest(text=text):
                self.assertTrue(self.check(text))

    def test_long_prose_is_advisory_and_literal_paragraphs_are_exempt(self):
        warnings = []
        self.assertEqual(self.check("word " * 21 + "end\n", warnings=warnings), [])
        self.assertEqual(warnings, [(1, "prefer prose lines within 100 columns")])
        for text in ("https://example.com/" + "a" * 120 + "\n",
                     "- `" + "a b " * 35 + "`\n",
                     "`" + "a b " * 35 + "`.\n",
                     "(`" + "a b " * 35 + "`)\n"):
            with self.subTest(text=text):
                warnings = []
                self.assertEqual(self.check(text, warnings=warnings), [])
                self.assertEqual(warnings, [])

    def test_valid_list_indentation_is_left_to_commonmark(self):
        for source in ("- - Text\n    continuation\n", "- Item\n continuation\n",
                       "- Item\nlazy continuation\n", "- 1. Text\n     continuation\n"):
            with self.subTest(source=source):
                self.assertEqual(self.check(source), [])

    def test_exempts_entire_image_and_hardbreak_paragraphs_from_wrapping(self):
        long = "word " * 30 + "end"
        for marker in ("![caption](image.png)", "hard break  ", "hard break\\"):
            with self.subTest(marker=marker):
                warnings = []
                self.assertEqual(self.check(long + "\n" + marker + "\ncontinued\n", warnings=warnings), [])
                self.assertEqual(warnings, [])

    def test_wrapping_exceptions_do_not_leak_between_list_items(self):
        for first in ("- ![caption](image.png)\n", "- Hard break  \n"):
            warnings = []
            self.assertEqual(self.check(first + "- " + "word " * 30 + "end\n", warnings=warnings), [])
            self.assertEqual(warnings, [(2, "prefer prose lines within 100 columns")])

    def test_horizontal_rules_are_not_list_items(self):
        self.assertEqual(self.check("# Guide\n\n* * *\n\n---\n"), [])

    def test_blockquote_and_github_reference_continuation(self):
        self.assertEqual(self.check(
            "> " + "word " * 30 + "end\n\nSee [CI run\n#12345](https://example.com).\n"), [])
        self.assertEqual(self.check("- See [CI run\n  #12345](https://example.com).\n"), [])

    def test_tables_allow_padding_and_require_consistent_cells(self):
        for table in ("| A | B |\n| -- | --- |\n", "| A | B |\n| --- | --- |\n| a |\n",
                      "Text\n| A | B |\n| --- | --- |\n",
                      "| A | B |\n| --- | --- |\nText\n"):
            with self.subTest(table=table):
                self.assertTrue(self.check(table))
        for table in ("| A    | B    |\n| ---- | ---- |\n| text | text |\n",
                      "|A|B|\n|:-----|-----:|\n|a|b|\n",
                      "A | B\n--- | ---\na | b\n"):
            with self.subTest(table=table):
                self.assertEqual(self.check(table), [])
        self.assertEqual(self.check("| A | B |\n| --- | --- |\n| a | " + "b" * 150 + " |\n"), [])

    def test_escaped_table_pipes_respect_backslash_parity(self):
        self.assertEqual(markdown.cells(r"| a \| b | c |"), [r" a \| b ", " c "])
        self.assertEqual(markdown.cells(r"| a \\| b |"), [" a \\\\", " b "])

    def test_preserves_fenced_code_longer_fences_and_embedded_shorter_fences(self):
        for opener, closer in (("```rust", "```"), ("~~~~", "~~~~~"),
                               ("````markdown", "````")):
            with self.subTest(opener=opener):
                text = "# Guide\n\n" + opener + "\n#NoSpace\n\n\n* literal   \n" + "x" * 130
                if opener.startswith("````"):
                    text += "\n```\nText\n```"
                self.assertEqual(self.check(text + "\n" + closer + "\n"), [])
        self.assertTrue(self.check("Text\n```text\ncode\n```\n"))
        self.assertTrue(self.check("```text\ncode\n```\nText\n"))

    def test_nested_fenced_and_indented_code_remain_literal(self):
        self.assertEqual(self.check(
            "- Example:\n\n  ```text\n  * literal   \n\n\n  #NoSpace\n  ```\n"
            "\n- Other:\n\n      * literal   \n\n      #NoSpace\n"), [])
        self.assertEqual(self.check("    * literal   \n\n\n    #NoSpace\n"), [])
        self.assertEqual(self.check("- ```text\n  * literal   \n  ```\n"), [])

    def test_front_matter_html_and_comments_are_preserved(self):
        self.assertEqual(self.check("---\ndescription: " + "word " * 30 +
                                    "\n---\n\n# Guide\n", front_matter=True), [])
        for literal in ("<div>\n* literal   \n",
                        "<custom-tag>\n* literal   \n",
                        "<!--\n#NoSpace\n\n\n-->\n",
                        "<script>\n\n\n#NoSpace\n</script>\n"):
            with self.subTest(literal=literal):
                self.assertEqual(self.check(literal + "\n# Guide\n"), [])

    def test_unicode_separators_do_not_shift_source_line_numbers(self):
        for separator in ("\u2028", "\u0085"):
            with self.subTest(separator=separator):
                front = f"---\ndescription: first{separator}second\n---"
                self.assertEqual(self.check(front + "\n\n# Guide\n", front_matter=True), [])
                self.assertEqual(
                    self.check(front + "\n\n# Guide\n\n* Bad marker\n", front_matter=True),
                    [(7, "use '- ' for unordered lists")],
                )
                self.assertEqual(self.check(front, front_matter=True),
                                 [(3, "end with exactly one newline")])
                self.assertEqual(self.check(f"first{separator}second"),
                                 [(1, "end with exactly one newline")])

    def test_generated_documents_are_owned_by_generators(self):
        self.assertEqual(self.check("<!-- Generated by tool; do not edit. -->\n#Title\n\n\n"), [])

    def test_indented_prose_after_list_is_checked_as_prose(self):
        self.assertEqual(self.check("  - Item.\n\n  A separate paragraph.\n"), [])
        warnings = []
        self.assertEqual(self.check("  - Item.\n\n  " + "word " * 30 + "end\n", warnings=warnings), [])
        self.assertEqual(warnings, [(3, "prefer prose lines within 100 columns")])

    def test_indentation_cannot_turn_a_paragraph_continuation_into_code(self):
        warnings = []
        self.assertEqual(self.check("A paragraph.\n    " + "word " * 30 + "end\n", warnings=warnings), [])
        self.assertEqual(warnings, [(2, "prefer prose lines within 100 columns")])

    def test_quoted_fenced_code_preserves_trailing_spaces(self):
        for source in ("> ```text\n> trailing   \n> ```\n",
                       ">     trailing   \n>     code\n",
                       "> > ~~~text\n> > trailing\t\n> > ~~~\n",
                       "> - Example:\n>\n>   ```text\n>   trailing   \n>   ```\n"):
            with self.subTest(source=source):
                self.assertEqual(self.check(source), [])

    def test_unclosed_list_fence_does_not_hide_following_prose(self):
        source = "- Example:\n\n  ```text\n  code\n\n" + "outside " * 20 + "end\n"
        warnings = []
        self.assertEqual(self.check(source, warnings=warnings), [])
        self.assertEqual(warnings, [(6, "prefer prose lines within 100 columns")])
        self.assertTrue(self.check(source.rstrip("\n") + "   \n"))

    def test_multiline_inline_code_preserves_only_its_own_trailing_spaces(self):
        for source in ("`first   \nsecond`\n", "``first `tick`   \nsecond``\n",
                       "- `first   \n  second`\n", "> `first   \n> second`\n"):
            with self.subTest(source=source):
                self.assertEqual(self.check(source), [])
        for source in ("`short` outside   \n", "`first   \nsecond` outside   \n",
                       "Text   \n`next\nend`\n", "\\`first   \nsecond`\n"):
            with self.subTest(source=source):
                self.assertTrue(self.check(source))

    def test_horizontal_rules_do_not_mask_prose_or_style_errors(self):
        source = "---\n\n" + "word " * 30 + "end\n\n* Bad marker\n\n---\n"
        warnings = []
        self.assertIn((5, "use '- ' for unordered lists"), self.check(source, warnings=warnings))
        self.assertEqual(warnings, [(3, "prefer prose lines within 100 columns")])

    def test_hashtags_are_prose_rather_than_inferred_headings(self):
        self.assertEqual(self.check("A paragraph about #tags.\n#tag\n"), [])


class DiscoveryAndCliTests(unittest.TestCase):
    def init_repository(self, root):
        subprocess.run(["git", "init", "-q", str(root)], check=True)

    def test_git_selects_tracked_unignored_and_case_insensitive_paths(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.init_repository(root)
            (root / ".gitignore").write_text("target/\nvendor/\nnode_modules/\nthird_party/\nsandbox/*.md\nignored.md\n")
            names = ["new guide.md", ".agents/guide.MD", "docs/guide.mD",
                     "target/output.md", "examples/target/output.md", ".git/hidden.md",
                     "vendor/README.md", "third_party/README.md", "node_modules/README.md",
                     "sandbox/draft.md", "ignored.md"]
            expected = [".agents/guide.MD", "docs/guide.mD", "ignored.md", "new guide.md"]
            if os.name != "nt":
                names.append("docs/line\nbreak.Md")
                expected.append("docs/line\nbreak.Md")
            for name in names:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("# Guide\n", encoding="utf-8")
            subprocess.run(["git", "-C", directory, "add", "-f", "ignored.md"], check=True)
            self.assertEqual([p.relative_to(root).as_posix() for p in markdown.markdown_files(root)],
                             sorted(expected))
            (root / "sandbox/draft.md").write_text("* Invalid ignored draft   \n")
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as error:
                self.assertEqual(markdown.main(["--root", directory]), 0)
                self.assertEqual(error.getvalue(), "")
                (root / "ignored.md").write_text("* Invalid tracked file\n")
                self.assertEqual(markdown.main(["--root", directory]), 1)
                self.assertIn("ignored.md:1:", error.getvalue())

    def test_markdown_looking_ignore_file_is_not_selected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.init_repository(root)
            (root / ".gitignore").write_text("*.md\n")
            (root / "ignored.md").write_text("invalid Markdown\n")
            self.assertEqual(markdown.markdown_files(root), [])

    def test_attributes_keep_markdown_lf_with_autocrlf_enabled(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.init_repository(root)
            subprocess.run(["git", "-C", directory, "config", "core.autocrlf", "true"], check=True)
            (root / ".gitattributes").write_bytes((markdown.ROOT / ".gitattributes").read_bytes())
            names = ["lower.md", "upper.MD", "mixed-lower.mD", "mixed-upper.Md"]
            for name in names:
                (root / name).write_bytes(b"# Guide\n\nParagraph.\n")
            subprocess.run(["git", "-C", directory, "add", ".gitattributes", *names], check=True,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            for name in names:
                (root / name).unlink()
            subprocess.run(["git", "-C", directory, "checkout-index", "--all"], check=True)
            for name in names:
                self.assertEqual((root / name).read_bytes(), b"# Guide\n\nParagraph.\n")
                self.assertEqual(markdown.check_content((root / name).read_bytes()), [])

    def test_cli_exit_status_diagnostics_and_no_mutation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.init_repository(root)
            path = root / "guide.md"
            for data, status in ((b"# Guide\n", 0), (b"# Guide\n\n* Item\n", 1)):
                with self.subTest(data=data):
                    path.write_bytes(data)
                    output, error = io.StringIO(), io.StringIO()
                    with contextlib.redirect_stdout(output), contextlib.redirect_stderr(error):
                        self.assertEqual(markdown.main(["--root", directory]), status)
                    self.assertEqual(path.read_bytes(), data)
                    if status:
                        self.assertIn("guide.md:3:", error.getvalue())
                    else:
                        self.assertIn("1 files checked", output.getvalue())

    def test_cli_reports_width_warnings_without_failing_or_rewriting(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.init_repository(root)
            path = root / "guide.md"
            data = ("word " * 30 + "end\n").encode()
            path.write_bytes(data)
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as error:
                self.assertEqual(markdown.main(["--root", directory]), 0)
            self.assertIn("guide.md:1: warning:", error.getvalue())
            self.assertEqual(path.read_bytes(), data)

    def test_front_matter_exemption_is_only_enabled_for_skill_metadata(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.init_repository(root)
            data = b"---\nname: example\ndescription: metadata\n---\n\n# Guide\n"
            (root / "SKILL.md").write_bytes(data)
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(markdown.main(["--root", directory]), 0)
                (root / "guide.md").write_bytes(data)
                self.assertEqual(markdown.main(["--root", directory]), 1)

    def test_empty_root_fails_instead_of_passing_without_checks(self):
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stderr(io.StringIO()):
            self.init_repository(Path(directory))
            self.assertEqual(markdown.main(["--root", directory]), 1)

    def test_non_git_root_fails_with_a_diagnostic(self):
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stderr(io.StringIO()) as error:
            self.assertEqual(markdown.main(["--root", directory]), 1)
            self.assertIn("cannot list Markdown files with Git", error.getvalue())


if __name__ == "__main__":
    unittest.main()
