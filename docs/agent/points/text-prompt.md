# `text-prompt`: contribution

A contribution: an array of tables `[[text-prompt]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

A field where the user types one line, such as the name of a new branch: `ask-text` shows it, and Enter runs a command of the plugin with what the user typed. The core writes the name of the plugin in the dialog.

## `[[text-prompt]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `title-key` (string, required): Key of the title in the string resources.
- `placeholder-key` (string): Key of the text in the empty field.
- `command` (string, required): A command of the plugin with the parameter `text` of the kind `text` (`dialogs.invalid-prompt`): it gets what the user typed, also nothing, when the user presses Enter. Escape runs nothing.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `dialogs.invalid-prompt`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `text-prompt` and does something a person sees: every file of its folder, [`examples/text-prompt`](../examples/text-prompt/). A plugin is a folder named by its id, here `author.ask`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A text prompt: "Ask: Your Name" asks for a name; Enter runs "author.ask.answer" with what the person typed, which
# says "Nice to meet you, <name>".
id = "author.ask"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[text-prompt]]
id = "author.ask.name"
title-key = "prompts.name"
placeholder-key = "prompts.hint"
command = "author.ask.answer"

[[command]]
id = "author.ask.start"
title-key = "commands.start"

[[command]]
id = "author.ask.answer"
title-key = "commands.answer"
parameters = [{ name = "text", kind = "text", required = true }]

[[notification]]
id = "author.ask.met"
severity = "information"
text-key = "notifications.met"
```

### `src/main.ts`

```ts
// `dialogs.askText` shows the prompt while the person waits for the command; the answer is the argument `text` of
// the command of the prompt.
import { dialogs, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.ask.start") {
        dialogs.askText("author.ask.name", "", undefined, []);
      } else if (command === "author.ask.answer") {
        const text = args.find((arg) => arg.name === "text")?.value;
        const name = text?.tag === "text" ? text.val : "";
        notifications.show("author.ask.met", [{ name: "name", value: name }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Ask"

[prompts]
name = "Your name"
hint = "Ada"

[commands]
start = "Ask: Your Name"
answer = "Ask: Answer"

[notifications]
met = "Nice to meet you, %{name}"
```

## JSON Schema of an entry of `[[text-prompt]]`

```json
{
  "description": "A field where the user types one line, such as the name of a new branch: `ask-text` shows it, and Enter runs a command of the plugin with what the user typed. The core writes the name of the plugin in the dialog.",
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
    "placeholder-key": {
      "description": "Key of the text in the empty field.",
      "type": "string"
    },
    "command": {
      "description": "A command of the plugin with the parameter `text` of the kind `text` (`dialogs.invalid-prompt`): it gets what the user typed, also nothing, when the user presses Enter. Escape runs nothing.",
      "type": "string"
    }
  },
  "required": [
    "id",
    "title-key",
    "command"
  ],
  "additionalProperties": false
}
```

