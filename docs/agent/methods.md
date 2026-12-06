# Methods of the control API 0.2.0

Generated from the table of methods of WebCyclone; do not edit.

Each method is a request of JSON-RPC 2.0 on the socket of WebCyclone, a tool of MCP with the same name (`webcyclone ctl mcp`) and a command, `webcyclone ctl <method>`. The parameters are an object by name, the answer is an object. Only the methods that answer in this version are here.

## Connecting

A running WebCyclone listens on `<data directory>/control/<pid>.sock`, which only the user who runs it can reach; the data directory is `~/Library/Application Support/webcyclone-data` on macOS, or `$WEBCYCLONE_CONFIG_DIR` when it is set. `webcyclone ctl` and its bridge of MCP find the process themselves: `--pid` or `--project` choose one when several run. The API is on unless the person set `app.control-api` to `false`.

On the socket every message is one line of JSON: a request `{"jsonrpc": "2.0", "id": 1, "method": "app.info", "params": {}}` and its answer, in any order while several requests are in flight; batches are not taken. `{"jsonrpc": "2.0", "method": "rpc.cancel", "params": {"id": 1}}` cancels a request, which is then answered once with `control.cancelled`; closing the connection cancels its requests. A request that timed out, was cancelled or lost its connection before it started is never done. A line may be 1 MiB long, a connection may have 8 requests in flight and a process 16 connections; a message must end within 10 s and its answer be read within 10 s.

Who calls goes in the parameters: `"_meta": {"agent": "<your name>"}`, one printable line of at most 64 characters that the person sees with the changes you make. `webcyclone ctl` takes it from `--agent` or `$WEBCYCLONE_AGENT`, the bridge of MCP from `--agent`, then the name its client gives, then `$WEBCYCLONE_AGENT`. Without it the agent is named after the way it came: `socket`, `ctl` or `mcp`.

## Versions

`app.info` gives `api_version`. A new method, a new optional parameter, a new field of an answer or a new value an answer may have raise the minor number: read answers so that a field you do not know does not matter. Anything an agent written for an older version breaks on raises the major number or gives the method a new name. A code of an error never changes its meaning and is never given to another error.

## Errors

An error is an error of JSON-RPC: `error.code` is its class — -32700 and -32600 the message is not JSON-RPC, -32601 the method is unknown, -32602 the parameters do not fit, -32000 the method refused or failed, -32800 it was cancelled; `error.message` is `<code>: <message>`; `error.data` is the error itself: `code`, `place`, `message`, `expected`, `fix`. Act on `code` and `fix`. In MCP the tool answers with `isError` and the same text.

Every method may answer `control.invalid-params`, `control.answer-too-large`, `call.timeout`, `control.cancelled`, `app.quitting`, `control.internal`. A method that acts is refused with `control.safe-mode` while WebCyclone runs with `--safe-mode`. A method of a project may answer `project.not-open`, `project.ambiguous`, `project.closed`. A method that changes files of the configuration may answer the refusals of its repository: `changes.no-git`, `changes.git-failed`, `changes.git-timeout`, `changes.busy`, `changes.index-locked`, `changes.in-the-middle`, `changes.broken-repository`, `changes.foreign-repository`, `changes.outside`.

## Projects

A method of a project has the parameter `project`: the root of an open project as `app.info` lists it. Without it the only open project is meant.

## Methods

### `app.info`

Which WebCyclone process this is: its id, versions, the safe mode and the open projects.

Call it first. It answers at once, also while the application is busy. `projects` are the roots to pass as `project` to the methods of a project; when exactly one project is open, `project` may be left out. `contract_version` is the `api-version` of a new plugin. In `safe_mode` no third-party plugin runs and every method that acts is refused with `control.safe-mode`.

- Kind: reads the process.
- Scope: of the application.
- Limits: request 4 KiB, answer 256 KiB, 2 s.
- Since: 0.1.0.
- Errors: only the ones of every method.

Example: `webcyclone ctl app.info --json '{}'` answers

