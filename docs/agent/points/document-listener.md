# `document-listener`: contribution

A contribution: an array of tables `[[document-listener]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

The plugin is told about the documents of some languages: opened, changed, saved, closed (`document-handler.event`). Without one a plugin hears nothing of documents. A document of its languages that opens wakes a plugin that sleeps.

## `[[document-listener]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `languages` (array of: string): The languages of the documents, see `documents`; empty means all of them.
- `selections` (boolean): Whether the plugin is told that the caret or the selection of the active editor moved (`document-event.selection-changed`). Added in 0.4.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Its handler: `documentHandler`

The code of the plugin implements `documentHandler` of its default export, the handler [`document-handler`](document-handler.md); these are its functions and types, from `webcyclone.d.ts`.

```ts
event(event: DocumentEvent): Promise<void> | void;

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
```

## Example

The smallest plugin that uses `document-listener` and does something a person sees: every file of its folder, [`examples/document-listener`](../examples/document-listener/). A plugin is a folder named by its id, here `author.opened`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Listens to Markdown documents: the status bar says "Opened: <path>" for the last one opened. A listener hears only
# of the files the plugin may read, so it asks for them. A document of its language wakes the plugin.
id = "author.opened"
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
id = "author.opened.last"
side = "left"
order = 100
```

### `src/main.ts`

```ts
// The core calls `event` of `documentHandler` for every event of a document of the languages of the listener.
import { documents, statusBar, type Plugin } from "webcyclone:plugin";

function show(path: string) {
  statusBar.update("author.opened.last", {
    text: { key: "status.opened", arguments: [{ name: "path", value: path }] },
    level: "normal",
  });
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        show(event.val.path);
      } else if (event.tag === "lost") {
        // Some events did not come, such as the one that woke the plugin and did not wait until it was loaded.
        const open = documents.openDocuments().filter((document) => document.language === "markdown");
        const last = open.at(-1);
        if (last !== undefined) {
          show(last.path);
        }
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Opened"

[status]
opened = "Opened: %{path}"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## JSON Schema of an entry of `[[document-listener]]`

```json
{
  "description": "The plugin is told about the documents of some languages: opened, changed, saved, closed (`document-handler.event`). Without one a plugin hears nothing of documents. A document of its languages that opens wakes a plugin that sleeps.",
  "type": "object",
  "properties": {
    "languages": {
      "description": "The languages of the documents, see `documents`; empty means all of them.",
      "type": "array",
      "items": {
        "type": "string"
      }
    },
    "selections": {
      "description": "Whether the plugin is told that the caret or the selection of the active editor moved (`document-event.selection-changed`). Added in 0.4.",
      "type": "boolean"
    }
  },
  "additionalProperties": false
}
```

