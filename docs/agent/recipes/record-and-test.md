# Recipe: recording a plugin and testing it

The tests of a plugin are recordings of its calls: you record what it does now, and later replay the recording against its changed code to see that it still does the same. A replay runs nothing real — the recording answers every call of a service — so a test changes no file and no setting.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. A plugin to test

A counter that keeps its count in the storage of the plugin and shows it in a notification.

```sh
webcyclone ctl plugins.create --json '{"id": "acme.tally", "name": "Tally"}'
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
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.tally",
  "id": "acme.tally"
}
```

```toml plugin.toml
id = "acme.tally"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.tally.count"
title-key = "commands.count"

[[notification]]
id = "acme.tally.counted"
severity = "information"
text-key = "notifications.counted"
```

```toml strings/en.toml
name = "Tally"

[commands]
count = "Tally: Count"

[notifications]
counted = "Counted %{count}"
```

```ts src/main.ts
import { notifications, storage, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.tally.count") {
        const count = Number(storage.get("global", "count") ?? "0") + 1;
        storage.set("global", "count", String(count));
        notifications.show("acme.tally.counted", [{ name: "count", value: String(count) }]);
      }
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.tally", "message": "a counter"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "found": [],
  "paths": [
    "plugins/acme.tally/plugin.toml",
    "plugins/acme.tally/src/main.ts",
    "plugins/acme.tally/strings/en.toml"
  ]
}
```

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.tally"}'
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
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.tally",
    "frozen": false,
    "id": "acme.tally",
    "name": "Tally",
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

## 2. Record

`recording.start` loads the plugin again and records every call of it in the project from then on, in the order its code ran: what it was given, its calls of services with their answers, what it answered. Secrets and the clipboard — the plugin's own and the ones another plugin got and passed on to it —, what a person types into its windows and files outside of the project (by their real paths: a link in the project that leads out of it counts as outside) are kept out of the recording. A call the plugin never saw — an event that waited past its limit while the plugin was busy — is not in it.

```sh
webcyclone ctl recording.start --json '{"plugin": "acme.tally", "name": "counts-twice"}'
```

```json
{
  "plugin": "acme.tally",
  "recording": "counts-twice"
}
```

Run what the test should cover:

```sh
webcyclone ctl commands.execute --json '{"command": "acme.tally.count"}'
```

```json
{
  "command": "acme.tally.count",
  "milliseconds": 3
}
```

```sh
webcyclone ctl commands.execute --json '{"command": "acme.tally.count"}'
```

```json
{
  "command": "acme.tally.count",
  "milliseconds": 3
}
```

`recording.stop` keeps the recording in `recordings/counts-twice.json` of the folder of the plugin. Its file is your change: it rolls back. A recording that still runs when WebCyclone quits is kept too, as if it were stopped.

```sh
webcyclone ctl recording.stop --json '{"plugin": "acme.tally"}'
```

```json
{
  "change": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
  "plugin": "acme.tally",
  "recording": {
    "bytes": 1426,
    "calls": 3,
    "ended": "2026-12-06T10:00:00Z",
    "name": "counts-twice"
  }
}
```

```sh
webcyclone ctl recording.list --json '{"plugin": "acme.tally"}'
```

```json
{
  "plugin": "acme.tally",
  "recordings": [
    {
      "bytes": 1426,
      "calls": 3,
      "ended": "2026-12-06T10:00:00Z",
      "name": "counts-twice"
    }
  ]
}
```

## 3. Test

`plugins.test` replays every recording of the plugin against its code as it is in its folder now. The plugin that runs is not touched.

```sh
webcyclone ctl plugins.test --json '{"plugin": "acme.tally"}'
```

```json
{
  "code": "draft",
  "passed": true,
  "plugin": "acme.tally",
  "recordings": [
    {
      "calls": 3,
      "differences": [],
      "name": "counts-twice",
      "passed": true,
      "replayed": 3
    }
  ]
}
```

## 4. A change that breaks it

The counter now counts by two:

```ts src/main.ts
import { notifications, storage, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.tally.count") {
        const count = Number(storage.get("global", "count") ?? "0") + 2;
        storage.set("global", "count", String(count));
        notifications.show("acme.tally.counted", [{ name: "count", value: String(count) }]);
      }
    },
  },
} satisfies Plugin;
```

The test replays the edited code — committed or not; commit it before you run or record anything else — and gives each difference: `kind`, `place` (the line of the recording, the call into the plugin `calls[n]` and its call of a service `host[m]`), what the recording `expected`, what the plugin did (`found`) and `fix`.

```sh
webcyclone ctl plugins.test --json '{"plugin": "acme.tally"}'
```