```json
{
  "api_version": "0.1.0",
  "contract_version": "0.4.0",
  "pid": 4242,
  "projects": [
    "/Users/me/projects/shop"
  ],
  "safe_mode": false,
  "version": "0.1.0"
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "description": "No parameters.",
  "title": "Nothing",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The process.",
  "properties": {
    "api_version": {
      "description": "The version of the control API: what the reference of the methods is for.",
      "type": "string"
    },
    "contract_version": {
      "description": "The version of the contract of plugins: the `api-version` a new plugin writes in its `plugin.toml`.",
      "type": "string"
    },
    "pid": {
      "description": "The id of the process: what `--pid` of `webcyclone ctl` names.",
      "format": "uint32",
      "minimum": 0,
      "type": "integer"
    },
    "projects": {
      "description": "The roots of the open projects, absolute: what the parameter `project` of a method of a project and\n`--project` of `ctl` name.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "safe_mode": {
      "description": "Started with `--safe-mode`: no third-party plugin runs, and only the methods that read answer.",
      "type": "boolean"
    },
    "version": {
      "description": "The version of WebCyclone.",
      "type": "string"
    }
  },
  "required": [
    "pid",
    "version",
    "api_version",
    "contract_version",
    "safe_mode",
    "projects"
  ],
  "title": "AppInfoAnswer",
  "type": "object"
}
```

### `commands.list`

The commands of a project with their parameters, their keys and whether an agent may run them.

Every command of the registry: of the core, of the built-in plugins and of the third-party ones. `action` commands are in Find Action and have keys; the others need arguments. `keys` are the bindings that run the command now. A command with `closed` is refused by `commands.execute` with that code: a person runs it in WebCyclone.

- Kind: reads the registry of the project.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 MiB, 2 s.
- Since: 0.1.0.
- Errors: only the ones of every method.

Example: `webcyclone ctl commands.list --json '{"plugin":"acme.hello"}'` answers

```json
{
  "commands": [
    {
      "action": true,
      "available": true,
      "id": "acme.hello.say-hello",
      "keys": [
        {
          "keys": "ctrl-alt-h",
          "layer": "plugin",
          "plugin": "acme.hello"
        }
      ],
      "parameters": [],
      "plugin": "acme.hello",
      "title": "Hello: Say Hello"
    }
  ]
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "plugin": {
      "default": null,
      "description": "Only the commands of this plugin. Without it: every one.",
      "type": [
        "string",
        "null"
      ]
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "title": "CommandsListInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The commands.",
  "properties": {
    "commands": {
      "description": "In the order they were registered.",
      "items": {
        "description": "A command of the registry.",
        "properties": {
          "action": {
            "description": "Find Action shows it and keys run it: it has no required parameter.",
            "type": "boolean"
          },
          "available": {
            "description": "Its condition holds in the window of the project now, as Find Action shows it.",
            "type": "boolean"
          },
          "closed": {
            "description": "The code `commands.execute` refuses it with: `control.person-only`, `commands.confirmation-only`,\n`control.clipboard`, or `dialogs.not-asked` for a window where a person chooses, types or confirms. Absent: an\nagent may run it.",
            "type": [
              "string",
              "null"
            ]
          },
          "condition": {
            "description": "When it is available, as `plugin.toml` writes it; absent: always.",
            "type": [
              "string",
              "null"
            ]
          },
          "id": {
            "description": "What `commands.execute` takes: `acme.hello.say-hello`.",
            "type": "string"
          },
          "keys": {
            "description": "The keys that run it now, the strongest first.",
            "items": {
              "description": "Keys bound to a command.",
              "properties": {
                "context": {
                  "description": "When the binding works, as it was written; absent: everywhere.",
                  "type": [
                    "string",
                    "null"
                  ]
                },
                "keys": {
                  "description": "As `keymap.toml` writes them: `cmd-shift-a`, `cmd-k cmd-s`.",
                  "type": "string"
                },
                "layer": {
                  "description": "Where a binding is declared, the weakest first.",
                  "oneOf": [
                    {
                      "const": "default",
                      "description": "The default keymap of the platform.",
                      "type": "string"
                    },
                    {
                      "const": "plugin",
                      "description": "A contribution of a plugin.",
                      "type": "string"
                    },
                    {
                      "const": "user",
                      "description": "`keymap.toml` of the user: what `keymap.bind` writes.",
                      "type": "string"
                    }
                  ]
                },
                "line": {
                  "description": "For the layer `user`: the line of `keymap.toml`, from one.",
                  "format": "uint32",
                  "minimum": 0,
                  "type": [
                    "integer",
                    "null"
                  ]
                },
                "plugin": {
                  "description": "For the layer `plugin`: which.",
                  "type": [
                    "string",
                    "null"
                  ]
                }
              },
              "required": [
                "keys",
                "layer"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "parameters": {
            "items": {
              "description": "A parameter of a command.",
              "properties": {
                "kind": {
                  "description": "The kind of a value.",
                  "enum": [
                    "boolean",
                    "integer",
                    "number",
                    "text",
                    "texts"
                  ],
                  "type": "string"
                },
                "name": {
                  "type": "string"
                },
                "required": {
                  "type": "boolean"
                }
              },
              "required": [
                "name",
                "kind",
                "required"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "plugin": {
            "description": "The plugin that has it, or the part of the core.",
            "type": "string"
          },
          "title": {
            "description": "In the language of the interface.",
            "type": "string"
          }
        },
        "required": [
          "id",
          "title",
          "plugin",
          "parameters",
          "available",
          "action",
          "keys"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "commands"
  ],
  "title": "CommandsListAnswer",
  "type": "object"
}
```

