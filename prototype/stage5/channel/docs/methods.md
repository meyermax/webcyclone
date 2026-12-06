# Methods of the control API 0.1.0

Generated from the table of methods. Each method is a request of JSON-RPC 2.0 on the socket, a tool of MCP with the same name, and `webcyclone ctl <method>`.

## `app.info`

Which process this is: its pid, the version of the API, the safe mode, the open projects.

Answers at once, also while the application is busy: the thread of the server keeps what the main thread last told it. `ctl` asks every running process this to pick the one named by `--pid` or `--project`. Kind: reads. Limits: request 4 KiB, answer 256 KiB, 2 s.

Example: `webcyclone ctl app.info --json '{}'`

### Input

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "description": "No parameters.",
  "title": "NoInput",
  "type": "object"
}
```

### Answer

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The process the client is connected to.",
  "properties": {
    "api_version": {
      "description": "The version of the control API.",
      "type": "string"
    },
    "pid": {
      "description": "The process: what `--pid` of `ctl` names.",
      "format": "uint32",
      "minimum": 0,
      "type": "integer"
    },
    "projects": {
      "description": "The roots of the open projects: what `--project` of `ctl` names.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "safe_mode": {
      "description": "Started with `--safe-mode`: only the methods that read answer.",
      "type": "boolean"
    }
  },
  "required": [
    "pid",
    "api_version",
    "safe_mode",
    "projects"
  ],
  "title": "AppInfo",
  "type": "object"
}
```

## `plugins.list`

The third-party plugins with their state, scope and number of calls.

Global plugins always; the plugins of a project when `project` names an open one. In `--safe-mode` the list is empty: no plugin is looked for (PL-19). Kind: reads. Limits: request 4 KiB, answer 1024 KiB, 2 s.

Example: `webcyclone ctl plugins.list --json '{}'`

### Input

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "project": {
      "default": null,
      "description": "The root of an open project: its plugins in `.webcyclone/plugins` too. Without it, the global ones only.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "title": "PluginsListInput",
  "type": "object"
}
```

### Answer

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "plugins": {
      "description": "The plugins in the order of their identifiers.",
      "items": {
        "properties": {
          "calls": {
            "description": "Calls since the start.",
            "format": "uint64",
            "minimum": 0,
            "type": "integer"
          },
          "frozen": {
            "description": "Runs from its snapshot (PL-21).",
            "type": "boolean"
          },
          "id": {
            "description": "The identifier of the plugin: `acme.hello`.",
            "type": "string"
          },
          "project": {
            "description": "The root of the project for a project plugin.",
            "type": [
              "string",
              "null"
            ]
          },
          "scope": {
            "description": "`global` (the folder of the settings) or `project` (`.webcyclone/plugins` of a project).",
            "type": "string"
          },
          "state": {
            "description": "`sleeping`, `active`, `failed`, `disabled` (by a person), `waiting` (for a person to answer about\npermissions).",
            "type": "string"
          },
          "version": {
            "description": "Its version from `plugin.toml`.",
            "type": "string"
          }
        },
        "required": [
          "id",
          "version",
          "state",
          "scope",
          "frozen",
          "calls"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "plugins"
  ],
  "title": "PluginsList",
  "type": "object"
}
```

## `commands.execute`

Runs a command of the registry, as Find Action does.

Refuses the commands only a person runs (permissions, trust, switching plugins on and off), the answers of confirmations and the commands of the clipboard (AG-5). Refused in `--safe-mode`. Kind: acts; refused in `--safe-mode`. Limits: request 4 KiB, answer 4 KiB, 2 s.

Example: `webcyclone ctl commands.execute --json '{"command":"acme.hello.say-hello"}'`

