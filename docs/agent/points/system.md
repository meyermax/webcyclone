# `system`: service

A service: the code of the plugin calls it as `system` of the module `webcyclone:plugin`. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

The operating system, and what the sandbox of a third-party plugin has of it.

The code of a third-party plugin runs in a sandbox of JavaScript without a browser and without Node: no `fetch`, no `Intl`, no `require` or `process`; bytes are `Uint8Array`, and `TextEncoder` and `TextDecoder` are for UTF-8 only. `Date` gives the real time in UTC whatever zone the person is in: `getTimezoneOffset()` is `0` and `getHours()` is the hour in UTC. The offset of the person is not given: ask for it in a setting of the plugin, or show UTC and say so.

## In the code

```ts
import { system } from "webcyclone:plugin";

await system.openUrl(url);
```

## Functions

### `system.openUrl`

```ts
openUrl(url: string): Promise<void>;
```

Opens a link with the application the system has for it: the browser, the mail program. Only the schemes `http`, `https` and `mailto`, without spaces and control characters (`system.unsupported-url`); a file is opened by the editor (`editor.open-file`). Ends when the system has taken the link (`system.cannot-open`).

A third-party plugin needs the permission `network` with the host of the link, since what is in the link goes out with it; `mailto` is not for third-party plugins. The browser comes over what the person does, so a third-party plugin opens a link only while a person waits for it, as `dialogs.ask-text` (`dialogs.not-asked`).

- Permission: `network = ["<the host of the link>"]` in `[permissions]` of `plugin.toml`.
- Throws `ApiError` when it fails.
- Errors: `dialogs.not-asked`, `permissions.not-granted`, `system.cannot-open`, `system.unsupported-url`.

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

The smallest plugin that uses `system` and does something a person sees: every file of its folder, [`examples/system`](../examples/system/). A plugin is a folder named by its id, here `author.docs-link`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Opens a link in the browser: "Docs: Open" opens https://example.com/docs. What is in a link goes out with it, so
# the host is one that a person allows (`network`).
id = "author.docs-link"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
network = ["example.com"]

[[command]]
id = "author.docs-link.open"
title-key = "commands.open"
```

### `src/main.ts`

```ts
// `system.openUrl` ends when the system has taken the link.
import { system, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.docs-link.open") {
        await system.openUrl("https://example.com/docs");
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Docs Link"

[commands]
open = "Docs: Open"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

