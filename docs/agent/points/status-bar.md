# `status-bar`: service

A service: the code of the plugin calls it as `statusBar` of the module `webcyclone:plugin`. Contract 0.4.0. Generated from the contract of plugins; do not edit.

## What it is

Extension point "status items": texts in the status bar.

**Check it:** `status-bar.items` of the control API reads what `update` gave, and whether the item is visible.

## In the code

```ts
import { statusBar } from "webcyclone:plugin";

statusBar.update(item, status);
```

## Functions

### `statusBar.update`

```ts
update(item: string, status: Status | undefined): void;
```

Changes what the item shows; absent hides it. Returns at once.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
/** What a tool window or a button is for. */
export type ActionIcon = "project" | "structure" | "problems" | "find" | "search" | "settings" | "refresh" | "expand-all" | "collapse-all" | "previous" | "next" | "close" | "run" | "stop" | "branch" | "tag" | "stash" | "package" | "script" | "terminal" | "commit" | "history" | "plugin" | "sleeping" | "disabled" | "locked" | "draft" | "frozen";

/** What an icon stands for. Which picture it is, the core decides. */
export type Icon =
  /** The type of a file. The payload is its name or its path. */
  | { tag: "file"; val: string }
  | { tag: "directory" }
  | { tag: "symbol"; val: SymbolKind }
  | { tag: "severity"; val: Severity }
  | { tag: "action"; val: ActionIcon };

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

export interface Status {
  text: Message;
  /** Shown when the pointer is over the item. */
  tooltip?: Message;
  level: StatusLevel;
  /**
   * Run when the user presses the item. A command that shows a list of choices above the item calls
   * `pick-lists.show` with the anchor `status-item`.
   */
  command?: string;
  /** Shown before the text. */
  icon?: Icon;
}

export type StatusLevel = "normal" | "busy" | "warning" | "error";

/** What a name stands for. It decides the icon. */
export type SymbolKind = "file" | "directory" | "module" | "class" | "interface" | "type-alias" | "enum" | "enum-member" | "function" | "method" | "constructor" | "property" | "variable" | "constant" | "type-parameter" | "keyword" | "text";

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

The smallest plugin that uses `status-bar` and does something a person sees: every file of its folder, [`examples/status-bar`](../examples/status-bar/). A plugin is a folder named by its id, here `author.busy`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Changes an item of the status bar: "Busy: Toggle" switches it between "Working" with the busy mark and "Idle";
# pressing the item runs the same command.
id = "author.busy"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.busy.toggle"
title-key = "commands.toggle"

[[status-item]]
id = "author.busy.state"
side = "left"
order = 100
initial = { text = { key = "status.idle" }, level = "normal", command = "author.busy.toggle" }
```

### `src/main.ts`

```ts
// `statusBar.update` replaces what the item shows; `undefined` hides it.
import { statusBar, type Plugin } from "webcyclone:plugin";

let working = false;

export default {
  commandHandler: {
    run(command) {
      if (command === "author.busy.toggle") {
        working = !working;
        statusBar.update("author.busy.state", {
          text: { key: working ? "status.working" : "status.idle", arguments: [] },
          level: working ? "busy" : "normal",
          command: "author.busy.toggle",
        });
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Busy"

[commands]
toggle = "Busy: Toggle"

[status]
idle = "Idle"
working = "Working"
```

