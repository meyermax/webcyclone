# `settings-handler`: handler

A handler: the code of the plugin implements it as `settingsHandler` of its default export, and the core calls it. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What a plugin that reacts to changes of its settings implements.

## In the code

```ts
import { type Plugin } from "webcyclone:plugin";

export default {
  settingsHandler: {
    async changed(key, value) {
      // …
    },
  },
} satisfies Plugin;
```

A method may return its value or a promise of it. It ends with an error when it throws: an `ApiError` it makes, or anything else as `plugin.exception` with the place in the source. A method the plugin does not have is `plugin.missing-handler` when the core needs it.

## Functions

### `changed`

```ts
changed(key: string, value: Value): Promise<void> | void;
```

Event: the value of a setting of this plugin changed. The limit is 50 ms. A third-party plugin that is woken and not loaded yet gets the last value of each setting that changed meanwhile once it is loaded; one that sleeps is not told and reads its settings when it wakes.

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

The smallest plugin that uses `settings-handler` and does something a person sees: every file of its folder, [`examples/settings-handler`](../examples/settings-handler/). A plugin is a folder named by its id, here `author.speed`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Follows its setting: the status bar says "Speed: slow" once "Speed: Show" woke the plugin, and "Speed: fast" as
# soon as a person sets `author.speed.mode` to "fast". A plugin that sleeps is not told: it reads the setting when
# its code is loaded.
id = "author.speed"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[setting]]
key = "author.speed.mode"
kind = "text"
default = "slow"
description-key = "settings.mode"
choices = [
  { value = "slow", title-key = "settings.slow" },
  { value = "fast", title-key = "settings.fast" },
]

[[status-item]]
id = "author.speed.state"
side = "right"
order = 100

[[command]]
id = "author.speed.show"
title-key = "commands.show"
```

### `src/main.ts`

```ts
// The top level runs when the plugin is loaded; `changed` of `settingsHandler` is the event of a change after it.
import { settings, statusBar, type Plugin, type Value } from "webcyclone:plugin";

function show(value: Value) {
  const mode = value.tag === "text" ? value.val : "?";
  statusBar.update("author.speed.state", {
    text: { key: "status.speed", arguments: [{ name: "mode", value: mode }] },
    level: "normal",
  });
}

show(settings.get("author.speed.mode"));

export default {
  settingsHandler: {
    changed(key, value) {
      if (key === "author.speed.mode") {
        show(value);
      }
    },
  },
  commandHandler: {
    run() {
      // Loading the code is all it does: the top level shows the setting.
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Speed"

[settings]
mode = "How fast"
slow = "Slow"
fast = "Fast"

[status]
speed = "Speed: %{mode}"

[commands]
show = "Speed: Show"
```

