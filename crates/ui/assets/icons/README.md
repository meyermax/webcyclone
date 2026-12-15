# Icons of WebCyclone

Most icons of the interface are the pictures of the reference in `reference/`, under the paths of its repository
(`NOTICE`, `docs/decisions/0143`). The pictures in this directory were drawn for WebCyclone and are a part of the
product under its license, Apache 2.0. They are not copied or traced from another set; no mark of a company, product
or file format is used.

| File | What it stands for |
| --- | --- |
| `file-tsx.svg`, `file-jsx.svg`, `file-scss.svg` and their `_dark.svg` | Files `.tsx`, `.jsx`, `.scss` (and `.sass`), which the open pictures of the reference do not have (step 6a, UI-18): a square with round corners in a color of the scales of the theme of the reference — the blue of TypeScript, the yellow of JavaScript, the purple of the scales — with two letters, `TX`, `JX`, `SC`, as its pictures of TypeScript and JavaScript are; for the light and for the dark theme |
| `mark-implemented.svg`, `mark-implements.svg` | The marks of inheritance before the line numbers (stage 2a, NAV-8): implemented below, implements above. A circle (an interface or what is abstract) with an arrow down or up |
| `mark-overridden.svg`, `mark-overrides.svg` | The same for a class: overridden below, overrides above. A square with round corners with an arrow down or up |

The types of files are drawn in their own colors, 16 by 16 units, the letters in lines of 1 unit with round ends; the
interface draws the one of the theme. The marks of inheritance are drawn in one color, which the interface paints with
the color of their role in the light or the dark theme: 24 by 24 units, lines of 2.25 units, drawn at 12 pixels. The
marks were drawn for WebCyclone on 2026-11-29 (stage 2a), not copied or traced from the marks of another editor; the
types of files on 2026-12-15 (step 6a), the same way.

The icons of Lucide that are still drawn — the states of a plugin that sleeps, is turned off or is frozen, and the mark
of what is busy — are the ones gpui-kit-assets 0.11.0 carries (see `NOTICE`); which picture stands for what is in
`crates/ui/src/icons.rs`.
