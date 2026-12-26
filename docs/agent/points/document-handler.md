# `document-handler`: handler

A handler: the code of the plugin implements it as `documentHandler` of its default export, and the core calls it. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What a plugin with a `document-listener` implements.

## In the code

```ts
import { type Plugin } from "webcyclone:plugin";

export default {
  documentHandler: {
    async event(event) {
      // …
    },
  },
} satisfies Plugin;
```

A method may return its value or a promise of it. It ends with an error when it throws: an `ApiError` it makes, or anything else as `plugin.exception` with the place in the source. A method the plugin does not have is `plugin.missing-handler` when the core needs it.

## Functions

### `event`

```ts
event(event: DocumentEvent): Promise<void> | void;
```

Event: something happened to a document in one of the languages of the listener. The limit is 50 ms. The documents that are open when the plugin is registered are in `documents.open-documents`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
/** Where the user is. */
export interface ActiveEditor {
  path: string;
  version: number;
  /** Empty when nothing is selected. */
  selection: Range;
  /** The end of the selection that moves. */
  caret: Position;
}

/** An open file. */
export interface Document {
  path: string;
  language: string;
  /**
   * Grows with every change of the text. A path never gets the same version twice while the
   * application runs, also when the file is closed and opened again.
   */
  version: number;
  /** How the file is indented: what `.editorconfig` and the settings say. */
  indentation: Indentation;
}

/**
 * The change of a text from one version to another. Changes are joined while the plugin handles an
 * earlier event, so the versions may be more than one apart.
 *
 * A plugin with a copy of the text compares the versions. `version` not newer than its copy: it has
 * the change already, because `text` gave it. `previous-version` other than the one of its copy: it
 * missed something and takes the text anew.
 */
export interface DocumentChange {
  path: string;
  previousVersion: number;
  version: number;
  /**
   * One after another: each range is in the text that the edits before it left. Absent when there
   * are too many of them: take the text with `text`.
   */
  edits?: TextEdit[];
}

/**
 * Something that happened to an open document, see `document-handler.event`.
 *
 * When its file gets another name on the disk, the document is closed and opened with that name; when
 * the file is deleted, the document stays open, with changes that are not saved.
 */
export type DocumentEvent =
  /** It is open now. `text` gives its text. */
  | { tag: "opened"; val: Document }
  | { tag: "changed"; val: DocumentChange }
  /** It is indented in another way now. The text is the same. */
  | { tag: "indentation-changed"; val: Document }
  /** Its text is on the disk now. */
  | { tag: "saved"; val: Document }
  /** The payload is the path. */
  | { tag: "closed"; val: string }
  /**
   * Some events did not reach the plugin: too many were waiting, a handler did not end in time, or the plugin
   * was being loaded — an event waits for a third-party plugin that it wakes no longer than 40 ms. What is open
   * is in `open-documents`, the texts are in `text`.
   */
  | { tag: "lost" }
  /**
   * The caret or the selection of the editor that has the focus moved, or another editor got the focus:
   * for a listener with `selections`. While the plugin handles an earlier event, these are joined: the last
   * one stays. Added in 0.4.
   */
  | { tag: "selection-changed"; val: ActiveEditor };

export interface Indentation {
  /** Columns. */
  size: number;
  tabs: boolean;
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

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
}

/**
 * A replacement of a range; an empty range is an insertion, an empty text a deletion. Where the core
 * makes an edit, the line breaks of the new text, whatever they are, become the ones of the file.
 */
export interface TextEdit {
  range: Range;
  newText: string;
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

The smallest plugin that uses `document-handler` and does something a person sees: every file of its folder, [`examples/document-handler`](../examples/document-handler/). A plugin is a folder named by its id, here `author.words`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Counts the words of the Markdown document that was opened or changed last: the status bar says "Words: 3". A
# document of its language wakes the plugin; it hears only of the files it may read.
id = "author.words"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[document-listener]]
languages = ["markdown"]

[[status-item]]
id = "author.words.count"
side = "right"
order = 100
```

### `src/main.ts`

```ts
// `event` hears each event of a document of the languages of the listener, one at a time; it has 50 ms, so it only
// reads the text from memory.
import { documents, statusBar, type Plugin } from "webcyclone:plugin";

function count(path: string) {
  const text = documents.text(path);
  if (text === undefined) {
    return;
  }
  const words = text.text.split(/\s+/).filter((word) => word.length > 0).length;
  statusBar.update("author.words.count", {
    text: { key: "status.words", arguments: [{ name: "count", value: String(words) }] },
    level: "normal",
  });
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        count(event.val.path);
      } else if (event.tag === "changed") {
        count(event.val.path);
      } else if (event.tag === "lost") {
        // Some events did not come, such as the one that woke the plugin and did not wait until it was loaded.
        const open = documents.openDocuments().filter((document) => document.language === "markdown");
        const last = open.at(-1);
        if (last !== undefined) {
          count(last.path);
        }
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Words"

[status]
words = "Words: %{count}"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

