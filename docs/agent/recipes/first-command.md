# Recipe: a first plugin with a command

A global plugin with one command that shows a notification and writes a line to its log: create it, write its files, commit them, load it, run its command and see what it did.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. Create the plugin

`plugins.create` writes a working plugin from a template into the folder of the settings and answers where it is. The id is `<author>.<name>`; `name` is what the person sees.

```sh
webcyclone ctl plugins.create --json '{"id": "acme.greeter", "name": "Greeter"}'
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
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.greeter",
  "id": "acme.greeter"
}
```

`change` is the creation: rolling it back removes the plugin. Every open project registers it within a second: the command of the template is there, though none of its code has run yet.

```sh
webcyclone ctl commands.list --json '{"plugin": "acme.greeter"}'
```

```json
{
  "commands": [
    {
      "action": true,
      "available": true,
      "id": "acme.greeter.hello",
      "keys": [],
      "parameters": [],
      "plugin": "acme.greeter",
      "title": "Greeter: Say Hello"
    }
  ]
}
```

## 2. Write its files

Replace three files in `folder` with your own tools. The manifest names the command and the notification; their texts are in `strings/en.toml`; `%{name}` in a text is filled by the code.

```toml plugin.toml
id = "acme.greeter"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.greeter.greet"
title-key = "commands.greet"

[[notification]]
id = "acme.greeter.greeted"
severity = "information"
text-key = "notifications.greeted"
```

```toml strings/en.toml
name = "Greeter"

[commands]
greet = "Greeter: Greet"

[notifications]
greeted = "Hello, %{name}!"
```

The code exports a handler for each kind of contribution that needs one: the command needs `commandHandler`. `console.log` writes the log of the plugin.

```ts src/main.ts
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.greeter.greet") {
        notifications.show("acme.greeter.greeted", [{ name: "name", value: "world" }]);
        console.log("greeted the world");
      }
    },
  },
} satisfies Plugin;
```

## 3. Commit the files

Your own edits become a change of their own when you commit them. Commit before you run: after every edit, before you load the plugin, run its command or test it — edit, commit, run. An edit you have not committed yet stays yours, in a plugin you made: running the plugin leaves it as it is, and a rollback of the plugin takes it along.

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.greeter", "message": "a command that greets"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "found": [],
  "paths": [
    "plugins/acme.greeter/plugin.toml",
    "plugins/acme.greeter/src/main.ts",
    "plugins/acme.greeter/strings/en.toml"
  ]
}
```

## 4. Load it

WebCyclone loads a saved edit by itself within a second; `plugins.reload` does it now and answers the state. `sleeping` is right: its code runs when its command first runs. A mistake would be `failed` with `error` — see [finding a mistake](plugin-error.md).

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.greeter"}'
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
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.greeter",
    "frozen": false,
    "id": "acme.greeter",
    "name": "Greeter",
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

## 5. Run its command and see what it did

`commands.execute` answers when the command has ended. Two answers are not about your code: `plugin.not-now` that names the first frame of the window — no code of a plugin runs before the window of the project has drawn, and `plugins.list` says `waits-for-window` until then — and `plugin.loading` while the first command after a start compiles the engine of plugins. Call again in a moment.

```sh
webcyclone ctl commands.execute --json '{"command": "acme.greeter.greet"}'
```

```json
{
  "command": "acme.greeter.greet",
  "milliseconds": 3
}
```

The person now sees "Hello, world!". `notifications.list` gives what they were shown about the plugin — its text, whether it is still on the screen, its buttons — and what WebCyclone told them about it:

```sh
webcyclone ctl notifications.list --json '{"plugin": "acme.greeter"}'
```

```json
{
  "notifications": [
    {
      "actions": [],
      "by": "plugin",
      "id": "acme.greeter.greeted",
      "plugins": [
        "acme.greeter"
      ],
      "severity": "information",
      "shown": true,
      "text": "Hello, world!",
      "time": "2026-12-06T10:00:00Z"
    }
  ],
  "truncated": 0
}
```

You see the log of the plugin:

```sh
webcyclone ctl plugins.log --json '{"plugin": "acme.greeter"}'
```

```json
{
  "lines": [
    {
      "level": "info",
      "text": "greeted the world"
    }
  ],
  "plugin": "acme.greeter"
}
```

`plugins.list` gives its state and what its calls cost, with every other plugin of the project.

## What next

- The command in Find Action is "Greeter: Greet". To give it keys, see [keys for a command](key-binding.md).
- To keep this behaviour as a test, see [recording a plugin](record-and-test.md); to take it all back, [rolling changes back](roll-back.md).
