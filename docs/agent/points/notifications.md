# `notifications`: service

A service: the code of the plugin calls it as `notifications` of the module `webcyclone:plugin`. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "notifications": messages that the user can act on.

**Check it:** `notifications.list` of the control API reads what `show` showed the person and whether `hide` took it away.

## In the code

```ts
import { notifications } from "webcyclone:plugin";

notifications.show(notification, arguments);
notifications.hide(notification);
```

## Functions

### `notifications.show`

```ts
show(notification: string, arguments: readonly MessageArgument[]): void;
```

Shows the notification until the user closes it or `hide` is called. One that only informs — the severity `information` and no buttons — hides by itself 10 s after it was shown, counted while the pointer is not over it; every notification stays in the history of the window. If it is shown already, with these arguments from now on. The arguments replace `%{name}` in the text. Returns at once.

Of a third-party plugin the last 3 are on the screen, the last 20 in the history, and of a text of more than 2000 characters a part is shown.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

### `notifications.hide`

```ts
hide(notification: string): void;
```

Hides the notification if it is shown. Returns at once.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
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

The smallest plugin that uses `notifications` and does something a person sees: every file of its folder, [`examples/notifications`](../examples/notifications/). A plugin is a folder named by its id, here `author.reminder`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Shows and hides a notification: "Reminder: Remind" shows "Drink some water" with the button "Done", which hides it,
# and so does "Reminder: Dismiss". A warning stays until it is hidden; an information hides by itself.
id = "author.reminder"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.reminder.remind"
title-key = "commands.remind"

[[command]]
id = "author.reminder.dismiss"
title-key = "commands.dismiss"

[[notification]]
id = "author.reminder.water"
severity = "warning"
text-key = "notifications.water"
actions = [{ title-key = "notifications.done", command = "author.reminder.dismiss" }]
```

### `src/main.ts`

```ts
// `show` shows a notification of the plugin with its arguments; `hide` takes it away.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.reminder.remind") {
        notifications.show("author.reminder.water", []);
      } else if (command === "author.reminder.dismiss") {
        notifications.hide("author.reminder.water");
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Reminder"

[commands]
remind = "Reminder: Remind"
dismiss = "Reminder: Dismiss"

[notifications]
water = "Drink some water"
done = "Done"
```

