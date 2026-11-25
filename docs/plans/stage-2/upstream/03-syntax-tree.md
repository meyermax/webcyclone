# Editor: read the syntax tree

Draft of a proposal to <https://github.com/longbridge/gpui-kit>, not sent. Version: gpui-base and gpui-component 0.11.0.
The change: `third_party/patches/0004-read-the-syntax-tree.patch`.

## Problem

`gpui-component` keeps a tree-sitter tree of the text of every editor and keeps it in step with the edits. The application cannot read
it, so a command that needs the tree, such as expanding the selection by syntax, parses the text again with a
`SyntaxHighlighter` of its own: 0.7 s and as much memory again for 104 thousand lines, and it has to follow the edits, too.

## Proposed change

`gpui-base` knows no parser, so it only lets the crate that provides the highlighter find it again:

```rust
pub trait InputHighlighter {
    /// The implementation itself, for the crate that provides it.
    fn as_any(&self) -> Option<&dyn std::any::Any> { None }
}

impl EditorState {
    /// Read the installed highlighter.
    pub fn read_highlighter<R>(&self, read: impl FnOnce(&dyn InputHighlighter) -> R) -> Option<R>;
}
```

`gpui-component` returns its own `SyntaxHighlighter`, which already has `tree()`, `text()` and `language()`:

```rust
pub fn read_syntax_highlighter<R>(
    editor: &EditorState,
    read: impl FnOnce(&SyntaxHighlighter) -> R,
) -> Option<R>;

impl SyntaxHighlighter {
    /// The trees that describe the text at the byte `offset`: the tree of the document, then
    /// those of the languages embedded in it there.
    pub fn trees_at(&self, offset: usize) -> impl Iterator<Item = &Tree>;
}
```

The default of `as_any` keeps other implementations of the trait compiling. The closure keeps the borrow of the
highlighter short: it cannot be updated while it is read. A tree can be cloned and read in the background. While a parse runs in the
background the tree is only moved by the edits, and `has_changes` of its root node says so.

Our tests are in `crates/editor/tests/fork/syntax.rs`.
