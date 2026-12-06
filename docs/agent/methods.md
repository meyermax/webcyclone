# Methods of the control API 0.2.0

Generated from the table of methods of WebCyclone; do not edit.

Each method is a request of JSON-RPC 2.0 on the socket of WebCyclone, a tool of MCP with the same name (`webcyclone ctl mcp`) and a command, `webcyclone ctl <method>`. The parameters are an object by name, the answer is an object. Only the methods that answer in this version are here.

## Versions

`app.info` gives `api_version`. A new method, a new optional parameter, a new field of an answer or a new value an answer may have raise the minor number: read answers so that a field you do not know does not matter. Anything an agent written for an older version breaks on raises the major number or gives the method a new name. A code of an error never changes its meaning and is never given to another error.

## Errors

An error is an error of JSON-RPC: `error.code` is its class — -32700 and -32600 the message is not JSON-RPC, -32601 the method is unknown, -32602 the parameters do not fit, -32000 the method refused or failed, -32800 it was cancelled; `error.message` is `<code>: <message>`; `error.data` is the error itself: `code`, `place`, `message`, `expected`, `fix`. Act on `code` and `fix`. In MCP the tool answers with `isError` and the same text.

Every method may answer `control.invalid-params`, `control.answer-too-large`, `call.timeout`, `control.cancelled`, `app.quitting`, `control.internal`. A method that acts is refused with `control.safe-mode` while WebCyclone runs with `--safe-mode`. A method of a project may answer `project.not-open`, `project.ambiguous`, `project.closed`. A method that changes files of the configuration may answer the refusals of its repository: `changes.no-git`, `changes.git-failed`, `changes.git-timeout`, `changes.busy`, `changes.index-locked`, `changes.in-the-middle`, `changes.broken-repository`, `changes.foreign-repository`, `changes.outside`.

## Projects

A method of a project has the parameter `project`: the root of an open project as `app.info` lists it. Without it the only open project is meant.

## Methods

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
