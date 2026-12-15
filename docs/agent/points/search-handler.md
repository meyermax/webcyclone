# `search-handler`: handler

A handler: the code of the plugin implements it as `searchHandler` of its default export, and the core calls it. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What a plugin with search sources implements.

**Check it:** `search.results` of the control API calls `search` as Search Everywhere does and answers what it added.

## In the code

```ts
import { type Plugin } from "webcyclone:plugin";

export default {
  searchHandler: {
    async search(source, query) {
      // …
    },
  },
} satisfies Plugin;
```

A method may return its value or a promise of it. It ends with an error when it throws: an `ApiError` it makes, or anything else as `plugin.exception` with the place in the source. A method the plugin does not have is `plugin.missing-handler` when the core needs it.

## Functions

### `search`

```ts
search(source: string, query: SearchQuery): Promise<void> | void;
```

Looks for the query and adds the results with `search.add` as it finds them. Ends when there are no more. A search that is not needed any more is cancelled: the future is dropped at its next `await` and `search.add` answers no. The limit is 60 s.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

/** For the kind `text`; the other ones match the way they think best. */
export interface SearchOptions {
  /** Only inside of this directory, see `documents`. Absent means the whole project. */
  directory?: string;
  matchCase: boolean;
  wholeWord: boolean;
  regularExpression: boolean;
  /**
   * Masks of file names, such as `*.ts`; one that starts with `!` leaves files out. Empty means
   * every file.
   */
  files: string[];
}

export interface SearchQuery {
  /** For `search.add`. */
  run: number;
  /** What the user typed. Not empty; only for the kind `text` it may be nothing but spaces. */
  text: string;
  /**
   * How many results are needed. Of more than that the ones that were added first are kept: a source
   * whose results differ in rank adds the best ones first.
   */
  limit: number;
  options: SearchOptions;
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

The smallest plugin that uses `search-handler` and does something a person sees: every file of its folder, [`examples/search-handler`](../examples/search-handler/). A plugin is a folder named by its id, here `author.glossary`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A source of the tab Symbols of Search Everywhere: typing "api" finds "API" of the glossary, whose choice opens
# GLOSSARY.md at its line. The search wakes the plugin.
id = "author.glossary"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[search-source]]
id = "author.glossary.terms"
kind = "symbols"
```

### `src/main.ts`

```ts
// `search` adds what it finds with `search.add` and ends when there is no more; the answer of `add` says whether
// more are needed.
import { search, type Plugin, type SearchResult } from "webcyclone:plugin";

const terms = [
  { term: "API", line: 2 },
  { term: "Plugin", line: 5 },
];

export default {
  searchHandler: {
    search(source, query) {
      const wanted = query.text.toLowerCase();
      const found: SearchResult[] = terms
        .filter((entry) => entry.term.toLowerCase().includes(wanted))
        .map((entry) => ({
          label: entry.term,
          matches: [],
          detail: "GLOSSARY.md",
          icon: { tag: "symbol", val: "constant" },
          rank: 0,
          target: {
            tag: "location",
            val: { path: "GLOSSARY.md", range: { start: { line: entry.line, character: 0 }, end: { line: entry.line, character: 0 } } },
          },
        }));
      search.add(query.run, found);
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Glossary"
```

