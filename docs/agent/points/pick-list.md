# `pick-list`: contribution

A contribution: an array of tables `[[pick-list]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "pick lists": a short list of choices with a field to filter it, such as the branches of the repository. The plugin gives the items when the list is shown; the core draws the list, filters it by what the user types and runs the command of the chosen item.

Open to third-party plugins since 0.4: the core writes the name of the plugin that shows a list over it, so that a plugin does not pass for the application.

## `[[pick-list]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `title-key` (string, required): Key of the title in the string resources: a list in the middle of the window shows it, a screen reader says it.
- `placeholder-key` (string): Key of the text in the empty field.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Its handler: `pickListHandler`

The code of the plugin implements `pickListHandler` of its default export, the handler [`pick-list-handler`](pick-list-handler.md); these are its functions and types, from `webcyclone.d.ts`.

```ts
items(list: string, context: string | undefined): Promise<PickItem[]> | PickItem[];

/** What a tool window or a button is for. */
export type ActionIcon = "project" | "structure" | "problems" | "find" | "search" | "settings" | "refresh" | "expand-all" | "collapse-all" | "previous" | "next" | "close" | "run" | "stop" | "branch" | "tag" | "stash" | "package" | "script" | "terminal" | "commit" | "history" | "plugin" | "sleeping" | "disabled" | "locked" | "draft" | "frozen" | "add" | "locate";

export interface Argument {
  name: string;
  value: Value;
}

export interface CommandTarget {
  /** The id of the command. */
  command: string;
  arguments: Argument[];
}

/** What an icon stands for. Which picture it is, the core decides. */
export type Icon =
  /** The type of a file. The payload is its name or its path. */
  | { tag: "file"; val: string }
  | { tag: "directory" }
  | { tag: "symbol"; val: SymbolKind }
  | { tag: "severity"; val: Severity }
  | { tag: "action"; val: ActionIcon }
  /**
   * A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host
   * reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of
   * shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no
   * second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.
   * Added in 0.4.3.
   */
  | { tag: "picture"; val: string };

/** What a node of a tree, an item of a list, a cell of a table or a choice says. */
export type Label =
  /**
   * A text of the string resources of the plugin, such as an action or a note: "No package.json in the
   * project", "Checkout".
   */
  | { tag: "message"; val: Message }
  /**
   * Data shown as it is, such as the name of a file or of a branch. Of more than 500 UTF-16 code units a
   * part is shown.
   */
  | { tag: "data"; val: string };

/**
 * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the
 * argument `name`. The values are data, such as the name of a file or a version: they are shown as
 * they are.
 */
export interface Message {
  key: string;
  arguments: MessageArgument[];
}

export interface MessageArgument {
  name: string;
  value: string;
}

export interface PickItem {
  /**
   * What the item says: an action is a text of the string resources, a branch is data. Of more than 500
   * UTF-16 code units of data a part is shown.
   */
  label: Label;
  /** Shown after the label, such as the upstream of a branch; data, shown as it is. */
  detail?: string;
  icon?: Icon;
  /**
   * Key of the title of the group of the item in the string resources, such as "Local" and "Remote".
   * The items of a group are together, the groups in the order of their first items.
   */
  groupKey?: string;
  /** Shown above the others whatever the user types, such as "New Branch…". */
  pinned: boolean;
  /**
   * Run when the user chooses the item; the list is closed then. The command may show another list,
   * such as the actions of a branch.
   */
  command: CommandTarget;
}

export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

export type Severity = "error" | "warning" | "information" | "hint";

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
}

/** What a name stands for. It decides the icon. */
export type SymbolKind = "file" | "directory" | "module" | "class" | "interface" | "type-alias" | "enum" | "enum-member" | "function" | "method" | "constructor" | "property" | "variable" | "constant" | "type-parameter" | "keyword" | "text";

/** The value of a setting or of a command argument. */
export type Value =
  | { tag: "boolean"; val: boolean }
  | { tag: "integer"; val: number }
  | { tag: "number"; val: number }
  | { tag: "text"; val: string }
  | { tag: "texts"; val: string[] };
```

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

