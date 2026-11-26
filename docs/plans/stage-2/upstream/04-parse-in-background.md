# Editor: typing does not wait for a parser

Draft of a proposal to <https://github.com/longbridge/gpui-kit>, not sent. Version: gpui-base and gpui-component 0.11.0.
The change: `third_party/patches/0005-parse-in-the-background.patch` (the line "Added by The WebCyclone Authors" at the top
of the new file is ours and is not a part of the proposal).

## Problem

Every edit of a document of up to 256 KB runs tree-sitter on the main thread, before the frame that shows it:

- `TreeSitterInputHighlighter::update` parses with a budget of 2 ms and then runs the injections query over the whole tree
  (`parse_injection_layers`), without a budget. In a file of 5 thousand lines of TypeScript (220 KB) that is 10 ms per keystroke,
  24 ms at the 99th percentile, for a language whose files hardly ever have an injection.
- `TreeSitterSyntaxContext::context_at`, which every bracket, quote and Enter asks, parses the whole text from scratch
  with a budget of 5 ms. In a document of about 70 KB or more the budget is spent on every such key and the answer is
  always `Code`, so a quote is closed inside of a comment.

A larger document is only parsed 150 ms after the last keystroke: somebody who does not stop typing sees no colours
for what they type.

## Proposed change

An edit only moves the trees there are (`Tree::edit`), in a document of any size. `background_parse.rs` then runs
two jobs:

- The parse of the document starts with the edit, without a pause. Edits made while it runs neither cancel it nor make it
  useless: its tree is moved by them when it comes and the next parse starts. The colours are behind by one parse at most.
- The injection layers and the fold candidates are read from the new tree after that, also in the background; in a
  document of more than 256 KB after a pause of 150 ms.

The frame that shows a character is drawn from the moved tree: every token keeps its colour, and text typed at the end of
a token takes the colour of the token. When the parse comes, the editor is only notified if
`Tree::changed_ranges` says that nodes have changed.

The first parse of a text of up to 256 KB still has its budget of 2 ms on the main thread, so a file does not appear
without colours. The trees of a text that is replaced as a whole are dropped: they would colour the new one.

`SyntaxContextProvider` gets a method with a default:

```rust
fn context_with_highlighter(
    &self, text: &Rope, offset: usize, highlighter: &dyn InputHighlighter,
) -> SyntaxContext { self.context_at(text, offset) }
```

The one of `gpui-component` reads the tree of the highlighter. Providers of applications work as before. (It finds the
tree through `as_any` of `03-syntax-tree.md`.)

Trees that are replaced are dropped in the background: freeing the tree of a large text takes tens of milliseconds.

## Result

Handling of a keystroke on the main thread, Apple M4 Pro, optimized build: see `docs/plans/stage-2/report-step-5.md`.

Our tests are in `crates/editor/tests/fork/highlighting.rs`.
