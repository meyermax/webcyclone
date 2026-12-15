# `clipboard`: service

A service: the code of the plugin calls it as `clipboard` of the module `webcyclone:plugin`. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Text on the clipboard of the system. A third-party plugin needs the permission `clipboard` with `read` or `write`.

## In the code

```ts
import { clipboard } from "webcyclone:plugin";

await clipboard.readText();
await clipboard.writeText(text);
```

## Functions

### `clipboard.readText`

```ts
readText(): Promise<string | undefined>;
```

The text on the clipboard; absent when there is none, such as when it holds a picture.

- Permission: `clipboard = ["read"]` in `[permissions]` of `plugin.toml`.
- Throws `ApiError` when it fails.
- Errors: `permissions.not-granted`.

### `clipboard.writeText`

```ts
writeText(text: string): Promise<void>;
```

Puts a text on the clipboard in place of what is there; at most 4 MiB (`clipboard.too-big`).

- Permission: `clipboard = ["write"]` in `[permissions]` of `plugin.toml`.
- Throws `ApiError` when it fails.
- Errors: `clipboard.too-big`, `permissions.not-granted`.

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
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

The smallest plugin that uses `clipboard` and does something a person sees: every file of its folder, [`examples/clipboard`](../examples/clipboard/). A plugin is a folder named by its id, here `author.copy-path`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Puts a text on the clipboard: "Copy Path: Copy" copies the path of the active document and says "Copied". Writing
# the clipboard is something a person allows (`clipboard`).
id = "author.copy-path"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
clipboard = ["write"]
files = { read = ["project"] }

[[command]]
id = "author.copy-path.copy"
title-key = "commands.copy"

[[notification]]
id = "author.copy-path.copied"
severity = "information"
text-key = "notifications.copied"
```

### `src/main.ts`

```ts
// `clipboard.writeText` replaces what is on the clipboard; `readText` needs `clipboard = ["read"]`.
import { clipboard, documents, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      const active = documents.active();
      if (command === "author.copy-path.copy" && active !== undefined) {
        await clipboard.writeText(active.path);
        notifications.show("author.copy-path.copied", [{ name: "path", value: active.path }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Copy Path"

[commands]
copy = "Copy Path: Copy"

[notifications]
copied = "Copied %{path}"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

