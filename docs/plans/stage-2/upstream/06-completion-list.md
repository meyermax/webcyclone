# Editor: the completion list stays while a word is typed

Draft of a proposal to <https://github.com/longbridge/gpui-kit>, not sent. Version: gpui-base 0.11.0. The change:
`third_party/patches/0007-completion-list-stays-while-typing.patch` (the line "Added by The WebCyclone Authors" at the top
of the new file is ours and is not a part of the proposal).

## Problem

`replace_text_in_ranges` closes the completion menu on every edit. When the edit is a typed character, new items are asked
for and the menu opens again with the answer. With a language server that is 22 to 24 ms later in the median and 36 to 53 ms
at the 99th percentile: the list vanishes for one to six frames with every character.

## Proposed change

When the edit only inserted typed text at the caret and continues the word the menu is for, the menu stays with
the items that still match: those whose label or filter text has the characters of the query in their order, in any
case. The answer of the provider replaces them, as before. If no item matches, the menu closes, as before.

What is shown is then one character or more behind the text, so `insert_completion` takes that into account. The menu remembers the
text and the caret its items were asked for: ranges of text edits are positions in that text, and a range that reached the
caret has what was typed since, too; `insert_text` loses the typed characters it begins with; a plain label
replaces the word up to the caret.

Everything else closes the menu as before: a deletion, white space, a moved caret, several cursors, a replaced selection,
a bracket that closes itself, a character the provider does not want to be asked about.

Our tests are in `crates/editor/tests/fork/completions.rs`.
