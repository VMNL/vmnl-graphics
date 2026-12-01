#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 VMNL contributors
# SPDX-License-Identifier: MIT

"""Check Markdown conventions using CommonMark block boundaries, without rewriting files."""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys

from markdown_it import MarkdownIt
from markdown_it.rules_inline.backticks import backtick

ROOT = Path(__file__).resolve().parents[1]
PARSER = MarkdownIt("commonmark").enable("table")


def code_with_source_lines(state, silent):
    """Keep the parser's code-span boundaries for source whitespace checks."""
    start, previous = state.pos, len(state.tokens)
    matched = backtick(state, silent)
    if matched and not silent and len(state.tokens) > previous:
        token = state.tokens[-1]
        if token.type == "code_inline":
            token.meta["source_lines"] = (state.src[:start].count("\n"),
                                          state.src[:state.pos].count("\n"))
    return matched


PARSER.inline.ruler.at("backticks", code_with_source_lines)


def markdown_files(root: Path) -> list[Path]:
    result = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z", "--cached", "--others",
         "--exclude-standard", "--", ":(icase)*.md"],
        check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    paths = {root / os.fsdecode(name) for name in result.stdout.split(b"\0") if name}
    return sorted(path for path in paths if path.exists() and not path.is_symlink())


def cells(line: str) -> list[str]:
    # A pipe preceded by an odd number of backslashes is literal cell content.
    parts, start = [], 0
    for index, character in enumerate(line):
        if character == "|":
            slashes = len(line[:index]) - len(line[:index].rstrip("\\"))
            if slashes % 2 == 0:
                parts.append(line[start:index])
                start = index + 1
    parts.append(line[start:])
    if line.startswith("|"):
        parts.pop(0)
    if line.endswith("|") and parts[-1] == "":
        parts.pop()
    return parts


def check_content(data: bytes, *, front_matter: bool = False,
                  warnings: list[tuple[int, str]] | None = None) -> list[tuple[int, str]]:
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        return [(1, "use UTF-8 text")]
    if text.startswith("<!-- Generated"):
        return []
    issues = []
    if "\r" in text:
        issues.append((1, "use LF line endings"))
    if not text.endswith("\n") or text.endswith("\n\n"):
        last_line = text.count("\n") + int(not text.endswith("\n"))
        issues.append((max(1, last_line), "end with exactly one newline"))
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    lines = text.split("\n")
    if lines[-1] == "":
        lines.pop()
    protected = set()
    # Metadata is opt-in: horizontal rules in ordinary Markdown must remain visible.
    front = re.match(r"\A---\n.*?\n(?:---|\.\.\.)(?:\n|$)", text, re.S) if front_matter else None
    if front:
        count = front[0].count("\n") + int(not front[0].endswith("\n"))
        protected.update(range(count))
        text = "\n" * count + text[front.end():]
    tokens = PARSER.parse(text)
    inline_code_lines = set()
    for token in tokens:
        if token.type in ("fence", "code_block", "html_block"):
            protected.update(range(*token.map))
        if token.type == "inline":
            for child in token.children:
                if child.type == "code_inline":
                    start, end = child.meta["source_lines"]
                    inline_code_lines.update(range(token.map[0] + start, token.map[0] + end))

    stack = []
    for token in tokens:
        if token.nesting == -1:
            stack.pop()
        if token.map:
            start, end = token.map
            quoted = any(parent.type == "blockquote_open" for parent in stack)
            if token.level == 0 and token.type in (
                    "heading_open", "bullet_list_open", "ordered_list_open", "table_open", "fence"):
                boundary = end
                while boundary > start and not lines[boundary - 1].strip():
                    boundary -= 1
                if start and lines[start - 1].strip():
                    issues.append((start + 1, "add a blank line before this block"))
                if boundary < len(lines) and lines[boundary].strip():
                    issues.append((boundary, "add a blank line after this block"))
            if token.type == "heading_open" and token.markup in ("=", "-"):
                issues.append((start + 1, "use ATX headings (#, ##, ###)"))
            if token.type == "list_item_open":
                if token.markup in ("+", "*"):
                    issues.append((start + 1, "use '- ' for unordered lists"))
                if token.markup == ")":
                    issues.append((start + 1, "use '1.' style ordered list markers"))
            if token.type == "table_open" and token.level == 0:
                count = len(cells(lines[start]))
                for index in range(start, end):
                    row = cells(lines[index])
                    if index == start + 1 and any(not re.fullmatch(r":?-{3,}:?", c.strip()) for c in row):
                        issues.append((index + 1, "use at least three hyphens in table separator cells"))
                    if len(row) != count:
                        issues.append((index + 1, "keep the same number of table cells in every row"))
            if token.type == "inline" and stack[-1].type == "paragraph_open" and not quoted:
                plain = not any(c.type in ("image", "hardbreak", "code_inline") for c in token.children)
                if plain and warnings is not None:
                    for index, content in zip(range(start, end), token.content.split("\n")):
                        if len(lines[index]) > 100 and len(content.split()) > 1:
                            warnings.append((index + 1, "prefer prose lines within 100 columns"))
        if token.nesting == 1:
            stack.append(token)
    for index, line in enumerate(lines):
        if index in protected:
            continue
        trailing = line[len(line.rstrip()):]
        if trailing and index not in inline_code_lines and (not line.strip() or trailing != "  "):
            issues.append((index + 1, "remove trailing whitespace (two-space hard breaks are allowed)"))
        if index and not line.strip() and not lines[index - 1].strip() and index - 1 not in protected:
            issues.append((index + 1, "use a single blank line between blocks"))
    return sorted(set(issues))


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="Git repository root")
    root = parser.parse_args(argv).root.resolve()
    try:
        files = markdown_files(root)
    except (OSError, subprocess.CalledProcessError) as error:
        print(f"{root}: cannot list Markdown files with Git: {error}", file=sys.stderr)
        return 1
    if not files:
        print(f"{root}: no Markdown files found", file=sys.stderr)
        return 1
    failed = 0
    for path in files:
        advisories = []
        try:
            issues = check_content(path.read_bytes(), front_matter=path.name == "SKILL.md", warnings=advisories)
        except OSError as error:
            issues = [(1, f"cannot read file: {error}")]
        for line, message in issues:
            print(f"{path.relative_to(root)}:{line}: {message}", file=sys.stderr)
        for line, message in advisories:
            print(f"{path.relative_to(root)}:{line}: warning: {message}", file=sys.stderr)
        failed += bool(issues)
    if failed:
        print(f"Markdown: {failed}/{len(files)} files failed; see docs/markdown_style.md", file=sys.stderr)
        return 1
    print(f"Markdown: {len(files)} files checked (generated files exempt)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