```json
{
  "code": "draft",
  "passed": false,
  "plugin": "acme.tally",
  "recordings": [
    {
      "calls": 3,
      "differences": [
        {
          "call": 1,
          "expected": {
            "key": "count",
            "store": "global",
            "value": "1"
          },
          "fix": "if the new arguments are right, write them into calls[1].host[1].args, or record the scenario again; else change the plugin",
          "found": {
            "key": "count",
            "store": "global",
            "value": "2"
          },
          "host": 1,
          "kind": "other-arguments",
          "line": 23,
          "message": "the plugin calls storage.set with other arguments",
          "place": "recordings/counts-twice.json:23: calls[1] command-handler.run acme.tally.count, host[1] storage.set"
        },
        {
          "call": 1,
          "expected": {
            "arguments": [
              {
                "name": "count",
                "value": "1"
              }
            ],
            "notification": "acme.tally.counted"
          },
          "fix": "if the new arguments are right, write them into calls[1].host[2].args, or record the scenario again; else change the plugin",
          "found": {
            "arguments": [
              {
                "name": "count",
                "value": "2"
              }
            ],
            "notification": "acme.tally.counted"
          },
          "host": 2,
          "kind": "other-arguments",
          "line": 24,
          "message": "the plugin calls notifications.show with other arguments",
          "place": "recordings/counts-twice.json:24: calls[1] command-handler.run acme.tally.count, host[2] notifications.show"
        },
        {
          "call": 2,
          "expected": {
            "key": "count",
            "store": "global",
            "value": "2"
          },
          "fix": "if the new arguments are right, write them into calls[2].host[1].args, or record the scenario again; else change the plugin",
          "found": {
            "key": "count",
            "store": "global",
            "value": "3"
          },
          "host": 1,
          "kind": "other-arguments",
          "line": 33,
          "message": "the plugin calls storage.set with other arguments",
          "place": "recordings/counts-twice.json:33: calls[2] command-handler.run acme.tally.count, host[1] storage.set"
        },
        {
          "call": 2,
          "expected": {
            "arguments": [
              {
                "name": "count",
                "value": "2"
              }
            ],
            "notification": "acme.tally.counted"
          },
          "fix": "if the new arguments are right, write them into calls[2].host[2].args, or record the scenario again; else change the plugin",
          "found": {
            "arguments": [
              {
                "name": "count",
                "value": "3"
              }
            ],
            "notification": "acme.tally.counted"
          },
          "host": 2,
          "kind": "other-arguments",
          "line": 34,
          "message": "the plugin calls notifications.show with other arguments",
          "place": "recordings/counts-twice.json:34: calls[2] command-handler.run acme.tally.count, host[2] notifications.show"
        }
      ],
      "name": "counts-twice",
      "passed": false,
      "replayed": 3
    }
  ]
}
```

If the new behaviour is the right one, take the old recording away — delete its file `recordings/<name>.json` from the folder of the plugin and commit it with `changes.commit` and `plugin`, or change the recording where each `fix` says — and record the new behaviour under a new name: a recording that is no longer right fails every later test and every port to Rust. If not, mend the code. Here the edit was a mistake: write the file back as it was, and the test passes again.

```ts src/main.ts
import { notifications, storage, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.tally.count") {
        const count = Number(storage.get("global", "count") ?? "0") + 1;
        storage.set("global", "count", String(count));
        notifications.show("acme.tally.counted", [{ name: "count", value: String(count) }]);
      }
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl plugins.test --json '{"plugin": "acme.tally"}'
```

```json
{
  "code": "draft",
  "passed": true,
  "plugin": "acme.tally",
  "recordings": [
    {
      "calls": 3,
      "differences": [],
      "name": "counts-twice",
      "passed": true,
      "replayed": 3
    }
  ]
}
```

## The file of a recording

`recordings/<name>.json` is JSON you can read and edit — to check another value, or to take back a difference whose new behaviour is right (the `fix` of the difference says where):

- At the top: `format` (`webcyclone-recording/1`), `api` (the version of the contract), `plugin`, `version` (of the plugin), `name`, `project` (the name of its directory, never a path of this machine), `ended`, `granted` (the permissions the plugin had, which the replay gives it again), `seed` (of its random numbers) and `calls`.
- `calls`: each call into the plugin in order — `call` (`activate` for the top level of its module, `command-handler.run`, …), `args`, `time` (each reading of a clock the code of the call made, `["wall", microseconds]` or `["monotonic", nanoseconds]`, in their order: a replay answers the readings of a call one after another, and past them the clocks go on), `host` (each call of a service its code made, one line each: `fn`, `args`, `answer`) and `answer`.
- Values are written as `webcyclone.d.ts` declares them: an object has its fields in lowerCamelCase and leaves out a field that is absent (`null` for an absent value elsewhere); a union of cases is `{"tag": "<case>", "val": …}`; a name of a case is a string; an answer or a result is `{"ok": …}` or `{"error": {…}}`; bytes (`Uint8Array`), such as the output of a program, are a string when they are UTF-8 text and `{"base64": "…"}` when they are not.
- What is kept out of a recording — a secret, the clipboard, text the person typed, a file outside of the project — is a mark in place of the value: replace the mark with a value to check what the plugin makes of it.

## What a difference can be

| `kind` | Means |
| --- | --- |
| `other-answer` | The plugin answered a call otherwise: another value, another error |
| `other-arguments` | It called the service the recording expects next with other arguments |
| `extra-call` | It called a service the recording does not have there |
| `missing-call` | It did not make a call the recording has |
| `out-of-order` | It made a recorded call later than calls recorded after it |
| `not-comparable` | The plugin got a mark instead of a value kept out of the recording (a secret, typed text, a file outside the project); not a failure — put a value in place of the mark in the recording to check it |
| `stopped` | The last one: where the replay stopped and why |

The time limits of a replay are the real ones: on a busy machine a replay may stop with `call.timeout` that the recording does not have — run it again.
