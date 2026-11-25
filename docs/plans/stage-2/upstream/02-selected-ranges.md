# InputBaseState: read every selection

Draft of a proposal to <https://github.com/longbridge/gpui-kit>, not sent. Version: gpui-base 0.11.0. The change:
`third_party/patches/0003-read-every-selection.patch`.

## Problem

The editor has several cursors, and `add_selection` adds one from code, but only the active selection can be read:
`selected_range`, `is_selection_reversed`, `selected_value`. So a command of the application cannot work for every
cursor: expand the selection by syntax, transform the selected texts, show the number of cursors, or put the selections
back later.

## Proposed change

```rust
impl<M: InputModeKind> InputBaseState<M> {
    /// Returns every selection as a byte range into the text, the active one first, and whether
    /// its caret is at the start of the range.
    pub fn selected_ranges(&self) -> Vec<(Range<usize>, bool)>;
}
```

It only reads. The first element is what `selected_range` and `is_selection_reversed` return today. A setter of the whole
list would be the other half; with `set_selected_range_with_direction` and `add_selection` it can be done from outside, without the direction
of the added ones.

Our tests are in `crates/editor/tests/fork/selections.rs`.
