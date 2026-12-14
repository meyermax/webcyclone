# `pick-lists`: service

A service: the code of the plugin calls it as `pickLists` of the module `webcyclone:plugin`. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "pick lists": a short list of choices with a field to filter it, such as the branches of the repository. The plugin gives the items when the list is shown; the core draws the list, filters it by what the user types and runs the command of the chosen item.

Open to third-party plugins since 0.4: the core writes the name of the plugin that shows a list over it, so that a plugin does not pass for the application.

## In the code

```ts
import { pickLists } from "webcyclone:plugin";

pickLists.show(list, context, anchor);
```

## Functions

### `pickLists.show`

```ts
show(list: string, context: string | undefined, anchor: PickAnchor): void;
```

Shows the list and returns at once; the core asks `pick-list-handler.items` for its items with `context`, such as the branch whose actions the list offers. Whatever was shown before closes. When the user closes the list, nothing is run. A third-party plugin shows one only while a person waits for it, as `dialogs.ask-text` (`dialogs.not-asked`), and only over its own status item or in the middle.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `dialogs.not-asked`, `permissions.foreign-contribution`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
/** Where the list is shown. */
export type PickAnchor =
  /** In the middle of the window at the top, as Search Everywhere. */
  | { tag: "center" }
  /** Above a status item of the plugin, the payload is its id; in the middle while it is not shown. */
  | { tag: "status-item"; val: string };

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

The smallest plugin that uses `pick-lists` and does something a person sees: every file of its folder, [`examples/pick-lists`](../examples/pick-lists/). A plugin is a folder named by its id, here `author.mood`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A pick list over the status bar: pressing the item "Mood" shows three moods above it; a choice puts it into the
# item. A list shows only while the person waits for the plugin: here they pressed its item.
id = "author.mood"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[pick-list]]
id = "author.mood.list"
title-key = "lists.mood"

[[command]]
id = "author.mood.pick"
title-key = "commands.pick"

[[command]]
id = "author.mood.set"
title-key = "commands.set"
parameters = [{ name = "mood", kind = "text", required = true }]

[[status-item]]
id = "author.mood.item"
side = "right"
order = 100
initial = { text = { key = "status.mood", arguments = [{ name = "mood", value = "?" }] }, level = "normal", command = "author.mood.pick" }
```

### `src/main.ts`

```ts
// `pickLists.show` with the anchor of the status item; the core asks `items` and runs the command of the choice.
import { pickLists, statusBar, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.mood.pick") {
        pickLists.show("author.mood.list", undefined, { tag: "status-item", val: "author.mood.item" });
      } else if (command === "author.mood.set") {
        const mood = args.find((arg) => arg.name === "mood")?.value;
        statusBar.update("author.mood.item", {
          text: { key: "status.mood", arguments: [{ name: "mood", value: mood?.tag === "text" ? mood.val : "?" }] },
          level: "normal",
          command: "author.mood.pick",
        });
      }
    },
  },
  pickListHandler: {
    items() {
      return ["calm", "busy", "away"].map((mood) => ({
        label: { tag: "data", val: mood },
        pinned: false,
        command: { command: "author.mood.set", arguments: [{ name: "mood", value: { tag: "text", val: mood } }] },
      }));
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Mood"

[lists]
mood = "Mood"

[commands]
pick = "Mood: Pick"
set = "Mood: Set"

[status]
mood = "Mood: %{mood}"
```

