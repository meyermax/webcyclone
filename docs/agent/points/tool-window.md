# `tool-window`: contribution

A contribution: an array of tables `[[tool-window]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.0. Generated from the contract of plugins; do not edit.

## What it is

Extension point "tool windows": panels around the editor. The plugin describes the content with data, the core draws it: a tree, a list, a text, a table or a form. A built-in plugin may draw a window itself (`native`).

The core asks for the content when it has to show it, and for a tree one level at a time, so a project with 100 thousand files costs as much as the part of it that is expanded. When the content changes, the plugin calls `refresh` and the core asks again.

## `[[tool-window]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `title-key` (string, required): Key of the title in the string resources.
- `location` (one of `"left"`, `"right"`, `"bottom"`, required): Where the window is placed until the user moves it.

  A side of the main window. Called `location` until 0.4.
- `icon` (one of `{ file = … }`, `"directory"`, `{ symbol = … }`, `{ severity = … }`, `{ action = … }`): For the button of the window; absent means the title.

  What an icon stands for. Which picture it is, the core decides.
  - `file = …` (string): The type of a file. The payload is its name or its path.
  - `symbol = …` (one of `"file"`, `"directory"`, `"module"`, `"class"`, `"interface"`, `"type-alias"`, `"enum"`, `"enum-member"`, `"function"`, `"method"`, `"constructor"`, `"property"`, `"variable"`, `"constant"`, `"type-parameter"`, `"keyword"`, `"text"`): What a name stands for. It decides the icon.

    `text`: Everything else.
  - `severity = …` (one of `"error"`, `"warning"`, `"information"`, `"hint"`): `hint`: Not shown among the problems, only in the editor.
  - `action = …` (one of `"project"`, `"structure"`, `"problems"`, `"find"`, `"search"`, `"settings"`, `"refresh"`, `"expand-all"`, `"collapse-all"`, `"previous"`, `"next"`, `"close"`, `"run"`, `"stop"`, `"branch"`, `"tag"`, `"stash"`, `"package"`, `"script"`, `"terminal"`, `"commit"`, `"history"`, `"plugin"`, `"sleeping"`, `"disabled"`, `"locked"`, `"draft"`, `"frozen"`): What a tool window or a button is for.

    `find`: What was found, such as the usages of a name.

    `run`: Starts something, such as a script.

    `stop`: Ends what runs.

    `branch`: A branch of a version control system.

    `stash`: Changes put aside.

    `package`: A package, such as one with a `package.json`.

    `script`: A script, such as one of `package.json`.

    `terminal`: A terminal, where the user types commands and programs run.

    `commit`: A commit of a version control system, and the window where one is made.

    `history`: The history of a version control system: its commits, as a log shows them.

    `plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.

    `sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.

    `disabled`: Turned off by a person.

    `locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.

    `draft`: Changes as its sources do, such as a plugin that runs from its sources.

    `frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.
- `toggle-command` (string, required): The command that shows and hides the window: the plugin contributes it too, without required parameters. The button of the window runs it, so the button, a shortcut and Find Action are the same; usually it calls `toggle`.
- `content` (one of `"tree"`, `"list"`, `"text"`, `{ table = … }`, `"form"`, `{ native = … }`, required): What the window shows and which function of `tool-window-handler` the core calls for it.
  - `table = …` (table): `table-rows`. Added in 0.4.
    - `columns` (array of tables): At least one, the ids unique in the table (`tool-windows.invalid-table`).
      - `id` (string, required): Unique in the table, such as `file`; `table-sort.by` and `check-change.cell` name it.
      - `title-key` (string, required): Key of the title in the string resources.
      - `kind` (one of `"text"`, `"number"`, `"check"`, `"icon"`, required): What the cells of a column are. A cell of another kind is shown empty.

        `number`: Aligned to the right.

        `check`: A check box: the user checks it at once, and the plugin is told (`tool-window-event.checked`).

        `icon`: An icon, such as the state of something. Added in 0.4.
      - `width` (integer): In logical pixels; absent: the core decides. The user changes it.
      - `sortable` (boolean): A click on the title sorts the rows by the column: the core asks the plugin for the rows in that order.
  - `native = …` (table): None: a built-in plugin draws the window itself. It gives the core the view of the window with the id of the contribution outside of this contract; the core shows it where the window is. `refresh` and `select` do not apply to it (`tool-windows.wrong-content`); `show`, `toggle`, the button and the place are the same as for any window. Built-in plugins only (`contribution.trust`).
    - `key-context` (string): A view with a key context takes the keystrokes before the key bindings while it has the focus: all of them but the ones with `cmd` and the ones of the bindings whose condition has this key, which the core sets while the focus is in the view. So the terminal names `terminal`, and a shell gets Escape, Ctrl+M and the arrows that a global binding would take. The key is not one of the core (`keymap.key-binding.context`, `tool-windows.invalid-key-context`). Absent: the bindings come first, as everywhere.
- `open-at-start` (boolean): Whether it is shown at its first appearance in the project, before the user or the plugin shows it. A window the project had before — its plugin registered again, turned off and on, installed again, the application started again — is shown or hidden as the person left it, hidden when nothing says that.
- `actions` (array of tables): Buttons in the title of the window, in this order. A command that does not exist is not an error: the plugin that owns it may be absent, and the button is not shown. Where the command is not available, the button is inactive. A command with the parameter `element` gets the selected node, see `menus.menu-item.command`.
  - `command` (string, required): A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. Its title is the tooltip of the button.
  - `icon` (one of `{ file = … }`, `"directory"`, `{ symbol = … }`, `{ severity = … }`, `{ action = … }`, required): What an icon stands for. Which picture it is, the core decides.
    - `file = …` (string): The type of a file. The payload is its name or its path.
    - `symbol = …` (one of `"file"`, `"directory"`, `"module"`, `"class"`, `"interface"`, `"type-alias"`, `"enum"`, `"enum-member"`, `"function"`, `"method"`, `"constructor"`, `"property"`, `"variable"`, `"constant"`, `"type-parameter"`, `"keyword"`, `"text"`): What a name stands for. It decides the icon.

      `text`: Everything else.
    - `severity = …` (one of `"error"`, `"warning"`, `"information"`, `"hint"`): `hint`: Not shown among the problems, only in the editor.
    - `action = …` (one of `"project"`, `"structure"`, `"problems"`, `"find"`, `"search"`, `"settings"`, `"refresh"`, `"expand-all"`, `"collapse-all"`, `"previous"`, `"next"`, `"close"`, `"run"`, `"stop"`, `"branch"`, `"tag"`, `"stash"`, `"package"`, `"script"`, `"terminal"`, `"commit"`, `"history"`, `"plugin"`, `"sleeping"`, `"disabled"`, `"locked"`, `"draft"`, `"frozen"`): What a tool window or a button is for.

      `find`: What was found, such as the usages of a name.

      `run`: Starts something, such as a script.

      `stop`: Ends what runs.

      `branch`: A branch of a version control system.

      `stash`: Changes put aside.

      `package`: A package, such as one with a `package.json`.

      `script`: A script, such as one of `package.json`.

      `terminal`: A terminal, where the user types commands and programs run.

      `commit`: A commit of a version control system, and the window where one is made.

      `history`: The history of a version control system: its commits, as a log shows them.

      `plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.

      `sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.

      `disabled`: Turned off by a person.

      `locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.

      `draft`: Changes as its sources do, such as a plugin that runs from its sources.

      `frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `contribution.foreign-command`, `contribution.trust`, `tool-windows.invalid-key-context`, `tool-windows.invalid-table`, `tool-windows.wrong-content`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `tool-window` and does something a person sees: every file of its folder, [`examples/tool-window`](../examples/tool-window/). A plugin is a folder named by its id, here `author.notes`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A tool window with a list, at the bottom: "Notes: Toggle Window" or its button shows it, with two notes. The core
# draws the list and asks the plugin for its items when it shows it.
id = "author.notes"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.notes.toggle"
title-key = "commands.toggle"

[[tool-window]]
id = "author.notes.list"
title-key = "windows.list"
location = "bottom"
icon = { action = "find" }
toggle-command = "author.notes.toggle"
content = "list"
open-at-start = false
```

### `src/main.ts`

```ts
// The command of the button shows and hides the window; `listItems` gives what the list shows.
import { toolWindows, type ListItem, type Plugin } from "webcyclone:plugin";

const notes: ListItem[] = [
  { id: "milk", label: { tag: "data", val: "Buy milk" }, matches: [] },
  { id: "call", label: { tag: "data", val: "Call Ada" }, matches: [], detail: "today" },
];

export default {
  commandHandler: {
    run(command) {
      if (command === "author.notes.toggle") {
        toolWindows.toggle("author.notes.list");
      }
    },
  },
  toolWindowHandler: {
    listItems(window) {
      return window === "author.notes.list" ? notes : [];
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Notes"

[commands]
toggle = "Notes: Toggle Window"

[windows]
list = "Notes"
```

## JSON Schema of an entry of `[[tool-window]]`

```json
{
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    },
    "title-key": {
      "description": "Key of the title in the string resources.",
      "type": "string"
    },
    "location": {
      "description": "Where the window is placed until the user moves it.\n\nA side of the main window. Called `location` until 0.4.",
      "type": "string",
      "enum": [
        "left",
        "right",
        "bottom"
      ]
    },
    "icon": {
      "description": "For the button of the window; absent means the title.\n\nWhat an icon stands for. Which picture it is, the core decides.",
      "oneOf": [
        {
          "description": "The type of a file. The payload is its name or its path.",
          "type": "object",
          "properties": {
            "file": {
              "type": "string"
            }
          },
          "required": [
            "file"
          ],
          "additionalProperties": false
        },
        {
          "const": "directory"
        },
        {
          "type": "object",
          "properties": {
            "symbol": {
              "description": "What a name stands for. It decides the icon.\n\n`text`: Everything else.",
              "type": "string",
              "enum": [
                "file",
                "directory",
                "module",
                "class",
                "interface",
                "type-alias",
                "enum",
                "enum-member",
                "function",
                "method",
                "constructor",
                "property",
                "variable",
                "constant",
                "type-parameter",
                "keyword",
                "text"
              ]
            }
          },
          "required": [
            "symbol"
          ],
          "additionalProperties": false
        },
        {
          "type": "object",
          "properties": {
            "severity": {
              "description": "`hint`: Not shown among the problems, only in the editor.",
              "type": "string",
              "enum": [
                "error",
                "warning",
                "information",
                "hint"
              ]
            }
          },
          "required": [
            "severity"
          ],
          "additionalProperties": false
        },
        {
          "type": "object",
          "properties": {
            "action": {
              "description": "What a tool window or a button is for.\n\n`find`: What was found, such as the usages of a name.\n\n`run`: Starts something, such as a script.\n\n`stop`: Ends what runs.\n\n`branch`: A branch of a version control system.\n\n`stash`: Changes put aside.\n\n`package`: A package, such as one with a `package.json`.\n\n`script`: A script, such as one of `package.json`.\n\n`terminal`: A terminal, where the user types commands and programs run.\n\n`commit`: A commit of a version control system, and the window where one is made.\n\n`history`: The history of a version control system: its commits, as a log shows them.\n\n`plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.\n\n`sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.\n\n`disabled`: Turned off by a person.\n\n`locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.\n\n`draft`: Changes as its sources do, such as a plugin that runs from its sources.\n\n`frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.",
              "type": "string",
              "enum": [
                "project",
                "structure",
                "problems",
                "find",
                "search",
                "settings",
                "refresh",
                "expand-all",
                "collapse-all",
                "previous",
                "next",
                "close",
                "run",
                "stop",
                "branch",
                "tag",
                "stash",
                "package",
                "script",
                "terminal",
                "commit",
                "history",
                "plugin",
                "sleeping",
                "disabled",
                "locked",
                "draft",
                "frozen"
              ]
            }
          },
          "required": [
            "action"
          ],
          "additionalProperties": false
        }
      ]
    },
    "toggle-command": {
      "description": "The command that shows and hides the window: the plugin contributes it too, without required parameters. The button of the window runs it, so the button, a shortcut and Find Action are the same; usually it calls `toggle`.",
      "type": "string"
    },
    "content": {
      "description": "What the window shows and which function of `tool-window-handler` the core calls for it.",
      "oneOf": [
        {
          "description": "`tree-children`",
          "const": "tree"
        },
        {
          "description": "`list-items`",
          "const": "list"
        },
        {
          "description": "`text`",
          "const": "text"
        },
        {
          "description": "`table-rows`. Added in 0.4.",
          "type": "object",
          "properties": {
            "table": {
              "description": "The columns of a table. The rows come from `tool-window-handler.table-rows` in pages, so a table of many thousands of rows costs a frame the rows in sight.",
              "type": "object",
              "properties": {
                "columns": {
                  "description": "At least one, the ids unique in the table (`tool-windows.invalid-table`).",
                  "type": "array",
                  "items": {
                    "type": "object",
                    "properties": {
                      "id": {
                        "description": "Unique in the table, such as `file`; `table-sort.by` and `check-change.cell` name it.",
                        "type": "string"
                      },
                      "title-key": {
                        "description": "Key of the title in the string resources.",
                        "type": "string"
                      },
                      "kind": {
                        "description": "What the cells of a column are. A cell of another kind is shown empty.\n\n`number`: Aligned to the right.\n\n`check`: A check box: the user checks it at once, and the plugin is told (`tool-window-event.checked`).\n\n`icon`: An icon, such as the state of something. Added in 0.4.",
                        "type": "string",
                        "enum": [
                          "text",
                          "number",
                          "check",
                          "icon"
                        ]
                      },
                      "width": {
                        "description": "In logical pixels; absent: the core decides. The user changes it.",
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 4294967295
                      },
                      "sortable": {
                        "description": "A click on the title sorts the rows by the column: the core asks the plugin for the rows in that order.",
                        "type": "boolean"
                      }
                    },
                    "required": [
                      "id",
                      "title-key",
                      "kind"
                    ],
                    "additionalProperties": false
                  }
                }
              },
              "additionalProperties": false
            }
          },
          "required": [
            "table"
          ],
          "additionalProperties": false
        },
        {
          "description": "`form`. Added in 0.4.",
          "const": "form"
        },
        {
          "description": "None: a built-in plugin draws the window itself. It gives the core the view of the window with the id of the contribution outside of this contract; the core shows it where the window is. `refresh` and `select` do not apply to it (`tool-windows.wrong-content`); `show`, `toggle`, the button and the place are the same as for any window. Built-in plugins only (`contribution.trust`).",
          "type": "object",
          "properties": {
            "native": {
              "description": "A window that a built-in plugin draws.",
              "type": "object",
              "properties": {
                "key-context": {
                  "description": "A view with a key context takes the keystrokes before the key bindings while it has the focus: all of them but the ones with `cmd` and the ones of the bindings whose condition has this key, which the core sets while the focus is in the view. So the terminal names `terminal`, and a shell gets Escape, Ctrl+M and the arrows that a global binding would take. The key is not one of the core (`keymap.key-binding.context`, `tool-windows.invalid-key-context`). Absent: the bindings come first, as everywhere.",
                  "type": "string"
                }
              },
              "additionalProperties": false
            }
          },
          "required": [
            "native"
          ],
          "additionalProperties": false
        }
      ]
    },
    "open-at-start": {
      "description": "Whether it is shown at its first appearance in the project, before the user or the plugin shows it. A window the project had before — its plugin registered again, turned off and on, installed again, the application started again — is shown or hidden as the person left it, hidden when nothing says that.",
      "type": "boolean"
    },
    "actions": {
      "description": "Buttons in the title of the window, in this order. A command that does not exist is not an error: the plugin that owns it may be absent, and the button is not shown. Where the command is not available, the button is inactive. A command with the parameter `element` gets the selected node, see `menus.menu-item.command`.",
      "type": "array",
      "items": {
        "description": "A button in the title of a tool window.",
        "type": "object",
        "properties": {
          "command": {
            "description": "A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. Its title is the tooltip of the button.",
            "type": "string"
          },
          "icon": {
            "description": "What an icon stands for. Which picture it is, the core decides.",
            "oneOf": [
              {
                "description": "The type of a file. The payload is its name or its path.",
                "type": "object",
                "properties": {
                  "file": {
                    "type": "string"
                  }
                },
                "required": [
                  "file"
                ],
                "additionalProperties": false
              },
              {
                "const": "directory"
              },
              {
                "type": "object",
                "properties": {
                  "symbol": {
                    "description": "What a name stands for. It decides the icon.\n\n`text`: Everything else.",
                    "type": "string",
                    "enum": [
                      "file",
                      "directory",
                      "module",
                      "class",
                      "interface",
                      "type-alias",
                      "enum",
                      "enum-member",
                      "function",
                      "method",
                      "constructor",
                      "property",
                      "variable",
                      "constant",
                      "type-parameter",
                      "keyword",
                      "text"
                    ]
                  }
                },
                "required": [
                  "symbol"
                ],
                "additionalProperties": false
              },
              {
                "type": "object",
                "properties": {
                  "severity": {
                    "description": "`hint`: Not shown among the problems, only in the editor.",
                    "type": "string",
                    "enum": [
                      "error",
                      "warning",
                      "information",
                      "hint"
                    ]
                  }
                },
                "required": [
                  "severity"
                ],
                "additionalProperties": false
              },
              {
                "type": "object",
                "properties": {
                  "action": {
                    "description": "What a tool window or a button is for.\n\n`find`: What was found, such as the usages of a name.\n\n`run`: Starts something, such as a script.\n\n`stop`: Ends what runs.\n\n`branch`: A branch of a version control system.\n\n`stash`: Changes put aside.\n\n`package`: A package, such as one with a `package.json`.\n\n`script`: A script, such as one of `package.json`.\n\n`terminal`: A terminal, where the user types commands and programs run.\n\n`commit`: A commit of a version control system, and the window where one is made.\n\n`history`: The history of a version control system: its commits, as a log shows them.\n\n`plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.\n\n`sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.\n\n`disabled`: Turned off by a person.\n\n`locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.\n\n`draft`: Changes as its sources do, such as a plugin that runs from its sources.\n\n`frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.",
                    "type": "string",
                    "enum": [
                      "project",
                      "structure",
                      "problems",
                      "find",
                      "search",
                      "settings",
                      "refresh",
                      "expand-all",
                      "collapse-all",
                      "previous",
                      "next",
                      "close",
                      "run",
                      "stop",
                      "branch",
                      "tag",
                      "stash",
                      "package",
                      "script",
                      "terminal",
                      "commit",
                      "history",
                      "plugin",
                      "sleeping",
                      "disabled",
                      "locked",
                      "draft",
                      "frozen"
                    ]
                  }
                },
                "required": [
                  "action"
                ],
                "additionalProperties": false
              }
            ]
          }
        },
        "required": [
          "command",
          "icon"
        ],
        "additionalProperties": false
      }
    }
  },
  "required": [
    "id",
    "title-key",
    "location",
    "toggle-command",
    "content"
  ],
  "additionalProperties": false
}
```

