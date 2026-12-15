# `process`: contribution

A contribution: an array of tables `[[process]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "processes": other programs, such as a linter or a script that a task runs. Open to third-party plugins since 0.4, with two rules: the program of `start` is one that the permission `processes` names, compared as `process-command.program` writes it (`permissions.not-granted`), and the process gets a clean environment: of the application's variables only `PATH`, `HOME`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE` and `TERM`, with `PATH` the one of the shell of the user (see `start`), then the changes of the command. The contribution owns the process, the call names the program.

What a process reads and writes is bytes, `Uint8Array` in TypeScript. The engine of a third-party plugin has no `TextEncoder` and no `TextDecoder`: a plugin turns ASCII into bytes with `Uint8Array.from(text, (c) => c.charCodeAt(0))` and bytes into ASCII with `String.fromCharCode(...bytes)`, and decodes UTF-8 itself.

A process belongs to a contribution. When that is removed and when the application quits, the core closes the input of the process and 50 ms later ends it; a process with a pseudoterminal is ended without the end of its input, which would end a shell that does not pass its hang-up on to its jobs.

A process leads a process group of its own, and the core ends the whole group: what the program started does not outlive it, such as the `ssh` of a `git` that is killed. A program that leaves its group on purpose, such as a daemon, does. The end of a process without a pseudoterminal is `SIGTERM` to its group, so that the program cleans up after itself (`git` removes its `index.lock`), and `SIGKILL` 300 ms later (30 ms when the application quits; 5 s for a process to finish before leaving, also when the application quits, so that it cleans up on a busy machine) or when it has ended. Nobody waits for that time. The end of a process with a pseudoterminal is `SIGHUP` to its program and to the group in the foreground, and 2 s later (30 ms when the application quits), if the program has not left, `SIGKILL` to them and `SIGHUP` to the other groups of its session, whose jobs the program could not end.

## `[[process]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `permissions.not-granted`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `process` and does something a person sees: every file of its folder, [`examples/process`](../examples/process/). A plugin is a folder named by its id, here `author.system`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A process: "System: Name the System" runs `uname -s` and shows what it printed, "System: Darwin" on macOS. The
# program is one that a person allows (`processes`).
id = "author.system"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
processes = ["uname"]

[[process]]
id = "author.system.uname"

[[command]]
id = "author.system.name"
title-key = "commands.name"

[[notification]]
id = "author.system.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// Starts the program as the process of the contribution and reads its output up to its end. The output is bytes:
// this one is ASCII.
import { notifications, processes, type Plugin } from "webcyclone:plugin";

async function output(process: number): Promise<string> {
  let text = "";
  for (;;) {
    const part = await processes.read(process);
    if (part.tag === "exited") {
      return text;
    }
    if (part.tag === "standard") {
      text += String.fromCharCode(...part.val);
    }
  }
}

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.system.name") {
        const process = await processes.start("author.system.uname", {
          program: "uname",
          arguments: ["-s"],
          environment: [],
        });
        const name = (await output(process)).trim();
        notifications.show("author.system.said", [{ name: "name", value: name }]);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "System"

[commands]
name = "System: Name the System"

[notifications]
said = "System: %{name}"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## JSON Schema of an entry of `[[process]]`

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

