# `settings`: service

A service: the code of the plugin calls it as `settings` of the module `webcyclone:plugin`. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "settings": the schema of what a plugin lets its user configure.

## In the code

```ts
import { settings } from "webcyclone:plugin";

settings.get(key);
```

## Functions

### `settings.get`

```ts
get(key: string): Value;
```

The current value of a setting of any plugin or of the core.

A third-party plugin reads its own settings and the ones of the core that say how the program looks and works; a setting of another plugin is refused, and so is one of the core that says something of the person: their directories, the words they taught the spelling (`permissions.foreign-setting`).

- Permission: none.
- Rule: its own settings and the ones of the core; a setting of another plugin is refused.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-setting`.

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

The smallest plugin that uses `settings` and does something a person sees: every file of its folder, [`examples/settings`](../examples/settings/). A plugin is a folder named by its id, here `author.margin`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Reads a setting: "Margin: Show" says "The margin is 80 columns", or what a person set in `author.margin.columns`.
id = "author.margin"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[setting]]
key = "author.margin.columns"
kind = "integer"
default = 80
description-key = "settings.columns"

[[command]]
id = "author.margin.show"
title-key = "commands.show"

[[notification]]
id = "author.margin.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// `settings.get` gives the current value of a setting of the plugin or of the core, as a `Value` of its kind.
import { notifications, settings, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.margin.show") {
        const columns = settings.get("author.margin.columns");
        const shown = columns.tag === "integer" ? String(columns.val) : "?";
        notifications.show("author.margin.said", [{ name: "columns", value: shown }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Margin"

[settings]
columns = "Where the margin is, in columns"

[commands]
show = "Margin: Show"

[notifications]
said = "The margin is %{columns} columns"
```