### `commands.execute`

Runs a command of a project, as Find Action does, and answers when it ends.

The command runs in the window of the project with `arguments`, and the answer comes when it ends: its error is the error of this method. Refused before it runs, with what to do instead: the commands only a person runs (`control.person-only`: permissions, trust, turning plugins on and off, rolling back as the person), the answers of confirmations (`commands.confirmation-only`), the clipboard (`control.clipboard`), and the commands that open a window where a person chooses, types or confirms (`dialogs.not-asked`; closing a tab while a document is not saved too). `commands.list` names them in `closed`. A command of a plugin an agent started shows no dialog, does not move the focus and reaches neither the clipboard nor the secrets; what it runs is the agent's as well. A command that changes the settings or the keymap is a change of the configuration: `change` rolls it back.

- Kind: acts: runs a command; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 64 KiB, answer 4 KiB, 15 s.
- Since: 0.1.0.
- Errors: `commands.unknown`, `commands.unavailable`, `commands.invalid-arguments`, `control.person-only`, `commands.confirmation-only`, `control.clipboard`, `dialogs.not-asked`, `call.too-many` and the refusals of the repository.

Example: `webcyclone ctl commands.execute --json '{"command":"acme.hello.say-hello"}'` answers

```json
{
  "command": "acme.hello.say-hello",
  "milliseconds": 3
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "arguments": {
      "additionalProperties": {
        "anyOf": [
          {
            "type": "boolean"
          },
          {
            "format": "int64",
            "type": "integer"
          },
          {
            "format": "double",
            "type": "number"
          },
          {
            "type": "string"
          },
          {
            "items": {
              "type": "string"
            },
            "type": "array"
          }
        ],
        "description": "The value of a setting or of an argument of a command: a boolean, an integer, a number, a text or a list of\ntexts. A whole number is an integer; where a number is expected, an integer is that number."
      },
      "default": {},
      "description": "Its arguments by the names of its parameters, each of the kind the parameter has.",
      "type": "object"
    },
    "command": {
      "description": "The id of a command from `commands.list`.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "command"
  ],
  "title": "CommandsExecuteInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "How the command ended.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration, when the command changed the settings or the keymap:\nwhat `changes.rollback` takes.",
      "type": [
        "string",
        "null"
      ]
    },
    "command": {
      "type": "string"
    },
    "milliseconds": {
      "description": "From its start to its end.",
      "format": "uint64",
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "command",
    "milliseconds"
  ],
  "title": "CommandsExecuteAnswer",
  "type": "object"
}
```

### `changes.list`

The latest changes of the configuration: who, which method, which files, what rolled them back.

The history of the repository of the configuration: changes of agents, edits found on the disk, rollbacks. Take the `id` of a change of an agent to `changes.rollback`. It reads also while the repository is in the middle of a merge of somebody else.

- Kind: reads the history of the configuration.
- Scope: of the application.
- Limits: request 4 KiB, answer 4 MiB, 30 s.
- Since: 0.1.0.
- Errors: `changes.no-git`, `changes.broken-repository`.

Example: `webcyclone ctl changes.list --json '{"limit":2}'` answers

