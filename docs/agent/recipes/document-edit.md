# Recipe: reading the selection and editing a document

A command that turns the selected text of the active editor into capitals. The plugin needs to read and write the files of the project, so it asks for these permissions and the person allows them. You open the file with the selection, run the command and read the text back.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. The plugin

```sh
webcyclone ctl plugins.create --json '{"id": "acme.capitals", "name": "Capitals"}'
```

```json
{
  "change": "a3775fa5e15bae4a8081f73e1e97cb964e1084d0",
  "files": [
    "plugin.toml",
    "src/main.ts",
    "strings/en.toml",
    "tsconfig.json",
    "webcyclone.d.ts"
  ],
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.capitals",
  "id": "acme.capitals"
}
```

`[permissions]` asks to read and write the files of the project: `documents.active` and `documents.text` need `read`, `documents.apply` needs `write`.

```toml plugin.toml
id = "acme.capitals"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"], write = ["project"] }

[[command]]
id = "acme.capitals.capitalize"
title-key = "commands.capitalize"
```

```toml strings/en.toml
name = "Capitals"

[commands]
capitalize = "Capitals: Capitalize the Selection"
```

`documents.active()` is the editor that has the focus, or had it last: its path, the version of its text and the selection, in lines and UTF-16 code units from zero. It shows only a file the plugin may read: until the person allows reading the files of the project (writing includes reading), it gives nothing. `documents.apply` changes the document as typing does — it stays unsaved, one step of undo — and refuses the edit if the text is no longer of that version.

```ts src/main.ts
import { documents, type Plugin, type Position } from "webcyclone:plugin";

/** The offset of a position in a text whose lines end with "\n". */
function offset(text: string, at: Position): number {
  const lines = text.split("\n");
  let offset = 0;
  for (let line = 0; line < at.line; line++) {
    offset += lines[line].length + 1;
  }
  return offset + at.character;
}

export default {
  commandHandler: {
    async run(command) {
      if (command !== "acme.capitals.capitalize") {
        return;
      }
      const editor = documents.active();
      const current = editor && documents.text(editor.path);
      if (!editor || !current) {
        console.log("no editor");
        return;
      }
      const { start, end } = editor.selection;
      const selected = current.text.slice(offset(current.text, start), offset(current.text, end));
      await documents.apply([
        {
          path: editor.path,
          version: current.version,
          edits: [{ range: editor.selection, newText: selected.toUpperCase() }],
        },
      ]);
      console.log(`capitalized "${selected}" in ${editor.path}`);
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.capitals", "message": "capitals of the selection"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "found": [],
  "paths": [
    "plugins/acme.capitals/plugin.toml",
    "plugins/acme.capitals/src/main.ts",
    "plugins/acme.capitals/strings/en.toml"
  ]
}
```

The plugin that `plugins.create` made asked for nothing and is registered by now, so this is a version that asks for more: it runs with nothing allowed, and `asking` says the person is being asked. (A reload right after `plugins.create`, before the first version is registered, says `waits-for-permissions`: then none of the code runs, and the command is not there.)

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.capitals"}'
```

```json
{
  "plugin": {
    "account": {
      "busiest_code_microseconds": 0,
      "calls": 0,
      "code_microseconds": 0,
      "errors": 0,
      "reloads": 0,
      "total_microseconds": 0,
      "worst_microseconds": 0
    },
    "asking": true,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.capitals",
    "frozen": false,
    "id": "acme.capitals",
    "name": "Capitals",
    "origin": "global",
    "permissions": [
      {
        "dangerous": false,
        "granted": false,
        "new": true,
        "text": "Read the files of the project"
      },
      {
        "dangerous": true,
        "granted": false,
        "new": true,
        "text": "Change the files of the project"
      }
    ],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "sleeping",
    "version": "0.1.0"
  }
}
```

## 2. The person allows it

You cannot allow permissions. Tell the person: "the plugin Capitals asks to read and change the files of the project — allow it in WebCyclone". They see a notification "Plugins ask for permissions" and answer in a dialog.

<!-- person: allow acme.capitals -->

After their answer the plugin is registered:

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.capitals"}'
```

```json
{
  "plugin": {
    "account": {
      "busiest_code_microseconds": 0,
      "calls": 0,
      "code_microseconds": 0,
      "errors": 0,
      "reloads": 0,
      "total_microseconds": 0,
      "worst_microseconds": 0
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.capitals",
    "frozen": false,
    "id": "acme.capitals",
    "name": "Capitals",
    "origin": "global",
    "permissions": [
      {
        "dangerous": false,
        "granted": true,
        "new": false,
        "text": "Read the files of the project"
      },
      {
        "dangerous": true,
        "granted": true,
        "new": false,
        "text": "Change the files of the project"
      }
    ],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "sleeping",
    "version": "0.1.0"
  }
}
```

## 3. Select, run, read

A file of the project to work on — you may write it with your own tools:

```ts <project>/src/names.ts
export const names = ["ada", "grace"];
```

`editor.open-file` opens it with a selection from (`line`, `character`) to (`end-line`, `end-character`): here `ada`, line 0, characters 23 to 26.

```sh
webcyclone ctl commands.execute --json '{"command": "editor.open-file", "arguments": {"path": "src/names.ts", "line": 0, "character": 23, "end-line": 0, "end-character": 26}}'
```

```json
{
  "command": "editor.open-file",
  "milliseconds": 3
}
```

`documents.list` shows the open documents and the selection of the active editor:

```sh
webcyclone ctl documents.list
```

```json
{
  "active": {
    "caret": {
      "character": 23,
      "line": 0
    },
    "path": "src/names.ts",
    "selection": {
      "end": {
        "character": 26,
        "line": 0
      },
      "start": {
        "character": 23,
        "line": 0
      }
    },
    "version": 1
  },
  "documents": [
    {
      "language": "typescript",
      "modified": false,
      "path": "src/names.ts",
      "version": 1
    }
  ]
}
```

```sh
webcyclone ctl commands.execute --json '{"command": "acme.capitals.capitalize"}'
```

```json
{
  "command": "acme.capitals.capitalize",
  "milliseconds": 3
}
```

The document has the edit and is not saved (`modified`); `version` grew:

```sh
webcyclone ctl documents.text --json '{"path": "src/names.ts"}'
```

```json
{
  "modified": true,
  "path": "src/names.ts",
  "text": "export const names = [\"ADA\", \"grace\"];\n",
  "version": 2
}
```

```sh
webcyclone ctl plugins.log --json '{"plugin": "acme.capitals"}'
```

```json
{
  "lines": [
    {
      "level": "info",
      "text": "capitalized \"ada\" in src/names.ts"
    }
  ],
  "plugin": "acme.capitals"
}
```

`editor.save` would save it, as the person does.

## See also

- What the person sees and what you do when a plugin asks for more: [a plugin that asks for permissions](permissions.md).
