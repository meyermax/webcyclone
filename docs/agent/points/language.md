# `language`: contribution

A contribution: an array of tables `[[language]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

A language of documents that the core does not have, such as TOML. A file gets it by its name, see `documents.language-of`; the editor colors it with the grammar, the language servers of it and the listeners to it are told about it.

## `[[language]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): How documents, listeners and conditions call it: one segment, lowercase letters, digits and single dashes, not a built-in language nor one of another plugin (`languages.taken`): `toml`. It does not start with the id of the plugin.
- `name-key` (string, required): Key of its name in the string resources.
- `extensions` (array of: string): Without the dot, lowercase: `toml`. Not one of a built-in language nor of another plugin (`languages.taken`).
- `file-names` (array of: string): Whole names of files that are in the language whatever their extension: `Cargo.lock`. The same rule.
- `comment` (string): What starts a comment that goes to the end of its line, for Comment Line: `#`.
- `block-comment` (table): What starts and ends a comment, for Comment Block: `/*` and `*/`.

  An opening and a closing part, each not empty.
  - `open` (string, required)
  - `close` (string, required)
- `brackets` (array of tables): What the editor matches and highlights as brackets: `[` and `]`.
  - `open` (string, required)
  - `close` (string, required)
- `auto-closing` (array of tables): What the editor closes when the user types the opening part: `"` and `"`.
  - `open` (string, required)
  - `close` (string, required)
- `grammar` (table): The colors and the folds of the text. Absent: the text has none, the rest works.

  A grammar of tree-sitter and its queries in the folder of the plugin; paths relative to the folder, `/` between the names, without `.` and `..` (`languages.invalid-grammar`). The host runs it in WASM with the limits of a plugin: no code of a plugin runs natively.
  - `module` (string, required): The module: the runtime of tree-sitter with the grammar, built to WASM (`wasm32-wasip1`). Neither WebCyclone nor its control API builds one: it is made from the grammar outside of WebCyclone, with the tools of tree-sitter and a compiler for WASI. Without a grammar the language works, without colors.
  - `highlights` (string, required): The query of the highlights, `.scm`, with the captures of tree-sitter such as `@keyword`, `@string`.
  - `folds` (string): The query of what folds, `.scm`; absent: nothing folds.
  - `structure` (string): The query of what the window Structure shows, `.scm`, as the file `tags.scm` of a published grammar: `@definition.function` over a declaration and `@name` over its name; absent: nothing is shown. Added in 0.4.3.
  - `injections` (string): The query of the pieces that are written in another language, `.scm`, as the file `injections.scm` of a published grammar: `@injection.content`, with `@injection.language` or `#set! injection.language`; absent: there are none. Added in 0.4.3.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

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

## Errors

What the text names: `languages.invalid-grammar`, `languages.taken`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `language` and does something a person sees: every file of its folder, [`examples/language`](../examples/language/). A plugin is a folder named by its id, here `author.ini`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A language without code: files `*.ini` and `.editorconfig` are in the language "ini"; Comment Line writes `;`, the
# editor pairs the brackets. Without a grammar the text has no colors.
id = "author.ini"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"

[[language]]
id = "ini"
name-key = "languages.ini"
extensions = ["ini"]
file-names = [".editorconfig"]
comment = ";"
brackets = [{ open = "[", close = "]" }]
auto-closing = [{ open = "[", close = "]" }, { open = "\"", close = "\"" }]
```

### `strings/en.toml`

```toml
name = "INI Files"

[languages]
ini = "INI"
```

## JSON Schema of an entry of `[[language]]`

```json
{
  "description": "A language of documents that the core does not have, such as TOML. A file gets it by its name, see `documents.language-of`; the editor colors it with the grammar, the language servers of it and the listeners to it are told about it.",
  "type": "object",
  "properties": {
    "id": {
      "description": "How documents, listeners and conditions call it: one segment, lowercase letters, digits and single dashes, not a built-in language nor one of another plugin (`languages.taken`): `toml`. It does not start with the id of the plugin.",
      "type": "string"
    },
    "name-key": {
      "description": "Key of its name in the string resources.",
      "type": "string"
    },
    "extensions": {
      "description": "Without the dot, lowercase: `toml`. Not one of a built-in language nor of another plugin (`languages.taken`).",
      "type": "array",
      "items": {
        "type": "string"
      }
    },
    "file-names": {
      "description": "Whole names of files that are in the language whatever their extension: `Cargo.lock`. The same rule.",
      "type": "array",
      "items": {
        "type": "string"
      }
    },
    "comment": {
      "description": "What starts a comment that goes to the end of its line, for Comment Line: `#`.",
      "type": "string"
    },
    "block-comment": {
      "description": "What starts and ends a comment, for Comment Block: `/*` and `*/`.\n\nAn opening and a closing part, each not empty.",
      "type": "object",
      "properties": {
        "open": {
          "type": "string"
        },
        "close": {
          "type": "string"
        }
      },
      "required": [
        "open",
        "close"
      ],
      "additionalProperties": false
    },
    "brackets": {
      "description": "What the editor matches and highlights as brackets: `[` and `]`.",
      "type": "array",
      "items": {
        "description": "An opening and a closing part, each not empty.",
        "type": "object",
        "properties": {
          "open": {
            "type": "string"
          },
          "close": {
            "type": "string"
          }
        },
        "required": [
          "open",
          "close"
        ],
        "additionalProperties": false
      }
    },
    "auto-closing": {
      "description": "What the editor closes when the user types the opening part: `\"` and `\"`.",
      "type": "array",
      "items": {
        "description": "An opening and a closing part, each not empty.",
        "type": "object",
        "properties": {
          "open": {
            "type": "string"
          },
          "close": {
            "type": "string"
          }
        },
        "required": [
          "open",
          "close"
        ],
        "additionalProperties": false
      }
    },
    "grammar": {
      "description": "The colors and the folds of the text. Absent: the text has none, the rest works.\n\nA grammar of tree-sitter and its queries in the folder of the plugin; paths relative to the folder, `/` between the names, without `.` and `..` (`languages.invalid-grammar`). The host runs it in WASM with the limits of a plugin: no code of a plugin runs natively.",
      "type": "object",
      "properties": {
        "module": {
          "description": "The module: the runtime of tree-sitter with the grammar, built to WASM (`wasm32-wasip1`). Neither WebCyclone nor its control API builds one: it is made from the grammar outside of WebCyclone, with the tools of tree-sitter and a compiler for WASI. Without a grammar the language works, without colors.",
          "type": "string"
        },
        "highlights": {
          "description": "The query of the highlights, `.scm`, with the captures of tree-sitter such as `@keyword`, `@string`.",
          "type": "string"
        },
        "folds": {
          "description": "The query of what folds, `.scm`; absent: nothing folds.",
          "type": "string"
        },
        "structure": {
          "description": "The query of what the window Structure shows, `.scm`, as the file `tags.scm` of a published grammar: `@definition.function` over a declaration and `@name` over its name; absent: nothing is shown. Added in 0.4.3.",
          "type": "string"
        },
        "injections": {
          "description": "The query of the pieces that are written in another language, `.scm`, as the file `injections.scm` of a published grammar: `@injection.content`, with `@injection.language` or `#set! injection.language`; absent: there are none. Added in 0.4.3.",
          "type": "string"
        }
      },
      "required": [
        "module",
        "highlights"
      ],
      "additionalProperties": false
    }
  },
  "required": [
    "id",
    "name-key"
  ],
  "additionalProperties": false
}
```

