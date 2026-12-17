# Recipe: settings and keys of the IDE

How to change a setting of WebCyclone and the keys of one of its commands, and take it back. Every such change is written to the files of the user — `settings.toml`, `keymap.toml` — checked first, and is a change that rolls back.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. A setting

`settings.list` gives every setting of the core and of the plugins of the project — `prefix` narrows it — with its kind, its default, the value in force and where that comes from (`origin`: `default`, `user` or `project`). A setting with `closed` only the person changes: `settings.set` refuses it with that code — among them every setting that names a program WebCyclone starts, such as `git.path` or `terminal.shell-path`.

```sh
webcyclone ctl settings.list --json '{"prefix": "editor."}'
```

```json
{
  "file": "/Users/me/Library/Application Support/webcyclone/settings.toml",
  "settings": [
    {
      "choices": [],
      "default": true,
      "description": "Save the documents when the window loses the focus and when their tab is left or closed",
      "key": "editor.autosave",
      "kind": "boolean",
      "origin": "default",
      "plugin": "editor",
      "value": true
    },
    {
      "choices": [],
      "default": true,
      "description": "Show the completion list while a name or a trigger character is typed",
      "key": "editor.complete-while-typing",
      "kind": "boolean",
      "origin": "default",
      "plugin": "editor",
      "value": true
    },
    {
      "choices": [],
      "default": "",
      "description": "The font family of the editor, as Font Book names it, or JetBrains Mono NL, which comes with WebCyclone; empty: JetBrains Mono NL",
      "key": "editor.font-family",
      "kind": "text",
      "origin": "default",
      "plugin": "editor",
      "value": ""
    },
    {
      "choices": [],
      "default": 0.0,
      "description": "The size of the font of the editor in points, from 6 to 72; 0: the standard size, 13",
      "key": "editor.font-size",
      "kind": "number",
      "origin": "default",
      "plugin": "editor",
      "value": 0.0
    },
    {
      "choices": [],
      "default": false,
      "description": "Format the document with Save and Save All",
      "key": "editor.format-on-save",
      "kind": "boolean",
      "origin": "default",
      "plugin": "editor",
      "value": false
    },
    {
      "choices": [],
      "default": true,
      "description": "Show the marks of inheritance before the line numbers: implemented, overridden, implements, overrides",
      "key": "editor.inheritance-marks",
      "kind": "boolean",
      "origin": "default",
      "plugin": "editor",
      "value": true
    },
    {
      "choices": [],
      "default": true,
      "description": "Show who last changed the line of the caret, when and why, after the end of the line",
      "key": "editor.inline-annotations",
      "kind": "boolean",
      "origin": "default",
      "plugin": "editor",
      "value": true
    },
    {
      "choices": [],
      "default": 0.0,
      "description": "The height of a line of the editor in heights of the font, from 0.6 to 3, such as 1.1; 0: the standard height, 1.2",
      "key": "editor.line-spacing",
      "kind": "number",
      "origin": "default",
      "plugin": "editor",
      "value": 0.0
    }
  ]
}
```

`settings.set` writes the value into `settings.toml` of the user and answers the change and the value in force:

```sh
webcyclone ctl settings.set --json '{"key": "editor.format-on-save", "value": true}'
```

```json
{
  "change": "a3775fa5e15bae4a8081f73e1e97cb964e1084d0",
  "key": "editor.format-on-save",
  "origin": "user",
  "value": true
}
```

A value of the project's own settings file wins over the user's, and `settings.set` never writes the file of the project: `origin: project` in the answer says so.

A setting that does not exist, or a value of another kind, is refused before anything is written:

```sh
webcyclone ctl settings.set --json '{"key": "editor.format-on-save", "value": "yes"}'
```

```json
{
  "error": {
    "code": -32000,
    "data": {
      "code": "settings.wrong-kind",
      "expected": "a value of the kind boolean, for example `true`",
      "fix": "pass a value of the right kind",
      "message": "the value is of the kind text",
      "place": "setting editor.format-on-save"
    },
    "message": "settings.wrong-kind: the value is of the kind text"
  }
}
```

`settings.reset` takes the user's value away: the default is in force again.

```sh
webcyclone ctl settings.reset --json '{"key": "editor.format-on-save"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "key": "editor.format-on-save",
  "origin": "default",
  "value": false
}
```

Some settings only the person changes — for example the one that turns the control API off:

