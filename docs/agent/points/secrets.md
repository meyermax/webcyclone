# `secrets`: service

A service: the code of the plugin calls it as `secrets` of the module `webcyclone:plugin`. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

The plugin's own secrets, such as a token of a service, in the keychain of the system: never in a file of the plugin, of the settings or of the project, never in a recording of calls. A plugin reaches only its own; a third-party plugin needs the permission `secrets`. The system may ask the user, so the calls may take seconds.

## In the code

```ts
import { secrets } from "webcyclone:plugin";

await secrets.get(name);
await secrets.set(name, value);
await secrets.delete(name);
```

## Functions

### `secrets.get`

```ts
get(name: string): Promise<string | undefined>;
```

The value of a secret; absent when there is none. A name is 1 to 128 bytes without control characters (`secrets.invalid-name`).

- Permission: `secrets = true` in `[permissions]` of `plugin.toml`.
- Throws `ApiError` when it fails.
- Errors: `permissions.not-granted`, `secrets.invalid-name`.

### `secrets.set`

```ts
set(name: string, value: string): Promise<void>;
```

Keeps a secret in place of the one with the same name; a value is at most 16 KiB (`secrets.too-big`).

- Permission: `secrets = true` in `[permissions]` of `plugin.toml`.
- Throws `ApiError` when it fails.
- Errors: `permissions.not-granted`, `secrets.too-big`.

### `secrets.delete`

```ts
delete(name: string): Promise<void>;
```

Removes a secret; one that is not there is nothing to do.

- Permission: `secrets = true` in `[permissions]` of `plugin.toml`.
- Throws `ApiError` when it fails.
- Errors: `permissions.not-granted`.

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

The smallest plugin that uses `secrets` and does something a person sees: every file of its folder, [`examples/secrets`](../examples/secrets/). A plugin is a folder named by its id, here `author.token`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Keeps a secret in the keychain of the system: "Token: Remember" keeps a token, "Token: Check" says "A token is kept"
# or "No token". Secrets are something a person allows (`secrets`).
id = "author.token"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
secrets = true

[[command]]
id = "author.token.remember"
title-key = "commands.remember"

[[command]]
id = "author.token.check"
title-key = "commands.check"

[[notification]]
id = "author.token.kept"
severity = "information"
text-key = "notifications.kept"

[[notification]]
id = "author.token.none"
severity = "information"
text-key = "notifications.none"
```

### `src/main.ts`

```ts
// `secrets.set`, `get` and `delete` reach only the plugin's own secrets; the system may ask the person, so they may
// take seconds.
import { notifications, secrets, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.token.remember") {
        await secrets.set("token", "t0k3n");
      } else if (command === "author.token.check") {
        const token = await secrets.get("token");
        notifications.show(token === undefined ? "author.token.none" : "author.token.kept", []);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Token"

[commands]
remember = "Token: Remember"
check = "Token: Check"

[notifications]
kept = "A token is kept"
none = "No token"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

