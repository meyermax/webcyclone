# `diagnostics`: service

A service: the code of the plugin calls it as `diagnostics` of the module `webcyclone:plugin`. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What is wrong with the code. The editor and the window Problems show it.

## In the code

```ts
import { diagnostics } from "webcyclone:plugin";

diagnostics.publish(provider, path, version, diagnostics);
```

## Functions

### `diagnostics.publish`

```ts
publish(provider: string, path: string, version: number | undefined, diagnostics: readonly Diagnostic[]): void;
```

Replaces everything that the provider published about the file; an empty list takes it back. `provider` is the id of a language provider; when it is removed, so is what it published. `version` is the one of the open document the ranges belong to; an older one than published before is ignored. Of more than 10 000 diagnostics of a file the first ones are kept.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
export interface Diagnostic {
  range: Range;
  severity: Severity;
  /** In the language of the provider. */
  message: string;
  /** `2304` */
  code?: string;
  /** Who found it, for showing: `ts`. */
  source?: string;
  tags: DiagnosticTag[];
  /** Other places that explain it. */
  related: RelatedPlace[];
}

export type DiagnosticTag = "unnecessary" | "deprecated";

export interface Location {
  path: string;
  range: Range;
}

export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

/** From `start` up to and not including `end`, which is not before `start`. */
export interface Range {
  start: Position;
  end: Position;
}

export interface RelatedPlace {
  location: Location;
  /** In the language of the provider. */
  message: string;
}

export type Severity = "error" | "warning" | "information" | "hint";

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

The smallest plugin that uses `diagnostics` and does something a person sees: every file of its folder, [`examples/diagnostics`](../examples/diagnostics/). A plugin is a folder named by its id, here `author.long-lines`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Publishes diagnostics on demand: "Long Lines: Check" marks every line longer than 80 characters of the open documents
# as a warning, in the editor and in the window Problems. Diagnostics are published as a language provider of the
# plugin, which needs no feature for it.
id = "author.long-lines"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[language-provider]]
id = "author.long-lines.checks"

[[command]]
id = "author.long-lines.check"
title-key = "commands.check"
```

### `src/main.ts`

```ts
// `publish` replaces what the provider said of a file; the ranges belong to the version of the text they were found in.
import { diagnostics, documents, type Diagnostic, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command !== "author.long-lines.check") {
        return;
      }
      for (const document of documents.openDocuments()) {
        const text = documents.text(document.path);
        if (text === undefined) {
          continue;
        }
        const found: Diagnostic[] = [];
        text.text.split("\n").forEach((line, index) => {
          if (line.length > 80) {
            found.push({
              range: { start: { line: index, character: 80 }, end: { line: index, character: line.length } },
              severity: "warning",
              message: `The line is ${line.length} characters long`,
              tags: [],
              related: [],
            });
          }
        });
        diagnostics.publish("author.long-lines.checks", document.path, text.version, found);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Long Lines"

[commands]
check = "Long Lines: Check"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

