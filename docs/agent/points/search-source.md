# `search-source`: contribution

A contribution: an array of tables `[[search-source]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "search sources": where the results of Search Everywhere and of Find in Files come from.

**Check it:** `search.results` of the control API asks the source as Search Everywhere does and answers its results, with what each opens.

## `[[search-source]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `kind` (one of `"files"`, `"symbols"`, `"actions"`, `"text"`, required): The tabs of Search Everywhere. Find in Files asks the sources of the kind `text`.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Its handler: `searchHandler`

The code of the plugin implements `searchHandler` of its default export, the handler [`search-handler`](search-handler.md); these are its functions and types, from `webcyclone.d.ts`.

```ts
search(source: string, query: SearchQuery): Promise<void> | void;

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
```

## Example

The smallest plugin that uses `search-source` and does something a person sees: every file of its folder, [`examples/search-source`](../examples/search-source/). A plugin is a folder named by its id, here `author.bookmarks`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A source of Search Everywhere, the tab Actions: typing "home" finds "Bookmark: Home Page", whose choice says
# "Bookmark: https://example.com/". The search wakes the plugin.
id = "author.bookmarks"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[search-source]]
id = "author.bookmarks.actions"
kind = "actions"

[[command]]
id = "author.bookmarks.show"
title-key = "commands.show"
parameters = [{ name = "url", kind = "text", required = true }]

[[notification]]
id = "author.bookmarks.chosen"
severity = "information"
text-key = "notifications.chosen"
```

### `src/main.ts`

```ts
// `search` gets the query of a source and adds results with `search.add`; a result runs a command when chosen.
import { notifications, search, type Plugin } from "webcyclone:plugin";

const bookmarks = [
  { title: "Bookmark: Home Page", url: "https://example.com/" },
  { title: "Bookmark: Docs", url: "https://example.com/docs" },
];

export default {
  searchHandler: {
    search(source, query) {
      const wanted = query.text.toLowerCase();
      const found = bookmarks.filter((bookmark) => bookmark.title.toLowerCase().includes(wanted));
      search.add(
        query.run,
        found.map((bookmark) => ({
          label: bookmark.title,
          matches: [],
          rank: 0,
          target: {
            tag: "command",
            val: {
              command: "author.bookmarks.show",
              arguments: [{ name: "url", value: { tag: "text", val: bookmark.url } }],
            },
          },
        })),
      );
    },
  },
  commandHandler: {
    run(command, args) {
      const url = args.find((arg) => arg.name === "url")?.value;
      if (command === "author.bookmarks.show" && url?.tag === "text") {
        notifications.show("author.bookmarks.chosen", [{ name: "url", value: url.val }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Bookmarks"

[commands]
show = "Bookmarks: Show"

[notifications]
chosen = "Bookmark: %{url}"
```

## JSON Schema of an entry of `[[search-source]]`

```json
{
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    },
    "kind": {
      "description": "The tabs of Search Everywhere. Find in Files asks the sources of the kind `text`.",
      "type": "string",
      "enum": [
        "files",
        "symbols",
        "actions",
        "text"
      ]
    }
  },
  "required": [
    "id",
    "kind"
  ],
  "additionalProperties": false
}
```

