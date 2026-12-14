# `theme`: contribution

A contribution: an array of tables `[[theme]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "themes": a color theme is data.

## `[[theme]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `name-key` (string, required): Key of the name in the string resources.
- `appearance` (one of `"light"`, `"dark"`, required)
- `colors` (array of tables): A role that is not listed keeps the color the core has for this appearance. For some roles it is the color of another role of the same theme: the role says which.
  - `role` (one of `"background"`, `"foreground"`, `"muted-foreground"`, `"border"`, `"accent"`, `"accent-foreground"`, `"focus-border"`, `"selection"`, `"caret"`, `"link"`, `"panel-background"`, `"panel-foreground"`, `"title-bar-background"`, `"status-bar-background"`, `"tab-bar-background"`, `"tab-active-background"`, `"tab-active-foreground"`, `"row-hover-background"`, `"row-selected-background"`, `"popup-background"`, `"popup-foreground"`, `"input-border"`, `"scrollbar"`, `"error"`, `"warning"`, `"success"`, `"info"`, `"muted-background"`, `"vcs-added"`, `"vcs-modified"`, `"vcs-deleted"`, `"vcs-renamed"`, `"vcs-untracked"`, `"vcs-ignored"`, `"vcs-conflicted"`, `"graph1"`, `"graph2"`, `"graph3"`, `"graph4"`, `"graph5"`, `"graph6"`, `"graph7"`, `"graph8"`, `"terminal-foreground"`, `"terminal-background"`, `"terminal-cursor"`, `"terminal-selection"`, `"ansi-black"`, `"ansi-red"`, `"ansi-green"`, `"ansi-yellow"`, `"ansi-blue"`, `"ansi-magenta"`, `"ansi-cyan"`, `"ansi-white"`, `"ansi-bright-black"`, `"ansi-bright-red"`, `"ansi-bright-green"`, `"ansi-bright-yellow"`, `"ansi-bright-blue"`, `"ansi-bright-magenta"`, `"ansi-bright-cyan"`, `"ansi-bright-white"`, required): What a color is used for.

    `background`: The window behind everything else.

    `muted-foreground`: Text of secondary importance, such as a description.

    `accent`: The color that marks what is active: a default button, the focused tab.

    `focus-border`: The ring around the focused element.

    `selection`: Selected text.

    `panel-background`: Tool windows.

    `row-hover-background`: A row of a tree or a list.

    `popup-background`: Menus, palettes and hints.

    `muted-background`: Behind what stands back, such as the folded lines of a difference.

    `vcs-added`: The name of a file in a tree or on a tab by its state in the version control system (`vcs`). Without them: `success`, `info`, `muted-foreground`, `info`, `error`, `warning`, `error`.

    `graph1`: The lines of the graph of the log, one for each branch, round, on `panel-background`.

    `terminal-foreground`: The terminal. Its text and what is behind it; without them `foreground` and `background`.

    `terminal-cursor`: Without it `caret`.

    `terminal-selection`: Without it `selection`.

    `ansi-black`: The 16 colors that programs name by number, 0 to 15.
  - `color` (table, required)
    - `red` (integer, required)
    - `green` (integer, required)
    - `blue` (integer, required)
    - `alpha` (integer, required)

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Example

The smallest plugin that uses `theme` and does something a person sees: every file of its folder, [`examples/theme`](../examples/theme/). A plugin is a folder named by its id, here `author.dusk`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A color theme without code: "Dusk" among the themes of Settings and of the command that picks a theme. A role that
# is not listed keeps the color of the dark theme of WebCyclone.
id = "author.dusk"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"

[[theme]]
id = "author.dusk.theme"
name-key = "themes.dusk"
appearance = "dark"
colors = [
  { role = "background", color = { red = 30, green = 27, blue = 46, alpha = 255 } },
  { role = "foreground", color = { red = 230, green = 225, blue = 240, alpha = 255 } },
  { role = "accent", color = { red = 255, green = 140, blue = 90, alpha = 255 } },
]
```

### `strings/en.toml`

```toml
name = "Dusk Theme"

[themes]
dusk = "Dusk"
```

## JSON Schema of an entry of `[[theme]]`

```json
{
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    },
    "name-key": {
      "description": "Key of the name in the string resources.",
      "type": "string"
    },
    "appearance": {
      "type": "string",
      "enum": [
        "light",
        "dark"
      ]
    },
    "colors": {
      "description": "A role that is not listed keeps the color the core has for this appearance. For some roles it is the color of another role of the same theme: the role says which.",
      "type": "array",
      "items": {
        "type": "object",
        "properties": {
          "role": {
            "description": "What a color is used for.\n\n`background`: The window behind everything else.\n\n`muted-foreground`: Text of secondary importance, such as a description.\n\n`accent`: The color that marks what is active: a default button, the focused tab.\n\n`focus-border`: The ring around the focused element.\n\n`selection`: Selected text.\n\n`panel-background`: Tool windows.\n\n`row-hover-background`: A row of a tree or a list.\n\n`popup-background`: Menus, palettes and hints.\n\n`muted-background`: Behind what stands back, such as the folded lines of a difference.\n\n`vcs-added`: The name of a file in a tree or on a tab by its state in the version control system (`vcs`). Without them: `success`, `info`, `muted-foreground`, `info`, `error`, `warning`, `error`.\n\n`graph1`: The lines of the graph of the log, one for each branch, round, on `panel-background`.\n\n`terminal-foreground`: The terminal. Its text and what is behind it; without them `foreground` and `background`.\n\n`terminal-cursor`: Without it `caret`.\n\n`terminal-selection`: Without it `selection`.\n\n`ansi-black`: The 16 colors that programs name by number, 0 to 15.",
            "type": "string",
            "enum": [
              "background",
              "foreground",
              "muted-foreground",
              "border",
              "accent",
              "accent-foreground",
              "focus-border",
              "selection",
              "caret",
              "link",
              "panel-background",
              "panel-foreground",
              "title-bar-background",
              "status-bar-background",
              "tab-bar-background",
              "tab-active-background",
              "tab-active-foreground",
              "row-hover-background",
              "row-selected-background",
              "popup-background",
              "popup-foreground",
              "input-border",
              "scrollbar",
              "error",
              "warning",
              "success",
              "info",
              "muted-background",
              "vcs-added",
              "vcs-modified",
              "vcs-deleted",
              "vcs-renamed",
              "vcs-untracked",
              "vcs-ignored",
              "vcs-conflicted",
              "graph1",
              "graph2",
              "graph3",
              "graph4",
              "graph5",
              "graph6",
              "graph7",
              "graph8",
              "terminal-foreground",
              "terminal-background",
              "terminal-cursor",
              "terminal-selection",
              "ansi-black",
              "ansi-red",
              "ansi-green",
              "ansi-yellow",
              "ansi-blue",
              "ansi-magenta",
              "ansi-cyan",
              "ansi-white",
              "ansi-bright-black",
              "ansi-bright-red",
              "ansi-bright-green",
              "ansi-bright-yellow",
              "ansi-bright-blue",
              "ansi-bright-magenta",
              "ansi-bright-cyan",
              "ansi-bright-white"
            ]
          },
          "color": {
            "type": "object",
            "properties": {
              "red": {
                "type": "integer",
                "minimum": 0,
                "maximum": 255
              },
              "green": {
                "type": "integer",
                "minimum": 0,
                "maximum": 255
              },
              "blue": {
                "type": "integer",
                "minimum": 0,
                "maximum": 255
              },
              "alpha": {
                "type": "integer",
                "minimum": 0,
                "maximum": 255
              }
            },
            "required": [
              "red",
              "green",
              "blue",
              "alpha"
            ],
            "additionalProperties": false
          }
        },
        "required": [
          "role",
          "color"
        ],
        "additionalProperties": false
      }
    }
  },
  "required": [
    "id",
    "name-key",
    "appearance"
  ],
  "additionalProperties": false
}
```