```json
{
  "changes": [
    {
      "agent": "claude-code",
      "by": "agent",
      "id": "9a41be7",
      "kind": "agent",
      "method": "settings.set",
      "paths": [
        "settings.toml"
      ],
      "subject": "editor.font-size",
      "time": "2026-12-06T10:15:00Z"
    },
    {
      "by": "webcyclone",
      "id": "77c1e05",
      "kind": "found",
      "paths": [
        "keymap.toml"
      ],
      "subject": "edits found",
      "time": "2026-12-06T10:14:58Z"
    }
  ]
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "limit": {
      "default": null,
      "description": "The last changes, at most this many: 20 without it.",
      "format": "uint32",
      "maximum": 1000,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    }
  },
  "title": "ChangesListInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The history of the configuration.",
  "properties": {
    "changes": {
      "description": "The latest first.",
      "items": {
        "description": "A commit of the repository of the configuration.",
        "properties": {
          "agent": {
            "description": "The name of the agent, one line, for the changes of an agent.",
            "type": [
              "string",
              "null"
            ]
          },
          "by": {
            "description": "Who made it.",
            "oneOf": [
              {
                "enum": [
                  "agent",
                  "person"
                ],
                "type": "string"
              },
              {
                "const": "webcyclone",
                "description": "WebCyclone itself: the first snapshot, found edits.",
                "type": "string"
              }
            ]
          },
          "id": {
            "description": "What `changes.rollback` takes: the id of the commit, at least 7 characters.",
            "type": "string"
          },
          "kind": {
            "oneOf": [
              {
                "const": "initial",
                "description": "The configuration as it was when the repository was made.",
                "type": "string"
              },
              {
                "const": "found",
                "description": "Edits found on the disk before an operation: of a person, or an agent's own that it did not commit. No agent\nrolls them back.",
                "type": "string"
              },
              {
                "const": "agent",
                "description": "A change of an agent.",
                "type": "string"
              },
              {
                "const": "rollback",
                "description": "A rollback.",
                "type": "string"
              }
            ]
          },
          "method": {
            "description": "The method that made it: `settings.set`.",
            "type": [
              "string",
              "null"
            ]
          },
          "paths": {
            "description": "The files, relative to the directory of the settings.",
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "rolled_back_by": {
            "description": "The change that rolled this one back.",
            "type": [
              "string",
              "null"
            ]
          },
          "subject": {
            "description": "What changed, in a line: `editor.font-size`, `plugin acme.word-count`, or the message of `changes.commit`.",
            "type": "string"
          },
          "time": {
            "description": "In UTC, RFC 3339: `2026-12-06T10:15:00Z`.",
            "type": "string"
          }
        },
        "required": [
          "id",
          "time",
          "kind",
          "by",
          "subject",
          "paths"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "changes"
  ],
  "title": "ChangesListAnswer",
  "type": "object"
}
```

### `changes.commit`

Commits what you changed with your own tools in the folder of a global plugin or in named files.

Call it after you edit the files of a plugin (or `settings.toml`, `keymap.toml`) yourself, so that the edit is a change you can roll back. Only the scope you name is yours: other edits on the disk are committed before it as found edits. `found` names files of your scope a person saved meanwhile. Nothing of yours to commit is `changes.nothing`. A plugin folder with its own `.git` cannot be committed (`changes.nested-repository`); a file bigger than 32 MiB neither (`changes.too-big`). Commit right after you edit: an edit a person makes to the same file in another program before your commit cannot be told from yours, is committed with it and rolls back with it (an edit saved in WebCyclone is told).

- Kind: acts: commits the edits of the agent; refused in `--safe-mode`.
- Scope: of the application.
- Limits: request 64 KiB, answer 256 KiB, 30 s.
- Since: 0.1.0.
- Errors: `changes.nothing`, `changes.not-configuration`, `changes.nested-repository`, `changes.too-big`, `plugin.not-found`, `control.project-plugin` and the refusals of the repository.

Example: `webcyclone ctl changes.commit --json '{"plugin":"acme.word-count","message":"count words of the selection"}'` answers

