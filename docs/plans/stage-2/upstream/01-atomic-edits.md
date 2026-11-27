# EditorState: edit several ranges as one change

Draft of a proposal to <https://github.com/longbridge/gpui-kit>, not sent. Version: gpui-base 0.11.0. The change:
`third_party/patches/0002-atomic-edits-of-several-ranges.patch` (the line "Added by The WebCyclone Authors" at the top
of the new file is ours and is not a part of the proposal).

## Problem

Formatting, renaming, "replace all" with a search of the application, and reloading a file that changed on the disk
all end in a list of edits of the current text. There is no public way to make them as one change:

- `InputBaseState::replace_text_in_ranges` is what is needed for the text, the undo history and the highlighter, but it
  is `pub(crate)`, and it leaves one cursor at the end of each edit, as typing with several cursors wants.
- `EditorState::apply_lsp_edits` makes the edits one by one. Every edit is an undo step of its own, the caret and the
  view go to the last edit. The ranges of a list of `TextEdit` are those of the original document, but each edit is made
  in the text the previous ones left, so edits given from the top down corrupt it: `aaa bbb ccc` with `0..3 -> A` and
  `8..11 -> C` becomes `A bbb ccC`.
- One `replace` of the whole span from the first edit to the last reparses the span, stretches every decoration in it
  over it, and drops the other cursors.

Two costs show up as soon as a batch is large (5 thousand lines of TypeScript, Apple M4 Pro, optimized build):

- `replay_history` replays a batch change by change. Undo of 1000 edits parses the text 1000 times and emits 1000
  `InputEvent::Change`: 4 s.
- `replace_text_in_ranges` reads the fold candidates from the syntax tree once for each edit, and each reading walks all
  the top-level nodes. 1000 edits take 0.4 s here and 10 s in a file of 104 thousand lines.

## Proposed change

```rust
impl EditorState {
    pub fn apply_edits(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool;
}
```

- Ranges are UTF-8 byte ranges of the current text, in any order. Insertions at one offset keep their order and come
  before a replacement that starts there, as LSP says.
- One undo step, one batch for the highlighter, one `InputEvent::Change`.
- Selections stay on their text: a cursor stays before text inserted at it, a selection does not grow at its edges.
  Undo and redo restore them.
- The first visible line stays where it is, whatever is inserted above it. A view at the start of the text stays there.
- Overlapping ranges, ranges out of the text or inside a character, and edits while an input method composes text
  change nothing: the result is `false`.
- `replay_history` replays a transaction whose changes were one batch as one batch (`batch_edits`). Then undo and
  redo, of typing with several cursors too, are one parse and one event.
- `replace_text_in_ranges` reads the fold candidates once for the span of the batch.
- It wraps the rows of a batch once, too. Upstream wraps the rows of every edit and splices them into the tree of
  rows, then projects the folds again, one edit after another. Edits of a batch at most 8 rows apart are one span now:
  `DisplayMap::on_text_changed_steps` takes the edits with the text after each of them, `TextWrapper::update_steps`
  joins them into spans and wraps each span once, with one setup of the measuring; the folds are projected once.

With it 1000 edits of 5 thousand lines take 19 ms, their undo 22 ms; 10 000 edits of 104 thousand lines take 0.19 s
and 0.18 s. Replace all of 99 000 matches in 100 thousand lines took 1.0 s, its undo and redo too, and takes 0.45 s with
the wrapping once (optimized build, the editor of an application, 2026-11-27); what is left is the per-edit work of the
syntax tree and the rope. A batch that adds a line to each of 2000 folded functions took 4.5 s in a debug build and
takes 42 ms.

`apply_lsp_edits` could be built on it. The patch does not change it: positions are still counted in characters there and not in UTF-16
code units, which is a separate question.

The tests of gpui-base 0.11.0 pass with the change. Ours are in `crates/editor/tests/fork/edits.rs`.
