# Third-party copies

Our own copy of the crates of Rune that WebCyclone changes, and the changes. The reasons and the rules are in
`docs/decisions/0166-own-copy-of-rune.md`; the rules are those of the copies of gpui-kit in the branch `main`
(`docs/decisions/0020-thin-fork-of-the-editor.md`).

| Copy | Revision | Source | License |
| --- | --- | --- | --- |
| `rune/crates/rune-kit-core` | `3ed4d2b45efce6b40c8e495059f2f972b6cf31e1` | <https://github.com/anomalyco/rune>, branch `dev` | MIT, `rune/LICENSE` |

Only the crates that a patch changes are here, each of them whole, with the `Cargo.toml` and the `LICENSE` of the root of
Rune: the manifests of its crates take versions, dependencies and lints from there. Every other crate of Rune comes
from the same revision through Cargo. The crates that are copied take the place of the ones of the repository through
`[patch."https://github.com/anomalyco/rune"]` of the root `Cargo.toml`: in the graph there is one of each. The copy is
excluded from the workspace: rustfmt, clippy and `-D warnings` are for our code only.

`archives.txt` has a line for the copy: its name, the repository, the revision, the SHA-256 of what `git archive` makes
of the paths, the paths. The script takes the revision from what Cargo has fetched for the build
(`~/.cargo/git/db`), or fetches it.

**A copy is the files of its revision with the files of `patches` applied in the order of their names, byte for byte,
and nothing else.** Nothing here changes by itself as long as Cargo is not run inside of a copy.
`sh scripts/update-third-party.sh --check`, a step of `scripts/ci.sh`, checks it.

## Patches

| Patch | Why | Requirements |
| --- | --- | --- |
| `0001-notices-of-changed-files.patch` | The line "Changed by The WebCyclone Authors" in every file that the other patches change | QA-3 |
| `0002-a-workspace-of-the-copied-crates.patch` | The manifest of the root of Rune names only the copied crates as members and takes the other ones from the pinned revision; two warnings of a newer compiler are silent | RS-11 |
| `0003-color-on-while-nothing-else-happens.patch` | A file of more than about 30 thousand lines is colored to its end while nothing else happens in the window | ED-1 |
| `0004-colors-of-an-edit-after-the-pending-line.patch` | Text typed after the part the lexer has come to no longer moves the colors of the lines to wrong places | ED-1 |
| `0005-typing-while-the-lexer-works.patch` | A key does not read every line of the file while the lexer works | AR-4 |
| `0006-wrapped-rows-with-the-indent-of-their-line.patch` | The rows after the first one of a line that wraps begin under its first letter | RS-11 |

The header of a patch says why it is there, names the requirement, the decision, the tests that fail without it, and
the draft of the proposal to the authors of Rune (from 0003 on; the first two are for this repository only).
`crates/app/tests/policy/third_party.rs` checks the headers, this table and the notices in the changed files. Rune takes
no pull requests: a proposal is an issue, and the owner decides whether it is sent. A patch that is not in the list of
the decision needs a decision of its own.

## To add a patch

1. Change the files in `third_party/rune`, only what the patch is for.
2. A file that no patch has changed before gets its notice: the line
   `// Changed by The WebCyclone Authors, see third_party/README.md.` goes first in the file and into patch 0001.
   A new file starts with `// Added by The WebCyclone Authors, see third_party/README.md.` in the patch itself.
3. Write `patches/NNNN-what-it-does.patch` with the next number: the header as in the others, an empty line and the output of
   `sh scripts/update-third-party.sh --diff`, which is what the copy has besides the patches.
4. Write tests of our own that fail without the patch, and name them in the header. Add a row to the table above, the
   decision, and the draft of the proposal in `docs/plans/stage-*/upstream`.
5. `sh scripts/update-third-party.sh --check`, then `sh scripts/ci.sh`.

To change a patch, change the copy, move the file of the patch away and write it again: `--diff` then prints all of it.
If a later patch changes the same lines, it has to be written again too. Without a key the script writes the copy
anew; what it had besides the patches is kept in `target/third-party/replaced-*.patch`.

## To copy one more crate of Rune

1. Add its path to the line of `archives.txt` and set the checksum: the script names the one it found.
2. In `rune/Cargo.toml` add it to `members` and give its dependency a `path` again instead of `git`, `rev` and
   `version` (patch 0002).
3. Add it to `[patch."https://github.com/anomalyco/rune"]` of the root `Cargo.toml`, to `THIRD_PARTY_COPIES` in
   `crates/app/tests/policy/architecture.rs`, to `NOTICE` and to the table above.

## To move to another revision of Rune

1. Look whether Rune has a patch now: such a patch goes away together with its row above; its tests stay.
2. Change the revision in the root `Cargo.toml`, in `archives.txt` with the checksum, in patch 0002 with the versions of
   the crates, in `NOTICE` and here.
3. Move the files out of `patches` and run `sh scripts/update-third-party.sh`: the copy is the new revision. The diff of
   this commit is what Rune changed.
4. Move the patches back one by one and run the script after each. A patch that does not apply is named; make its change
   by hand in the copy and write the patch again with `--diff`. The notices of patch 0001 come first.
5. `sh scripts/update-licenses.sh`, then `sh scripts/ci.sh`. The tests that the headers name say whether the changes
   still do what they are for.
6. Run the tests of Rune on the copy, outside of the repository: see the decision.

Not to do: improvements, formatting and fixes of warnings in passing; files of other projects; Cargo inside of a copy.
