# Recipe: finding a mistake in a plugin

Where a mistake in a plugin shows and how to read it: code that does not load, an exception in a command, the lines the plugin logs. Every error names the file of the plugin and the position — line and character from zero — in `source`.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. Code that does not load

A plugin with a missing bracket in its code:

```sh
webcyclone ctl plugins.create --json '{"id": "acme.typo", "name": "Typo"}'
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
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.typo",
  "id": "acme.typo"
}
```

```toml plugin.toml
id = "acme.typo"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.typo.run"
title-key = "commands.run"
```

```toml strings/en.toml
name = "Typo"

[commands]
run = "Typo: Run"
```

```ts src/main.ts
import { type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.typo.run" {
        console.log("ran");
      }
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.typo", "message": "a command with a typo"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "found": [],
  "paths": [
    "plugins/acme.typo/plugin.toml",
    "plugins/acme.typo/src/main.ts",
    "plugins/acme.typo/strings/en.toml"
  ]
}
```

The plugin has not run yet, so `plugins.reload` answers `sleeping`: its code is read when something needs it first. A mistake in the code shows then.

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.typo"}'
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
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.typo",
    "frozen": false,
    "id": "acme.typo",
    "name": "Typo",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "sleeping",
    "version": "0.1.0"
  }
}
```

Its command needs it: the call fails with the error of the code — the code, the message, and `source`, the file and the position to fix.

```sh
webcyclone ctl commands.execute --json '{"command": "acme.typo.run"}'
```

```json
{
  "error": {
    "code": -32000,
    "data": {
      "code": "typescript.syntax",
      "expected": "TypeScript that parses",
      "fix": "correct the TypeScript at this place",
      "message": "Expected `)` but found `{`: `)` expected",
      "place": "plugin acme.typo, file src/main.ts:6:39",
      "source": {
        "path": "src/main.ts",
        "position": {
          "character": 38,
          "line": 5
        }
      }
    },
    "message": "typescript.syntax: Expected `)` but found `{`: `)` expected"
  }
}
```

From now on the plugin is `failed` with that `error`:

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.typo"}'
```

```json
{
  "plugin": {
    "account": {
      "busiest_code_microseconds": 0,
      "calls": 1,
      "code_microseconds": 0,
      "errors": 1,
      "last_error": {
        "code": "typescript.syntax",
        "expected": "TypeScript that parses",
        "fix": "correct the TypeScript at this place",
        "message": "Expected `)` but found `{`: `)` expected",
        "place": "plugin acme.typo, file src/main.ts:6:39",
        "source": {
          "path": "src/main.ts",
          "position": {
            "character": 38,
            "line": 5
          }
        }
      },
      "reloads": 0,
      "total_microseconds": 1200,
      "worst_microseconds": 1200
    },
    "asking": false,
    "draft_differs": false,
    "error": {
      "code": "typescript.syntax",
      "expected": "TypeScript that parses",
      "fix": "correct the TypeScript at this place",
      "message": "Expected `)` but found `{`: `)` expected",
      "place": "plugin acme.typo, file src/main.ts:6:39",
      "source": {
        "path": "src/main.ts",
        "position": {
          "character": 38,
          "line": 5
        }
      }
    },
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.typo",
    "frozen": false,
    "id": "acme.typo",
    "name": "Typo",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "none"
    },
    "problems": [
      {
        "code": "typescript.syntax",
        "expected": "TypeScript that parses",
        "fix": "correct the TypeScript at this place",
        "message": "Expected `)` but found `{`: `)` expected",
        "place": "plugin acme.typo, file src/main.ts:6:39",
        "source": {
          "path": "src/main.ts",
          "position": {
            "character": 38,
            "line": 5
          }
        }
      }
    ],
    "state": "failed",
    "version": "0.1.0"
  }
}
```

Mend the bracket and commit it:

```ts src/main.ts
import { type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.typo.run") {
        console.log("ran");
      }
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.typo", "message": "the bracket"}'
```

```json
{
  "change": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
  "found": [],
  "paths": [
    "plugins/acme.typo/src/main.ts"
  ]
}
```

`plugins.reload` answers when the fixed code is loaded — `running` — or with the error of the new version:

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.typo"}'
```

```json
{
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 1,
      "code_microseconds": 640,
      "errors": 1,
      "last_error": {
        "code": "typescript.syntax",
        "expected": "TypeScript that parses",
        "fix": "correct the TypeScript at this place",
        "message": "Expected `)` but found `{`: `)` expected",
        "place": "plugin acme.typo, file src/main.ts:6:39",
        "source": {
          "path": "src/main.ts",
          "position": {
            "character": 38,
            "line": 5
          }
        }
      },
      "memory_bytes": 1441792,
      "reloads": 0,
      "total_microseconds": 1200,
      "worst_microseconds": 1200
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.typo",
    "frozen": false,
    "id": "acme.typo",
    "name": "Typo",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "running",
    "version": "0.1.0"
  }
}
```

A plugin whose earlier version ran keeps that version answering while a new one fails, and shows the error in `problems` instead.

## 2. An exception in a command

Another plugin: the syntax is right, but the command throws when it runs.

```sh
webcyclone ctl plugins.create --json '{"id": "acme.divider", "name": "Divider"}'
```

```json
{
  "change": "25abd781a150c231f73c88a5718ecff58b577498",
  "files": [
    "plugin.toml",
    "src/main.ts",
    "strings/en.toml",
    "tsconfig.json",
    "webcyclone.d.ts"
  ],
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.divider",
  "id": "acme.divider"
}
```

```toml plugin.toml
id = "acme.divider"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.divider.divide"
title-key = "commands.divide"
```

```toml strings/en.toml
name = "Divider"

