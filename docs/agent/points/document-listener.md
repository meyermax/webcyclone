# `document-listener`: contribution

A contribution: an array of tables `[[document-listener]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.0. Generated from the contract of plugins; do not edit.

## What it is

The plugin is told about the documents of some languages: opened, changed, saved, closed (`document-handler.event`). Without one a plugin hears nothing of documents. A document of its languages that opens wakes a plugin that sleeps.

## `[[document-listener]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `languages` (array of: string): The languages of the documents, see `documents`; empty means all of them.
- `selections` (boolean): Whether the plugin is told that the caret or the selection of the active editor moved (`document-event.selection-changed`). Added in 0.4.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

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
import { statusBar, type Plugin } from "webcyclone:plugin";

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        statusBar.update("author.opened.last", {
          text: { key: "status.opened", arguments: [{ name: "path", value: event.val.path }] },
          level: "normal",
        });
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

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission ends with `permissions.not-granted`.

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

