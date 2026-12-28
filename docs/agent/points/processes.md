# `processes`: service

A service: the code of the plugin calls it as `processes` of the module `webcyclone:plugin`. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "processes": other programs, such as a linter or a script that a task runs. Open to third-party plugins since 0.4, with two rules: the program of `start` is one that the permission `processes` names, compared as `process-command.program` writes it (`permissions.not-granted`), and the process gets a clean environment: of the application's variables only `PATH`, `HOME`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE` and `TERM`, with `PATH` the one of the shell of the user (see `start`), then the changes of the command. The contribution owns the process, the call names the program.

What a process reads and writes is bytes, `Uint8Array` in TypeScript. The engine of a third-party plugin has no `TextEncoder` and no `TextDecoder`: a plugin turns ASCII into bytes with `Uint8Array.from(text, (c) => c.charCodeAt(0))` and bytes into ASCII with `String.fromCharCode(...bytes)`, and decodes UTF-8 itself.

A process belongs to a contribution. When that is removed and when the application quits, the core closes the input of the process and 50 ms later ends it; a process with a pseudoterminal is ended without the end of its input, which would end a shell that does not pass its hang-up on to its jobs.

A process leads a process group of its own, and the core ends the whole group: what the program started does not outlive it, such as the `ssh` of a `git` that is killed. A program that leaves its group on purpose, such as a daemon, does. The end of a process without a pseudoterminal is `SIGTERM` to its group, so that the program cleans up after itself (`git` removes its `index.lock`), and `SIGKILL` 300 ms later (30 ms when the application quits; 5 s for a process to finish before leaving, also when the application quits, so that it cleans up on a busy machine) or when it has ended. Nobody waits for that time. The end of a process with a pseudoterminal is `SIGHUP` to its program and to the group in the foreground, and 2 s later (30 ms when the application quits), if the program has not left, `SIGKILL` to them and `SIGHUP` to the other groups of its session, whose jobs the program could not end.

## In the code

```ts
import { processes } from "webcyclone:plugin";

await processes.start(process, command);
processes.write(process, data);
processes.closeInput(process);
await processes.read(process);
processes.kill(process);
processes.finishBeforeLeaving(process, doing);
processes.resize(process, size);
processes.foreground(process);
```

## Functions

### `processes.start`

```ts
start(process: string, command: ProcessCommand): Promise<number>;
```

Starts a program and returns the number of the process. `process` is the id of the contribution.

While the project is not trusted, a program inside of it is not started (`processes.untrusted`). That another program does not run the code of the project is up to the plugin. A call that is dropped leaves no process behind.

A third-party plugin runs no program at all in a project that is not trusted (`processes.untrusted`); gives no value to a variable that the core gives the program itself — `HOME`, `PATH`, `SHELL`, `USER`, `LOGNAME`, `TMPDIR`, `LANG`, `LC_*`, `TERM`, `XDG_*` and the like — and sets or removes none of the ones that change what a program runs, such as `NODE_OPTIONS`, `DYLD_*`, `GIT_*` (`processes.forbidden-environment`); its other names are its own. Its directory is in the project by its real path (`processes.outside-project`). Its program by its name is looked for in the directories of the `PATH` of the shell of the user, which the program gets: the login shell of the user, interactive, with the environment of the application, prints it once a process, when a program of a third-party plugin starts for the first time. It runs at most 16 programs at once (`processes.too-many`). A shell that does not answer within 5 s, or answers with something that is not a `PATH`, leaves the `PATH` of the application, and `processes.cannot-start` of a program that is not there says why.

- Permission: `processes = ["<the program as the command names it>"]` in `[permissions]` of `plugin.toml`.
- Rule: a program of the project runs only while the project is trusted.
- Throws `ApiError` when it fails.
- Errors: `permissions.not-granted`, `processes.cannot-start`, `processes.forbidden-environment`, `processes.outside-project`, `processes.too-many`, `processes.untrusted`.

### `processes.write`

```ts
write(process: number, data: Uint8Array): void;
```

Puts bytes into the queue of the input of the process and returns at once. When more than 16 MiB are waiting there, nothing is added (`processes.queue-full`): the process does not read.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`, `processes.queue-full`.

### `processes.closeInput`

```ts
closeInput(process: number): void;
```

Closes the input of the process when what is in the queue is written. For a pseudoterminal: when the program reads, it gets the end of its input.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

### `processes.read`

```ts
read(process: number): Promise<ProcessOutput>;
```

The next part of what the process writes, in order for each of the two outputs. Waits until there is one. While the plugin does not read, the core keeps a little of it and the process waits; a call that is dropped loses nothing. After `exited` there is nothing to read (`processes.ended`).

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`, `processes.ended`.

### `processes.kill`

```ts
kill(process: number): void;
```

Ends the process and its group: `SIGTERM`, then `SIGKILL` (see above). Returns at once; `read` gives `exited` when it is gone. The rest of the output need not be read: the core forgets the process when it is gone. Does nothing to a process that has ended.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

### `processes.finishBeforeLeaving`

