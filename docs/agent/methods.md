# Methods of the control API 0.3.0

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

### `plugins.test`

Replays the recordings of a plugin against its current code and gives every difference.

The tests of a plugin are its recordings (`recording.start`, `recording.stop`). Each is replayed in a new instance of the plugin, apart from the one that runs, which is not reloaded: it gets the recorded calls in order — the calls that ran at once begin where they began —, the recording answers its calls of services, with the recorded time and random numbers, and the permissions it had: no real service is called and nothing is written. The code is the one of its folder now: its sources, or its snapshot when it is frozen (`code`). Read a difference by `place`: `recordings/<name>.json:<line>` is the file in the folder of the plugin and the line where the call begins, `calls[<n>]` the call into the plugin with its command, `host[<m>]` the call of a service its code made; `expected` is what the recording has, `found` what the plugin did — an exception has its place in the code in `found.error.source`. Kinds: `other-answer`, `other-arguments`, `extra-call`, `missing-call`, `out-of-order`; `not-comparable` — the plugin got a mark instead of a secret, the clipboard, typed text, a file outside of the project or a long text, and what it made of it is not compared (put a value in place of the mark in the recording to check it); `stopped` — the last one, where the replay stopped and why. One difference does not hide the next. If the new behaviour is right, change the recording where `fix` says, or record again. A recording that is not one — another version, damaged, too large, a link — is refused before anything runs. At most 32 recordings at a time.

- Kind: acts: replays recordings in a new instance; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 64 KiB, answer 4 MiB, 300 s.
- Since: 0.1.0.
- Errors: `plugin.not-found`, `plugin.not-now`, `recording.none`, `recording.not-found`, `recording.invalid-name`, `recording.invalid`, `recording.other-version`, `recording.too-large`, `recording.outside`, `recording.too-many`.

