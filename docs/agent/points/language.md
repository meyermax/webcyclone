# `language`: contribution

A contribution: an array of tables `[[language]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.0. Generated from the contract of plugins; do not edit.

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
  - `module` (string, required): The module: the runtime of tree-sitter with the grammar, built to WASM (`wasm32-wasip1`) by the SDK.
  - `highlights` (string, required): The query of the highlights, `.scm`, with the captures of tree-sitter such as `@keyword`, `@string`.
  - `folds` (string): The query of what folds, `.scm`; absent: nothing folds.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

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
          "description": "The module: the runtime of tree-sitter with the grammar, built to WASM (`wasm32-wasip1`) by the SDK.",
          "type": "string"
        },
        "highlights": {
          "description": "The query of the highlights, `.scm`, with the captures of tree-sitter such as `@keyword`, `@string`.",
          "type": "string"
        },
        "folds": {
          "description": "The query of what folds, `.scm`; absent: nothing folds.",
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