```json
{
  "change": "3e8f2a0",
  "found": [],
  "paths": [
    "plugins/acme.word-count/src/main.ts"
  ]
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "message": {
      "description": "What you changed and why, one line of at most 200 characters. WebCyclone adds who made it.",
      "type": "string"
    },
    "paths": {
      "default": null,
      "description": "Files of the configuration, relative to the directory of the settings: `settings.toml`,\n`plugins/acme.word-count/src/main.ts`. Names, not patterns.",
      "items": {
        "type": "string"
      },
      "type": [
        "array",
        "null"
      ]
    },
    "plugin": {
      "default": null,
      "description": "The id of a global plugin: commit what changed in its folder. Name this or `paths`.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "message"
  ],
  "title": "ChangesCommitInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The commit.",
  "properties": {
    "change": {
      "description": "What `changes.rollback` takes.",
      "type": "string"
    },
    "found": {
      "description": "Files of the scope a person saved in WebCyclone since your last change: committed before yours as found\nedits, not as yours. Look at them before you go on.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "paths": {
      "description": "The files in it.",
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "change",
    "paths",
    "found"
  ],
  "title": "ChangesCommitAnswer",
  "type": "object"
}
```

### `changes.rollback`

Rolls back a change of an agent, or every one after a change, without touching what a person did.

Writes the files back as they were before the change, as a new commit; the history is not rewritten, and a rollback rolls back too. Plugins follow: a created one is removed, a frozen one unfrozen, a changed one loaded again. Refused, with nothing written: when the lines of the change were changed later (`changes.rollback-conflict`, with the paths and the later changes), when a file changes while it is written (`changes.changed-meanwhile`), for found edits and the first snapshot (`changes.not-rollable`).

- Kind: acts: rolls back changes of agents; refused in `--safe-mode`.
- Scope: of the application.
- Limits: request 4 KiB, answer 256 KiB, 60 s.
- Since: 0.1.0.
- Errors: `changes.unknown-change`, `changes.not-rollable`, `changes.already-rolled-back`, `changes.nothing-to-roll-back`, `changes.rollback-conflict`, `changes.changed-meanwhile` and the refusals of the repository.

Example: `webcyclone ctl changes.rollback --json '{"change":"9a41be7"}'` answers

```json
{
  "change": "d0c4f19",
  "paths": [
    "settings.toml"
  ],
  "plugins": [],
  "rolled_back": [
    "9a41be7"
  ]
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "change": {
      "default": null,
      "description": "The id of one change of an agent to roll back. Name this, `since` or neither: then the last change of an\nagent that is not rolled back.",
      "type": [
        "string",
        "null"
      ]
    },
    "since": {
      "default": null,
      "description": "Roll back every change of an agent after this one, the latest first.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "title": "ChangesRollbackInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The rollback.",
  "properties": {
    "change": {
      "description": "The commit of the rollback: a rollback is a change too, and rolls back.",
      "type": "string"
    },
    "paths": {
      "description": "The files written.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "plugins": {
      "description": "The plugins loaded again, created ones removed, frozen ones unfrozen.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "rolled_back": {
      "description": "The changes rolled back.",
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "change",
    "rolled_back",
    "paths",
    "plugins"
  ],
  "title": "ChangesRollbackAnswer",
  "type": "object"
}
```

### `recording.start`

Starts recording the calls of a plugin in a project, to replay them as its tests.

The plugin is loaded again, and from its new instance on every call of the plugin in the project is recorded: what its module did when it loaded (`activate`), what it got, what it answered, its calls of the host with their answers, refusals too. Its secrets, the clipboard, what a person types into its windows and the contents of files outside of the project are kept out: placeholders and marks. Run the plugin (for example with `commands.execute`), then `recording.stop`. The person sees a notification while it is being recorded. The file keeps what the plugin read with the permissions a person gave it — texts of files of the project among it — where you read it: a recording gives you nothing the plugin was not given. What the plugin made of a secret by itself (a part of it, another case) is not caught. A plugin already being recorded is `recording.already-on`; a name a recording of the plugin has is `recording.exists`; a plugin of a project is `control.project-plugin`. A change of the code of the plugin ends the recording and keeps it.

- Kind: acts: loads the code of a plugin again; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 KiB, 10 s.
- Since: 0.1.0.
- Errors: `plugin.not-found`, `plugin.built-in`, `plugin.not-now`, `recording.already-on`, `recording.invalid-name`, `recording.exists`, `control.project-plugin`.

Example: `webcyclone ctl recording.start --json '{"plugin":"acme.word-count","name":"count-words"}'` answers