```ts
finishBeforeLeaving(process: number, doing: Message): void;
```

The process changes the files of the user and is not to be cut in the middle, such as a `git checkout`: before its project closes and before the application quits by its command, the core waits for its end, 30 s at most, and says `doing` meanwhile; the user may stop waiting. Then it is ended as any other. A process with a pseudoterminal, and one that has ended, is not waited for; the call does nothing to it.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

### `processes.resize`

```ts
resize(process: number, size: TerminalSize): void;
```

Changes the size of the pseudoterminal of the process; the program is told (`SIGWINCH`). Only a process with a `terminal` has one (`processes.not-a-terminal`). Returns at once.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`, `processes.not-a-terminal`.

### `processes.foreground`

```ts
foreground(process: number): ForegroundGroup | undefined;
```

What runs in the foreground of the pseudoterminal of the process; absent when nothing does, such as after its end. Answers at once from the system. Only a process with a `terminal` has one (`processes.not-a-terminal`).

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`, `processes.not-a-terminal`.

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
export interface EnvironmentVariable {
  name: string;
  /** Absent removes the variable, such as a `GIT_DIR` that the application was started with. */
  value?: string;
}

/** Who has the pseudoterminal of a process now. */
export interface ForegroundGroup {
  /** The name of the program that leads the process group in the foreground: `zsh`, `npm`, `vim`. */
  program: string;
  /** Its current directory, absolute, as the system writes it; absent when the system does not say. */
  directory?: string;
  /** The group is the one of the process itself: a shell waits for a command. */
  leader: boolean;
}

/**
 * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the
 * argument `name`. The values are data, such as the name of a file or a version: they are shown as
 * they are.
 */
export interface Message {
  key: string;
  arguments: MessageArgument[];
}

export interface MessageArgument {
  name: string;
  value: string;
}

export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

export interface ProcessCommand {
  /**
   * The path of the program, see `documents`, or a name without separators, which is looked for in
   * the directories of `PATH`.
   */
  program: string;
  arguments: string[];
  /** Absent means `project.root`. */
  directory?: string;
  /** Changes of the environment of the application, in this order. */
  environment: EnvironmentVariable[];
  /**
   * What the program gets as the first word of its command line instead of its path, such as `-zsh` for
   * a login shell.
   */
  argv0?: string;
  /**
   * Present: the process gets a pseudoterminal of this size for its input and both of its outputs, and
   * is the leader of a session of its own with the pseudoterminal as the controlling terminal: a shell,
   * a program that draws on the screen. `read` gives `standard` only, the outputs mixed as on a screen;
   * `write` is typing. `kill` and the end of the contribution send the group of the session `SIGHUP`,
   * and 500 ms later `SIGKILL`.
   */
  terminal?: TerminalSize;
}

export type ProcessOutput =
  /** Bytes of the standard output, at most 64 KiB. */
  | { tag: "standard"; val: Uint8Array }
  /** Bytes of the error output, at most 64 KiB. */
  | { tag: "error"; val: Uint8Array }
  /**
   * The last one: everything the process wrote was read. The payload is the exit code; there is none
   * when the process was killed.
   */
  | { tag: "exited"; val: number | undefined };

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
}

/** The size of a pseudoterminal in cells. */
export interface TerminalSize {
  columns: number;
  rows: number;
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

## Errors

What the text names: `permissions.not-granted`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `processes` and does something a person sees: every file of its folder, [`examples/processes`](../examples/processes/). A plugin is a folder named by its id, here `author.line-count`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Talks to a program: "Line Count: Count" gives `wc -l` the text of the active document on its input and says
# "3 lines". The program is one that a person allows (`processes`); the text is one of a file the plugin may read.
id = "author.line-count"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }
processes = ["wc"]

[[process]]
id = "author.line-count.wc"

[[command]]
id = "author.line-count.count"
title-key = "commands.count"

[[notification]]
id = "author.line-count.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// `start` runs the program, `write` and `closeInput` feed its input, `read` gives its output in parts until
// `exited`. Input and output are bytes: this text is ASCII.
import { documents, notifications, processes, type Plugin } from "webcyclone:plugin";

function bytes(text: string): Uint8Array {
  return Uint8Array.from(text, (c) => c.charCodeAt(0));
}

export default {
  commandHandler: {
    async run(command) {
      if (command !== "author.line-count.count") {
        return;
      }
      const active = documents.active();
      const text = active === undefined ? "" : (documents.text(active.path)?.text ?? "");
      const process = await processes.start("author.line-count.wc", { program: "wc", arguments: ["-l"], environment: [] });
      processes.write(process, bytes(text));
      processes.closeInput(process);
      let output = "";
      for (;;) {
        const part = await processes.read(process);
        if (part.tag === "exited") {
          break;
        }
        if (part.tag === "standard") {
          output += String.fromCharCode(...part.val);
        }
      }
      notifications.show("author.line-count.said", [{ name: "count", value: output.trim() }]);
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Line Count"

[commands]
count = "Line Count: Count"

[notifications]
said = "%{count} lines"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

