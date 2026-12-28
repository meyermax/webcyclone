# `language-provider`: contribution

A contribution: an array of tables `[[language-provider]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What a plugin knows about the code in some languages; the core asks it with the functions of `language-handler` that its features name. A provider of a third-party plugin has no feature or only `code-actions`: it publishes diagnostics (`diagnostics.publish`) as the id of the provider and gives the quick fixes of them; completions, navigation and the rest come from language servers (`language-server`).

## `[[language-provider]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `languages` (array of: string): See `documents`; empty means all of them.
- `features` (array of: one of `"completion"`, `"hover"`, `"signatures"`, `"declaration"`, `"implementation"`, `"type-definition"`, `"usages"`, `"rename"`, `"code-actions"`, `"formatting"`, `"document-symbols"`, `"line-marks"`, `"document-highlights"`, `"completion-stops"`, `"inlay-hints"`, `"call-hierarchy"`, `"type-hierarchy"`, `"code-action-previews"`, `"members"`, `"source-definitions"`)
- `completion-triggers` (array of: string): Typing one of these characters asks for completions, as typing a name does; one character each.
- `signature-triggers` (array of: string): Typing one of these characters asks for the signature; one character each.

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

## Its handler: `languageHandler`

The code of the plugin implements `languageHandler` of its default export, the handler [`language-handler`](language-handler.md); these are its functions and types, from `webcyclone.d.ts`.

```ts
codeActions?(provider: string, document: Document, range: Range, kind: CodeActionKind | undefined): Promise<CodeAction[]> | CodeAction[];

resolveCodeAction?(provider: string, document: Document, data: string): Promise<DocumentEdits[]> | DocumentEdits[];

export interface CodeAction {
  /** In the language of the provider. */
  title: string;
  kind: CodeActionKind;
  /** The one that is suggested for the problem. */
  preferred: boolean;
  /** Of the provider, for `resolve-code-action`. */
  data: string;
}

export type CodeActionKind = "quick-fix" | "refactoring" | "organize-imports" | "source";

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
 * The edits of one file. All ranges are in the same text, the one before the edits; the edits do not
 * overlap. Insertions at the same position are made in the order of the list, and before a replacement
 * that starts there.
 */
export interface DocumentEdits {
  path: string;
  /**
   * The version of the open document the ranges belong to: if it is another one by now or the file is
   * not open any more, the edits are refused (`documents.stale`). Absent when they belong to the text
   * on the disk: if the file is open and has changes that are not saved, the edits are refused too.
   */
  version?: number;
  edits: TextEdit[];
}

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

The smallest plugin that uses `language-provider` and does something a person sees: every file of its folder, [`examples/language-provider`](../examples/language-provider/). A plugin is a folder named by its id, here `author.todos`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A language provider that publishes diagnostics: in a Markdown document every line with "TODO" is a warning, in the
# editor and in the window Problems. It has no feature, so the core asks it nothing; the provider is who publishes.
id = "author.todos"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[language-provider]]
id = "author.todos.checks"
languages = ["markdown"]

[[document-listener]]
languages = ["markdown"]
```

### `src/main.ts`

```ts
// On each opened or changed document: look at its text, publish the warnings as the provider.
import { diagnostics, documents, type Diagnostic, type Plugin } from "webcyclone:plugin";

function check(path: string) {
  const text = documents.text(path);
  if (text === undefined) {
    return;
  }
  const found: Diagnostic[] = [];
  text.text.split("\n").forEach((line, index) => {
    const at = line.indexOf("TODO");
    if (at >= 0) {
      found.push({
        range: { start: { line: index, character: at }, end: { line: index, character: at + 4 } },
        severity: "warning",
        message: "Something is left to do",
        source: "todos",
        tags: [],
        related: [],
      });
    }
  });
  diagnostics.publish("author.todos.checks", path, text.version, found);
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        check(event.val.path);
      } else if (event.tag === "changed") {
        check(event.val.path);
      } else if (event.tag === "lost") {
        // Some events did not come, such as the one that woke the plugin and did not wait until it was loaded.
        const open = documents.openDocuments().filter((document) => document.language === "markdown");
        open.forEach((document) => check(document.path));
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Todos"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## JSON Schema of an entry of `[[language-provider]]`

```json
{
  "description": "What a plugin knows about the code in some languages; the core asks it with the functions of `language-handler` that its features name. A provider of a third-party plugin has no feature or only `code-actions`: it publishes diagnostics (`diagnostics.publish`) as the id of the provider and gives the quick fixes of them; completions, navigation and the rest come from language servers (`language-server`).",
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    },
    "languages": {
      "description": "See `documents`; empty means all of them.",
      "type": "array",
      "items": {
        "type": "string"
      }
    },
    "features": {
      "type": "array",
      "items": {
        "description": "What a provider can be asked, a function of `language-handler` each.\n\n`completion`: `complete` and `resolve-completion`\n\n`signatures`: `signatures`\n\n`declaration`: `locate` with `declaration`\n\n`implementation`: `locate` with `implementation`\n\n`type-definition`: `locate` with `type-definition`\n\n`usages`: `locate` with `usages`\n\n`rename`: `prepare-rename` and `rename`\n\n`code-actions`: `code-actions` and `resolve-code-action`\n\n`formatting`: `format`\n\n`document-symbols`: `document-symbols`\n\n`line-marks`: `line-marks`. A provider with it has `implementation` too: a click on a mark of what is below asks `locate` with `implementation`.\n\n`document-highlights`: The uses of a name in its document. Built-in plugins only, in a `language-server` too: the client of the servers asks every server that knows them.\n\n`completion-stops`: The places that a completion leaves to fill in. Built-in plugins only, as `document-highlights`.\n\n`inlay-hints`: The names of parameters and the types that the editor may show between the words. Built-in plugins only, as `document-highlights`.\n\n`call-hierarchy`: Who calls a function and whom it calls. Built-in plugins only, as `document-highlights`.\n\n`type-hierarchy`: What a type inherits from and what inherits from it. Built-in plugins only, as `document-highlights`.\n\n`code-action-previews`: What an action of `code-actions` would change, before it is chosen. Built-in plugins only, as `document-highlights`.\n\n`members`: The members of the types of a document, also the inherited ones. Built-in plugins only, as `document-highlights`.\n\n`source-definitions`: The code behind a name whose declaration has none. Built-in plugins only, as `document-highlights`.",
        "type": "string",
        "enum": [
          "completion",
          "hover",
          "signatures",
          "declaration",
          "implementation",
          "type-definition",
          "usages",
          "rename",
          "code-actions",
          "formatting",
          "document-symbols",
          "line-marks",
          "document-highlights",
          "completion-stops",
          "inlay-hints",
          "call-hierarchy",
          "type-hierarchy",
          "code-action-previews",
          "members",
          "source-definitions"
        ]
      }
    },
    "completion-triggers": {
      "description": "Typing one of these characters asks for completions, as typing a name does; one character each.",
      "type": "array",
      "items": {
        "type": "string"
      }
    },
    "signature-triggers": {
      "description": "Typing one of these characters asks for the signature; one character each.",
      "type": "array",
      "items": {
        "type": "string"
      }
    }
  },
  "required": [
    "id"
  ],
  "additionalProperties": false
}
```

