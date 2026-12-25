# CodeEditor: no way to indent the continuation rows of a wrapped line

Draft of an issue for <https://github.com/anomalyco/rune>, not sent. Revision: `3ed4d2b45efce6b40c8e495059f2f972b6cf31e1`,
crate `rune-kit-core`. The change: `third_party/patches/0006-wrapped-rows-with-the-indent-of-their-line.patch`.

## Problem

`El::hanging_indent_leading_whitespace` makes a continuation row read as a part of its line, and the code blocks of the
Markdown view use it. `CodeEditor::wrap(true)` has no such option: the rows after the first one begin at column 0, so a
wrapped item of a nested list or a wrapped statement looks like a new one.

## Proposed change

`CodeEditor::wrap_to_indent(bool)`, off by default, passes `hanging_indent_leading_whitespace(0)` to the field when the
editor wraps.

What the patch leaves out: the line-number gutter measures its visual rows without the indent (`gutter/wrap_rows`), so
with `line_numbers(true)` a line whose indent adds a row would move the numbers below it. Our editor counts its rows
itself and has that gutter off. For everybody the measure has to take the indent too: the first row at the full
width, the rest at the width without the indent.

Our test: `crates/ui/src/editor/code_view/tests/wraps.rs`, `e40_rs11_the_rows_of_a_line_begin_under_its_first_letter`.