Example: `webcyclone ctl plugins.test --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "code": "draft",
  "passed": false,
  "plugin": "acme.word-count",
  "recordings": [
    {
      "calls": 4,
      "differences": [
        {
          "call": 2,
          "expected": {
            "arguments": [
              {
                "name": "count",
                "value": "120"
              }
            ],
            "notification": "acme.word-count.counted"
          },
          "fix": "if the new arguments are right, write them into calls[2].host[1].args, or record the scenario again; else change the plugin",
          "found": {
            "arguments": [
              {
                "name": "count",
                "value": "119"
              }
            ],
            "notification": "acme.word-count.counted"
          },
          "host": 1,
          "kind": "other-arguments",
          "line": 22,
          "message": "the plugin calls notifications.show with other arguments",
          "place": "recordings/count-words.json:22: calls[2] command-handler.run acme.word-count.count, host[1] notifications.show"
        }
      ],
      "name": "count-words",
      "passed": false,
      "replayed": 4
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
      "description": "The id of a plugin with recordings.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "recordings": {
      "default": null,
      "description": "The names of its recordings to replay, as `recording.list` gives them. Without it: every one.",
      "items": {
        "type": "string"
      },
      "type": [
        "array",
        "null"
      ]
    }
  },
  "required": [
    "plugin"
  ],
  "title": "PluginsTestInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "What the replay of the recordings found.",
  "properties": {
    "code": {
      "description": "What was replayed: `draft` — its sources as its folder has them now; `frozen` — its snapshot, which it runs from.",
      "enum": [
        "draft",
        "frozen"
      ],
      "type": "string"
    },
    "passed": {
      "description": "Every recording replayed without a difference that fails: `not-comparable` does not.",
      "type": "boolean"
    },
    "plugin": {
      "type": "string"
    },
    "recordings": {
      "description": "Each recording, in the order of their names or as asked.",
      "items": {
        "description": "One recording replayed against the current code of the plugin.",
        "properties": {
          "calls": {
            "description": "The calls into the plugin the recording has, `activate` and `reload` too.",
            "format": "uint32",
            "minimum": 0,
            "type": "integer"
          },
          "differences": {
            "description": "Each one, in the order found; at most a few per recording, the one that says where the replay stopped always.",
            "items": {
              "description": "Where the plugin did something other than the recording has.",
              "properties": {
                "call": {
                  "description": "The number of the call into the plugin in `calls` of the recording, from 0.",
                  "format": "uint32",
                  "minimum": 0,
                  "type": "integer"
                },
                "expected": {
                  "description": "What the recording has; absent for a call it does not have. Long texts are cut."
                },
                "fix": {
                  "description": "What to do: change the plugin, or the recording when the new behaviour is right.",
                  "type": "string"
                },
                "found": {
                  "description": "What the plugin did; absent for a call it did not make. An error of the plugin has its place in the code of\nthe plugin in `source`."
                },
                "host": {
                  "description": "The number of the call of a service in `host` of that call, from 0, when the difference is about one.",
                  "format": "uint32",
                  "minimum": 0,
                  "type": [
                    "integer",
                    "null"
                  ]
                },
                "kind": {
                  "description": "The kinds of differences, one list for the replay and for its answer.",
                  "oneOf": [
                    {
                      "const": "other-answer",
                      "description": "The plugin answered a call into it with another value or another error (an error by its code and texts, an\nerror of the engine by its code).",
                      "type": "string"
                    },
                    {
                      "const": "other-arguments",
                      "description": "It called a service where the recording has the call next, with other arguments.",
                      "type": "string"
                    },
                    {
                      "const": "extra-call",
                      "description": "It called a service where the recording has no such call; it got an empty value or `replay.not-recorded`.",
                      "type": "string"
                    },
                    {
                      "const": "missing-call",
                      "description": "It did not make a call of a service the recording has.",
                      "type": "string"
                    },
                    {
                      "const": "out-of-order",
                      "description": "It made a recorded call of a service later than calls the recording has after it.",
                      "type": "string"
                    },
                    {
                      "const": "not-comparable",
                      "description": "A difference in a call where the plugin got a mark instead of a value the recording keeps out — a secret, the\nclipboard, what a person typed, a file outside of the project, a long text: what it made of the mark cannot be\ncompared. It does not fail the test; put a value in place of the mark to check it.",
                      "type": "string"
                    },
                    {
                      "const": "stopped",
                      "description": "The replay stopped here, and the message says why: a call ran into its limit or broke the instance, the plugin\ndid not load, the time ran out, too many differences, a cancellation.",
                      "type": "string"
                    }
                  ]
                },
                "line": {
                  "description": "The line of the file of the recording, from 1.",
                  "format": "uint32",
                  "minimum": 0,
                  "type": [
                    "integer",
                    "null"
                  ]
                },
                "message": {
                  "description": "The difference in a sentence.",
                  "type": "string"
                },
                "place": {
                  "description": "`recordings/<name>.json:<line>: calls[<n>] <handler> [<command>][, host[<m>] <service>]`: the file of the\nrecording in the folder of the plugin and the line where the call begins, the call into the plugin, and the\ncall of a service its code made.",
                  "type": "string"
                }
              },
              "required": [
                "kind",
                "place",
                "call",
                "message",
                "fix"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "name": {
            "type": "string"
          },
          "not_shown": {
            "description": "The differences found that are not in `differences`: past the limit of what an answer shows.",
            "format": "uint32",
            "minimum": 0,
            "type": "integer"
          },
          "passed": {
            "type": "boolean"
          },
          "replayed": {
            "description": "The ones replayed: all of them, unless the replay stopped — then its last difference is `stopped`.",
            "format": "uint32",
            "minimum": 0,
            "type": "integer"
          }
        },
        "required": [
          "name",
          "passed",
          "calls",
          "replayed",
          "differences"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "plugin",
    "passed",
    "code",
    "recordings"
  ],
  "title": "PluginsTestAnswer",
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
