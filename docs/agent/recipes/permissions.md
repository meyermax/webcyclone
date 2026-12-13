# Recipe: a plugin that asks for permissions

What happens when a plugin needs more than its own contributions — here, to read the folders of the project — and what you see and do while only the person can allow it.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. A call without the permission

A command that counts the entries of the root of the project with `project.readDirectory`, which needs `files.read`:

```sh
webcyclone ctl plugins.create --json '{"id": "acme.census", "name": "Census"}'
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
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.census",
  "id": "acme.census"
}
```

It starts without `[permissions]`:

```toml plugin.toml
id = "acme.census"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.census.count"
title-key = "commands.count"
```

```toml strings/en.toml
name = "Census"

[commands]
count = "Census: Count the Entries of the Project"
```

```ts src/main.ts
import { project, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "acme.census.count") {
        const entries = await project.readDirectory("");
        console.log(`entries in the root of the project: ${entries.length}`);
      }
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.census", "message": "count the entries"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "found": [],
  "paths": [
    "plugins/acme.census/plugin.toml",
    "plugins/acme.census/src/main.ts",
    "plugins/acme.census/strings/en.toml"
  ]
}
```

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.census"}'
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
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.census",
    "frozen": false,
    "id": "acme.census",
    "name": "Census",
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

The service throws `permissions.not-granted`; the command ends with it, and so does `commands.execute`. `source` is the place in the code; `fix` names the line `plugin.toml` needs.

```sh
webcyclone ctl commands.execute --json '{"command": "acme.census.count"}'
```

```json
{
  "error": {
    "code": -32000,
    "data": {
      "code": "permissions.not-granted",
      "expected": "the permission files.read:project",
      "fix": "add `files = { read = [\"project\"] }` under `[permissions]` in plugin.toml; a person confirms it in WebCyclone",
      "message": "the plugin acme.census may not read files: it is not allowed any",
      "place": "plugin acme.census, project.read-directory, file "
    },
    "message": "permissions.not-granted: the plugin acme.census may not read files: it is not allowed any"
  }
}
```

## 2. Ask for it

Add the line to `plugin.toml`:

```toml plugin.toml
id = "acme.census"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[command]]
id = "acme.census.count"
title-key = "commands.count"
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.census", "message": "read the files of the project"}'
```

```json
{
  "change": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
  "found": [],
  "paths": [
    "plugins/acme.census/plugin.toml"
  ]
}
```

Editing `plugin.toml` allows nothing. A plugin that already ran keeps running with what was allowed before; `asking` says the person is being asked, and the new line of `permissions` is `granted: false, new: true`. (A plugin that asks before the person ever answered for it does not run at all: `waits-for-permissions`.)

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.census"}'
```

```json
{
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 0,
      "code_microseconds": 640,
      "errors": 0,
      "memory_bytes": 1441792,
      "reloads": 1,
      "total_microseconds": 0,
      "worst_microseconds": 0
    },
    "asking": true,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.census",
    "frozen": false,
    "id": "acme.census",
    "name": "Census",
    "origin": "global",
    "permissions": [
      {
        "dangerous": false,
        "granted": false,
        "new": true,
        "text": "Read the files of the project"
      }
    ],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "running",
    "version": "0.1.0"
  }
}
```

## 3. The person answers

No method allows a permission. Tell the person which plugin asks for what — the `text` of each line of `permissions` is what their question says. They see a notification "Plugins ask for permissions" and answer in a dialog; "Don't Allow" is the default. `notifications.list` shows you that notification on their screen:

```sh
webcyclone ctl notifications.list --json '{"plugin": "acme.census"}'
```

```json
{
  "notifications": [
    {
      "actions": [
        {
          "command": "app.plugin-permissions",
          "title": "Review…"
        }
      ],
      "by": "webcyclone",
      "id": "app.plugins-ask",
      "plugins": [
        "acme.census"
      ],
      "severity": "warning",
      "shown": true,
      "text": "Plugins ask for permissions: Census (acme.census, made by an agent)",
      "time": "2026-12-06T10:00:00Z"
    }
  ],
  "truncated": 0
}
```

<!-- person: allow acme.census -->

After they allowed it:

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.census"}'
```

```json
{
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 0,
      "code_microseconds": 640,
      "errors": 0,
      "memory_bytes": 1441792,
      "reloads": 2,
      "total_microseconds": 0,
      "worst_microseconds": 0
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.census",
    "frozen": false,
    "id": "acme.census",
    "name": "Census",
    "origin": "global",
    "permissions": [
      {
        "dangerous": false,
        "granted": true,
        "new": false,
        "text": "Read the files of the project"
      }
    ],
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
webcyclone ctl commands.execute --json '{"command": "acme.census.count"}'
```

```json
{
  "command": "acme.census.count",
  "milliseconds": 3
}
```

```sh
webcyclone ctl plugins.log --json '{"plugin": "acme.census"}'
```

```json
{
  "lines": [
    {
      "level": "info",
      "text": "entries in the root of the project: 1"
    }
  ],
  "plugin": "acme.census"
}
```

A refusal is remembered: the same request is not asked again. Asking for less needs no answer.

## What a permission covers

| In `[permissions]` | What it allows |
| --- | --- |
| `files = { read = ["project"], write = ["project"] }` | The files of the project; `{ path = "~/notes" }` names another place. Writing includes reading |
| `processes = ["eslint"]` | Running these programs |
| `network = ["registry.npmjs.org"]` | Opening links to these hosts, downloads |
| `clipboard = ["read", "write"]` | The clipboard (never in a command an agent started) |
| `secrets = true` | Its own secrets (never in a command an agent started) |
| `commands = ["git.fetch"]` | Running commands of other plugins |

A program runs only in a project the person trusts, whatever the plugin was allowed: `trusted` of `app.info` names those projects, and in another one `processes.start` throws `processes.untrusted`. Tell the person to trust the project when the task needs a program; only they can.

What no permission gives, and what is closed in a call an agent started: [closed.md](../closed.md).
