# `command-handler`: handler

A handler: the code of the plugin implements it as `commandHandler` of its default export, and the core calls it. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What a plugin with commands implements.

**Check it:** `commands.execute` of the control API runs the command; `plugins.log` reads what it wrote, `notifications.list` what it showed.

## In the code

```ts
import { type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command, args) {
      // …
    },
  },
} satisfies Plugin;
```

A method may return its value or a promise of it. It ends with an error when it throws: an `ApiError` it makes, or anything else as `plugin.exception` with the place in the source. A method the plugin does not have is `plugin.missing-handler` when the core needs it.

## Functions

### `run`

```ts
run(command: string, args: readonly Argument[]): Promise<void> | void;
```

Runs a command of this plugin. The core has checked the arguments against the parameters. The limit is 5 s.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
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

The smallest plugin that uses `command-handler` and does something a person sees: every file of its folder, [`examples/command-handler`](../examples/command-handler/). A plugin is a folder named by its id, here `author.counter`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A command with a parameter: "Counter: Add" adds 1 and shows "Count: 1", "Count: 2"…; run by other code with the
# argument `step` it adds that many. The count lives as long as the code of the plugin.
id = "author.counter"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.counter.add"
title-key = "commands.add"
parameters = [{ name = "step", kind = "integer", required = false }]

[[notification]]
id = "author.counter.count"
severity = "information"
text-key = "notifications.count"
```

### `src/main.ts`

```ts
// `run` gets the id of the command and its arguments, checked by the core against its parameters. Throwing an
// `ApiError` ends it with that error, which the person sees.
import { ApiError, notifications, type Plugin } from "webcyclone:plugin";

let count = 0;

export default {
  commandHandler: {
    run(command, args) {
      if (command !== "author.counter.add") {
        throw new ApiError({ code: "author.unknown-command", message: `no command ${command}` });
      }
      const step = args.find((arg) => arg.name === "step")?.value;
      count += step?.tag === "integer" ? step.val : 1;
      notifications.show("author.counter.count", [{ name: "count", value: String(count) }]);
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Counter"

[commands]
add = "Counter: Add"

[notifications]
count = "Count: %{count}"
```

