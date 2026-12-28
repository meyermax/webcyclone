# `decoration-source`: contribution

A contribution: an array of tables `[[decoration-source]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "decoration sources": how a plugin marks the text in the editor beyond diagnostics, such as the lines a test covers or a value next to its name. The plugin gives the decorations of a file as data; the core draws them, in the colors of the roles of the current theme, so both themes keep their contrast. Open to third-party plugins.

## `[[decoration-source]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.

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

The smallest plugin that uses `decoration-source` and does something a person sees: every file of its folder, [`examples/decoration-source`](../examples/decoration-source/). A plugin is a folder named by its id, here `author.notes-marks`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A decoration source: in a Markdown document every line that starts with "NOTE" gets the background of the role
# `info` of the theme and an icon on the margin. A document of its language wakes the plugin.
id = "author.notes-marks"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[decoration-source]]
id = "author.notes-marks.notes"

[[document-listener]]
languages = ["markdown"]
```

### `src/main.ts`

```ts
// On each opened or changed document: the decorations of its lines, set for its version.
import { decorations, documents, type Decoration, type Plugin } from "webcyclone:plugin";

function mark(path: string) {
  const text = documents.text(path);
  if (text === undefined) {
    return;
  }
  const found: Decoration[] = [];
  text.text.split("\n").forEach((line, index) => {
    if (line.startsWith("NOTE")) {
      const range = { start: { line: index, character: 0 }, end: { line: index, character: line.length } };
      found.push({ range, kind: { tag: "background", val: "info" } });
      found.push({
        range,
        kind: { tag: "gutter-icon", val: { icon: { tag: "severity", val: "information" }, tooltip: { key: "marks.note", arguments: [] } } },
      });
    }
  });
  decorations.set("author.notes-marks.notes", path, text.version, found);
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        mark(event.val.path);
      } else if (event.tag === "changed") {
        mark(event.val.path);
      } else if (event.tag === "lost") {
        // Some events did not come, such as the one that woke the plugin and did not wait until it was loaded.
        const open = documents.openDocuments().filter((document) => document.language === "markdown");
        open.forEach((document) => mark(document.path));
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Note Marks"

[marks]
note = "A note"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## JSON Schema of an entry of `[[decoration-source]]`

```json
{
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    }
  },
  "required": [
    "id"
  ],
  "additionalProperties": false
}
```

