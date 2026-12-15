# `command`: contribution

A contribution: an array of tables `[[command]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "commands": actions with a stable id that Find Action, shortcuts and other plugins run.

**Check it:** `commands.execute` of the control API runs the command; what it showed, `notifications.list`, `status-bar.items` and `tool-windows.content` read.

## `[[command]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `title-key` (string, required): Key of the title in the string resources.
- `condition` (string): When the command is available; absent means always. See `keymap.key-binding.context` for the syntax. Where it is not, Find Action shows it as inactive and its keys are free for the next binding.
- `parameters` (array of tables): A command with required parameters is run by other code only: Find Action and shortcuts have nothing to pass.
  - `name` (string, required): Not blank, unique in the command.
  - `kind` (one of `"boolean"`, `"integer"`, `"number"`, `"text"`, `"texts"`, required): The type of a setting or of a command argument.
  - `required` (boolean)

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Its handler: `commandHandler`

The code of the plugin implements `commandHandler` of its default export, the handler [`command-handler`](command-handler.md); these are its functions and types, from `webcyclone.d.ts`.

```ts
run(command: string, args: readonly Argument[]): Promise<void> | void;

export interface Argument {
  name: string;
  value: Value;
}

export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
}

/** The value of a setting or of a command argument. */
export type Value =
  | { tag: "boolean"; val: boolean }
  | { tag: "integer"; val: number }
  | { tag: "number"; val: number }
  | { tag: "text"; val: string }
  | { tag: "texts"; val: string[] };
```

## Example

The smallest plugin that uses `command` and does something a person sees: every file of its folder, [`examples/command`](../examples/command/). A plugin is a folder named by its id, here `author.hello`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A command: Find Action has "Hello: Say Hello", and running it shows the notification "Hello from a command".
id = "author.hello"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.hello.say"
title-key = "commands.say"

[[notification]]
id = "author.hello.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// The core calls `run` of `commandHandler` with the id of the command a person ran.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.hello.say") {
        notifications.show("author.hello.said", []);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Hello"

[commands]
say = "Hello: Say Hello"

[notifications]
said = "Hello from a command"
```

## JSON Schema of an entry of `[[command]]`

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
    "condition": {
      "description": "When the command is available; absent means always. See `keymap.key-binding.context` for the syntax. Where it is not, Find Action shows it as inactive and its keys are free for the next binding.",
      "type": "string"
    },
    "parameters": {
      "description": "A command with required parameters is run by other code only: Find Action and shortcuts have nothing to pass.",
      "type": "array",
      "items": {
        "type": "object",
        "properties": {
          "name": {
            "description": "Not blank, unique in the command.",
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
          "required": {
            "type": "boolean"
          }
        },
        "required": [
          "name",
          "kind"
        ],
        "additionalProperties": false
      }
    }
  },
  "required": [
    "id",
    "title-key"
  ],
  "additionalProperties": false
}
```

