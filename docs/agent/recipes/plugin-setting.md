# Recipe: a setting of a plugin

A plugin that contributes a setting and reads it in its command; you change the setting through the control API and see the plugin use the new value.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. Create the plugin and write its files

```sh
webcyclone ctl plugins.create --json '{"id": "acme.welcome", "name": "Welcome"}'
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
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.welcome",
  "id": "acme.welcome"
}
```

A `[[setting]]` has a key that starts with the id of the plugin, a `kind` (`text`, `integer`, `number`, `boolean`, `texts`), a `default` of that kind and a description; `choices` would limit it to a list.

```toml plugin.toml
id = "acme.welcome"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.welcome.say"
title-key = "commands.say"

[[setting]]
key = "acme.welcome.greeting"
kind = "text"
default = "Hello"
description-key = "settings.greeting"
```

```toml strings/en.toml
name = "Welcome"

[commands]
say = "Welcome: Say the Greeting"

[settings]
greeting = "The greeting the command says"
```

`settings.get` gives the value in force as `{ tag, val }`: the tag is the kind. A plugin reads its own settings and the ones of the core, not the ones of other plugins.

```ts src/main.ts
import { settings, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.welcome.say") {
        const greeting = settings.get("acme.welcome.greeting");
        if (greeting.tag === "text") {
          console.log(`${greeting.val}, world`);
        }
      }
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.welcome", "message": "a greeting the person chooses"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "found": [],
  "paths": [
    "plugins/acme.welcome/plugin.toml",
    "plugins/acme.welcome/src/main.ts",
    "plugins/acme.welcome/strings/en.toml"
  ]
}
```

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.welcome"}'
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
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.welcome",
    "frozen": false,
    "id": "acme.welcome",
    "name": "Welcome",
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

## 2. The setting is there

`settings.list` with `prefix` gives the settings whose keys start with it: the kind, the default, the value in force and where it comes from (`origin`).

```sh
webcyclone ctl settings.list --json '{"prefix": "acme.welcome."}'
```

```json
{
  "file": "/Users/me/Library/Application Support/webcyclone/settings.toml",
  "settings": [
    {
      "choices": [],
      "default": "Hello",
      "description": "The greeting the command says",
      "key": "acme.welcome.greeting",
      "kind": "text",
      "origin": "default",
      "plugin": "acme.welcome",
      "value": "Hello"
    }
  ]
}
```

The command says the default:

```sh
webcyclone ctl commands.execute --json '{"command": "acme.welcome.say"}'
```

```json
{
  "command": "acme.welcome.say",
  "milliseconds": 3
}
```

## 3. Change it

`settings.set` writes `settings.toml` of the user — the value must be of the kind of the setting — and answers the change, which rolls back:

```sh
webcyclone ctl settings.set --json '{"key": "acme.welcome.greeting", "value": "Good morning"}'
```

```json
{
  "change": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
  "key": "acme.welcome.greeting",
  "origin": "user",
  "value": "Good morning"
}
```

A plugin reads its setting when it needs it, so the next run of the command uses the new value:

```sh
webcyclone ctl commands.execute --json '{"command": "acme.welcome.say"}'
```

```json
{
  "command": "acme.welcome.say",
  "milliseconds": 3
}
```

```sh
webcyclone ctl plugins.log --json '{"plugin": "acme.welcome"}'
```

```json
{
  "lines": [
    {
      "level": "info",
      "text": "Hello, world"
    },
    {
      "level": "info",
      "text": "Good morning, world"
    }
  ],
  "plugin": "acme.welcome"
}
```

A value of another kind is refused before anything is written:

```sh
webcyclone ctl settings.set --json '{"key": "acme.welcome.greeting", "value": 3}'
```

```json
{
  "error": {
    "code": -32000,
    "data": {
      "code": "settings.wrong-kind",
      "expected": "a value of the kind text, for example `\"abc\"`",
      "fix": "pass a value of the right kind",
      "message": "the value is of the kind integer",
      "place": "setting acme.welcome.greeting"
    },
    "message": "settings.wrong-kind: the value is of the kind integer"
  }
}
```

`settings.reset` takes the user's value away, so that the default is in force again; it is a change too.

```sh
webcyclone ctl settings.reset --json '{"key": "acme.welcome.greeting"}'
```

```json
{
  "change": "25abd781a150c231f73c88a5718ecff58b577498",
  "key": "acme.welcome.greeting",
  "origin": "default",
  "value": "Hello"
}
```

## See also

- The settings of the IDE itself: [settings and keys of the IDE](ide-settings.md).
- A plugin that does more when a setting changes can listen to it: see the extension points in [the overview](../README.md).
