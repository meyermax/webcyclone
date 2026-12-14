# `leaving`: service

A service: the code of the plugin calls it as `leaving` of the module `webcyclone:plugin`. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Something of the plugin would be lost if its project closed or the application quit now, such as a program that runs in the foreground of a terminal. The core asks the user before it closes the project or quits by its command, with every mark in one question, and calls no plugin then. A process that changes files and must not be cut waits instead: `processes.finish-before-leaving`.

## In the code

```ts
import { leaving } from "webcyclone:plugin";

leaving.mark(doing);
```

## Functions

### `leaving.mark`

```ts
mark(doing: Message | undefined): void;
```

A message while there is something to lose: what the question says of the plugin, such as "npm run dev runs in the terminal"; absent when it is over. A plugin has one mark: a call replaces the one before. The mark ends with the plugin. Returns at once.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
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

The smallest plugin that uses `leaving` and does something a person sees: every file of its folder, [`examples/leaving`](../examples/leaving/). A plugin is a folder named by its id, here `author.upload`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Says that something would be lost: after "Upload: Start" the question before the project closes or WebCyclone quits
# says "An upload runs"; "Upload: Done" takes it back.
id = "author.upload"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.upload.start"
title-key = "commands.start"

[[command]]
id = "author.upload.done"
title-key = "commands.done"
```

### `src/main.ts`

```ts
// `leaving.mark` with a message while there is something to lose; `undefined` when it is over.
import { leaving, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.upload.start") {
        leaving.mark({ key: "leaving.upload", arguments: [] });
      } else if (command === "author.upload.done") {
        leaving.mark(undefined);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Upload"

[commands]
start = "Upload: Start"
done = "Upload: Done"

[leaving]
upload = "An upload runs"
```

