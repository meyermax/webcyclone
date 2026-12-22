# CodeEditor: colours move to wrong lines after an edit beyond the pending cursor of the lexer

Draft of an issue for <https://github.com/anomalyco/rune>, not sent. Revision: `3ed4d2b45efce6b40c8e495059f2f972b6cf31e1`,
crate `rune-kit-core`. The change: `third_party/patches/0004-colors-of-an-edit-after-the-pending-line.patch`.

## Problem

While a session is pending, an edit after the pending cursor is reported by `rune-highlights` from the line of the cursor:
`EditReport::line_changes` is `cursor..line_count`. `EditorSyntaxCache::apply_incremental` takes the start of that range as
`dirty_start` and looks for its byte offset around the edit:

```rust
} else if dirty_start == hint_line && dirty_start < edit_start {
    hint_byte
} else {
    let lines_back = edit_start - dirty_start; // 0
    ... line_start_before(src, edit_anchor, lines_back)
```

The comment above says that `edit_anchor` lies on `edit_start`; here it does not, it may be thousands of lines further.
`start_byte` becomes the start of the *edited* line, and the spans of all lines from the cursor on are put after it: every
colour is shifted by the distance between the cursor and the edit, the last ones are past the end of the text. The spans
stay wrong after the session has settled, until the document is lexed anew.

## Reproduction

Open 12 000 lines of TypeScript, go to line 11 000 before the lexer is there and type a letter. In a random test (14
documents of 6 000–20 000 lines, 40 edits each, LF and CRLF) the settled spans differed from those of a cold session in 10
documents, and 281 of 560 steps had spans past the end of the text.

## Proposed change

The start of the cursor's line is known, `hint_byte`, whenever the edit is not before it:

```rust
} else if dirty_start == hint_line && edit_anchor >= hint_byte {
    hint_byte
```

With it the same random test has no difference.

Our test: `crates/ui/src/rune_copy.rs`, `ed1_rs11_typing_after_the_colored_part_keeps_the_colors`.
