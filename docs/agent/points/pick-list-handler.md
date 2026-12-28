# `pick-list-handler`: handler

A handler: the code of the plugin implements it as `pickListHandler` of its default export, and the core calls it. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What a plugin with a `pick-list` implements.

## In the code

```ts
import { type Plugin } from "webcyclone:plugin";

export default {
  pickListHandler: {
    async items(list, context) {
      // …
    },
  },
} satisfies Plugin;
```

A method may return its value or a promise of it. It ends with an error when it throws: an `ApiError` it makes, or anything else as `plugin.exception` with the place in the source. A method the plugin does not have is `plugin.missing-handler` when the core needs it.

## Functions

### `items`

```ts
items(list: string, context: string | undefined): Promise<PickItem[]> | PickItem[];
```

The items of a list in the order they are shown; of more than 10 000 the first ones are kept. The limit is 5 s.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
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

/**
 * An error that a person or an agent can act on. A service throws it; a handler throws it to end
 * with an error. Anything else a handler throws ends it with the error `plugin.exception` and the place
 * in the source.
 */
export class ApiError extends Error {
  constructor(error: { code: string; message: string; place?: string; expected?: string; fix?: string; source?: SourcePlace });
  /**
   * Stable identifier of the kind of error, `<area>.<reason>`: `commands.unknown`. Every code of WebCyclone,
   * with what to do about it, is on the page `errors.md` of the documentation for agents (`docs.get`).
   */
  readonly code: string;
  /** Where it happened: `plugin themes, command themes.toggle`. */
  readonly place: string;
  /** What was expected instead. */
  readonly expected: string;
  /** How to fix it. */
  readonly fix: string;
  /**
   * Where in the files of a third-party plugin, so that the IDE opens it and lists it among the problems:
   * the line of `plugin.toml` with the mistake, the place in TypeScript that does not parse, the frame of
   * the plugin's code that threw. Absent for anything else, such as every error of a built-in plugin.
   */
  readonly source?: SourcePlace;
}
```

## Example

The smallest plugin that uses `pick-list-handler` and does something a person sees: every file of its folder, [`examples/pick-list-handler`](../examples/pick-list-handler/). A plugin is a folder named by its id, here `author.pets`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A pick list whose items depend on what shows it: "Pets: Choose a Cat" and "Pets: Choose a Dog" show the same list
# with the cats or the dogs, grouped, "Any" pinned on top. A choice says "You chose Tom".
id = "author.pets"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[pick-list]]
id = "author.pets.list"
title-key = "lists.pets"

[[command]]
id = "author.pets.cats"
title-key = "commands.cats"

[[command]]
id = "author.pets.dogs"
title-key = "commands.dogs"

[[command]]
id = "author.pets.chosen"
title-key = "commands.chosen"
parameters = [{ name = "pet", kind = "text", required = true }]

[[notification]]
id = "author.pets.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// `items` gets the `context` that `pickLists.show` passed: the same list for the cats and the dogs.
import { notifications, pickLists, type PickItem, type Plugin } from "webcyclone:plugin";

const pets: Record<string, { name: string; old: boolean }[]> = {
  cats: [{ name: "Tom", old: true }, { name: "Kit", old: false }],
  dogs: [{ name: "Rex", old: true }, { name: "Bo", old: false }],
};

function item(name: string, group: string | undefined, pinned: boolean): PickItem {
  return {
    label: { tag: "data", val: name },
    groupKey: group,
    pinned,
    command: { command: "author.pets.chosen", arguments: [{ name: "pet", value: { tag: "text", val: name } }] },
  };
}

export default {
  pickListHandler: {
    items(list, context) {
      const found = pets[context ?? "cats"] ?? [];
      const any: PickItem = {
        label: { tag: "message", val: { key: "lists.any", arguments: [] } },
        pinned: true,
        command: { command: "author.pets.chosen", arguments: [{ name: "pet", value: { tag: "text", val: found[0]?.name ?? "" } }] },
      };
      return [any, ...found.map((pet) => item(pet.name, pet.old ? "lists.old" : "lists.young", false))];
    },
  },
  commandHandler: {
    run(command, args) {
      if (command === "author.pets.cats") {
        pickLists.show("author.pets.list", "cats", { tag: "center" });
      } else if (command === "author.pets.dogs") {
        pickLists.show("author.pets.list", "dogs", { tag: "center" });
      } else if (command === "author.pets.chosen") {
        const pet = args.find((arg) => arg.name === "pet")?.value;
        notifications.show("author.pets.said", [{ name: "pet", value: pet?.tag === "text" ? pet.val : "" }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Pets"

[lists]
pets = "Pets"
young = "Young"
old = "Old"
any = "Any"

[commands]
cats = "Pets: Choose a Cat"
dogs = "Pets: Choose a Dog"
chosen = "Pets: Chosen"

[notifications]
said = "You chose %{pet}"
```