```json
{
  "plugin": "acme.word-count",
  "recording": "count-words"
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "name": {
      "default": null,
      "description": "The name of the recording: lowercase Latin letters, digits and dashes. Without it: one made of the time.",
      "type": [
        "string",
        "null"
      ]
    },
    "plugin": {
      "description": "The id of a third-party plugin of the project.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "plugin"
  ],
  "title": "RecordingStartInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "plugin": {
      "type": "string"
    },
    "recording": {
      "description": "The name of the recording that runs now.",
      "type": "string"
    }
  },
  "required": [
    "plugin",
    "recording"
  ],
  "title": "RecordingStartAnswer",
  "type": "object"
}
```

### `recording.stop`

Stops recording a plugin in a project and keeps the recording as its test.

The recording is kept in `recordings/<name>.json` of the folder of the plugin, written when it ends and never over another one: a file of that name that came meanwhile gives the recording the name `<name>-2`, which the answer says. `plugins.test` replays it. A plugin that is not being recorded is `recording.not-on`.

- Kind: acts: keeps the recording of a plugin in its folder; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 KiB, 30 s.
- Since: 0.1.0.
- Errors: `plugin.not-found`, `recording.not-on`, `recording.unwritable`, `control.project-plugin` and the refusals of the repository.

Example: `webcyclone ctl recording.stop --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "change": "aa01f3c",
  "plugin": "acme.word-count",
  "recording": {
    "bytes": 2310,
    "calls": 4,
    "ended": "2026-12-06T10:20:00Z",
    "name": "count-words"
  }
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "plugin": {
      "description": "The id of a third-party plugin.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "plugin"
  ],
  "title": "RecordingInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The recording that was kept.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration when the recording is kept there.",
      "type": [
        "string",
        "null"
      ]
    },
    "plugin": {
      "type": "string"
    },
    "recording": {
      "description": "A recording.",
      "properties": {
        "bytes": {
          "format": "uint64",
          "minimum": 0,
          "type": "integer"
        },
        "calls": {
          "description": "The calls of the plugin it has.",
          "format": "uint32",
          "minimum": 0,
          "type": "integer"
        },
        "ended": {
          "description": "When it ended, in UTC, RFC 3339; absent while it runs.",
          "type": [
            "string",
            "null"
          ]
        },
        "name": {
          "description": "What `plugins.test` takes.",
          "type": "string"
        }
      },
      "required": [
        "name",
        "calls",
        "bytes"
      ],
      "type": "object"
    }
  },
  "required": [
    "plugin",
    "recording"
  ],
  "title": "RecordingStopAnswer",
  "type": "object"
}
```

### `recording.list`

The recordings of a plugin: its tests for plugins.test.

Every recording kept in `recordings/` of the folder of the plugin, and the one being made in an open project, without `ended`.

- Kind: reads the recordings of a plugin.
- Scope: of the application.
- Limits: request 4 KiB, answer 256 KiB, 10 s.
- Since: 0.1.0.
- Errors: `plugin.not-found`.

Example: `webcyclone ctl recording.list --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "plugin": "acme.word-count",
  "recordings": [
    {
      "bytes": 2310,
      "calls": 4,
      "ended": "2026-12-06T10:20:00Z",
      "name": "count-words"
    }
  ]
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "plugin": {
      "description": "The id of a third-party plugin.",
      "type": "string"
    }
  },
  "required": [
    "plugin"
  ],
  "title": "RecordingInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The recordings of a plugin.",
  "properties": {
    "plugin": {
      "type": "string"
    },
    "recordings": {
      "description": "By name.",
      "items": {
        "description": "A recording.",
        "properties": {
          "bytes": {
            "format": "uint64",
            "minimum": 0,
            "type": "integer"
          },
          "calls": {
            "description": "The calls of the plugin it has.",
            "format": "uint32",
            "minimum": 0,
            "type": "integer"
          },
          "ended": {
            "description": "When it ended, in UTC, RFC 3339; absent while it runs.",
            "type": [
              "string",
              "null"
            ]
          },
          "name": {
            "description": "What `plugins.test` takes.",
            "type": "string"
          }
        },
        "required": [
          "name",
          "calls",
          "bytes"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "plugin",
    "recordings"
  ],
  "title": "RecordingListAnswer",
  "type": "object"
}
```