### Input

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "command": {
      "description": "The identifier of a command of the registry: `acme.hello.say-hello`.",
      "type": "string"
    },
    "project": {
      "default": null,
      "description": "The root of the open project to run it in; without it, the project in front.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "command"
  ],
  "title": "ExecuteInput",
  "type": "object"
}
```

### Answer

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "command": {
      "description": "The command that ran.",
      "type": "string"
    },
    "project": {
      "description": "The project it ran in.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "command"
  ],
  "title": "Executed",
  "type": "object"
}
```

## `docs.get`

A page of the documentation for agents, from the binary.

The same pages as the resources of MCP. Without `path`, the index. Kind: reads. Limits: request 4 KiB, answer 4096 KiB, 2 s.

Example: `webcyclone ctl docs.get --json '{"path":"index.md"}'`

### Input

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "path": {
      "default": null,
      "description": "A page of `docs/agent`: `index.md`, `methods.md`. Without it, `index.md`.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "title": "DocsInput",
  "type": "object"
}
```

### Answer

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "path": {
      "description": "The page.",
      "type": "string"
    },
    "text": {
      "description": "Its Markdown.",
      "type": "string"
    }
  },
  "required": [
    "path",
    "text"
  ],
  "title": "Doc",
  "type": "object"
}
```

## `probe.wait`

Probe only: waits without holding a thread, like a long method.

Ends with `project.closed` when its project closes, with `app.quitting` when the application quits, with the error -32800 when the client cancels it. Kind: reads. Limits: request 4 KiB, answer 4 KiB, 61 s.

Example: `webcyclone ctl probe.wait --json '{"ms":1}'`

### Input

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "ms": {
      "description": "How long, in milliseconds, at most 60000.",
      "format": "uint64",
      "maximum": 60000,
      "minimum": 0,
      "type": "integer"
    },
    "project": {
      "default": null,
      "description": "The root of an open project the wait belongs to: closing it ends the wait.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "ms"
  ],
  "title": "WaitInput",
  "type": "object"
}
```

### Answer

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "waited_ms": {
      "description": "How long it waited.",
      "format": "uint64",
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "waited_ms"
  ],
  "title": "Waited",
  "type": "object"
}
```

## `probe.block-main`

Probe only: holds the main thread, like a busy frame.

What a method on the main thread meets when the application does not answer in time. Kind: reads. Limits: request 4 KiB, answer 4 KiB, 61 s.

Example: `webcyclone ctl probe.block-main --json '{"ms":1}'`

### Input

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "ms": {
      "description": "How long, in milliseconds, at most 60000.",
      "format": "uint64",
      "maximum": 60000,
      "minimum": 0,
      "type": "integer"
    },
    "project": {
      "default": null,
      "description": "The root of an open project the wait belongs to: closing it ends the wait.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "ms"
  ],
  "title": "WaitInput",
  "type": "object"
}
```

### Answer

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "waited_ms": {
      "description": "How long it waited.",
      "format": "uint64",
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "waited_ms"
  ],
  "title": "Waited",
  "type": "object"
}
```

## `probe.close-project`

Probe only: closes a project, as a person does.

The requests that wait for the project end with `project.closed`. Kind: acts; refused in `--safe-mode`. Limits: request 4 KiB, answer 4 KiB, 2 s.

Example: `webcyclone ctl probe.close-project --json '{"project":"/nowhere"}'`

### Input

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "The root of an open project.",
      "type": "string"
    }
  },
  "required": [
    "project"
  ],
  "title": "CloseInput",
  "type": "object"
}
```

### Answer

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "description": "No parameters.",
  "title": "NoInput",
  "type": "object"
}
```

## `probe.executed`

Probe only: what commands.execute ran.

For the tests of other processes. Kind: reads. Limits: request 4 KiB, answer 64 KiB, 2 s.

Example: `webcyclone ctl probe.executed --json '{}'`

### Input

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "description": "No parameters.",
  "title": "NoInput",
  "type": "object"
}
```

### Answer

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "executed": {
      "description": "What `commands.execute` ran, in order.",
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "executed"
  ],
  "title": "ExecutedList",
  "type": "object"
}
```
