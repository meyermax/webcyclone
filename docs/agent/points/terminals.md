# `terminals`: service

A service: the code of the plugin calls it as `terminals` of the module `webcyclone:plugin`. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "terminal providers": a program in a tab of the terminal, such as a script of `package.json` that the user watches and answers. One plugin gives the terminal, others run programs in it through the core: a plugin never calls another one, and a build without the terminal works, with an error for the ones that ask (`terminals.no-provider`).

The provider is a built-in plugin, one in a registry (`contribution.only-one`). `run`, `wait` and `stop` are open to third-party plugins since 0.4: the program is one that the permission `processes` names, and its environment is clean, as in `processes`.

## In the code

```ts
import { terminals } from "webcyclone:plugin";

await terminals.run(title, command);
await terminals.wait(run);
terminals.stop(run);
```

## Functions

### `terminals.run`

```ts
run(title: string, command: ProcessCommand): Promise<number>;
```

Runs a program in a new tab of the terminal and returns the number of the run, when the provider has taken it. `title` is the title of the tab, data shown as it is, such as the name of a script. The program runs in the pseudoterminal of the tab, not typed into a shell; a program by its name the provider may start through the shell of the user, so that it finds what the files of the shell put into `PATH`. Its `terminal` is the size of the tab, whatever `command` says. The tab stays after the end, with the code.

While the project is not trusted, nothing is run (`terminals.untrusted`): a plugin runs nothing the project brings. What the user types into a shell is not a call. Without a provider: `terminals.no-provider`. The environment and the directory of a run of a third-party plugin follow the rules of `processes.start`, and so does its program: the core finds a name in the `PATH` of the shell of the user (`processes.cannot-start` when it is not there) and gives the provider the program by its absolute path with that `PATH`; the provider starts it as it is, never through the shell, whose files would run with the variables of the plugin. A third-party plugin runs at most 8 programs at once in the terminal and starts at most 20 within a minute (`processes.too-many`): each has a tab that stays.

- Permission: `processes = ["<the program as the command names it>"]` in `[permissions]` of `plugin.toml`.
- Rule: a program of the project runs only while the project is trusted.
- Throws `ApiError` when it fails.
- Errors: `permissions.not-granted`, `processes.cannot-start`, `processes.too-many`, `terminals.no-provider`, `terminals.untrusted`.

### `terminals.wait`

```ts
wait(run: number): Promise<number | undefined>;
```

Completes when the program of the run has ended: its exit code, none when it was killed. Answers at once for a run that has ended. A call that is dropped changes nothing.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

### `terminals.stop`

```ts
stop(run: number): void;
```

Ends the program of the run, as `processes.kill` does; the tab stays. Returns at once.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
export interface EnvironmentVariable {
  name: string;
  /** Absent removes the variable, such as a `GIT_DIR` that the application was started with. */
  value?: string;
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

What the text names: `contribution.only-one`, `terminals.no-provider`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `terminals` and does something a person sees: every file of its folder, [`examples/terminals`](../examples/terminals/). A plugin is a folder named by its id, here `author.tests`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Runs a program in a tab of the terminal: "Tests: Run" runs `npm test` in a tab "Tests", where the person watches and
# answers it. The program is one that a person allows (`processes`), and a project that is not trusted runs none.
id = "author.tests"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
processes = ["npm"]

[[command]]
id = "author.tests.run"
title-key = "commands.run"

[[notification]]
id = "author.tests.started"
severity = "information"
text-key = "notifications.started"
```

### `src/main.ts`

```ts
// `terminals.run` opens the tab and gives the number of the run; `wait` gives its exit code, `stop` ends it.
import { notifications, terminals, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.tests.run") {
        await terminals.run("Tests", { program: "npm", arguments: ["test"], environment: [] });
        notifications.show("author.tests.started", []);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Tests"

[commands]
run = "Tests: Run"

[notifications]
started = "The tests run in the terminal"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

