# Editor: an edit does not walk all the fold candidates

Draft of a proposal to <https://github.com/longbridge/gpui-kit>, not sent. Version: gpui-base and gpui-component 0.11.0.
The change: `third_party/patches/0006-fold-candidates-of-a-large-document.patch`.

## Problem

- `fold_ranges_for_edit` is for the edited region only, but `extract_fold_ranges_in_range` iterates all the children of
  the root and of every node that meets the region to find it. In a document of 104 thousand top-level statements that
  is 8 to 11 ms on the main thread for every keystroke; a file that is one large class or one function has the same cost one
  level down.
- `FoldMap::is_fold_candidate` looks through all the candidates for every visible line of every frame, and
  `FoldMap::set_candidates` does it for every folded range, although the candidates are sorted.

## Proposed change

`TreeCursor::goto_first_child_for_byte` finds the first child that meets the region, its siblings are visited until
the first one behind it. The candidates are looked up by binary search. The results are the same.

Our tests are in `crates/editor/tests/fork/folds.rs`.
