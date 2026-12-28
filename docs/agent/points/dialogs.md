# `dialogs`: service

A service: the code of the plugin calls it as `dialogs` of the module `webcyclone:plugin`. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension points "text prompts" and "confirmations": a field where the user types one line, such as the name of a new branch, and a question whether to do something that cannot be undone, such as deleting a stash. The answer goes to a command: the user takes longer than any call may wait.

Open to third-party plugins since 0.4: the core writes the name of the plugin that asks in the dialog, so that a plugin does not pass for the application.

## In the code

```ts
import { dialogs } from "webcyclone:plugin";

dialogs.askText(prompt, initial, error, arguments);
dialogs.confirm(confirmation, texts, arguments);
```

## Functions

### `dialogs.askText`

```ts
askText(prompt: string, initial: string, error: Message | undefined, arguments: readonly Argument[]): void;
```

Shows the field with `initial` in it, selected, and returns at once. `error` is shown under it: why the answer before was not taken, such as a name of a branch that is taken. The command of the prompt gets `arguments` together with `text`, such as the branch the new one starts from. Whatever was shown before closes. A third-party plugin asks only while a person waits for it: 5 s after they started a command of the plugin — its keys, a menu, Find Action, a button, the button of its notification, its search result — or did something in its window (`dialogs.not-asked`). What the core asks the plugin for a person, such as quick fixes, is not such a command. Otherwise it shows a notification with a button. `initial` is a line of at most 10 000 bytes (`call.too-big`).

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `call.too-big`, `dialogs.not-asked`, `permissions.foreign-contribution`.

### `dialogs.confirm`

```ts
confirm(confirmation: string, texts: readonly MessageArgument[], arguments: readonly Argument[]): void;
```

Shows the question and returns at once. Whatever was shown before closes. Added in 0.4. A third-party plugin asks only while a person waits for it, as `ask-text` (`dialogs.not-asked`).

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `dialogs.not-asked`, `permissions.foreign-contribution`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
export interface Argument {
  name: string;
  value: Value;
}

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

The smallest plugin that uses `dialogs` and does something a person sees: every file of its folder, [`examples/dialogs`](../examples/dialogs/). A plugin is a folder named by its id, here `author.new-note`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Asks for a line of text and checks it: "New Note: Create" asks for a title; an empty one is asked again with the
# error "A title is needed" under the field; a title says "Note created: <title>".
id = "author.new-note"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[text-prompt]]
id = "author.new-note.title"
title-key = "prompts.title"
command = "author.new-note.answer"

[[command]]
id = "author.new-note.create"
title-key = "commands.create"

[[command]]
id = "author.new-note.answer"
title-key = "commands.answer"
parameters = [{ name = "text", kind = "text", required = true }]

[[notification]]
id = "author.new-note.created"
severity = "information"
text-key = "notifications.created"
```

### `src/main.ts`

```ts
// `dialogs.askText` shows the prompt and returns at once; the answer comes as the command of the prompt. Asked from
// that command, it shows the prompt again with an error.
import { dialogs, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.new-note.create") {
        dialogs.askText("author.new-note.title", "", undefined, []);
      } else if (command === "author.new-note.answer") {
        const text = args.find((arg) => arg.name === "text")?.value;
        const title = text?.tag === "text" ? text.val.trim() : "";
        if (title === "") {
          dialogs.askText("author.new-note.title", "", { key: "prompts.empty", arguments: [] }, []);
        } else {
          notifications.show("author.new-note.created", [{ name: "title", value: title }]);
        }
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "New Note"

[prompts]
title = "Title of the note"
empty = "A title is needed"

[commands]
create = "New Note: Create"
answer = "New Note: Answer"

[notifications]
created = "Note created: %{title}"
```

