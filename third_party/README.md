# Third-party copies

Copies of two crates with the code editor of gpui-kit and of the platform of macOS of GPUI, and the changes WebCyclone
makes to them. The reasons and the rules are in `docs/decisions/0020-thin-fork-of-the-editor.md`; the copy of the
platform is there for the tab bar of the system (`docs/decisions/0043-system-tabs-and-menu.md`).

| Copy | Version | Source | License |
| --- | --- | --- | --- |
| `gpui-base` | 0.11.0 | `gpui-base-0.11.0.crate` of crates.io, <https://github.com/longbridge/gpui-kit> | Apache-2.0, `gpui-base/LICENSE-APACHE` |
| `gpui-component` | 0.11.0 | `gpui-component-0.11.0.crate` of crates.io, the same repository | Apache-2.0, `gpui-component/LICENSE-APACHE` |
| `gpui-pre-macos` | 0.3.14 | `gpui-pre-macos-0.3.14.crate` of crates.io, the GPUI of <https://github.com/zed-industries/zed> as gpui-kit takes it | Apache-2.0, `gpui-pre-macos/LICENSE-APACHE` |

`archives.txt` has the SHA-256 of the archives, those of crates.io. The commit of the repository an archive was made from is in
its `.cargo_vcs_info.json`; the archive of `gpui-pre-macos` has none. Cargo builds the copies through `[patch.crates-io]` of the root `Cargo.toml`; the other
crates of gpui-kit come from crates.io. The copies are excluded from the workspace: rustfmt, clippy and
`-D warnings` are for our code only.

**A copy is its archive with the files of `patches` applied in the order of their names, byte for byte, and nothing
else.** All of the archive is here, also what the build does not need (`Cargo.lock`, `Cargo.toml.orig`,
`.cargo_vcs_info.json`, `benches`, `tests`): there is no list of exceptions to keep. Nothing here changes by itself
as long as Cargo is not run inside of a copy. `sh scripts/update-third-party.sh --check`, a step of `scripts/ci.sh`,
checks it.

## Patches

| Patch | Why | Requirements |
| --- | --- | --- |
| `0001-notices-of-changed-files.patch` | The line "Changed by The WebCyclone Authors" in every file that the other patches change: section 4(b) of the Apache License 2.0 | QA-3 |
| `0002-atomic-edits-of-several-ranges.patch` | `EditorState::apply_edits`: edits of several ranges as one change that keeps the cursors, the view, the highlighting and the decorations | ED-2, ED-3, ED-6 |
| `0003-read-every-selection.patch` | `selected_ranges`: every selection, not only the active one | ED-2 |
| `0004-read-the-syntax-tree.patch` | `highlighter::read_syntax_highlighter`: the syntax tree of an editor, so that the text is not parsed twice | ED-2 |
| `0005-parse-in-the-background.patch` | Typing does not wait for tree-sitter: an edit moves the trees, the parse, the embedded languages and the fold candidates come from the background, the syntax context from the tree there is | ED-1, ED-2, ED-4 |
| `0006-fold-candidates-of-a-large-document.patch` | The fold candidates around an edit are found by the cursor of the tree, not among all the nodes; the candidates are looked up by binary search | ED-4 |
| `0007-completion-list-stays-while-typing.patch` | The completion list stays with the items that still match while the word it is for is typed | NAV-2 |
| `0008-system-tab-bar-of-macos.patch` | The tab bar of the system is shown on macOS and the system switches its tabs: GPUI hid it and took the switching | UI-8 |
| `0009-diff-numbers-in-the-middle.patch` | The view of a difference can put the numbers of both sides in the middle with one lane for the markers of a change between them, and takes the height of a row from outside | UI-28 |

The header of a patch says why it is there, names the requirement, the decision, the tests that fail without it, and
the draft of the proposal to upstream. `crates/app/tests/policy/third_party.rs` checks the headers, this table and
the notices in the changed files. A patch that is not in the list of the decision needs a decision of its own.

## To add a patch

1. Change the files in `third_party/gpui-base`, `third_party/gpui-component` or `third_party/gpui-pre-macos`, only what the patch is for. New code
   is best put in a new file: that does not get in the way of the next version.
2. A file that no patch has changed before gets its notice: the line
   `// Changed by The WebCyclone Authors, see third_party/README.md.` goes first in the file and into patch 0001.
   A new file starts with `// Added by The WebCyclone Authors, see third_party/README.md.` in the patch itself.
3. Write `patches/NNNN-what-it-does.patch` with the next number: the header as in the others, an empty line and the output of
   `sh scripts/update-third-party.sh --diff`, which is what the copies have besides the patches.
4. Write tests of our own that fail without the patch, and name them in the header. Add a row to the table above, the
   decision, and the draft of the proposal in `docs/plans/stage-*/upstream`.
5. `sh scripts/update-third-party.sh --check`, then `sh scripts/ci.sh`.

To change a patch, change the copies, move the file of the patch away and write it again: `--diff` then prints all of it.
If a later patch changes the same lines, it has to be written again too. Without a key the script writes the
copies anew; what they had besides the patches is kept in `target/third-party/replaced-*.patch`.

## To move to another version of gpui-kit

1. Read the notes of the release. For every patch look whether upstream has it now: such a patch goes away together
   with its row above; its tests stay.
2. Change the pin of `gpui-kit` in the root `Cargo.toml`, and in `archives.txt` the versions and the checksums. They are
   in the index: <https://index.crates.io/gp/ui/gpui-base> and <https://index.crates.io/gp/ui/gpui-component>, `cksum` of
   the version. The version of `gpui-pre-macos` is the one of `gpui-pre` that the new gpui-kit takes (`Cargo.lock`),
   <https://index.crates.io/gp/ui/gpui-pre-macos>.
3. Move the files out of `patches` and run `sh scripts/update-third-party.sh`: the copies are the new archives. Run
   `cargo update -p gpui-kit --precise <version>` and commit the copies without patches: the diff of this commit is what
   upstream changed.
4. Move the patches back one by one and run the script after each. A patch that does not apply is named; make its change
   by hand in the copy and write the patch again with `--diff`. The notices of patch 0001 come first.
5. Look for new files that have to be in the archive (`LICENSE*`, `NOTICE*`): the content of a `NOTICE` goes into
   ours. Correct the versions in `NOTICE` and here, run `sh scripts/update-licenses.sh`.
6. `sh scripts/ci.sh`. The tests that the headers name say whether the changes still do what they are for.
7. Run the tests of upstream on the copies, outside of the repository: see the decision.

Not to do: improvements, formatting and fixes of warnings in passing; files of other projects; Cargo inside of a copy.
