# `notification`: contribution

A contribution: an array of tables `[[notification]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "notifications": messages that the user can act on.

**Check it:** `notifications.list` of the control API reads what the person was shown, whether it is still on the screen, and its buttons.

## `[[notification]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `severity` (one of `"error"`, `"warning"`, `"information"`, `"hint"`, required): `hint`: Not shown among the problems, only in the editor.
- `text-key` (string, required): Key of the text in the string resources.
- `actions` (array of tables): The buttons, the main one first.
  - `title-key` (string, required): Key of the title in the string resources.
  - `command` (string, required): Run without arguments when the user presses the button, which also hides the notification. A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. The person who presses it waits for the plugin: its command may ask them something (`dialogs`).

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `contribution.foreign-command`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `notification` and does something a person sees: every file of its folder, [`examples/notification`](../examples/notification/). A plugin is a folder named by its id, here `author.greeting`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A notification with a button: "Greeting: Greet" shows "Hello, World!" with the button "Again", which greets again.
id = "author.greeting"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.greeting.greet"
title-key = "commands.greet"

[[notification]]
id = "author.greeting.hello"
severity = "information"
text-key = "notifications.hello"
actions = [{ title-key = "notifications.again", command = "author.greeting.greet" }]
```

### `src/main.ts`

```ts
// Shows the notification with the value of its argument `who`.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.greeting.greet") {
        notifications.show("author.greeting.hello", [{ name: "who", value: "World" }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Greeting"

[commands]
greet = "Greeting: Greet"

[notifications]
# `%{who}` is replaced with the argument `who` of `notifications.show`.
hello = "Hello, %{who}!"
again = "Again"
```

## JSON Schema of an entry of `[[notification]]`

```json
{
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    },
    "severity": {
      "description": "`hint`: Not shown among the problems, only in the editor.",
      "type": "string",
      "enum": [
        "error",
        "warning",
        "information",
        "hint"
      ]
    },
    "text-key": {
      "description": "Key of the text in the string resources.",
      "type": "string"
    },
    "actions": {
      "description": "The buttons, the main one first.",
      "type": "array",
      "items": {
        "type": "object",
        "properties": {
          "title-key": {
            "description": "Key of the title in the string resources.",
            "type": "string"
          },
          "command": {
            "description": "Run without arguments when the user presses the button, which also hides the notification. A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. The person who presses it waits for the plugin: its command may ask them something (`dialogs`).",
            "type": "string"
          }
        },
        "required": [
          "title-key",
          "command"
        ],
        "additionalProperties": false
      }
    }
  },
  "required": [
    "id",
    "severity",
    "text-key"
  ],
  "additionalProperties": false
}
```

