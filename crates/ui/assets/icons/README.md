# Icons of WebCyclone

Most icons of the interface are the pictures of the reference in `reference/`, under the paths of its repository
(`NOTICE`, `docs/decisions/0143`). The pictures in this directory were drawn for WebCyclone and are a part of the
product under its license, Apache 2.0. They are not copied or traced from another set; no mark of a company, product
or file format is used.

| File | What it stands for |
| --- | --- |
| `file-tsx.svg`, `file-jsx.svg`, `file-scss.svg` and their `_dark.svg` | Files `.tsx`, `.jsx`, `.scss` (and `.sass`), which the open pictures of the reference do not have (step 6a, UI-18): a square with round corners in a color of the scales of the theme of the reference — the blue of TypeScript, the yellow of JavaScript, the purple of the scales — with two letters, `TX`, `JX`, `SC`, as its pictures of TypeScript and JavaScript are; for the light and for the dark theme |
| `arrow-left.svg`, `arrow-right.svg`, `undo.svg`, `check.svg`, `minus.svg` | What the views of the built-in plugins draw and neither the contract nor the reference pictures here have (stage S, `docs/decisions/0163`): the previous and the next file of a difference, the arrow that takes a change back, the marks of a box of three states; masks in the color of their place |
| `difference.svg`, `take-out.svg`, `take-out-and-drop.svg`, `delete.svg` | The buttons of the window Commit (stage S, `docs/decisions/0163`): the difference of a file, an entry of the shelf that is applied, one that is applied and dropped, one that is dropped; masks as well |
| `hide-panel.svg`, `show-panel.svg`, `update.svg`, `remove.svg`, `fetch.svg`, `soft-wrap.svg`, `scroll-to-end.svg` | The buttons of the window Git (stage S, `docs/decisions/0167`): the panel of the branches that hides and comes back, a branch that is updated, one that is deleted, the branches that are fetched, and in the console the wrap of long lines and the end; masks as well |

The types of files are drawn in their own colors, 16 by 16 units, the letters in lines of 1 unit with round ends; the
interface draws the one of the theme. They were drawn for WebCyclone on 2026-12-15 (step 6a), not copied or traced from
another set. The marks of inheritance before the line numbers (NAV-8), drawn for WebCyclone at stage 2a, gave way to
the ones of the reference on 2026-12-15 (`docs/decisions/0143`, «Мелочи вида»).

The icons of Lucide that are still drawn — the states of a plugin that sleeps, is turned off or is frozen, and the mark
of what is busy — are the ones gpui-kit-assets 0.11.0 carries (see `NOTICE`); which picture stands for what is in
`crates/ui/src/icons.rs`.
