# `project-handler`: handler

A handler: the code of the plugin implements it as `projectHandler` of its default export, and the core calls it. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What a plugin with a `project-listener` implements.

## In the code

```ts
import { type Plugin } from "webcyclone:plugin";

export default {
  projectHandler: {
    async event(event) {
      // …
    },
  },
} satisfies Plugin;
```

A method may return its value or a promise of it. It ends with an error when it throws: an `ApiError` it makes, or anything else as `plugin.exception` with the place in the source. A method the plugin does not have is `plugin.missing-handler` when the core needs it.

## Functions

### `event`

```ts
event(event: ProjectEvent): Promise<void> | void;
```

Event: something happened to the project. The limit is 50 ms.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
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

The smallest plugin that uses `project-handler` and does something a person sees: every file of its folder, [`examples/project-handler`](../examples/project-handler/). A plugin is a folder named by its id, here `author.trusted`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Says in the status bar whether the project is trusted: "Project: trusted", "Project: not trusted" as soon as that
# changes. A project with a package.json wakes it (`activation`); the events of the project do not wake a plugin.
id = "author.trusted"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"
activation = [{ project-file = "package.json" }]

[[project-listener]]

[[status-item]]
id = "author.trusted.state"
side = "right"
order = 100
```

### `src/main.ts`

```ts
// The top level reads the state when the plugin is loaded; `event` of `projectHandler` hears the changes after it.
import { project, statusBar, type Plugin } from "webcyclone:plugin";

function show(trusted: boolean) {
  statusBar.update("author.trusted.state", {
    text: { key: trusted ? "status.trusted" : "status.untrusted", arguments: [] },
    level: trusted ? "normal" : "warning",
  });
}

show(project.isTrusted());

export default {
  projectHandler: {
    event(event) {
      if (event.tag === "trust-changed") {
        show(event.val);
      } else if (event.tag === "rescan") {
        // Some events did not come, such as one while the plugin was being loaded: the state is read again.
        show(project.isTrusted());
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Trusted"

[status]
trusted = "Project: trusted"
untrusted = "Project: not trusted"
```