[commands]
divide = "Divider: Divide"
```

```ts src/main.ts
import { type Plugin } from "webcyclone:plugin";

function divide(a: number, b: number): number {
  if (b === 0) {
    throw new Error("cannot divide by zero");
  }
  return a / b;
}

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.divider.divide") {
        console.log(`6 / 3 = ${divide(6, 3)}`);
        console.log(`1 / 0 = ${divide(1, 0)}`);
      }
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.divider", "message": "a command that divides"}'
```

```json
{
  "change": "ec21aacac30b18dfde57edef450cd92e8125566e",
  "found": [],
  "paths": [
    "plugins/acme.divider/plugin.toml",
    "plugins/acme.divider/src/main.ts",
    "plugins/acme.divider/strings/en.toml"
  ]
}
```

The error of the command is the error of `commands.execute`: `plugin.exception`, with `source` at the `throw`.

```sh
webcyclone ctl commands.execute --json '{"command": "acme.divider.divide"}'
```

```json
{
  "error": {
    "code": -32000,
    "data": {
      "code": "plugin.exception",
      "expected": "a handler that returns or throws an ApiError",
      "fix": "correct the plugin at the place; the stack is in the log of the plugin",
      "message": "Error: cannot divide by zero",
      "place": "plugin acme.divider, commandHandler.run, src/main.ts:5:15",
      "source": {
        "path": "src/main.ts",
        "position": {
          "character": 14,
          "line": 4
        }
      }
    },
    "message": "plugin.exception: Error: cannot divide by zero"
  }
}
```

The log has what the plugin wrote before it failed, and the stack:

```sh
webcyclone ctl plugins.log --json '{"plugin": "acme.divider"}'
```

```json
{
  "lines": [
    {
      "level": "info",
      "text": "6 / 3 = 2"
    },
    {
      "level": "error",
      "text": "Error: cannot divide by zero\n    at divide (src/main.ts:5:15)\n    at run (src/main.ts:15:32)"
    }
  ],
  "plugin": "acme.divider"
}
```

## 3. Mend it

```ts src/main.ts
import { type Plugin } from "webcyclone:plugin";

function divide(a: number, b: number): number | undefined {
  return b === 0 ? undefined : a / b;
}

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.divider.divide") {
        console.log(`6 / 3 = ${divide(6, 3)}`);
        console.log(`1 / 0 = ${divide(1, 0) ?? "nothing"}`);
      }
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.divider", "message": "no division by zero"}'
```

```json
{
  "change": "c96a828d20bf12de39a6be15c1971b7b73ee1750",
  "found": [],
  "paths": [
    "plugins/acme.divider/src/main.ts"
  ]
}
```

`plugins.reload` of a plugin that runs answers when its new version is loaded — or with the error of the new version. `account` counts its calls, the ones that ended with an error, and the last error.

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.divider"}'
```

```json
{
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 1,
      "code_microseconds": 640,
      "errors": 1,
      "last_error": {
        "code": "plugin.exception",
        "expected": "a handler that returns or throws an ApiError",
        "fix": "correct the plugin at the place; the stack is in the log of the plugin",
        "message": "Error: cannot divide by zero",
        "place": "plugin acme.divider, commandHandler.run, src/main.ts:5:15",
        "source": {
          "path": "src/main.ts",
          "position": {
            "character": 14,
            "line": 4
          }
        }
      },
      "memory_bytes": 1441792,
      "reloads": 1,
      "total_microseconds": 1200,
      "worst_microseconds": 1200
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.divider",
    "frozen": false,
    "id": "acme.divider",
    "name": "Divider",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "running",
    "version": "0.1.0"
  }
}
```

```sh
webcyclone ctl commands.execute --json '{"command": "acme.divider.divide"}'
```

```json
{
  "command": "acme.divider.divide",
  "milliseconds": 3
}
```

A new version of the code starts a new log:

```sh
webcyclone ctl plugins.log --json '{"plugin": "acme.divider"}'
```

```json
{
  "lines": [
    {
      "level": "info",
      "text": "6 / 3 = 2"
    },
    {
      "level": "info",
      "text": "1 / 0 = nothing"
    }
  ],
  "plugin": "acme.divider"
}
```

## Where else to look

- `diagnostics.list` gives what the language providers say about the files **of the project** — the errors of TypeScript in the code of the project, the diagnostics a plugin of yours publishes. The folder of a plugin is not in the project, so the mistakes of a plugin are where this page shows them.
- A promise nobody awaits fails as `plugin.unhandled-rejection`; code past its time limit as `call.timeout`, with the place it was at. Every code: [errors.md](../errors.md).
