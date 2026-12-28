# `project`: service

A service: the code of the plugin calls it as `project` of the module `webcyclone:plugin`. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

The open project.

## In the code

```ts
import { project } from "webcyclone:plugin";

await project.root();
await project.readDirectory(path);
await project.readTimes(path);
project.absolutePath(path);
project.isTrusted();
```

## Functions

### `project.root`

```ts
root(): Promise<string>;
```

The absolute path of the root without symbolic links, as the system writes it: the one to tell other programs. The core recognizes a file of the project by this path and by the one that the project was opened with.

- Permission: none.
- Does not throw.

### `project.readDirectory`

```ts
readDirectory(path: string): Promise<DirectoryEntry[]>;
```

The entries of a directory of the project, without its subdirectories' content, in no particular order. The root is the empty path. Entries whose names are not Unicode are left out.

A third-party plugin needs the permission to read the directory (`permissions.files`), by its real path. Since 0.4.3 it reads a directory outside of the project too, by its absolute path (`absolute-path`), when a person allowed it that place; built-in plugins read the project only.

- Permission: `files = { read = ["project"] }` in `[permissions]` of `plugin.toml`.
- Rule: the file is in a place that `files.read` or `files.write` names, by its real path: `"project"` for the files of the project, `{ path = "~/notes" }` for a place outside of it.
- Throws `ApiError` when it fails.
- Errors: `permissions.not-granted`.

### `project.readTimes`

```ts
readTimes(path: string): Promise<EntryTime[]>;
```

When the entries of a directory were changed, in no particular order: a question of its own, since the disk is asked about each entry. An entry whose time the disk does not tell is left out. The path and the permission are the ones of `read-directory`. Added in 0.4.2.

- Permission: `files = { read = ["project"] }` in `[permissions]` of `plugin.toml`.
- Rule: the file is in a place that `files.read` or `files.write` names, by its real path: `"project"` for the files of the project, `{ path = "~/notes" }` for a place outside of it.
- Throws `ApiError` when it fails.
- Errors: `permissions.not-granted`.

### `project.absolutePath`

```ts
absolutePath(path: string): string;
```

The absolute path of a file or a directory, as the system writes it: for `documents.read`, `read-directory` and the command `editor.open-file`, and for a program, whose arguments nobody expands. `~/` at the beginning is the home directory of the person, as in `permissions.files` of `plugin.toml`, and here only: every other function takes `~` for a name in the project. The other paths are the ones of `documents`. The disk is not looked at: the file may not be there, and symbolic links stay as they are.

A third-party plugin needs the permission to read or to write the file (`permissions.files`), by the path as it is written: a path in the home directory has the name of the person. Added in 0.4.3.

- Permission: `files = { read = ["project"] }` in `[permissions]` of `plugin.toml`.
- Rule: the file is in a place that `files.read` or `files.write` names, by its real path: `"project"` for the files of the project, `{ path = "~/notes" }` for a place outside of it.
- Throws `ApiError` when it fails.
- Errors: `permissions.not-granted`.

### `project.isTrusted`

```ts
isTrusted(): boolean;
```

Whether the user said that the project is trusted. A plugin runs nothing that the project brings, such as its programs and its scripts, while it is not; a third-party plugin runs no program at all then. A person trusts the project with the command `app.trust-project`, which no plugin runs.

- Permission: none.
- Does not throw.

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
export interface DirectoryEntry {
  name: string;
  /** For a symbolic link it is the kind of what the link points to. */
  kind: EntryKind;
  symbolicLink: boolean;
}

export type EntryKind = "file" | "directory" | "other";

/** When an entry of a directory was changed. */
export interface EntryTime {
  name: string;
  /** Milliseconds since the beginning of 1970, UTC. For a symbolic link it is the time of what the link points to. */
  modified: number;
}

export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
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

The smallest plugin that uses `project` and does something a person sees: every file of its folder, [`examples/project`](../examples/project/). A plugin is a folder named by its id, here `author.where`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Reads the project: "Where: Show the Project" says "Project shop, trusted" with the name of the folder of the
# project and whether a person trusts it.
id = "author.where"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.where.show"
title-key = "commands.show"

[[notification]]
id = "author.where.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// `root` is the absolute path of the project; `isTrusted` whether a person trusts it.
import { notifications, project, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.where.show") {
        const root = await project.root();
        const name = root.split("/").pop() ?? root;
        const trust = project.isTrusted() ? "trusted" : "not trusted";
        notifications.show("author.where.said", [
          { name: "name", value: name },
          { name: "trust", value: trust },
        ]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Where"

[commands]
show = "Where: Show the Project"

[notifications]
said = "Project %{name}, %{trust}"
```

