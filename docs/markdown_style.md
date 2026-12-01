# Markdown style

This style applies to maintained Markdown in both `vmnl-audio` and `vmnl-graphics`, including README
files, guides, API reference pages, contribution rules and agent documentation. Each repository
keeps a copy of this guide so that it can be read independently.

## Content preservation

A formatting change preserves wording, language, punctuation, section order, heading levels, list
order and nesting, link labels and destinations, images, and table cell contents. Do not translate,
rewrite, rename files or headings, or update technical claims while formatting.

Keep code examples, commands, fence language annotations, HTML blocks and YAML front matter
unchanged. Preserve explicit line breaks: two trailing spaces or a backslash can be meaningful.

## Headings and spacing

- Use ATX headings (`#`, `##`, `###`) with a space before the title.
- Keep existing heading text and levels so that section links remain valid.
- Separate top-level headings, paragraphs, lists, fenced code blocks and tables with one blank line.
- Use one blank line between ordinary text blocks; avoid consecutive empty lines outside literal
  content such as code, HTML and front matter.
- Use UTF-8 text, LF line endings and exactly one final newline.
- Remove trailing whitespace except the two spaces used for an explicit Markdown line break.

## Paragraphs and lists

Prefer wrapping ordinary prose at 100 columns, including list indentation. This is advisory:
long prose produces a warning and does not fail validation. A source newline within a paragraph
is a soft break; it does not start a new paragraph. Keep inline code spans intact.

Long URLs and other indivisible tokens may exceed 100 columns. Tables, headings, code blocks, HTML,
front matter, image paragraphs, blockquotes and paragraphs containing inline code or explicit hard
breaks are exempt from prose-width warnings.

Use `- ` for unordered list items and `1.`, `2.`, etc. for ordered steps. Prefer aligning continuation
lines with the item's text for readability. Exact source indentation is not enforced; CommonMark
determines list structure. Preserve existing nesting and item numbers.

```markdown
- First item with a continuation that remains part of the same item.
  Continuation text starts under the first character of the item.
- Second item.

1. First step.
2. Second step.
```

## Tables

Prefer leading and trailing pipes and spaces around cells for readability. Both padded and compact
tables are accepted, with or without outer pipes. Use at least three hyphens in separator cells and
keep the same number of cells in each row. Preserve alignment colons and escaped pipes. Keep each
row on one source line.

```markdown
| Name | Meaning |
| --- | --- |
| `value` | Existing description |
```

## Links and code

Use relative links for local documentation. Keep existing destinations and fragments unchanged
during formatting. Keep inline code between backticks, and retain fenced and indented code exactly
as written. Formatting prose must not change a command or Rust example.

## Generated files

Files beginning with a generated-file notice are exempt from manual formatting. Their generator owns
their layout; run an update only when the underlying inventory intentionally changes. This includes
API snapshots, symbol and method indexes, and the graphics GLFW inventory and window compatibility
matrix. Build outputs and third-party documentation are outside this scope.

## Automated checks

Prepare the pinned parser through [the build guide](build.md#markdown-checker-setup), then run
`just test-markdown` using Python 3.10+ and Git. It runs the checker's regression tests and then
`python3 tools/check_markdown.py`. The check is read-only, reports `file:line:rule` diagnostics,
and exits with a nonzero status for violations or an empty Markdown inventory. It is included
in `just validate` and the CI Quality job.

Git selects tracked and untracked, unignored Markdown files, including hidden agent guides and
mixed-case extensions. The exact command is:

```sh
git ls-files -z --cached --others --exclude-standard -- ':(icase)*.md'
```

The checker handles NUL-separated paths, deduplicates entries and skips deleted files and symlinks.
Ignored drafts such as `sandbox/*.md` are not checked unless tracked. There is no separate directory
exclusion list. Generated-file notices still exempt their files from style checks.

The root `.gitattributes` rule `*.[mM][dD] text eol=lf` keeps Markdown checkouts in LF even with
`core.autocrlf=true`. It does not rewrite an already-existing worktree; the checker still rejects
CRLF bytes. The checkout regression verifies the rule using a temporary Git repository.

The checker enforces UTF-8/LF, the final newline, trailing whitespace outside literal content,
blank-line spacing, ATX heading style, list markers, and top-level table separators and cell counts.
Prose-width warnings never change the exit status. Exact list indentation and table padding do not
fail checks.

CommonMark parsing supplies code, HTML, list and blockquote boundaries, including source lines
inside multiline inline code. Front matter is exempt only in `SKILL.md` metadata files, without
shifting line numbers. Other Markdown is parsed normally even when it starts with horizontal rules.
Hashtags such as `#tag` are prose, not inferred headings. The parser handles quoted code and list
fences without extending their scope beyond their container. The checker does not rewrite documents
or validate meaning.
Link/anchor validity and preservation of existing wording, examples and section order remain
part of documentation checks and review.

## Reviewing a formatting change

Compare the Markdown structure and inline content before and after formatting. Text may differ only
in soft whitespace; headings, lists, links, images, table contents and literal blocks must retain
their meaning and order. Check that formatting a second time produces no further changes.

Check local links and anchors, and verify that generated files and code examples remain unchanged.
Follow [the contribution guide](../CONTRIBUTING.md#before-submission) for applicable documentation
checks. A formatting-only change does not require runtime or hardware validation.
