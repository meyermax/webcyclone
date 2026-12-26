# Icons of WebCyclone

Most icons of the interface are the pictures of the reference in `reference/`, under the paths of its repository
(`NOTICE`, `docs/decisions/0143`). The pictures in this directory were drawn for WebCyclone and are a part of the
product under its license, Apache 2.0. They are not copied or traced from another set; no mark of a company, product
or file format is used.

| File | What it stands for |
| --- | --- |
| `file-tsx.svg`, `file-jsx.svg`, `file-scss.svg` and their `_dark.svg` | Files `.tsx`, `.jsx`, `.scss` (and `.sass`), which the open pictures of the reference do not have (step 6a, UI-18): a square with round corners in a color of the scales of the theme of the reference — the blue of TypeScript, the yellow of JavaScript, the purple of the scales — with two letters, `TX`, `JX`, `SC`, as its pictures of TypeScript and JavaScript are; for the light and for the dark theme |
| `file-http.svg`, `file-dockerfile.svg` and their `_dark.svg` | Files `.http` and `.rest`, a request with its answer, and `Dockerfile`, a container (stage E, `docs/decisions/0205`), in the blue of the scales of the reference; for the light and for the dark theme |
| `delete.svg` | What the console of the window Git draws where neither the contract nor the pictures of the reference here have a picture (stage S, `docs/decisions/0163`): the removal; a mask in the color of its place |
| `hide-panel.svg`, `show-panel.svg`, `update.svg`, `remove.svg`, `fetch.svg`, `soft-wrap.svg`, `scroll-to-end.svg` | The buttons of the window Git (stage S, `docs/decisions/0167`): the panel of the branches that hides and comes back, a branch that is updated, one that is deleted, the branches that are fetched, and in the console the wrap of long lines and the end; masks as well |
| `pin.svg` | A tab that is pinned (stage E, `docs/decisions/0176`): in the place of its cross, takes the pin out; a mask |
| `bulb.svg` | Beside the line of the caret: something can be done there (stage E, `docs/decisions/0184`); a mask in the color of a warning or of an error |
| `step-over.svg`, `step-into.svg`, `step-out.svg`, `resume.svg`, `pause.svg`, `mute-breakpoints.svg` | The buttons of the window Debug (stage E, `docs/decisions/0203`); masks |
| `compound.svg` | Several runs that start together (stage R, `docs/decisions/0201`): a folder would be the same picture as the folders the runs lie in; a mask |
| `debug.svg`, `more.svg`, `rerun.svg` | The runs (stage R, `docs/decisions/0201`): Debug beside Run in the title bar, a beetle, and three dots for the rest; in the window Run, a program that is started again; masks |
| `services.svg`, `services@20x20.svg` | The window Services on the stripe, a program that runs in a housing (stage E, `docs/decisions/0202`): the contract has no such picture; masks |
| `tests.svg`, `tests@20x20.svg` | The window Tests on the stripe, a flask (stage E, `docs/decisions/0204`): the contract has no such picture, and the triangle is of the window Run; masks |
| `auto-test.svg`, `passed.svg`, `ignored.svg`, `sort-by-name.svg`, `sort-by-time.svg` | The buttons of the window Tests that turn something on (stage E, `docs/decisions/0204`): the tests that run again by themselves, the passed and the ignored ones, the order of the tree; masks |
| `todo.svg`, `todo@20x20.svg`, `clock@20x20.svg` | The windows TODO and Local History on the stripe (stage U, `docs/decisions/0188`): the contract has no such pictures; masks |
| `debug@20x20.svg`, `endpoints.svg`, `endpoints@20x20.svg`, `requests.svg`, `requests@20x20.svg` | The windows Debug, Endpoints and HTTP Client on the stripe (stage E, `docs/decisions/0203`, `0205`): the beetle of Debug, a server, a request with its answer; the contract has no such pictures; masks |
| `clock.svg`, `funnel.svg` | In Find in Files (stage E, `docs/decisions/0182`): the list of what a field had before, and what of a text counts; masks |
| `bookmark.svg` | A line that a person marked (stage E, `docs/decisions/0185`): in the place of its number; a mask |
| `bell.svg`, `bell@20x20.svg` | The window Notifications (stage U, `docs/decisions/0188`): the contract has no such picture; masks |
| `agent.svg`, `agent@20x20.svg` | The window Agent Sessions on the stripe (stage E, `docs/decisions/0212`): what somebody says, with the prompt of a terminal in it; the contract has no such picture; masks |
| `merge-requests.svg`, `merge-requests@20x20.svg` | The window Merge Requests on the stripe (stage E, `docs/decisions/0200`): two lines of commits, the arrow of one goes to the other; the contract has no such picture, and the nearest one is the branch of the window Git; masks |
| `layout-text.svg`, `layout-both.svg`, `layout-preview.svg` | In the corner of a Markdown text (stage E, `docs/decisions/0208`): only the text, the text with its preview, only the preview; masks |
| `markdown-heading.svg`, `markdown-bold.svg`, `markdown-italic.svg`, `markdown-strikethrough.svg`, `markdown-code.svg`, `markdown-link.svg`, `markdown-bullets.svg`, `markdown-numbers.svg`, `markdown-tasks.svg` | The buttons over what is chosen in a Markdown text (stage E, `docs/decisions/0208`): a heading, bold, italic, struck out, code, a link, the three kinds of lists; masks |
| `eye.svg` | In the corner of an editor: the text is not analyzed yet (stage E, `docs/decisions/0180`); a mask |

The types of files are drawn in their own colors, 16 by 16 units, the letters in lines of 1 unit with round ends; the
interface draws the one of the theme. They were drawn for WebCyclone on 2026-12-15 (step 6a), not copied or traced from
another set. The marks of inheritance before the line numbers (NAV-8), drawn for WebCyclone at stage 2a, gave way to
the ones of the reference on 2026-12-15 (`docs/decisions/0143`, «Мелочи вида»).

`lucide/` has the icons of Lucide 1.43.0 that `main` draws in the window Commit, in its shelf, in a difference and
for the comparison in the log (RS-12, `docs/decisions/0173`): the files of gpui-kit-assets 0.11.0, unchanged (see `NOTICE`); which picture stands for what is in
`crates/ui/src/icons.rs`.
