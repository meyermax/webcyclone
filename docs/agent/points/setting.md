# `setting`: contribution

A contribution: an array of tables `[[setting]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "settings": the schema of what a plugin lets its user configure.

## `[[setting]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `key` (string, required): Also the place in the settings file: `themes.current` is `current` in the table `[themes]`.
- `kind` (one of `"boolean"`, `"integer"`, `"number"`, `"text"`, `"texts"`, required): The type of a setting or of a command argument.
- `default` (the value of its kind: string, integer, number, boolean or array of strings, required): Has the kind `kind`.

  The value of a setting or of a command argument.
- `description-key` (string, required): Key of the description in the string resources.
- `choices` (array of tables): The values it may have, `default` among them; empty means any. A value in a settings file that is not one of them is not used.
  - `value` (the value of its kind: string, integer, number, boolean or array of strings, required): Has the kind of the setting.

    The value of a setting or of a command argument.
  - `title-key` (string, required): Key of its name in the string resources.
- `program` (boolean): The value names a program that WebCyclone or the plugin starts, its arguments or its environment (`git.path`, `terminal.shell-path`): only a person changes it, and an agent of the control API is refused (`control.person-only`). In `plugin.toml`: `program = true`; absent, false.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `control.person-only`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `setting` and does something a person sees: every file of its folder, [`examples/setting`](../examples/setting/). A plugin is a folder named by its id, here `author.salute`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A setting: `author.salute.name` in the table `[author.salute]` of the settings, "World" by default. "Salute: Greet"
# shows "Hello, World!", or the name the person set.
id = "author.salute"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[setting]]
key = "author.salute.name"
kind = "text"
default = "World"
description-key = "settings.name"

[[command]]
id = "author.salute.greet"
title-key = "commands.greet"

[[notification]]
id = "author.salute.hello"
severity = "information"
text-key = "notifications.hello"
```

### `src/main.ts`

```ts
// Reads the setting when the command runs: its value is a `Value`, `{ tag: "text", val: "World" }` here.
import { notifications, settings, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.salute.greet") {
        const name = settings.get("author.salute.name");
        const who = name.tag === "text" ? name.val : "World";
        notifications.show("author.salute.hello", [{ name: "who", value: who }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Salute"

[settings]
name = "Whom Salute greets"

[commands]
greet = "Salute: Greet"

[notifications]
hello = "Hello, %{who}!"
```

## JSON Schema of an entry of `[[setting]]`

```json
{
  "type": "object",
  "properties": {
    "key": {
      "description": "Also the place in the settings file: `themes.current` is `current` in the table `[themes]`.",
      "type": "string"
    },
    "kind": {
      "description": "The type of a setting or of a command argument.",
      "type": "string",
      "enum": [
        "boolean",
        "integer",
        "number",
        "text",
        "texts"
      ]
    },
    "default": {
      "description": "Has the kind `kind`.\n\nThe value of a setting or of a command argument.",
      "type": [
        "string",
        "integer",
        "number",
        "boolean",
        "array"
      ],
      "items": {
        "type": "string"
      }
    },
    "description-key": {
      "description": "Key of the description in the string resources.",
      "type": "string"
    },
    "choices": {
      "description": "The values it may have, `default` among them; empty means any. A value in a settings file that is not one of them is not used.",
      "type": "array",
      "items": {
        "type": "object",
        "properties": {
          "value": {
            "description": "Has the kind of the setting.\n\nThe value of a setting or of a command argument.",
            "type": [
              "string",
              "integer",
              "number",
              "boolean",
              "array"
            ],
            "items": {
              "type": "string"
            }
          },
          "title-key": {
            "description": "Key of its name in the string resources.",
            "type": "string"
          }
        },
        "required": [
          "value",
          "title-key"
        ],
        "additionalProperties": false
      }
    },
    "program": {
      "description": "The value names a program that WebCyclone or the plugin starts, its arguments or its environment (`git.path`, `terminal.shell-path`): only a person changes it, and an agent of the control API is refused (`control.person-only`). In `plugin.toml`: `program = true`; absent, false.",
      "type": "boolean"
    }
  },
  "required": [
    "key",
    "kind",
    "default",
    "description-key"
  ],
  "additionalProperties": false
}
```

