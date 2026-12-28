# `project-listener`: contribution

A contribution: an array of tables `[[project-listener]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

The plugin is told about the project: that it is trusted or not any more, which files changed on the disk (with `file-changes`), what to look at again (`project-handler.event`). These events do not wake a plugin that sleeps: it hears them from the time something else wakes it — its command, its window, a file of the project that `activation` names — and reads the state then.

## `[[project-listener]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `file-changes` (boolean): Whether the plugin is told about changes of files. It is told about the rest anyway, the end of its programs too.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Its handler: `projectHandler`

The code of the plugin implements `projectHandler` of its default export, the handler [`project-handler`](project-handler.md); these are its functions and types, from `webcyclone.d.ts`.

```ts
event(event: ProjectEvent): Promise<void> | void;

export type ChangeKind = "created" | "changed" | "deleted";

export type EndedProgram =
  /** The number that `processes.start` gave. */
  | { tag: "process"; val: number }
  /** The number that `terminals.run` gave. */
  | { tag: "run"; val: number };

export interface FileChange {
  path: string;
  kind: ChangeKind;
}

export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

/** A program that is gone. */
export interface ProgramEnd {
  program: EndedProgram;
  /** The exit code; absent when it was killed. */
  code?: number;
}

/** Something that happened to the project, see `project-handler.event`. */
export type ProjectEvent =
  /** Whether the project is trusted now. */
  | { tag: "trust-changed"; val: boolean }
  /**
   * Files and directories changed on the disk, whoever changed them. What is inside `.git` is left
   * out. The plugin may have seen some of it already.
   */
  | { tag: "files-changed"; val: FileChange[] }
  /**
   * Too much changed to list it, or some events did not reach the plugin, also while a third-party plugin
   * that is woken was being loaded: look again at these files and directories, at the directories with
   * everything in them. Empty means the whole project, and `is-trusted` too.
   */
  | { tag: "rescan"; val: string[] }
  /**
   * A program that this third-party plugin started is gone, for whatever reason: it ended, it was killed, a person took
   * back its permission or the trust of the project. Only the plugin that started it hears it, whatever
   * `project-listener.file-changes` says, so nobody has to wait in `processes.read` or `terminals.wait` for longer than
   * a command may. What a process wrote last may still be there to read. Of a program that ends at once it may come
   * before the call that started it has given the number. Added in 0.4.3.
   */
  | { tag: "program-ended"; val: ProgramEnd };

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
}
```

## Example

The smallest plugin that uses `project-listener` and does something a person sees: every file of its folder, [`examples/project-listener`](../examples/project-listener/). A plugin is a folder named by its id, here `author.changes`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Listens to the files of the project: the status bar says "Changed: <path>" for the last file changed on the disk. A
# project with a README.md wakes the plugin (`activation`): changes of files do not wake a plugin that sleeps.
id = "author.changes"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"
activation = [{ project-file = "README.md" }]

[permissions]
files = { read = ["project"] }

[[project-listener]]
file-changes = true

[[status-item]]
id = "author.changes.last"
side = "left"
order = 100
```

### `src/main.ts`

```ts
// The core calls `event` of `projectHandler`; `files-changed` comes only to a listener with `file-changes`.
import { statusBar, type Plugin } from "webcyclone:plugin";

export default {
  projectHandler: {
    event(event) {
      if (event.tag === "files-changed" && event.val.length > 0) {
        const last = event.val[event.val.length - 1];
        statusBar.update("author.changes.last", {
          text: { key: "status.changed", arguments: [{ name: "path", value: last.path }] },
          level: "normal",
        });
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Changes"

[status]
changed = "Changed: %{path}"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## JSON Schema of an entry of `[[project-listener]]`

```json
{
  "description": "The plugin is told about the project: that it is trusted or not any more, which files changed on the disk (with `file-changes`), what to look at again (`project-handler.event`). These events do not wake a plugin that sleeps: it hears them from the time something else wakes it — its command, its window, a file of the project that `activation` names — and reads the state then.",
  "type": "object",
  "properties": {
    "file-changes": {
      "description": "Whether the plugin is told about changes of files. It is told about the rest anyway, the end of its programs too.",
      "type": "boolean"
    }
  },
  "additionalProperties": false
}
```

