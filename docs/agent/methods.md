# Methods of the control API 0.1.0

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
