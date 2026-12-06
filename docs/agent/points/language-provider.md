# `language-provider`: contribution

A contribution: an array of tables `[[language-provider]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.0. Generated from the contract of plugins; do not edit.

## What it is

What a plugin knows about the code in some languages; the core asks it with the functions of `language-handler` that its features name. A provider of a third-party plugin has no feature or only `code-actions`: it publishes diagnostics (`diagnostics.publish`) as the id of the provider and gives the quick fixes of them; completions, navigation and the rest come from language servers (`language-server`).

## `[[language-provider]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `languages` (array of: string): See `documents`; empty means all of them.
- `features` (array of: one of `"completion"`, `"hover"`, `"signatures"`, `"declaration"`, `"implementation"`, `"type-definition"`, `"usages"`, `"rename"`, `"code-actions"`, `"formatting"`, `"document-symbols"`, `"line-marks"`)
- `completion-triggers` (array of: string): Typing one of these characters asks for completions, as typing a name does; one character each.
- `signature-triggers` (array of: string): Typing one of these characters asks for the signature; one character each.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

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
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Todos"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission ends with `permissions.not-granted`.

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
        "description": "What a provider can be asked, a function of `language-handler` each.\n\n`completion`: `complete` and `resolve-completion`\n\n`signatures`: `signatures`\n\n`declaration`: `locate` with `declaration`\n\n`implementation`: `locate` with `implementation`\n\n`type-definition`: `locate` with `type-definition`\n\n`usages`: `locate` with `usages`\n\n`rename`: `prepare-rename` and `rename`\n\n`code-actions`: `code-actions` and `resolve-code-action`\n\n`formatting`: `format`\n\n`document-symbols`: `document-symbols`\n\n`line-marks`: `line-marks`. A provider with it has `implementation` too: a click on a mark of what is below asks `locate` with `implementation`.",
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
          "line-marks"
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

