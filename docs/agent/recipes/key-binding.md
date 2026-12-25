# Recipe: keys for a command

Two ways to give a command keys: the plugin contributes a binding in its `plugin.toml`, or you add one to the keymap of the user with `keymap.bind`. `commands.list` shows the keys of a command and where each comes from.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. A plugin with a binding

```sh
webcyclone ctl plugins.create --json '{"id": "acme.stamp", "name": "Stamp"}'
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
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.stamp",
  "id": "acme.stamp"
}
```

`[[key-binding]]` names a command of the plugin itself and the keys: modifiers and a key joined by `-` (`ctrl`, `alt`, `shift`, `cmd`), a sequence separated by a space. Keys WebCyclone or a built-in plugin already uses on this platform, and keys that type text outside of the plugin's own window, are not registered: the plugin works, and `plugins.list` names the problem.

```toml plugin.toml
id = "acme.stamp"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.stamp.stamp"
title-key = "commands.stamp"

[[key-binding]]
command = "acme.stamp.stamp"
keys = "ctrl-alt-shift-y"
```

```toml strings/en.toml
name = "Stamp"

[commands]
stamp = "Stamp: Stamp"
```

```ts src/main.ts
import { type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.stamp.stamp") {
        console.log("stamped");
      }
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.stamp", "message": "a command with keys"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "found": [],
  "paths": [
    "plugins/acme.stamp/plugin.toml",
    "plugins/acme.stamp/src/main.ts",
    "plugins/acme.stamp/strings/en.toml"
  ]
}
```

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.stamp"}'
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
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.stamp",
    "frozen": false,
    "id": "acme.stamp",
    "name": "Stamp",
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

`keys` of the command says which keys run it and from which layer: `plugin` is the binding of a plugin. `action` says the command may be bound: it takes no parameters it needs.

```sh
webcyclone ctl commands.list --json '{"plugin": "acme.stamp"}'
```

```json
{
  "commands": [
    {
      "action": true,
      "available": true,
      "id": "acme.stamp.stamp",
      "keys": [
        {
          "keys": "ctrl-alt-shift-y",
          "layer": "plugin",
          "plugin": "acme.stamp"
        }
      ],
      "parameters": [],
      "plugin": "acme.stamp",
      "title": "Stamp: Stamp"
    }
  ]
}
```

## 2. Keys in the keymap of the user

`keymap.bind` adds a binding to `keymap.toml` of the user, the layer that wins over the default keymap and the plugins. `notes` would name a conflict or keys the system takes; such a binding is written but may not run. The answer names the change.

```sh
webcyclone ctl keymap.bind --json '{"command": "acme.stamp.stamp", "keys": "cmd-k cmd-y"}'
```

```json
{
  "change": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
  "command": "acme.stamp.stamp",
  "keys": [
    {
      "keys": "cmd-k cmd-y",
      "layer": "user",
      "line": 1
    },
    {
      "keys": "ctrl-alt-shift-y",
      "layer": "plugin",
      "plugin": "acme.stamp"
    }
  ],
  "notes": []
}
```

```sh
webcyclone ctl commands.list --json '{"plugin": "acme.stamp"}'
```

```json
{
  "commands": [
    {
      "action": true,
      "available": true,
      "id": "acme.stamp.stamp",
      "keys": [
        {
          "keys": "cmd-k cmd-y",
          "layer": "user",
          "line": 1
        },
        {
          "keys": "ctrl-alt-shift-y",
          "layer": "plugin",
          "plugin": "acme.stamp"
        }
      ],
      "parameters": [],
      "plugin": "acme.stamp",
      "title": "Stamp: Stamp"
    }
  ]
}
```

`keymap.unbind` takes keys away from a command in the keymap of the user; for the keys of a plugin it writes a line that turns them off. It is a change too:

```sh
webcyclone ctl keymap.unbind --json '{"command": "acme.stamp.stamp", "keys": "ctrl-alt-shift-y"}'
```

```json
{
  "change": "25abd781a150c231f73c88a5718ecff58b577498",
  "command": "acme.stamp.stamp",
  "keys": [
    {
      "keys": "cmd-k cmd-y",
      "layer": "user",
      "line": 1
    }
  ],
  "notes": []
}
```

```sh
webcyclone ctl commands.list --json '{"plugin": "acme.stamp"}'
```

```json
{
  "commands": [
    {
      "action": true,
      "available": true,
      "id": "acme.stamp.stamp",
      "keys": [
        {
          "keys": "cmd-k cmd-y",
          "layer": "user",
          "line": 1
        }
      ],
      "parameters": [],
      "plugin": "acme.stamp",
      "title": "Stamp: Stamp"
    }
  ]
}
```

Keys that are not keys are refused before anything is written:

```sh
webcyclone ctl keymap.bind --json '{"command": "acme.stamp.stamp", "keys": "ctrl-banana"}'
```

```json
{
  "error": {
    "code": -32000,
    "data": {
      "code": "keymap.invalid-keys",
      "expected": "modifiers (`ctrl`, `alt`, `shift`, `fn`, `cmd`) and a key joined with dashes, all lowercase; several keystrokes are separated with spaces; a modifier alone is given twice",
      "fix": "use a single character, `f1` to `f35` or one of: backspace, back, delete, down, end, enter, escape, forward, home, insert, left, menu, pagedown, pageup, right, space, tab, up, click, doubleclick, tripleclick, button4, button5",
      "message": "`banana` is not a key",
      "place": "keymap.bind: keys, column 6"
    },
    "message": "keymap.invalid-keys: `banana` is not a key"
  }
}
```

## See also

- The keys of the commands of WebCyclone: [settings and keys of the IDE](ide-settings.md).
- Keys for a command closed to an agent have stricter rules: [closed.md](../closed.md).