```sh
webcyclone ctl settings.set --json '{"key": "app.control-api", "value": false}'
```

```json
{
  "error": {
    "code": -32000,
    "data": {
      "code": "control.person-only",
      "expected": "a setting of settings.list that is not closed to an agent",
      "fix": "ask the person to change it in the window Settings",
      "message": "the setting app.control-api turns the control API on and off: what agents may do at all is the person's to say: only a person changes it",
      "place": "setting app.control-api"
    },
    "message": "control.person-only: the setting app.control-api turns the control API on and off: what agents may do at all is the person's to say: only a person changes it"
  }
}
```

## 2. Keys of a command

`commands.list` gives the commands with their keys; `plugin` narrows it to one plugin (the core is `ui`, `editor`, `navigation`, `app`). The layer of a binding is `default`, `plugin` or `user`.

```sh
webcyclone ctl commands.list --json '{"plugin": "themes"}'
```

```json
{
  "commands": [
    {
      "action": true,
      "available": true,
      "id": "themes.toggle",
      "keys": [
        {
          "keys": "ctrl-`",
          "layer": "plugin",
          "plugin": "themes"
        }
      ],
      "parameters": [],
      "plugin": "themes",
      "title": "Toggle Light and Dark Theme"
    }
  ]
}
```

`keymap.bind` adds a binding to `keymap.toml` of the user, which wins over the others; the command must be an `action`.

```sh
webcyclone ctl keymap.bind --json '{"command": "themes.toggle", "keys": "cmd-alt-shift-t"}'
```

```json
{
  "change": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
  "command": "themes.toggle",
  "keys": [
    {
      "keys": "alt-cmd-shift-t",
      "layer": "user",
      "line": 1
    },
    {
      "keys": "ctrl-`",
      "layer": "plugin",
      "plugin": "themes"
    }
  ],
  "notes": []
}
```

`keymap.unbind` takes keys away; keys of the default keymap or of a plugin are turned off by a line in the keymap of the user:

```sh
webcyclone ctl keymap.unbind --json '{"command": "themes.toggle", "keys": "ctrl-`"}'
```

```json
{
  "change": "25abd781a150c231f73c88a5718ecff58b577498",
  "command": "themes.toggle",
  "keys": [
    {
      "keys": "alt-cmd-shift-t",
      "layer": "user",
      "line": 1
    }
  ],
  "notes": []
}
```

```sh
webcyclone ctl commands.list --json '{"plugin": "themes"}'
```

```json
{
  "commands": [
    {
      "action": true,
      "available": true,
      "id": "themes.toggle",
      "keys": [
        {
          "keys": "alt-cmd-shift-t",
          "layer": "user",
          "line": 1
        }
      ],
      "parameters": [],
      "plugin": "themes",
      "title": "Toggle Light and Dark Theme"
    }
  ]
}
```

## 3. Take it back

Every change above is in the history; `changes.rollback` with `since` takes back every change of an agent after the one named — here the two changes of the keys, after `settings.reset`:

```sh
webcyclone ctl changes.rollback --json '{"since": "20c327b9dea28a63ac16ddb73b9f37b7822dd317"}'
```

```json
{
  "change": "ec21aacac30b18dfde57edef450cd92e8125566e",
  "paths": [
    "keymap.toml"
  ],
  "plugins": [],
  "rolled_back": [
    "25abd781a150c231f73c88a5718ecff58b577498",
    "56a38d3f9e546214cb5b866d6792cfd0b77506e2"
  ]
}
```

The rollback answers when the keys are what the files say again: the command has the keys it had before.

```sh
webcyclone ctl commands.list --json '{"plugin": "themes"}'
```

```json
{
  "commands": [
    {
      "action": true,
      "available": true,
      "id": "themes.toggle",
      "keys": [
        {
          "keys": "ctrl-`",
          "layer": "plugin",
          "plugin": "themes"
        }
      ],
      "parameters": [],
      "plugin": "themes",
      "title": "Toggle Light and Dark Theme"
    }
  ]
}
```

The history has the rollback, a change of its own: `changes.list` names it, and the changes it rolled back say `rolled_back_by` ([rolling changes back](roll-back.md)).

## See also

- What the person alone decides, and the rules for keys of a command closed to an agent: [closed.md](../closed.md).
- Rolling back in general: [rolling changes back](roll-back.md).
