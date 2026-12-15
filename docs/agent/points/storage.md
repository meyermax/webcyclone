# `storage`: service

A service: the code of the plugin calls it as `storage` of the module `webcyclone:plugin`. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

The data of a plugin: values by keys that the plugin keeps between the runs of the application, such as the mode of a view or the last query. The core keeps them outside of the folder of the plugin and of the project: one store of a plugin everywhere and one in each project. A plugin reaches only its own stores, built-in plugins too; no permission is needed.

## In the code

```ts
import { storage } from "webcyclone:plugin";

storage.get(store, key);
storage.keys(store, prefix);
storage.set(store, key, value);
await storage.flush(store);
```

## Functions

### `storage.get`

```ts
get(store: Store, key: string): string | undefined;
```

The value of a key; absent when there is none. From memory.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

### `storage.keys`

```ts
keys(store: Store, prefix: string): string[];
```

The keys that start with `prefix`, in the order of their bytes; an empty prefix gives all. From memory.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

### `storage.set`

```ts
set(store: Store, key: string, value: string | undefined): void;
```

Changes the value of a key in memory at once; absent removes the key. The core writes the store to the disk later, whole, together with other changes, and when the plugin is removed or the application quits. A key is 1 to 256 bytes without control characters (`storage.invalid-key`); a value is at most 1 MiB, a store at most 8 MiB (`storage.too-big`). A value is text: what is not, such as JSON, the plugin writes as text.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`, `storage.invalid-key`, `storage.too-big`.

### `storage.flush`

```ts
flush(store: Store): Promise<void>;
```

Ends when what was set before the call is on the disk.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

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

/** Which store of the plugin. */
export type Store = "global" | "project";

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

The smallest plugin that uses `storage` and does something a person sees: every file of its folder, [`examples/storage`](../examples/storage/). A plugin is a folder named by its id, here `author.visits`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Keeps a value between the runs of WebCyclone: "Visits: Count" says "Visit 1", "Visit 2"… and goes on after a
# restart. The store is the plugin's own and needs no permission.
id = "author.visits"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.visits.count"
title-key = "commands.count"

[[notification]]
id = "author.visits.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// `storage.get` and `set` work in memory at once; the core writes the store later. Values are text.
import { notifications, storage, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.visits.count") {
        const count = Number(storage.get("global", "visits") ?? "0") + 1;
        storage.set("global", "visits", String(count));
        notifications.show("author.visits.said", [{ name: "count", value: String(count) }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Visits"

[commands]
count = "Visits: Count"

[notifications]
said = "Visit %{count}"
```

