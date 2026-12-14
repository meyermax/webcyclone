# `documents`: service

A service: the code of the plugin calls it as `documents` of the module `webcyclone:plugin`. Contract 0.4.1. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

The files that are open in the editor and the texts of files.

A path here and everywhere else in the API names a file: relative to the root of the project, with `/` between the names and without `.` and `..`, or, for a file outside of the project, absolute, as the system writes it. A plugin may pass the absolute path of a file of the project too, also through a symbolic link to the root; the core always gives the relative one.

The language of a document is one of `typescript`, `typescriptreact`, `javascript`, `javascriptreact`, `json`, `jsonc`, `css`, `scss`, `html`, `markdown` and `plaintext`, which is everything else, or the id of a language that a plugin contributes (`languages.language`).

A third-party plugin reads the documents and the texts of the files it may read, and changes the ones it may change (`permissions.files`), by their real paths. The list of open documents and the events of a listener are only about the files it may read.

## In the code

```ts
import { documents } from "webcyclone:plugin";

documents.openDocuments();
documents.active();
documents.languageOf(path);
documents.text(path);
await documents.read(path);
await documents.apply(edits);
await documents.save(paths);
```

## Functions

### `documents.openDocuments`

```ts
openDocuments(): Document[];
```

The documents that are open in the editor, each once whatever the number of its tabs. From memory.

- Permission: `files = { read = ["project"] }` in `[permissions]` of `plugin.toml`.
- Rule: the file is in a place that `files.read` or `files.write` names, by its real path: `"project"` for the files of the project, `{ path = "~/notes" }` for a place outside of it.
- Does not throw.
- Without the permission: no error — the files the plugin may not read are left out, as if they were not open (`undefined`, an empty list).

### `documents.active`

```ts
active(): ActiveEditor | undefined;
```

The editor that has the focus, or had it last.

- Permission: `files = { read = ["project"] }` in `[permissions]` of `plugin.toml`.
- Rule: the file is in a place that `files.read` or `files.write` names, by its real path: `"project"` for the files of the project, `{ path = "~/notes" }` for a place outside of it.
- Does not throw.
- Without the permission: no error — the files the plugin may not read are left out, as if they were not open (`undefined`, an empty list).

### `documents.languageOf`

```ts
languageOf(path: string): string;
```

The language of a file by its name, open or not: the built-in languages first, then the ones of the plugins (`languages.language`); `plaintext` for anything else. From memory. Added in 0.4: a plugin does not keep a copy of the table.

- Permission: none.
- Does not throw.

### `documents.text`

```ts
text(path: string): DocumentText | undefined;
```

The current text of an open document, with changes that are not saved; absent if it is not open. It is never older than the last event that the plugin got about the document. Its line breaks may be other ones than the file has; positions are the same. A byte order mark is not a part of a text.

- Permission: `files = { read = ["project"] }` in `[permissions]` of `plugin.toml`.
- Rule: the file is in a place that `files.read` or `files.write` names, by its real path: `"project"` for the files of the project, `{ path = "~/notes" }` for a place outside of it.
- Does not throw.
- Without the permission: no error — the files the plugin may not read are left out, as if they were not open (`undefined`, an empty list).

### `documents.read`

```ts
read(path: string): Promise<string>;
```

The text of any file: the current one of an open document, otherwise the one on the disk. Files that are not text (`documents.not-text`) or too big (`documents.too-big`) are refused. Edits of an open document are made for what `text` gives: it has the version too.

- Permission: `files = { read = ["project"] }` in `[permissions]` of `plugin.toml`.
- Rule: the file is in a place that `files.read` or `files.write` names, by its real path: `"project"` for the files of the project, `{ path = "~/notes" }` for a place outside of it.
- Throws `ApiError` when it fails.
- Errors: `documents.not-text`, `documents.too-big`, `permissions.not-granted`.

### `documents.apply`

```ts
apply(edits: readonly DocumentEdits[]): Promise<void>;
```

Changes several files at once, each of them listed once: all of them or, after an error, none. An open document is changed like by typing and stays unsaved; a file that is not open is changed on the disk. Returns when it is done: `text` and `read` give the new texts. It goes on when the call is dropped.

The change is one step of undo. Taking it back in one file takes it back in the other ones whose text is still the one that the change left; the rest stays as it is, and the user is told.

While the user composes a character with an input method, the editor cannot be changed (`documents.busy`).

- Permission: `files = { write = ["project"] }` in `[permissions]` of `plugin.toml`.
- Rule: the file is in a place that `files.write` names, by its real path: `"project"` for the files of the project, `{ path = "~/notes" }` for a place outside of it.
- Throws `ApiError` when it fails.
- Errors: `documents.busy`, `permissions.not-granted`.

### `documents.save`

```ts
save(paths: readonly string[]): Promise<void>;
```

Saves the open documents of these files that have changes that are not saved, as Save does: formatted first when the user wants it. Returns when they are written, so that a program that reads the files next, such as git for a commit, reads what the user sees. A file that is not open or has nothing to save is nothing to do. A document that is not written — the file changed on the disk meanwhile, the system refused the write — is `documents.not-saved` with its path; the others are written anyway. It goes on when the call is dropped. Added in 0.3.0.

- Permission: `files = { write = ["project"] }` in `[permissions]` of `plugin.toml`.
- Rule: the file is in a place that `files.write` names, by its real path: `"project"` for the files of the project, `{ path = "~/notes" }` for a place outside of it.
- Throws `ApiError` when it fails.
- Errors: `documents.not-saved`, `permissions.not-granted`.

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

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

export interface DocumentText {
  version: number;
  text: string;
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

The smallest plugin that uses `documents` and does something a person sees: every file of its folder, [`examples/documents`](../examples/documents/). A plugin is a folder named by its id, here `author.open-files`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Reads the open documents: "Open Files: Count" says "Open documents: 2, the active one is notes.md". The list has
# only the files the plugin may read, so it asks for them.
id = "author.open-files"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[command]]
id = "author.open-files.count"
title-key = "commands.count"

[[notification]]
id = "author.open-files.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// `openDocuments` and `active` answer at once from memory; `text` gives the current text of an open document,
// `read` the text of any file the plugin may read.
import { documents, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.open-files.count") {
        const open = documents.openDocuments();
        const active = documents.active()?.path ?? "none";
        notifications.show("author.open-files.said", [
          { name: "count", value: String(open.length) },
          { name: "active", value: active },
        ]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Open Files"

[commands]
count = "Open Files: Count"

[notifications]
said = "Open documents: %{count}, the active one is %{active}"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

