# `confirmation`: contribution

A contribution: an array of tables `[[confirmation]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

A question whether to do something that cannot be undone, such as deleting a stash: `confirm` shows it, and its button runs a command of the plugin. The core writes the name of the plugin in the dialog. Added in 0.4.

## `[[confirmation]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `title-key` (string, required): Key of the title in the string resources.
- `text-key` (string, required): Key of the question; `%{name}` in it is replaced with the `texts` of `confirm`, such as the name of the stash.
- `confirm-key` (string, required): Key of the title of the button that does it, such as "Delete". The button is drawn as dangerous; Return and Escape press Cancel.
- `command` (string, required): A command of the plugin (`dialogs.invalid-confirmation`): run with the `arguments` of `confirm` when the user presses the button. Cancel runs nothing.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `dialogs.invalid-confirmation`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `confirmation` and does something a person sees: every file of its folder, [`examples/confirmation`](../examples/confirmation/). A plugin is a folder named by its id, here `author.reset`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A confirmation: "Reset: Reset the Counter" asks "Reset the counter of 3 clicks?"; the button "Reset" runs
# "author.reset.confirmed", which says "The counter is reset". Cancel runs nothing.
id = "author.reset"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[confirmation]]
id = "author.reset.ask"
title-key = "questions.title"
text-key = "questions.text"
confirm-key = "questions.confirm"
command = "author.reset.confirmed"

[[command]]
id = "author.reset.start"
title-key = "commands.start"

[[command]]
id = "author.reset.confirmed"
title-key = "commands.confirmed"

[[notification]]
id = "author.reset.done"
severity = "information"
text-key = "notifications.done"
```

### `src/main.ts`

```ts
// `dialogs.confirm` shows the question while the person waits for the command; only its button runs the command of
// the confirmation.
import { dialogs, notifications, type Plugin } from "webcyclone:plugin";

let clicks = 3;

export default {
  commandHandler: {
    run(command) {
      if (command === "author.reset.start") {
        dialogs.confirm("author.reset.ask", [{ name: "count", value: String(clicks) }], []);
      } else if (command === "author.reset.confirmed") {
        clicks = 0;
        notifications.show("author.reset.done", []);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Reset"

[questions]
title = "Reset the Counter"
text = "Reset the counter of %{count} clicks?"
confirm = "Reset"

[commands]
start = "Reset: Reset the Counter"
confirmed = "Reset: Confirmed"

[notifications]
done = "The counter is reset"
```

## JSON Schema of an entry of `[[confirmation]]`

```json
{
  "description": "A question whether to do something that cannot be undone, such as deleting a stash: `confirm` shows it, and its button runs a command of the plugin. The core writes the name of the plugin in the dialog. Added in 0.4.",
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
    "text-key": {
      "description": "Key of the question; `%{name}` in it is replaced with the `texts` of `confirm`, such as the name of the stash.",
      "type": "string"
    },
    "confirm-key": {
      "description": "Key of the title of the button that does it, such as \"Delete\". The button is drawn as dangerous; Return and Escape press Cancel.",
      "type": "string"
    },
    "command": {
      "description": "A command of the plugin (`dialogs.invalid-confirmation`): run with the `arguments` of `confirm` when the user presses the button. Cancel runs nothing.",
      "type": "string"
    }
  },
  "required": [
    "id",
    "title-key",
    "text-key",
    "confirm-key",
    "command"
  ],
  "additionalProperties": false
}
```

