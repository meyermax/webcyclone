# `menu-item`: contribution

A contribution: an array of tables `[[menu-item]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "menu items": commands in the menus that the right button opens, and in the one of the button "⋮" in the title of a tool window.

## `[[menu-item]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `command` (string, required): A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. A command that does not exist is not an error: the plugin that owns it may be absent, and the item is not shown. Where the command is not available, the item is inactive.

  In the menu of a tool window a command that has the parameter `element` of the kind `text` gets the id of the node or the list item that the menu was opened for. No other parameter may be required.

  The same command run otherwise while the focus is in the tool window, by its keys, by a button of the window (`tool-window.actions`) or from Find Action, gets the selected node or list item; without one it gets no `element`. So the parameter is not required.
- `menu` (one of `"editor"`, `{ tool-window = … }`, `{ tool-window-title = … }`, required)
  - `tool-window = …` (string): The payload is the id of the window.
  - `tool-window-title = …` (table): The menu of the button "⋮" in the title of a tool window: what is about the window and not about a row of it. The core draws the button when the menu has an item. Added in 0.4.2.
    - `window` (string, required): The id of the window.
    - `setting` (string): The key of a setting that is yes or no: the item has a check mark while it is yes. The command turns it. A setting that does not exist gives no mark.
    - `value` (string): The item is one of several to choose from: it has the mark while the setting, which is a text, is this value, and the command sets it.
- `group` (integer, required): Items of one group are together; the groups with smaller numbers come first. The ones of the core are tens: 10, 20 and so on.
- `order` (integer, required): The items of a group with smaller numbers come first, then the ones that were added earlier.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `contribution.foreign-command`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `menu-item` and does something a person sees: every file of its folder, [`examples/menu-item`](../examples/menu-item/). A plugin is a folder named by its id, here `author.menu`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# An item of the menu of the editor, which the right button opens: "Menu: Say Hello" shows "Hello from the menu".
id = "author.menu"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.menu.hello"
title-key = "commands.hello"

[[menu-item]]
command = "author.menu.hello"
menu = "editor"
group = 100
order = 1

[[notification]]
id = "author.menu.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// The item runs the command: `run` gets its id.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.menu.hello") {
        notifications.show("author.menu.said", []);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Menu"

[commands]
hello = "Menu: Say Hello"

[notifications]
said = "Hello from the menu"
```

## JSON Schema of an entry of `[[menu-item]]`

```json
{
  "type": "object",
  "properties": {
    "command": {
      "description": "A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. A command that does not exist is not an error: the plugin that owns it may be absent, and the item is not shown. Where the command is not available, the item is inactive.\n\nIn the menu of a tool window a command that has the parameter `element` of the kind `text` gets the id of the node or the list item that the menu was opened for. No other parameter may be required.\n\nThe same command run otherwise while the focus is in the tool window, by its keys, by a button of the window (`tool-window.actions`) or from Find Action, gets the selected node or list item; without one it gets no `element`. So the parameter is not required.",
      "type": "string"
    },
    "menu": {
      "oneOf": [
        {
          "const": "editor"
        },
        {
          "description": "The payload is the id of the window.",
          "type": "object",
          "properties": {
            "tool-window": {
              "type": "string"
            }
          },
          "required": [
            "tool-window"
          ],
          "additionalProperties": false
        },
        {
          "description": "The menu of the button \"⋮\" in the title of a tool window: what is about the window and not about a row of it. The core draws the button when the menu has an item. Added in 0.4.2.",
          "type": "object",
          "properties": {
            "tool-window-title": {
              "description": "An item of the menu in the title of a tool window.",
              "type": "object",
              "properties": {
                "window": {
                  "description": "The id of the window.",
                  "type": "string"
                },
                "setting": {
                  "description": "The key of a setting that is yes or no: the item has a check mark while it is yes. The command turns it. A setting that does not exist gives no mark.",
                  "type": "string"
                },
                "value": {
                  "description": "The item is one of several to choose from: it has the mark while the setting, which is a text, is this value, and the command sets it.",
                  "type": "string"
                }
              },
              "required": [
                "window"
              ],
              "additionalProperties": false
            }
          },
          "required": [
            "tool-window-title"
          ],
          "additionalProperties": false
        }
      ]
    },
    "group": {
      "description": "Items of one group are together; the groups with smaller numbers come first. The ones of the core are tens: 10, 20 and so on.",
      "type": "integer",
      "minimum": -2147483648,
      "maximum": 2147483647
    },
    "order": {
      "description": "The items of a group with smaller numbers come first, then the ones that were added earlier.",
      "type": "integer",
      "minimum": -2147483648,
      "maximum": 2147483647
    }
  },
  "required": [
    "command",
    "menu",
    "group",
    "order"
  ],
  "additionalProperties": false
}
```

