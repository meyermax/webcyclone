# `decoration-source`: contribution

A contribution: an array of tables `[[decoration-source]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.0. Generated from the contract of plugins; do not edit.

## What it is

Extension point "decoration sources": how a plugin marks the text in the editor beyond diagnostics, such as the lines a test covers or a value next to its name. The plugin gives the decorations of a file as data; the core draws them, in the colors of the roles of the current theme, so both themes keep their contrast. Open to third-party plugins.

## `[[decoration-source]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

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

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission ends with `permissions.not-granted`.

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

