# Diff: the numbers of both sides in the middle, and a row height from the application

Draft of a proposal to <https://github.com/longbridge/gpui-kit> (`gpui-component`, the view `Diff`), not sent. Version:
gpui-kit 0.11.0. Our change: `third_party/patches/0009-diff-numbers-in-the-middle.patch` (the line "Changed by The
WebCyclone Authors" at the top of the files is ours and is not a part of the proposal). The change keeps the present
behaviour by default; the proposal is the same.

## Problem

Two-pane diff viewers of IDEs put the line numbers of both sides between the two columns: the left column is mirrored,
its numbers at its right edge, and the strip between the numbers holds the controls of a change (take it back, include
it in a commit). `Diff` builds every cell of a split row the same way — `[numbers][marker lane][sign][text]` in
`code_line` — so the numbers of the original side are always at the left edge of the view, and each side has its own lane
one row wide: a change gets one control, on one side. An application cannot reorder this from outside.

The row height is `font_size * 1.6` inside `render_diff`. An application that shows the diff beside an editor with its
own line height (a setting of the person) cannot make them agree.

## Proposed change

Two builder methods, off by default:

- `Diff::middle_gutters(bool)`: in split mode the original cell is `[sign][text][numbers]`, the modified cell
  `[lane][numbers][sign][text]`, the lane two rows wide; the lane looks the marker up by the positions of both sides of the
  row (`render_cell` knows the other index), and a modified cell without a line still draws the lane, so a marker of a
  removed line shows there. The content width counts the shared lane once (half on each side). In unified mode the lane
  is two rows wide at its usual place.
- `Diff::row_height(Pixels)`: the height of every row instead of `font_size * 1.6`; it is a part of the layout key, so a
  change re-measures the rows.

`LayoutKey` gets both values. Nothing else changes: selection, folding, annotations and horizontal scrolling work on the
same elements, only their order in a row differs.

Our tests (`crates/editor/tests/fork/diff.rs`) draw the view in a window of the test and compare the bounds of the
numbers, the text and the markers: in the middle with the setting, at the left of each side without it, the row height
given and the standard one, and one column with its numbers at the left.
