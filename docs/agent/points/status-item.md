# `status-item`: contribution

A contribution: an array of tables `[[status-item]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "status items": texts in the status bar.

**Check it:** `status-bar.items` of the control API reads what the item shows, also its `initial` status before the code runs.

## `[[status-item]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `side` (one of `"left"`, `"right"`, required)
- `order` (integer, required): Of the items of one side the ones with a smaller number are closer to the edge of the window; the ones of the core are tens: 10, 20 and so on.
- `initial` (table): What the item shows until the plugin calls `update`, such as before a third-party plugin is woken: data of the manifest, no code runs for it. Its command wakes the plugin. Absent: nothing is shown until then. Added in 0.4.
  - `text` (table, required): A word or two: of more than 60 characters of a third-party plugin a part is shown. The tooltip says the rest.

    A text of the plugin's string resources. `%{name}` in it is replaced with the value of the argument `name`. The values are data, such as the name of a file or a version: they are shown as they are.
    - `key` (string, required)
    - `arguments` (array of tables)
      - `name` (string, required)
      - `value` (string, required)
  - `tooltip` (table): Shown when the pointer is over the item.

    A text of the plugin's string resources. `%{name}` in it is replaced with the value of the argument `name`. The values are data, such as the name of a file or a version: they are shown as they are.
    - `key` (string, required)
    - `arguments` (array of tables)
      - `name` (string, required)
      - `value` (string, required)
  - `level` (one of `"normal"`, `"busy"`, `"warning"`, `"error"`, required): `busy`: Something is going on: the core shows that it is.
  - `command` (string): Run when the user presses the item. A command that shows a list of choices above the item calls `pick-lists.show` with the anchor `status-item`.
  - `icon` (one of `{ file = … }`, `"directory"`, `{ symbol = … }`, `{ severity = … }`, `{ action = … }`, `{ picture = … }`): Shown before the text.

    What an icon stands for. Which picture it is, the core decides.
    - `file = …` (string): The type of a file. The payload is its name or its path.
    - `symbol = …` (one of `"file"`, `"directory"`, `"module"`, `"class"`, `"interface"`, `"type-alias"`, `"enum"`, `"enum-member"`, `"function"`, `"method"`, `"constructor"`, `"property"`, `"variable"`, `"constant"`, `"type-parameter"`, `"keyword"`, `"text"`): What a name stands for. It decides the icon.

      `text`: Everything else.
    - `severity = …` (one of `"error"`, `"warning"`, `"information"`, `"hint"`): `hint`: Not shown among the problems, only in the editor.
    - `action = …` (one of `"project"`, `"structure"`, `"problems"`, `"find"`, `"search"`, `"settings"`, `"refresh"`, `"expand-all"`, `"collapse-all"`, `"previous"`, `"next"`, `"close"`, `"run"`, `"stop"`, `"branch"`, `"tag"`, `"stash"`, `"package"`, `"script"`, `"terminal"`, `"commit"`, `"history"`, `"plugin"`, `"sleeping"`, `"disabled"`, `"locked"`, `"draft"`, `"frozen"`, `"add"`, `"locate"`): What a tool window or a button is for.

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

      `add`: Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.

      `locate`: Shows where something is, such as the file of the editor in a tree.
    - `picture = …` (string): A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`. Added in 0.4.3.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `icons.invalid-picture`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `status-item` and does something a person sees: every file of its folder, [`examples/status-item`](../examples/status-item/). A plugin is a folder named by its id, here `author.ready`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# An item of the status bar that needs no code: it says "Ready" on the right from the start, and its tooltip
# "Nothing to do". A plugin with code changes it with `statusBar.update`.
id = "author.ready"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"

[[status-item]]
id = "author.ready.state"
side = "right"
order = 100
initial = { text = { key = "status.ready" }, tooltip = { key = "status.idle" }, level = "normal" }
```

### `strings/en.toml`

```toml
name = "Ready"

[status]
ready = "Ready"
idle = "Nothing to do"
```

## JSON Schema of an entry of `[[status-item]]`

```json
{
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    },
    "side": {
      "type": "string",
      "enum": [
        "left",
        "right"
      ]
    },
    "order": {
      "description": "Of the items of one side the ones with a smaller number are closer to the edge of the window; the ones of the core are tens: 10, 20 and so on.",
      "type": "integer",
      "minimum": -2147483648,
      "maximum": 2147483647
    },
    "initial": {
      "description": "What the item shows until the plugin calls `update`, such as before a third-party plugin is woken: data of the manifest, no code runs for it. Its command wakes the plugin. Absent: nothing is shown until then. Added in 0.4.",
      "type": "object",
      "properties": {
        "text": {
          "description": "A word or two: of more than 60 characters of a third-party plugin a part is shown. The tooltip says the rest.\n\nA text of the plugin's string resources. `%{name}` in it is replaced with the value of the argument `name`. The values are data, such as the name of a file or a version: they are shown as they are.",
          "type": "object",
          "properties": {
            "key": {
              "type": "string"
            },
            "arguments": {
              "type": "array",
              "items": {
                "type": "object",
                "properties": {
                  "name": {
                    "type": "string"
                  },
                  "value": {
                    "type": "string"
                  }
                },
                "required": [
                  "name",
                  "value"
                ],
                "additionalProperties": false
              }
            }
          },
          "required": [
            "key"
          ],
          "additionalProperties": false
        },
        "tooltip": {
          "description": "Shown when the pointer is over the item.\n\nA text of the plugin's string resources. `%{name}` in it is replaced with the value of the argument `name`. The values are data, such as the name of a file or a version: they are shown as they are.",
          "type": "object",
          "properties": {
            "key": {
              "type": "string"
            },
            "arguments": {
              "type": "array",
              "items": {
                "type": "object",
                "properties": {
                  "name": {
                    "type": "string"
                  },
                  "value": {
                    "type": "string"
                  }
                },
                "required": [
                  "name",
                  "value"
                ],
                "additionalProperties": false
              }
            }
          },
          "required": [
            "key"
          ],
          "additionalProperties": false
        },
        "level": {
          "description": "`busy`: Something is going on: the core shows that it is.",
          "type": "string",
          "enum": [
            "normal",
            "busy",
            "warning",
            "error"
          ]
        },
        "command": {
          "description": "Run when the user presses the item. A command that shows a list of choices above the item calls `pick-lists.show` with the anchor `status-item`.",
          "type": "string"
        },
        "icon": {
          "description": "Shown before the text.\n\nWhat an icon stands for. Which picture it is, the core decides.",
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
                  "description": "What a tool window or a button is for.\n\n`find`: What was found, such as the usages of a name.\n\n`run`: Starts something, such as a script.\n\n`stop`: Ends what runs.\n\n`branch`: A branch of a version control system.\n\n`stash`: Changes put aside.\n\n`package`: A package, such as one with a `package.json`.\n\n`script`: A script, such as one of `package.json`.\n\n`terminal`: A terminal, where the user types commands and programs run.\n\n`commit`: A commit of a version control system, and the window where one is made.\n\n`history`: The history of a version control system: its commits, as a log shows them.\n\n`plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.\n\n`sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.\n\n`disabled`: Turned off by a person.\n\n`locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.\n\n`draft`: Changes as its sources do, such as a plugin that runs from its sources.\n\n`frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.\n\n`add`: Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.\n\n`locate`: Shows where something is, such as the file of the editor in a tree.",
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
                    "frozen",
                    "add",
                    "locate"
                  ]
                }
              },
              "required": [
                "action"
              ],
              "additionalProperties": false
            },
            {
              "description": "A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`. Added in 0.4.3.",
              "type": "object",
              "properties": {
                "picture": {
                  "type": "string"
                }
              },
              "required": [
                "picture"
              ],
              "additionalProperties": false
            }
          ]
        }
      },
      "required": [
        "text",
        "level"
      ],
      "additionalProperties": false
    }
  },
  "required": [
    "id",
    "side",
    "order"
  ],
  "additionalProperties": false
}
```

