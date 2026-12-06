# `pick-list`: contribution

A contribution: an array of tables `[[pick-list]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.0. Generated from the contract of plugins; do not edit.

## What it is

Extension point "pick lists": a short list of choices with a field to filter it, such as the branches of the repository. The plugin gives the items when the list is shown; the core draws the list, filters it by what the user types and runs the command of the chosen item.

Open to third-party plugins since 0.4: the core writes the name of the plugin that shows a list over it, so that a plugin does not pass for the application.

## `[[pick-list]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `title-key` (string, required): Key of the title in the string resources: a list in the middle of the window shows it, a screen reader says it.
- `placeholder-key` (string): Key of the text in the empty field.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Example

The smallest plugin that uses `pick-list` and does something a person sees: every file of its folder, [`examples/pick-list`](../examples/pick-list/). A plugin is a folder named by its id, here `author.colors`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A pick list: "Colors: Pick a Color" shows three colors over the window; the one a person picks runs
# "author.colors.chosen", which says "You picked red".
id = "author.colors"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[pick-list]]
id = "author.colors.list"
title-key = "lists.colors"
placeholder-key = "lists.type"

[[command]]
id = "author.colors.pick"
title-key = "commands.pick"

[[command]]
id = "author.colors.chosen"
title-key = "commands.chosen"
parameters = [{ name = "color", kind = "text", required = true }]

[[notification]]
id = "author.colors.picked"
severity = "information"
text-key = "notifications.picked"
```

### `src/main.ts`

```ts
// The command shows the list; the core asks `items` of `pickListHandler` and runs the command of the chosen item.
import { notifications, pickLists, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.colors.pick") {
        pickLists.show("author.colors.list", undefined, { tag: "center" });
      } else if (command === "author.colors.chosen") {
        const color = args.find((arg) => arg.name === "color")?.value;
        const name = color?.tag === "text" ? color.val : "?";
        notifications.show("author.colors.picked", [{ name: "color", value: name }]);
      }
    },
  },
  pickListHandler: {
    items() {
      return ["red", "green", "blue"].map((color) => ({
        label: { tag: "data", val: color },
        pinned: false,
        command: {
          command: "author.colors.chosen",
          arguments: [{ name: "color", value: { tag: "text", val: color } }],
        },
      }));
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Colors"

[lists]
colors = "Colors"
type = "Type a color"

[commands]
pick = "Colors: Pick a Color"
chosen = "Colors: Chosen"

[notifications]
picked = "You picked %{color}"
```

## JSON Schema of an entry of `[[pick-list]]`

```json
{
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    },
    "title-key": {
      "description": "Key of the title in the string resources: a list in the middle of the window shows it, a screen reader says it.",
      "type": "string"
    },
    "placeholder-key": {
      "description": "Key of the text in the empty field.",
      "type": "string"
    }
  },
  "required": [
    "id",
    "title-key"
  ],
  "additionalProperties": false
}
```

