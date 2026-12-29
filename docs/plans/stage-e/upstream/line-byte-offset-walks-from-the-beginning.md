# HighlightSession: `line_byte_offset` of a live session adds up every line before it

Draft of an issue for <https://github.com/anomalyco/rune>, not sent. Revision: `3ed4d2b45efce6b40c8e495059f2f972b6cf31e1`,
crate `rune-highlights`, `session/query.rs`. There is no patch: our code does without the call now.

## Problem

`HighlightSession::line_byte_offset(line)` of `Engine::Live` goes from line 0 to `line` and adds the lengths. The other
engines answer from a table. Who asks for the tokens of every line and for its place, in order, pays the square of the
number of lines: a TypeScript file of 100 thousand lines (3.7 MB) took 76 s in a build with `opt-level = 1` for Rune, and
0.45 s when the caller counts the place itself. Nothing in the documentation of the method says that it is not constant.

## Proposed change

Either of the two:

- a table of the beginnings of the lines beside the live engine, made anew after an edit from the edited line on;
- a sentence in the documentation, and an iterator over the lines with their places (`lines()` with `start`, `ending`).

Our place: `crates/ui/src/editor/code.rs`, `tokens`; the test `qa1_git3_the_difference_of_100_thousand_lines_keeps_the_memory_down`.
