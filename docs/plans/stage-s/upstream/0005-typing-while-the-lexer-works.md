# CodeEditor: a keystroke decodes every line of the document while the lexer is pending

Draft of an issue for <https://github.com/anomalyco/rune>, not sent. Revision: `3ed4d2b45efce6b40c8e495059f2f972b6cf31e1`,
crate `rune-kit-core`. The change: `third_party/patches/0005-typing-while-the-lexer-works.patch`; it needs the change of
`0004-colors-of-an-edit-after-the-pending-line.md`.

## Problem

A keystroke in a settled document decodes the lines the lexer went over. In a pending one it decodes much more:

- An edit after the pending cursor makes `cursor..line_count` dirty. `splice_session_lines` asks the session for the
  highlights, the text and the line ending of each of these lines, although all of them but the first 4096 are pending
  and have no highlights.
- An edit before the cursor makes `edit..cursor` dirty: `settled_lines` of the step ends at the cursor, which is not where
  this step has lexed but how far the document was settled before.
- `pending_byte_after_splice` then scans the bytes from the edit to the cursor to find the start of its line.

A document is pending for its first `lines / 4096` steps, and again after every character that changes the state of the
rest of it: a backtick, `/*`. In 200 000 lines of TypeScript the letters typed meanwhile cost 1 ms more each (6.3 instead of 5.4 ms).

## Proposed change

- Where the pending lines of the last commit begin now is known: `hint_line + line_count - previous_line_count` for an edit
  before them. If the settled range of the step ends there or before, only `lines_processed` lines are decoded, as in a
  settled document; if the cursor has not moved, its byte is `hint_byte + delta`.
- If the dirty range reaches the end of the document and the session is still pending, the lines are decoded up to the
  cursor and the old spans after it are dropped without decoding (`splice_session_lines_and_clear_rest`).

The spans are the same: in the random test of `0004` all 560 steps of both versions had equal digests.

Our test: `crates/ui/src/rune_copy.rs`, `ar4_rs11_typing_after_the_colored_part_does_not_read_every_line`.
