# `search`: service

A service: the code of the plugin calls it as `search` of the module `webcyclone:plugin`. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "search sources": where the results of Search Everywhere and of Find in Files come from.

**Check it:** `search.results` of the control API answers the results `add` gave, in the order the palette shows them.

## In the code

```ts
import { search } from "webcyclone:plugin";

search.add(run, results);
```

## Functions

### `search.add`

```ts
add(run: number, results: readonly SearchResult[]): boolean;
```

Adds results to a search that runs, at most 1000 at once. The answer says whether more are needed: not when there are enough of them and not when the search is cancelled. Results that are not needed are dropped. Returns at once.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
/** What a tool window or a button is for. */
export type ActionIcon = "project" | "structure" | "problems" | "find" | "search" | "settings" | "refresh" | "expand-all" | "collapse-all" | "previous" | "next" | "close" | "run" | "stop" | "branch" | "tag" | "stash" | "package" | "script" | "terminal" | "commit" | "history" | "plugin" | "sleeping" | "disabled" | "locked" | "draft" | "frozen" | "add" | "locate";

export interface Argument {
  name: string;
  value: Value;
}

export interface CommandTarget {
  /** The id of the command. */
  command: string;
  arguments: Argument[];
}

/** What an icon stands for. Which picture it is, the core decides. */
export type Icon =
  /** The type of a file. The payload is its name or its path. */
  | { tag: "file"; val: string }
  | { tag: "directory" }
  | { tag: "symbol"; val: SymbolKind }
  | { tag: "severity"; val: Severity }
  | { tag: "action"; val: ActionIcon }
  /**
   * A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host
   * reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of
   * shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no
   * second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.
   * Added in 0.4.3.
   */
  | { tag: "picture"; val: string };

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

export interface SearchResult {
  /**
   * The name of the file or of the symbol, the title of the action, the line of the text. Of more than
   * 500 UTF-16 code units a part is shown, with the first match in it.
   */
  label: string;
  /** The parts of the label that match, in order. */
  matches: Span[];
  /** Shown after the label: the directory, the symbol it is in. */
  detail?: string;
  icon?: Icon;
  /**
   * Of the results of a source the ones with a bigger rank come first, whenever they were added;
   * then the ones that were added earlier.
   */
  rank: number;
  target: SearchTarget;
}

/** What choosing a result does. */
export type SearchTarget =
  /** Opens the file. The payload is the path. */
  | { tag: "file"; val: string }
  /** Opens the file at a place. The preview shows it too. */
  | { tag: "location"; val: Location }
  /** Runs the command. */
  | { tag: "command"; val: CommandTarget };

export type Severity = "error" | "warning" | "information" | "hint";

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
}

/**
 * A part of a text of one line, such as a label: UTF-16 code units from the start of it, up to and
 * not including `end`.
 */
export interface Span {
  start: number;
  end: number;
}

/** What a name stands for. It decides the icon. */
export type SymbolKind = "file" | "directory" | "module" | "class" | "interface" | "type-alias" | "enum" | "enum-member" | "function" | "method" | "constructor" | "property" | "variable" | "constant" | "type-parameter" | "keyword" | "text";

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

The smallest plugin that uses `search` and does something a person sees: every file of its folder, [`examples/search`](../examples/search/). A plugin is a folder named by its id, here `author.find-todo`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A source of Find in Files: searching for "todo" finds the lines with "TODO" of the open documents, each opened at
# its place when chosen. It hears only of the files it may read, so it asks for them.
id = "author.find-todo"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[search-source]]
id = "author.find-todo.lines"
kind = "text"
```

### `src/main.ts`

```ts
// `search.add` gives results to the run of the query; it answers false when no more are needed.
import { documents, search, type Plugin, type SearchResult } from "webcyclone:plugin";

export default {
  searchHandler: {
    search(source, query) {
      if (query.text.toLowerCase() !== "todo") {
        return;
      }
      for (const document of documents.openDocuments()) {
        const text = documents.text(document.path);
        const results: SearchResult[] = [];
        (text?.text ?? "").split("\n").forEach((line, index) => {
          const at = line.indexOf("TODO");
          if (at >= 0) {
            results.push({
              label: line.trim(),
              matches: [],
              detail: document.path,
              rank: 0,
              target: { tag: "location", val: { path: document.path, range: { start: { line: index, character: at }, end: { line: index, character: at + 4 } } } },
            });
          }
        });
        if (!search.add(query.run, results)) {
          return;
        }
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Find TODO"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

