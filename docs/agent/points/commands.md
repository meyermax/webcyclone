# `commands`: service

A service: the code of the plugin calls it as `commands` of the module `webcyclone:plugin`. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "commands": actions with a stable id that Find Action, shortcuts and other plugins run.

## In the code

```ts
import { commands } from "webcyclone:plugin";

commands.execute(command, args);
```

## Functions

### `commands.execute`

```ts
execute(command: string, args: readonly Argument[]): void;
```

Starts a command of any plugin or of the core and returns without waiting for it to end. A command of a plugin with a `document-listener` is run when the plugin has handled the events that came before it, and the next event comes after the handler has reached its first `await`. The error says why the command was not started: it is unknown or the arguments do not fit. What the handler returns goes to the accounting of the plugin that owns the command; an error is shown to the user too.

The core registers its own commands the same way. The one a plugin may rely on in 0.4:

- `editor.open-file`, parameter `path: text` (see `documents`): opens a file in an editor tab, and the focus with it. The optional parameters `line`, `character`, `end-line` and `end-character`, all `integer`, are a range (see `text`): it is selected, with the caret at its start. `line` is required for the other ones, `end-line` for `end-character`; `character` and `end-character` are 0 when absent; without `end-line` nothing is selected.

A third-party plugin runs its own commands and `editor.open-file` without a permission; a command of another plugin or another one of the core needs the permission `commands` with its id (`permissions.not-granted`): a plugin does not do with the hands of another one what it may not do itself, such as `git.push`. What only a person does — the questions of the trust and of the permissions, the actions of the window Plugins — no permission allows (`permissions.not-granted`); the answer of a confirmation runs only from its question (`commands.confirmation-only`). `editor.open-file` moves what the person types into the file: a third-party plugin runs it only while a person waits for it, 5 s after they started a command of the plugin or did something in its window (`dialogs.not-asked`). Of a third-party plugin at most 1000 commands are started and have not ended, at most 64 of them in flight — their code has begun and waits at an `await` —, and a chain of commands that start each other is at most 8 deep (`call.too-many`): work for many events is collected and done by one command.

- Permission: `commands = ["<the id of the command>"]` in `[permissions]` of `plugin.toml`.
- Rule: only for a command of another plugin or of the core: the plugin's own commands and `editor.open-file` need none.
- Throws `ApiError` when it fails.
- Errors: `call.too-many`, `commands.confirmation-only`, `dialogs.not-asked`, `permissions.not-granted`.

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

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

The smallest plugin that uses `commands` and does something a person sees: every file of its folder, [`examples/commands`](../examples/commands/). A plugin is a folder named by its id, here `author.chain`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Runs a command from code: "Chain: Start" runs "author.chain.step" with the argument `step` = 2, which says "Step 2".
# Its own commands and `editor.open-file` need no permission; a command of another plugin needs `commands`.
id = "author.chain"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.chain.start"
title-key = "commands.start"

[[command]]
id = "author.chain.step"
title-key = "commands.step"
parameters = [{ name = "step", kind = "integer", required = true }]

[[notification]]
id = "author.chain.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// `commands.execute` starts a command and returns at once, without its result.
import { commands, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.chain.start") {
        commands.execute("author.chain.step", [{ name: "step", value: { tag: "integer", val: 2 } }]);
      } else if (command === "author.chain.step") {
        const step = args.find((arg) => arg.name === "step")?.value;
        notifications.show("author.chain.said", [{ name: "step", value: step?.tag === "integer" ? String(step.val) : "?" }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Chain"

[commands]
start = "Chain: Start"
step = "Chain: Step"

[notifications]
said = "Step %{step}"
```

