# Methods of the control API 0.14.0

<!-- Generated from the table of methods of WebCyclone; do not edit. -->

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

Call it first. It answers at once, also while the application is busy. `projects` are the roots to pass as `project` to the methods of a project; when exactly one project is open, `project` may be left out. `trusted` are the projects the person trusts: in one that is not, no plugin runs a program and the plugins of the project are not read — ask the person to trust it when a task needs that; only a person can. `contract_version` is the `api-version` of a new plugin. In `safe_mode` no third-party plugin runs and every method that acts is refused with `control.safe-mode`.

- Kind: reads the process.
- Scope: of the application.
- Limits: request 4 KiB, answer 256 KiB, 2 s.
- Since: 0.1.0.
- Errors: only the ones of every method.

Example: `webcyclone ctl app.info --json '{}'` answers

```json
{
  "api_version": "0.14.0",
  "contract_version": "0.4.3",
  "pid": 4242,
  "projects": [
    "/Users/me/projects/shop"
  ],
  "safe_mode": false,
  "trusted": [
    "/Users/me/projects/shop"
  ],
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
      "maximum": 4294967295,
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
    "trusted": {
      "description": "Of `projects`, the ones the person trusts. In a project that is not trusted no third-party plugin runs a\nprogram (`processes.untrusted`), the plugins of the project are not read (`untrusted-project` in\nplugins.list), and nothing of the project runs. Only a person trusts a project: ask them. Added in 0.6.0.",
      "items": {
        "type": "string"
      },
      "type": "array"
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
    "projects",
    "trusted"
  ],
  "title": "AppInfoAnswer",
  "type": "object"
}
```

### `docs.list`

The pages of the documentation for agents.

The overview, a page for each extension point of plugins with a minimal working plugin, recipes, the list of the error codes, what is closed to an agent and the reference of these methods: each page with its path, its title and a line about it, the overview first, then in the order the pages link each other. Read `README.md` first with `docs.get`. The same pages are the resources of MCP of the bridge.

- Kind: reads the documentation.
- Scope: of the application.
- Limits: request 4 KiB, answer 64 KiB, 2 s.
- Since: 0.1.0.
- Errors: only the ones of every method.

Example: `webcyclone ctl docs.list --json '{}'` answers

```json
{
  "pages": [
    {
      "about": "What an agent can do with a running WebCyclone and how.",
      "path": "README.md",
      "title": "WebCyclone for agents"
    },
    {
      "about": "Each method is a request of JSON-RPC 2.0 on the socket of WebCyclone, a tool of MCP with the same name (`webcyclone ctl mcp`) and a command, `webcyclone ctl <method>`.",
      "path": "methods.md",
      "title": "Methods of the control API 0.14.0"
    }
  ]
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
  "description": "The pages.",
  "properties": {
    "pages": {
      "description": "In the order of reading: the overview first.",
      "items": {
        "description": "A page of the documentation.",
        "properties": {
          "about": {
            "description": "What it is about: the first sentence of the page, on one line.",
            "type": "string"
          },
          "path": {
            "description": "What `docs.get` takes, from the root of the documentation: `README.md`, `recipes/first-command.md`.",
            "type": "string"
          },
          "title": {
            "description": "Its first heading.",
            "type": "string"
          }
        },
        "required": [
          "path",
          "title",
          "about"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "pages"
  ],
  "title": "DocsListAnswer",
  "type": "object"
}
```

### `docs.get`

A page of the documentation for agents.

The same text as the resource of MCP `webcyclone://docs/<path>`: a page, or a file of a plugin a page shows. Paths are from the root of the documentation: a link `../errors.md` of a page in `recipes/` is `errors.md`. A path with `..`, `.`, `\` or a leading `/` is `control.invalid-params`; a path the documentation does not have is `docs.not-found` with the nearest paths. The documentation is part of this build: nothing is read from the disk.

- Kind: reads the documentation.
- Scope: of the application.
- Limits: request 4 KiB, answer 4 MiB, 2 s.
- Since: 0.1.0.
- Errors: `docs.not-found`.

Example: `webcyclone ctl docs.get --json '{"path":"README.md"}'` answers

```json
{
  "path": "README.md",
  "text": "# WebCyclone for agents\n"
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "path": {
      "default": null,
      "description": "A path from `docs.list`, or the file of a plugin a page links, from the root of the documentation. Without\nit: `README.md`, the overview.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "title": "DocsGetInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "A page.",
  "properties": {
    "path": {
      "type": "string"
    },
    "text": {
      "description": "Its text: Markdown for a page.",
      "type": "string"
    }
  },
  "required": [
    "path",
    "text"
  ],
  "title": "DocsGetAnswer",
  "type": "object"
}
```

### `contract.list`

The extension points of the contract of plugins.

The contributions a `plugin.toml` declares, the handlers a plugin implements and the services it calls, for the contract `version`. Take the details of one with `contract.get`; the documentation (`docs.list`) has a page with a working plugin for each.

- Kind: reads the contract of plugins.
- Scope: of the application.
- Limits: request 4 KiB, answer 256 KiB, 2 s.
- Since: 0.1.0.
- Errors: only the ones of every method.

Example: `webcyclone ctl contract.list --json '{}'` answers

```json
{
  "points": [
    {
      "kind": "contribution",
      "name": "command",
      "summary": "A command that Find Action, keys and menus run."
    }
  ],
  "version": "0.4.3"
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
  "description": "The extension points.",
  "properties": {
    "points": {
      "description": "In the order of the reference of the contract.",
      "items": {
        "description": "An extension point in a line.",
        "properties": {
          "kind": {
            "description": "How a plugin uses an extension point.",
            "oneOf": [
              {
                "const": "contribution",
                "description": "A table of `plugin.toml` that declares something: `[[command]]`.",
                "type": "string"
              },
              {
                "const": "handler",
                "description": "An interface the plugin implements: the core calls it.",
                "type": "string"
              },
              {
                "const": "service",
                "description": "An interface the plugin calls.",
                "type": "string"
              }
            ]
          },
          "name": {
            "description": "What `contract.get` takes: `command`, `document-handler`, `documents`.",
            "type": "string"
          },
          "summary": {
            "description": "The first line of its description.",
            "type": "string"
          }
        },
        "required": [
          "name",
          "kind",
          "summary"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "version": {
      "description": "The version of the contract: the `api-version` of `plugin.toml`.",
      "type": "string"
    }
  },
  "required": [
    "version",
    "points"
  ],
  "title": "ContractListAnswer",
  "type": "object"
}
```

### `contract.get`

An extension point: its description, its table of plugin.toml with a schema, its functions.

What the page of the point in the documentation says, as data. For a contribution, `manifest.schema` is the JSON Schema of one entry of its table in `plugin.toml`. For a handler or a service, `functions` have their TypeScript declarations, the permission a third-party plugin needs and the codes of their errors, `types` the declarations of the types they use. `example` is a whole working plugin that uses the point. An unknown name is `contract.unknown-point` with the names that are near it.

- Kind: reads the contract of plugins.
- Scope: of the application.
- Limits: request 4 KiB, answer 1 MiB, 2 s.
- Since: 0.1.0.
- Errors: `contract.unknown-point`.

Example: `webcyclone ctl contract.get --json '{"name":"command"}'` answers

```json
{
  "example": {
    "files": [
      {
        "path": "plugin.toml",
        "text": "id = \"author.hello\"\n"
      }
    ],
    "id": "author.hello"
  },
  "kind": "contribution",
  "manifest": {
    "schema": {
      "required": [
        "id",
        "title-key"
      ],
      "type": "object"
    },
    "table": "command"
  },
  "name": "command",
  "summary": "A command that Find Action, keys and menus run.",
  "text": "A command that Find Action, keys and menus run."
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "name": {
      "description": "A name from `contract.list`.",
      "type": "string"
    }
  },
  "required": [
    "name"
  ],
  "title": "ContractGetInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "An extension point.",
  "properties": {
    "errors": {
      "description": "The codes of the errors that the text and the table name.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "example": {
      "description": "The smallest working plugin that uses the point, every file of its folder.",
      "properties": {
        "files": {
          "description": "In the order of their paths.",
          "items": {
            "description": "A file of a plugin.",
            "properties": {
              "path": {
                "description": "From the folder of the plugin, `/` between the names: `src/main.ts`.",
                "type": "string"
              },
              "text": {
                "type": "string"
              }
            },
            "required": [
              "path",
              "text"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "id": {
          "description": "Its id, which is the name of its folder among the plugins.",
          "type": "string"
        }
      },
      "required": [
        "id",
        "files"
      ],
      "type": "object"
    },
    "functions": {
      "description": "For a handler or a service: its functions.",
      "items": {
        "description": "A function of a handler or of a service.",
        "properties": {
          "declaration": {
            "description": "Its declaration in `webcyclone.d.ts` of the SDK.",
            "type": "string"
          },
          "errors": {
            "description": "The codes of the errors it may end with, besides the ones of every call.",
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "name": {
            "description": "As the TypeScript of a plugin calls it: `openDocuments`.",
            "type": "string"
          },
          "permission": {
            "description": "What `[permissions]` of `plugin.toml` a third-party plugin needs to call it, as TOML; absent when nothing.",
            "type": [
              "string",
              "null"
            ]
          },
          "rule": {
            "description": "What it asks of what the call names beyond a permission: that a contribution or a number is the plugin's own.",
            "type": [
              "string",
              "null"
            ]
          },
          "text": {
            "type": "string"
          },
          "throws": {
            "description": "Whether it throws `ApiError` when it fails: a function of a service that may fail.",
            "type": "boolean"
          }
        },
        "required": [
          "name",
          "text",
          "declaration"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "kind": {
      "description": "How a plugin uses an extension point.",
      "oneOf": [
        {
          "const": "contribution",
          "description": "A table of `plugin.toml` that declares something: `[[command]]`.",
          "type": "string"
        },
        {
          "const": "handler",
          "description": "An interface the plugin implements: the core calls it.",
          "type": "string"
        },
        {
          "const": "service",
          "description": "An interface the plugin calls.",
          "type": "string"
        }
      ]
    },
    "manifest": {
      "description": "For a contribution: its table in `plugin.toml`.",
      "properties": {
        "schema": {
          "description": "The JSON Schema of one entry, with the keys as `plugin.toml` writes them."
        },
        "table": {
          "description": "Its name: `command` is `[[command]]`.",
          "type": "string"
        }
      },
      "required": [
        "table",
        "schema"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "name": {
      "type": "string"
    },
    "script": {
      "description": "What the code of a plugin names: for a handler its key in the default export (`commandHandler`), for a\nservice its object in the module `webcyclone:plugin` (`toolWindows`).",
      "type": [
        "string",
        "null"
      ]
    },
    "summary": {
      "type": "string"
    },
    "text": {
      "description": "Its whole description, from the WIT files. A name in it is the one of the contract: `tool-windows.refresh`\nis `toolWindows.refresh` in TypeScript, the field `title-key` of a record is `titleKey`.",
      "type": "string"
    },
    "types": {
      "description": "The TypeScript declarations of the types that the functions take and give.",
      "items": {
        "description": "A type of the module `webcyclone:plugin`.",
        "properties": {
          "declaration": {
            "description": "As `webcyclone.d.ts` of the SDK declares it, with its documentation.",
            "type": "string"
          },
          "name": {
            "type": "string"
          }
        },
        "required": [
          "name",
          "declaration"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "name",
    "kind",
    "summary",
    "text",
    "example"
  ],
  "title": "Point",
  "type": "object"
}
```

### `documents.list`

The files open in the editor of a project, which are not saved, and the selection.

The documents of the project only: a file outside of its root that is open in its window (the settings, a file of another project) is not named. `active` is the editor that has the focus, or had it last, when it shows a document of the project: its selection and caret in lines and UTF-16 code units from zero, as the contract of plugins counts them (`👋` is 2). The selections of other editors and other carets are not known. `version` grows with every change of a text: the selection and the text of `documents.text` are of one version when their versions are equal. `modified`: the text is not the file on the disk — take it with `documents.text`; a saved file is on the disk. A project of the last run that waits for the person to look at it is put together as when they look at it, without coming to the front; while its documents are opening again the answer is `project.opening`: call again in a moment. Reading changes nothing.

- Kind: reads the open documents.
- Scope: of a project.
- Limits: request 4 KiB, answer 1 MiB, 2 s.
- Since: 0.1.0.
- Errors: `project.opening`.

Example: `webcyclone ctl documents.list --json '{}'` answers

```json
{
  "active": {
    "caret": {
      "character": 9,
      "line": 4
    },
    "path": "src/cart.ts",
    "selection": {
      "end": {
        "character": 9,
        "line": 4
      },
      "start": {
        "character": 2,
        "line": 4
      }
    },
    "version": 17
  },
  "documents": [
    {
      "language": "typescript",
      "modified": true,
      "path": "src/cart.ts",
      "version": 17
    }
  ]
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "description": "No parameters but `project`.",
  "properties": {
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "title": "Nothing",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The open documents of the project.",
  "properties": {
    "active": {
      "description": "The editor that has the focus, or had it last; absent when none was focused or it shows a file outside of\nthe project.",
      "properties": {
        "caret": {
          "additionalProperties": false,
          "description": "The end of the selection that moves.",
          "properties": {
            "character": {
              "description": "UTF-16 code units from the start of the line.",
              "maximum": 4294967295,
              "minimum": 0,
              "type": "integer"
            },
            "line": {
              "maximum": 4294967295,
              "minimum": 0,
              "type": "integer"
            }
          },
          "required": [
            "line",
            "character"
          ],
          "type": "object"
        },
        "path": {
          "type": "string"
        },
        "selection": {
          "additionalProperties": false,
          "description": "Empty when nothing is selected.",
          "properties": {
            "end": {
              "additionalProperties": false,
              "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
              "properties": {
                "character": {
                  "description": "UTF-16 code units from the start of the line.",
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                },
                "line": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                }
              },
              "required": [
                "line",
                "character"
              ],
              "type": "object"
            },
            "start": {
              "additionalProperties": false,
              "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
              "properties": {
                "character": {
                  "description": "UTF-16 code units from the start of the line.",
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                },
                "line": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                }
              },
              "required": [
                "line",
                "character"
              ],
              "type": "object"
            }
          },
          "required": [
            "start",
            "end"
          ],
          "type": "object"
        },
        "version": {
          "description": "The version of the text the positions belong to.",
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        }
      },
      "required": [
        "path",
        "version",
        "selection",
        "caret"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "documents": {
      "description": "By path.",
      "items": {
        "description": "A file of the project open in the editor.",
        "properties": {
          "language": {
            "description": "`typescript`, `json`, …, `plaintext`, or the id of a language of a plugin.",
            "type": "string"
          },
          "modified": {
            "description": "It has changes that are not on the disk, or its file is gone.",
            "type": "boolean"
          },
          "path": {
            "description": "Relative to the root of the project with `/`.",
            "type": "string"
          },
          "version": {
            "description": "Grows with every change of its text.",
            "maximum": 4294967295,
            "minimum": 0,
            "type": "integer"
          }
        },
        "required": [
          "path",
          "language",
          "version",
          "modified"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "documents"
  ],
  "title": "DocumentsListAnswer",
  "type": "object"
}
```

### `documents.text`

The current text of a document open in a project, with the changes that are not saved.

The text as the editor has it, what is not saved too (`modified`), with its `version`. Line breaks are `\n` whatever the file has; the positions of the other answers count lines and UTF-16 code units of this text. Only a document of the project, by its real path: a file outside of its root, or a link of the project that leads out of it, is `project.outside-root`. A path that is not open is `documents.not-open`: read a closed file from the disk. A path with `./` or a doubled `/`, and one in another case where the file system ignores the case, names the same document: the answer names it as `documents.list` does. A text whose answer would be over 16 MiB is `control.answer-too-large` with its size: read a saved file from the disk (the editor opens files of at most 32 MiB). Reading changes nothing: not the focus, not the selection.

- Kind: reads the open documents.
- Scope: of a project.
- Limits: request 4 KiB, answer 16 MiB, 5 s.
- Since: 0.1.0.
- Errors: `documents.not-open`, `project.outside-root`, `project.invalid-path`, `control.answer-too-large`, `project.opening`.

Example: `webcyclone ctl documents.text --json '{"path":"src/cart.ts"}'` answers

```json
{
  "modified": true,
  "path": "src/cart.ts",
  "text": "export const total = 0;\n",
  "version": 17
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "path": {
      "description": "The path of an open document of the project, as `documents.list` gives it.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "path"
  ],
  "title": "DocumentsTextInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The text of an open document, with the changes that are not saved.",
  "properties": {
    "modified": {
      "description": "The text is not the file on the disk.",
      "type": "boolean"
    },
    "path": {
      "description": "Relative to the root of the project with `/`, as `documents.list` gives it.",
      "type": "string"
    },
    "text": {
      "description": "Its line breaks may be other ones than the file has; positions are the same. Without a byte order mark.",
      "type": "string"
    },
    "version": {
      "description": "The version of this text: the one `documents.list` gives while nothing changed.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "path",
    "version",
    "modified",
    "text"
  ],
  "title": "DocumentsTextAnswer",
  "type": "object"
}
```

### `diagnostics.list`

The diagnostics the language providers of a project published: errors, warnings, hints.

What the window Problems and the editor show, by file and provider, the ranges in lines and UTF-16 code units from zero of the version of the document named (`version`; without it, of the file on the disk). A file with nothing to say is not listed. The files of the project only: what a provider published about a file outside of its root, or behind a link of the project that leads out of it, is not given, and such a `path` is `project.outside-root`. `limit` is 1 to 10000; `truncated` says that it, or the size of the answer (16 MiB), cut the list: narrow it with `path` or `severity`. The diagnostics of a plugin under development appear when its provider publishes them for an open document. Language servers start one at a time in WebCyclone, and by themselves only for a project on the screen: the call starts the ones of its project that wait and gives what they say once their start is over, waiting up to 4 s; if it is not over by then, or while the documents of a project of the last run are opening again, the call is `project.opening`: call again in a moment. Reading changes nothing else.

- Kind: reads the diagnostics.
- Scope: of a project.
- Limits: request 4 KiB, answer 16 MiB, 5 s.
- Since: 0.1.0.
- Errors: `project.outside-root`, `project.invalid-path`, `project.opening`.

Example: `webcyclone ctl diagnostics.list --json '{"path":"src/cart.ts","severity":"warning"}'` answers

```json
{
  "files": [
    {
      "diagnostics": [
        {
          "code": "2304",
          "message": "Cannot find name 'totl'.",
          "range": {
            "end": {
              "character": 11,
              "line": 3
            },
            "start": {
              "character": 6,
              "line": 3
            }
          },
          "severity": "error",
          "source": "ts"
        }
      ],
      "path": "src/cart.ts",
      "provider": "lsp-typescript.diagnostics",
      "version": 17
    }
  ],
  "truncated": false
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
      "description": "At most this many diagnostics, the files in the order of their paths: 1000 without it, at most 10000.",
      "maximum": 10000,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    },
    "path": {
      "default": null,
      "description": "Only this file: relative to the root of the project, or absolute. Without it: every file.",
      "type": [
        "string",
        "null"
      ]
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "severity": {
      "anyOf": [
        {
          "description": "How bad a diagnostic is, the worst first.",
          "oneOf": [
            {
              "enum": [
                "error",
                "warning",
                "information"
              ],
              "type": "string"
            },
            {
              "const": "hint",
              "description": "Shown in the editor only.",
              "type": "string"
            }
          ]
        },
        {
          "type": "null"
        }
      ],
      "default": null,
      "description": "The least severe to give: `error` gives errors only. Without it: `hint`, everything."
    }
  },
  "title": "DiagnosticsListInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The diagnostics.",
  "properties": {
    "files": {
      "description": "By path, then by provider.",
      "items": {
        "description": "What one provider published about one file.",
        "properties": {
          "diagnostics": {
            "items": {
              "description": "A diagnostic.",
              "properties": {
                "code": {
                  "description": "`2304`.",
                  "type": [
                    "string",
                    "null"
                  ]
                },
                "message": {
                  "description": "In the language of the provider.",
                  "type": "string"
                },
                "range": {
                  "additionalProperties": false,
                  "description": "From `start` up to and not including `end`.",
                  "properties": {
                    "end": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    },
                    "start": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "start",
                    "end"
                  ],
                  "type": "object"
                },
                "related": {
                  "description": "Other places that explain it.",
                  "items": {
                    "description": "A place that explains a diagnostic.",
                    "properties": {
                      "message": {
                        "type": "string"
                      },
                      "path": {
                        "type": "string"
                      },
                      "range": {
                        "additionalProperties": false,
                        "description": "From `start` up to and not including `end`.",
                        "properties": {
                          "end": {
                            "additionalProperties": false,
                            "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                            "properties": {
                              "character": {
                                "description": "UTF-16 code units from the start of the line.",
                                "maximum": 4294967295,
                                "minimum": 0,
                                "type": "integer"
                              },
                              "line": {
                                "maximum": 4294967295,
                                "minimum": 0,
                                "type": "integer"
                              }
                            },
                            "required": [
                              "line",
                              "character"
                            ],
                            "type": "object"
                          },
                          "start": {
                            "additionalProperties": false,
                            "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                            "properties": {
                              "character": {
                                "description": "UTF-16 code units from the start of the line.",
                                "maximum": 4294967295,
                                "minimum": 0,
                                "type": "integer"
                              },
                              "line": {
                                "maximum": 4294967295,
                                "minimum": 0,
                                "type": "integer"
                              }
                            },
                            "required": [
                              "line",
                              "character"
                            ],
                            "type": "object"
                          }
                        },
                        "required": [
                          "start",
                          "end"
                        ],
                        "type": "object"
                      }
                    },
                    "required": [
                      "path",
                      "range",
                      "message"
                    ],
                    "type": "object"
                  },
                  "type": "array"
                },
                "severity": {
                  "description": "How bad a diagnostic is, the worst first.",
                  "oneOf": [
                    {
                      "enum": [
                        "error",
                        "warning",
                        "information"
                      ],
                      "type": "string"
                    },
                    {
                      "const": "hint",
                      "description": "Shown in the editor only.",
                      "type": "string"
                    }
                  ]
                },
                "source": {
                  "description": "Who found it: `ts`.",
                  "type": [
                    "string",
                    "null"
                  ]
                },
                "tags": {
                  "description": "`unnecessary` (faded), `deprecated` (struck out).",
                  "items": {
                    "enum": [
                      "unnecessary",
                      "deprecated"
                    ],
                    "type": "string"
                  },
                  "type": "array"
                }
              },
              "required": [
                "range",
                "severity",
                "message"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "path": {
            "type": "string"
          },
          "provider": {
            "description": "The id of the language provider that published them.",
            "type": "string"
          },
          "version": {
            "description": "The version of the open document the ranges belong to; absent when they are about the file on the disk.",
            "maximum": 4294967295,
            "minimum": 0,
            "type": [
              "integer",
              "null"
            ]
          }
        },
        "required": [
          "path",
          "provider",
          "diagnostics"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "truncated": {
      "description": "There were more: `limit`, or the size of the answer, cut the list.",
      "type": "boolean"
    }
  },
  "required": [
    "files",
    "truncated"
  ],
  "title": "DiagnosticsListAnswer",
  "type": "object"
}
```

### `code.symbol`

What a name in the code is: its type, its documentation and where it is declared.

Give the file, the line from zero and the `name` as it stands there, or `character` in UTF-16 code units. The file does not have to be open; of an open one the text of the editor is meant, with what is not saved. The answer comes from the language server of the project, so it knows imports, types and shadowed names, which a search in the text does not. `outside` counts the declarations that are not in the project. To find a name without a place, call search.results with the source `lsp.symbols`. `project.opening`: the servers are starting, call again in a moment. Reading changes nothing.

- Kind: reads the code of the project.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 MiB, 60 s.
- Since: 0.12.0.
- Errors: `project.outside-root`, `project.invalid-path`, `project.opening`, `languages.no-provider`, `control.answer-too-large`.

Example: `webcyclone ctl code.symbol --json '{"path":"src/cart.ts","line":4,"name":"total"}'` answers

```json
{
  "declarations": [
    {
      "path": "src/total.ts",
      "range": {
        "end": {
          "character": 21,
          "line": 2
        },
        "start": {
          "character": 16,
          "line": 2
        }
      },
      "text": "export function total(items: Item[]): number {"
    }
  ],
  "documentation": "```ts\nfunction total(items: Item[]): number\n```",
  "outside": 0
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "description": "A name in a file of the project.",
  "properties": {
    "character": {
      "default": null,
      "description": "A place in the name: UTF-16 code units from the start of the line.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    },
    "line": {
      "description": "The line of the name, from zero, in the text of the editor when the file is open there.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "name": {
      "default": null,
      "description": "The name as it stands in the line: its first place there that is a whole word. Or give `character`.",
      "type": [
        "string",
        "null"
      ]
    },
    "path": {
      "description": "Relative to the root of the project with `/`, or absolute. The file does not have to be open.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "path",
    "line"
  ],
  "title": "CodeSymbolInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "What a name is.",
  "properties": {
    "declarations": {
      "description": "Where it is declared.",
      "items": {
        "description": "A place in the code of the project.",
        "properties": {
          "path": {
            "description": "Relative to the root of the project with `/`.",
            "type": "string"
          },
          "range": {
            "additionalProperties": false,
            "description": "From `start` up to and not including `end`.",
            "properties": {
              "end": {
                "additionalProperties": false,
                "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                "properties": {
                  "character": {
                    "description": "UTF-16 code units from the start of the line.",
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "line": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  }
                },
                "required": [
                  "line",
                  "character"
                ],
                "type": "object"
              },
              "start": {
                "additionalProperties": false,
                "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                "properties": {
                  "character": {
                    "description": "UTF-16 code units from the start of the line.",
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "line": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  }
                },
                "required": [
                  "line",
                  "character"
                ],
                "type": "object"
              }
            },
            "required": [
              "start",
              "end"
            ],
            "type": "object"
          },
          "text": {
            "description": "The line where it begins, without the spaces around it; a part of a long one.",
            "type": "string"
          }
        },
        "required": [
          "path",
          "range",
          "text"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "documentation": {
      "description": "Its type and its documentation, Markdown, as the editor shows them under the pointer.",
      "type": [
        "string",
        "null"
      ]
    },
    "outside": {
      "description": "How many of its declarations are outside of the project, such as in the library of the language.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "declarations",
    "outside"
  ],
  "title": "CodeSymbolAnswer",
  "type": "object"
}
```

### `code.usages`

Where a name is used in the whole project, with the line of each place.

As Find Usages of the editor: the uses of this very name, through imports and renames, and not of other things that are called the same. The place is given as in code.symbol. The declaration is among them. The first question about a big project takes as long as its server needs to load it. `truncated` says that `limit` cut the list. Uses outside of the project, and in files with passwords and keys, are not given. Reading changes nothing.

- Kind: reads the code of the project.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 MiB, 60 s.
- Since: 0.12.0.
- Errors: `project.outside-root`, `project.invalid-path`, `project.opening`, `languages.no-provider`, `control.answer-too-large`.

Example: `webcyclone ctl code.usages --json '{"path":"src/total.ts","line":2,"name":"total"}'` answers

```json
{
  "truncated": false,
  "usages": [
    {
      "path": "src/cart.ts",
      "range": {
        "end": {
          "character": 14,
          "line": 4
        },
        "start": {
          "character": 9,
          "line": 4
        }
      },
      "text": "return total(items);"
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
    "character": {
      "default": null,
      "description": "A place in the name: UTF-16 code units from the start of the line.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    },
    "limit": {
      "default": null,
      "description": "At most this many places: 200 without it, at most 2000.",
      "maximum": 2000,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    },
    "line": {
      "description": "The line of the name, from zero, in the text of the editor when the file is open there.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "name": {
      "default": null,
      "description": "The name as it stands in the line: its first place there that is a whole word. Or give `character`.",
      "type": [
        "string",
        "null"
      ]
    },
    "path": {
      "description": "Relative to the root of the project with `/`, or absolute. The file does not have to be open.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "path",
    "line"
  ],
  "title": "CodeUsagesInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "truncated": {
      "description": "There were more: `limit` or the size of the answer cut the list.",
      "type": "boolean"
    },
    "usages": {
      "description": "By path and place, the declaration too.",
      "items": {
        "description": "A place in the code of the project.",
        "properties": {
          "path": {
            "description": "Relative to the root of the project with `/`.",
            "type": "string"
          },
          "range": {
            "additionalProperties": false,
            "description": "From `start` up to and not including `end`.",
            "properties": {
              "end": {
                "additionalProperties": false,
                "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                "properties": {
                  "character": {
                    "description": "UTF-16 code units from the start of the line.",
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "line": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  }
                },
                "required": [
                  "line",
                  "character"
                ],
                "type": "object"
              },
              "start": {
                "additionalProperties": false,
                "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                "properties": {
                  "character": {
                    "description": "UTF-16 code units from the start of the line.",
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "line": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  }
                },
                "required": [
                  "line",
                  "character"
                ],
                "type": "object"
              }
            },
            "required": [
              "start",
              "end"
            ],
            "type": "object"
          },
          "text": {
            "description": "The line where it begins, without the spaces around it; a part of a long one.",
            "type": "string"
          }
        },
        "required": [
          "path",
          "range",
          "text"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "usages",
    "truncated"
  ],
  "title": "CodeUsagesAnswer",
  "type": "object"
}
```

### `code.calls`

Who calls a function, or whom it calls, in the whole project.

One level of the tree of calls: ask about a function of the answer to go on, by its `declaration`. The place is given as in code.symbol. With `direction` `outgoing` the functions that it calls, and `calls` are the places in the file asked about. What is not a function has none. Functions outside of the project are not given. Reading changes nothing.

- Kind: reads the code of the project.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 MiB, 60 s.
- Since: 0.12.0.
- Errors: `project.outside-root`, `project.invalid-path`, `project.opening`, `languages.no-provider`, `control.answer-too-large`.

Example: `webcyclone ctl code.calls --json '{"path":"src/total.ts","line":2,"name":"total","direction":"incoming"}'` answers

```json
{
  "functions": [
    {
      "calls": [
        {
          "end": {
            "character": 14,
            "line": 4
          },
          "start": {
            "character": 9,
            "line": 4
          }
        }
      ],
      "declaration": {
        "path": "src/cart.ts",
        "range": {
          "end": {
            "character": 24,
            "line": 3
          },
          "start": {
            "character": 16,
            "line": 3
          }
        },
        "text": "export function checkout(items: Item[]) {"
      },
      "name": "checkout"
    }
  ],
  "truncated": false
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "character": {
      "default": null,
      "description": "A place in the name: UTF-16 code units from the start of the line.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    },
    "direction": {
      "default": null,
      "description": "`incoming`, who calls the function — so without it —, or `outgoing`, whom it calls.",
      "enum": [
        "incoming",
        "outgoing",
        null
      ],
      "type": [
        "string",
        "null"
      ]
    },
    "limit": {
      "default": null,
      "description": "At most this many functions: 200 without it, at most 2000.",
      "maximum": 2000,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    },
    "line": {
      "description": "The line of the name of the function, from zero, in the text of the editor when the file is open there.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "name": {
      "default": null,
      "description": "The name as it stands in the line: its first place there that is a whole word. Or give `character`.",
      "type": [
        "string",
        "null"
      ]
    },
    "path": {
      "description": "Relative to the root of the project with `/`, or absolute. The file does not have to be open.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "path",
    "line"
  ],
  "title": "CodeCallsInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "functions": {
      "description": "The functions, of the project only.",
      "items": {
        "description": "A function that calls the one that was asked about, or that it calls.",
        "properties": {
          "calls": {
            "description": "Where the calls are: of `incoming` in the file of this function, of `outgoing` in the file asked about.",
            "items": {
              "additionalProperties": false,
              "description": "From `start` up to and not including `end`.",
              "properties": {
                "end": {
                  "additionalProperties": false,
                  "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                  "properties": {
                    "character": {
                      "description": "UTF-16 code units from the start of the line.",
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "line": {
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    }
                  },
                  "required": [
                    "line",
                    "character"
                  ],
                  "type": "object"
                },
                "start": {
                  "additionalProperties": false,
                  "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                  "properties": {
                    "character": {
                      "description": "UTF-16 code units from the start of the line.",
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "line": {
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    }
                  },
                  "required": [
                    "line",
                    "character"
                  ],
                  "type": "object"
                }
              },
              "required": [
                "start",
                "end"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "declaration": {
            "description": "Its name where it is declared.",
            "properties": {
              "path": {
                "description": "Relative to the root of the project with `/`.",
                "type": "string"
              },
              "range": {
                "additionalProperties": false,
                "description": "From `start` up to and not including `end`.",
                "properties": {
                  "end": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  },
                  "start": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  }
                },
                "required": [
                  "start",
                  "end"
                ],
                "type": "object"
              },
              "text": {
                "description": "The line where it begins, without the spaces around it; a part of a long one.",
                "type": "string"
              }
            },
            "required": [
              "path",
              "range",
              "text"
            ],
            "type": "object"
          },
          "detail": {
            "description": "Its class or its module, in the words of the provider.",
            "type": [
              "string",
              "null"
            ]
          },
          "name": {
            "type": "string"
          }
        },
        "required": [
          "name",
          "declaration",
          "calls"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "truncated": {
      "description": "There were more: `limit` or the size of the answer cut the list.",
      "type": "boolean"
    }
  },
  "required": [
    "functions",
    "truncated"
  ],
  "title": "CodeCallsAnswer",
  "type": "object"
}
```

### `code.rename`

Renames something of the code in the whole project, after the person agrees in WebCyclone.

As Rename of the editor: the name and all of its uses, through imports, and nothing else that is called the same. The place is given as in code.symbol. WebCyclone shows the person the files and the changes and waits for the answer up to four minutes, each time: tell the person before you call. Nothing is changed without it: `control.person-refused`, `control.person-silent`. The change is one step of undo for the person, and it is in what your last turn changed. Comments, strings and the name of the file stay. Files that are open in the editor are saved, except the ones in `unsaved`: read those with documents.text. `control.name-taken`: the new name means something else at one of the places. The project has to be trusted. Outside of the project nothing is renamed.

- Kind: acts: changes the files of the project when the person agrees; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 64 KiB, answer 1 MiB, 300 s.
- Since: 0.13.0.
- Errors: `control.person-refused`, `control.person-silent`, `control.changed-meanwhile`, `control.name-taken`, `project.untrusted`, `project.outside-root`, `project.invalid-path`, `project.opening`, `languages.no-provider`.

Example: `webcyclone ctl code.rename --json '{"path":"src/total.ts","line":2,"name":"total","to":"sum"}'` answers

```json
{
  "files": [
    {
      "path": "src/cart.ts",
      "places": 2
    },
    {
      "path": "src/total.ts",
      "places": 1
    }
  ],
  "unsaved": []
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "character": {
      "default": null,
      "description": "A place in the name: UTF-16 code units from the start of the line.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    },
    "line": {
      "description": "The line of the name, from zero, in the text of the editor when the file is open there.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "name": {
      "default": null,
      "description": "The name as it stands in the line: its first place there that is a whole word. Or give `character`.",
      "type": [
        "string",
        "null"
      ]
    },
    "path": {
      "description": "Relative to the root of the project with `/`, or absolute. The file does not have to be open.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "to": {
      "description": "The new name.",
      "type": "string"
    }
  },
  "required": [
    "path",
    "line",
    "to"
  ],
  "title": "CodeRenameInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "files": {
      "description": "By path.",
      "items": {
        "description": "A file that was changed.",
        "properties": {
          "path": {
            "description": "Relative to the root of the project with `/`.",
            "type": "string"
          },
          "places": {
            "description": "How many places of it.",
            "maximum": 4294967295,
            "minimum": 0,
            "type": "integer"
          }
        },
        "required": [
          "path",
          "places"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "unsaved": {
      "description": "The ones of them whose change is in the editor only: the person had something there that is not saved.",
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "files",
    "unsaved"
  ],
  "title": "CodeRenameAnswer",
  "type": "object"
}
```

### `code.format`

Formats files with the formatter of the project, after the person agrees in WebCyclone.

As Reformat Code of the editor: with Prettier or another formatter that the project has, else with the language server. WebCyclone shows the person the names of the files and waits for the answer up to four minutes, each time; the formatter runs after it. Nothing is changed without it: `control.person-refused`, `control.person-silent`. All of the files are one step of undo for the person. Files that are open in the editor are saved, except the ones in `unsaved`. The project has to be trusted.

- Kind: acts: changes the files of the project when the person agrees; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 64 KiB, answer 1 MiB, 300 s.
- Since: 0.13.0.
- Errors: `control.person-refused`, `control.person-silent`, `control.changed-meanwhile`, `control.name-taken`, `project.untrusted`, `project.outside-root`, `project.invalid-path`, `project.opening`, `languages.no-provider`.

Example: `webcyclone ctl code.format --json '{"paths":["src/cart.ts","src/total.ts"]}'` answers

```json
{
  "changed": [
    "src/cart.ts"
  ],
  "failed": [],
  "unsaved": []
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "paths": {
      "description": "Files of the project, relative to its root with `/`, or absolute; 100 at most.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "paths"
  ],
  "title": "CodeFormatInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "changed": {
      "description": "The files that look different now.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "failed": {
      "description": "The files that stay as they were, with the reason. The rest was formatted already.",
      "items": {
        "description": "A file that nobody formatted.",
        "properties": {
          "path": {
            "type": "string"
          },
          "reason": {
            "type": "string"
          }
        },
        "required": [
          "path",
          "reason"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "unsaved": {
      "description": "The ones of them whose change is in the editor only: the person had something there that is not saved.",
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "changed",
    "unsaved",
    "failed"
  ],
  "title": "CodeFormatAnswer",
  "type": "object"
}
```

### `code.check`

Runs the linters of the project over files and gives what is wrong there, after the person agrees.

ESLint of the project looks through the files as they are on the disk; the answer has what the language servers know of them too. WebCyclone shows the person the names of the files and waits for the answer up to four minutes, each time: tell the person before you call. Nothing runs without it: `control.person-refused`, `control.person-silent`. What is known already diagnostics.list says without a question. `failed` names a linter that did not look, such as in a project without ESLint. The project has to be trusted.

- Kind: acts: runs a program of the project when the person agrees; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 64 KiB, answer 4 MiB, 600 s.
- Since: 0.14.0.
- Errors: `control.person-refused`, `control.person-silent`, `control.changed-meanwhile`, `control.name-taken`, `project.untrusted`, `project.outside-root`, `project.invalid-path`, `project.opening`, `languages.no-provider`.

Example: `webcyclone ctl code.check --json '{"paths":["src/cart.ts"]}'` answers

```json
{
  "failed": [],
  "files": [
    {
      "diagnostics": [
        {
          "code": "no-unused-vars",
          "message": "'total' is never used",
          "range": {
            "end": {
              "character": 9,
              "line": 0
            },
            "start": {
              "character": 4,
              "line": 0
            }
          },
          "severity": "warning",
          "source": "eslint"
        }
      ],
      "path": "src/cart.ts",
      "provider": "lsp.eslint"
    }
  ],
  "truncated": false
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "paths": {
      "description": "Files of the project, relative to its root with `/`, or absolute; 100 at most.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "paths"
  ],
  "title": "CodeCheckInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "failed": {
      "description": "The linters that did not look, with the reason.",
      "items": {
        "description": "A linter that did not look at the files.",
        "properties": {
          "by": {
            "description": "The command of the plugin that runs it, such as `lsp.inspect-code`.",
            "type": "string"
          },
          "reason": {
            "type": "string"
          }
        },
        "required": [
          "by",
          "reason"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "files": {
      "description": "By path, then by provider: only files with problems.",
      "items": {
        "description": "What one provider published about one file.",
        "properties": {
          "diagnostics": {
            "items": {
              "description": "A diagnostic.",
              "properties": {
                "code": {
                  "description": "`2304`.",
                  "type": [
                    "string",
                    "null"
                  ]
                },
                "message": {
                  "description": "In the language of the provider.",
                  "type": "string"
                },
                "range": {
                  "additionalProperties": false,
                  "description": "From `start` up to and not including `end`.",
                  "properties": {
                    "end": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    },
                    "start": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "start",
                    "end"
                  ],
                  "type": "object"
                },
                "related": {
                  "description": "Other places that explain it.",
                  "items": {
                    "description": "A place that explains a diagnostic.",
                    "properties": {
                      "message": {
                        "type": "string"
                      },
                      "path": {
                        "type": "string"
                      },
                      "range": {
                        "additionalProperties": false,
                        "description": "From `start` up to and not including `end`.",
                        "properties": {
                          "end": {
                            "additionalProperties": false,
                            "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                            "properties": {
                              "character": {
                                "description": "UTF-16 code units from the start of the line.",
                                "maximum": 4294967295,
                                "minimum": 0,
                                "type": "integer"
                              },
                              "line": {
                                "maximum": 4294967295,
                                "minimum": 0,
                                "type": "integer"
                              }
                            },
                            "required": [
                              "line",
                              "character"
                            ],
                            "type": "object"
                          },
                          "start": {
                            "additionalProperties": false,
                            "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                            "properties": {
                              "character": {
                                "description": "UTF-16 code units from the start of the line.",
                                "maximum": 4294967295,
                                "minimum": 0,
                                "type": "integer"
                              },
                              "line": {
                                "maximum": 4294967295,
                                "minimum": 0,
                                "type": "integer"
                              }
                            },
                            "required": [
                              "line",
                              "character"
                            ],
                            "type": "object"
                          }
                        },
                        "required": [
                          "start",
                          "end"
                        ],
                        "type": "object"
                      }
                    },
                    "required": [
                      "path",
                      "range",
                      "message"
                    ],
                    "type": "object"
                  },
                  "type": "array"
                },
                "severity": {
                  "description": "How bad a diagnostic is, the worst first.",
                  "oneOf": [
                    {
                      "enum": [
                        "error",
                        "warning",
                        "information"
                      ],
                      "type": "string"
                    },
                    {
                      "const": "hint",
                      "description": "Shown in the editor only.",
                      "type": "string"
                    }
                  ]
                },
                "source": {
                  "description": "Who found it: `ts`.",
                  "type": [
                    "string",
                    "null"
                  ]
                },
                "tags": {
                  "description": "`unnecessary` (faded), `deprecated` (struck out).",
                  "items": {
                    "enum": [
                      "unnecessary",
                      "deprecated"
                    ],
                    "type": "string"
                  },
                  "type": "array"
                }
              },
              "required": [
                "range",
                "severity",
                "message"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "path": {
            "type": "string"
          },
          "provider": {
            "description": "The id of the language provider that published them.",
            "type": "string"
          },
          "version": {
            "description": "The version of the open document the ranges belong to; absent when they are about the file on the disk.",
            "maximum": 4294967295,
            "minimum": 0,
            "type": [
              "integer",
              "null"
            ]
          }
        },
        "required": [
          "path",
          "provider",
          "diagnostics"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "truncated": {
      "description": "The size of the answer cut the list.",
      "type": "boolean"
    }
  },
  "required": [
    "files",
    "truncated",
    "failed"
  ],
  "title": "CodeCheckAnswer",
  "type": "object"
}
```

### `plugins.list`

The plugins of a project with their state, what they ask for, the costs of their calls.

What the window Plugins shows: built-in plugins, global plugins (the folder of the settings) and the plugins of the project. A plugin that `failed` has `error` with the place in its files. `waits-for-permissions`, `disabled` and `untrusted-project` wait for a person: the control API cannot grant permissions, turn a plugin on or trust a project, so tell the person what the plugin needs. `waits-for-window`: the window of the project has not drawn its first frame yet, and no code of a third-party plugin runs before it. `account` is per project: calls, errors, time in microseconds, memory; `code_microseconds` is the part of the time its code ran, without the waits for services, `busiest_code_microseconds` the most of it within ten seconds. `port` is its version in Rust: `none`, `suggested` — within some ten seconds its own code ran at least the milliseconds of the setting `plugins.port-threshold` —, `project` — `rust/` is in its folder, its TypeScript runs —, `active`, `stale` and `fell-back` with `reason`. A plugin whose calls are being recorded is in `recording.list` with a recording without `ended`. A project the person does not trust is read as they see it: its plugins are `untrusted-project`. Reading changes nothing.

- Kind: reads the plugins.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 MiB, 2 s.
- Since: 0.1.0.
- Errors: only the ones of every method.

Example: `webcyclone ctl plugins.list --json '{}'` answers

```json
{
  "plugins": [
    {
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
      "error": {
        "code": "typescript.syntax",
        "expected": "TypeScript that parses",
        "fix": "correct the syntax at the place",
        "message": "Expected ';'",
        "place": "plugin acme.word-count, src/main.ts",
        "source": {
          "path": "src/main.ts",
          "position": {
            "character": 4,
            "line": 11
          }
        }
      },
      "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count",
      "frozen": false,
      "id": "acme.word-count",
      "name": "Word Count",
      "origin": "global",
      "permissions": [
        {
          "dangerous": false,
          "granted": true,
          "new": false,
          "text": "Read the files of the project"
        }
      ],
      "port": {
        "state": "none"
      },
      "problems": [],
      "state": "failed",
      "version": "0.1.0"
    }
  ]
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "description": "No parameters but `project`.",
  "properties": {
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "title": "Nothing",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The plugins of a project.",
  "properties": {
    "plugins": {
      "description": "The built-in ones first, then by id.",
      "items": {
        "description": "A plugin as the window Plugins shows it.",
        "properties": {
          "account": {
            "description": "What the calls of the handlers of a plugin cost since it was registered in the project.",
            "properties": {
              "busiest_code_microseconds": {
                "description": "Of a third-party plugin: the most of `code_microseconds` within ten seconds since it was registered in the\nproject — the measure the threshold of a suggested port compares (`port.state` `suggested`).",
                "minimum": 0,
                "type": [
                  "integer",
                  "null"
                ]
              },
              "calls": {
                "minimum": 0,
                "type": "integer"
              },
              "code_microseconds": {
                "description": "Of a third-party plugin: how long its instances ran, every version of its code together — its code, the values\nit passes converted, the services that answer at once —, without the waits for a service or for the\ninstance. What a faster form of the same code could win; `total_microseconds` has the waits too.",
                "minimum": 0,
                "type": [
                  "integer",
                  "null"
                ]
              },
              "errors": {
                "description": "The calls that ended with an error, a panic or a timeout.",
                "minimum": 0,
                "type": "integer"
              },
              "last_error": {
                "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
                "properties": {
                  "code": {
                    "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                    "type": "string"
                  },
                  "expected": {
                    "description": "What was expected instead.",
                    "type": "string"
                  },
                  "fix": {
                    "description": "How to fix it.",
                    "type": "string"
                  },
                  "message": {
                    "description": "What happened.",
                    "type": "string"
                  },
                  "place": {
                    "description": "Where it happened: `method plugins.reload, params.plugin`.",
                    "type": "string"
                  },
                  "source": {
                    "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                    "properties": {
                      "path": {
                        "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                        "type": "string"
                      },
                      "position": {
                        "additionalProperties": false,
                        "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                        "properties": {
                          "character": {
                            "description": "UTF-16 code units from the start of the line.",
                            "maximum": 4294967295,
                            "minimum": 0,
                            "type": "integer"
                          },
                          "line": {
                            "maximum": 4294967295,
                            "minimum": 0,
                            "type": "integer"
                          }
                        },
                        "required": [
                          "line",
                          "character"
                        ],
                        "type": "object"
                      }
                    },
                    "required": [
                      "path",
                      "position"
                    ],
                    "type": [
                      "object",
                      "null"
                    ]
                  }
                },
                "required": [
                  "code",
                  "place",
                  "message",
                  "expected",
                  "fix"
                ],
                "type": [
                  "object",
                  "null"
                ]
              },
              "memory_bytes": {
                "description": "Of the instance of a third-party plugin whose code is loaded.",
                "minimum": 0,
                "type": [
                  "integer",
                  "null"
                ]
              },
              "reloads": {
                "description": "How many times a new version of its code replaced the one that answered.",
                "minimum": 0,
                "type": "integer"
              },
              "total_microseconds": {
                "minimum": 0,
                "type": "integer"
              },
              "worst_microseconds": {
                "minimum": 0,
                "type": "integer"
              }
            },
            "required": [
              "calls",
              "errors",
              "total_microseconds",
              "worst_microseconds",
              "reloads"
            ],
            "type": "object"
          },
          "asking": {
            "description": "A person is being asked about its permissions now.",
            "type": "boolean"
          },
          "draft_differs": {
            "description": "Frozen, and its sources were edited since.",
            "type": "boolean"
          },
          "error": {
            "description": "Why it failed, with the place in its files: for the state `failed`.",
            "properties": {
              "code": {
                "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                "type": "string"
              },
              "expected": {
                "description": "What was expected instead.",
                "type": "string"
              },
              "fix": {
                "description": "How to fix it.",
                "type": "string"
              },
              "message": {
                "description": "What happened.",
                "type": "string"
              },
              "place": {
                "description": "Where it happened: `method plugins.reload, params.plugin`.",
                "type": "string"
              },
              "source": {
                "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                "properties": {
                  "path": {
                    "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                    "type": "string"
                  },
                  "position": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  }
                },
                "required": [
                  "path",
                  "position"
                ],
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "code",
              "place",
              "message",
              "expected",
              "fix"
            ],
            "type": [
              "object",
              "null"
            ]
          },
          "folder": {
            "description": "The folder of a third-party plugin, absolute.",
            "type": [
              "string",
              "null"
            ]
          },
          "frozen": {
            "description": "It runs from its snapshot `frozen/`.",
            "type": "boolean"
          },
          "id": {
            "description": "`<author>.<name>` of a third-party plugin, one word of a built-in one.",
            "type": "string"
          },
          "name": {
            "description": "In the language of the interface; the id while its manifest is not read.",
            "type": "string"
          },
          "origin": {
            "description": "Where a plugin comes from.",
            "oneOf": [
              {
                "const": "built-in",
                "description": "A part of the application.",
                "type": "string"
              },
              {
                "const": "global",
                "description": "The folder of the settings: in every project.",
                "type": "string"
              },
              {
                "const": "project",
                "description": "`.webcyclone/plugins` of the project, while it is trusted.",
                "type": "string"
              }
            ]
          },
          "owner": {
            "description": "A plugin the application made for another one, such as the client of a language server a plugin\ndescribes: the id of that one.",
            "type": [
              "string",
              "null"
            ]
          },
          "permissions": {
            "description": "What a third-party plugin asks for, as the question to the person says it.",
            "items": {
              "description": "One thing a plugin asks to be allowed.",
              "properties": {
                "dangerous": {
                  "description": "It reaches beyond the project or runs any code.",
                  "type": "boolean"
                },
                "granted": {
                  "description": "The person allowed it.",
                  "type": "boolean"
                },
                "new": {
                  "description": "The person has not answered for it yet.",
                  "type": "boolean"
                },
                "text": {
                  "description": "As the question says it: \"Read the files of the project\".",
                  "type": "string"
                }
              },
              "required": [
                "text",
                "granted",
                "new",
                "dangerous"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "port": {
            "description": "What became of its version in Rust: a faster form of the same plugin, built from `rust/src/` of its folder and\nturned on only when it replays every recording of the plugin as its frozen TypeScript did.",
            "properties": {
              "reason": {
                "description": "Why, for `stale` — what changed since it was checked — and for `fell-back` — the error its call ended with,\nwith its place in `rust/src/` in `source` when there is one.",
                "properties": {
                  "code": {
                    "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                    "type": "string"
                  },
                  "expected": {
                    "description": "What was expected instead.",
                    "type": "string"
                  },
                  "fix": {
                    "description": "How to fix it.",
                    "type": "string"
                  },
                  "message": {
                    "description": "What happened.",
                    "type": "string"
                  },
                  "place": {
                    "description": "Where it happened: `method plugins.reload, params.plugin`.",
                    "type": "string"
                  },
                  "source": {
                    "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                    "properties": {
                      "path": {
                        "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                        "type": "string"
                      },
                      "position": {
                        "additionalProperties": false,
                        "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                        "properties": {
                          "character": {
                            "description": "UTF-16 code units from the start of the line.",
                            "maximum": 4294967295,
                            "minimum": 0,
                            "type": "integer"
                          },
                          "line": {
                            "maximum": 4294967295,
                            "minimum": 0,
                            "type": "integer"
                          }
                        },
                        "required": [
                          "line",
                          "character"
                        ],
                        "type": "object"
                      }
                    },
                    "required": [
                      "path",
                      "position"
                    ],
                    "type": [
                      "object",
                      "null"
                    ]
                  }
                },
                "required": [
                  "code",
                  "place",
                  "message",
                  "expected",
                  "fix"
                ],
                "type": [
                  "object",
                  "null"
                ]
              },
              "state": {
                "description": "Where the port of a plugin to Rust is.",
                "oneOf": [
                  {
                    "const": "none",
                    "description": "No port: no `rust/` in its folder. So are a built-in plugin and one whose folder is not read.",
                    "type": "string"
                  },
                  {
                    "const": "suggested",
                    "description": "No port yet, and its own code was busy: within some ten seconds it ran at least the milliseconds of the setting\n`plugins.port-threshold`, without the waits for services. A port would make it faster. Any frozen plugin may be\nported; this marks the ones it would help.",
                    "type": "string"
                  },
                  {
                    "const": "project",
                    "description": "`rust/` is in its folder, and no version in Rust runs: its TypeScript does.",
                    "type": "string"
                  },
                  {
                    "const": "active",
                    "description": "Its version in Rust runs in place of its TypeScript, which waits as the version to go back to.",
                    "type": "string"
                  },
                  {
                    "const": "stale",
                    "description": "Its version in Rust was checked against what the plugin is no more — another snapshot of the TypeScript,\nedited sources, another version of the contract: its TypeScript runs; `reason` says what changed.",
                    "type": "string"
                  },
                  {
                    "const": "fell-back",
                    "description": "Its version in Rust failed in its work and WebCyclone went back to its TypeScript by itself: `reason` is why.\nIt is not turned on again by itself, also after a restart.",
                    "type": "string"
                  }
                ]
              }
            },
            "required": [
              "state"
            ],
            "type": "object"
          },
          "problems": {
            "description": "What is wrong while it works on: a new version that does not load while the one before answers, a\nhandler its contributions need that its code does not have.",
            "items": {
              "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "state": {
            "description": "Where a plugin is in its life.",
            "oneOf": [
              {
                "const": "found",
                "description": "Its folder is found; its manifest is being read.",
                "type": "string"
              },
              {
                "const": "sleeping",
                "description": "Registered; none of its code has run. The first event that needs it wakes it.",
                "type": "string"
              },
              {
                "const": "waits-for-window",
                "description": "Registered, and the window of the project has not drawn its first frame: no code of a third-party plugin\nruns before it, and a call that needs its code is refused with `plugin.not-now` after a few seconds. Call\nagain later; if it stays so, ask the person to show the window of the project.",
                "type": "string"
              },
              {
                "const": "running",
                "description": "Its code is loaded and answers.",
                "type": "string"
              },
              {
                "const": "waits-for-permissions",
                "description": "It asks for permissions and the person has not answered: nothing of it runs. Only a person answers, in\nWebCyclone.",
                "type": "string"
              },
              {
                "const": "failed",
                "description": "It cannot be registered or its code cannot be loaded: see `error`.",
                "type": "string"
              },
              {
                "const": "disabled",
                "description": "A person turned it off. Only a person turns it on.",
                "type": "string"
              },
              {
                "const": "safe-mode",
                "description": "WebCyclone runs with `--safe-mode`.",
                "type": "string"
              },
              {
                "const": "untrusted-project",
                "description": "A plugin of a project that is not trusted.",
                "type": "string"
              }
            ]
          },
          "version": {
            "description": "Absent while its manifest is not read.",
            "type": [
              "string",
              "null"
            ]
          }
        },
        "required": [
          "id",
          "name",
          "origin",
          "state",
          "frozen",
          "draft_differs",
          "problems",
          "permissions",
          "asking",
          "account",
          "port"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "plugins"
  ],
  "title": "PluginsListAnswer",
  "type": "object"
}
```

### `plugins.log`

The last lines a plugin wrote with console, and the exceptions it did not catch.

What the window Plugins shows of its console: the lines the instance of the plugin in the project wrote with `console` and the exceptions it did not catch, the oldest first, the last `count` (1 to 1000). The instance keeps the last 1000 lines and 1 MiB of their text; it starts anew when the plugin is loaded again. Empty while the plugin's code is not loaded, and for a built-in plugin. The lines are the plugin's own: the control API adds nothing to them. Reading changes nothing.

- Kind: reads the plugins.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 MiB, 2 s.
- Since: 0.1.0.
- Errors: `plugin.not-found`, `control.answer-too-large`.

Example: `webcyclone ctl plugins.log --json '{"plugin":"acme.word-count","count":2}'` answers

```json
{
  "lines": [
    {
      "level": "info",
      "text": "counted 120 words"
    },
    {
      "level": "error",
      "text": "Uncaught TypeError: x is undefined\n    at count (src/main.ts:14:9)"
    }
  ],
  "plugin": "acme.word-count"
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "count": {
      "default": null,
      "description": "The last lines, at most this many: 100 without it.",
      "maximum": 1000,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    },
    "plugin": {
      "description": "The id of a plugin of the project.",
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
  "title": "PluginsLogInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The console of a plugin.",
  "properties": {
    "lines": {
      "description": "The oldest first. Empty while its code is not loaded; it starts anew when the plugin is loaded again.",
      "items": {
        "description": "A line a plugin wrote with `console`, or an exception it did not catch.",
        "properties": {
          "level": {
            "enum": [
              "debug",
              "info",
              "warn",
              "error"
            ],
            "type": "string"
          },
          "text": {
            "type": "string"
          }
        },
        "required": [
          "level",
          "text"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "plugin": {
      "type": "string"
    }
  },
  "required": [
    "plugin",
    "lines"
  ],
  "title": "PluginsLogAnswer",
  "type": "object"
}
```

### `plugins.create`

Creates a global plugin from the template of the SDK: a command and a notification in TypeScript.

Writes `plugins/<id>/` in the folder of the settings: `plugin.toml`, `src/main.ts`, `strings/en.toml`, `tsconfig.json` and `webcyclone.d.ts` with the types of the contract, the id of the template replaced by `id`. Every open project finds it within a second; see it with `plugins.list`. Then edit its files and record your edits with `changes.commit`; the answer's `change` rolls the creation back. A plugin that asks for permissions waits for a person. Refused: an invalid or reserved id, an existing folder (`plugin.exists`).

- Kind: acts: the folder of a global plugin; refused in `--safe-mode`.
- Scope: of the application.
- Limits: request 4 KiB, answer 64 KiB, 30 s.
- Since: 0.1.0.
- Errors: `plugin.invalid-id`, `plugin.short-id`, `plugin.reserved-id`, `plugin.exists`, `plugin.invalid-name`, `paths.no-config-directory` and the refusals of the repository.

Example: `webcyclone ctl plugins.create --json '{"id":"acme.word-count","name":"Word Count"}'` answers

```json
{
  "change": "5f2c0d1",
  "files": [
    "plugin.toml",
    "src/main.ts",
    "strings/en.toml",
    "tsconfig.json",
    "webcyclone.d.ts"
  ],
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count",
  "id": "acme.word-count"
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "id": {
      "description": "`<author>.<name>`: lowercase Latin letters, digits and single dashes, the first part not a name of\nWebCyclone. Also the name of its folder.",
      "type": "string"
    },
    "name": {
      "default": null,
      "description": "Its name in the window Plugins and in the titles of the template, one line. Without it: the id.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "id"
  ],
  "title": "PluginsCreateInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The new plugin.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration: what `changes.rollback` takes.",
      "type": "string"
    },
    "files": {
      "description": "What was written, relative to the folder.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "folder": {
      "description": "Its folder, absolute: edit its files there.",
      "type": "string"
    },
    "id": {
      "type": "string"
    }
  },
  "required": [
    "id",
    "folder",
    "files",
    "change"
  ],
  "title": "PluginsCreateAnswer",
  "type": "object"
}
```

### `plugins.reload`

Loads a third-party plugin of a project again, from its files or its snapshot, and answers its state.

Its `plugin.toml` is read again; its code, when it was loaded, is loaded anew in a new instance, also when the files did not change and when it failed. Edits of a draft are loaded by themselves within a second: use this to try a failed plugin again. The answer comes when the code is loaded anew, or failed: the plugin after the reload, `running`, or `failed` with `error` that says what to fix; a plugin that waits for the person's answer about its permissions is answered with `waits-for-permissions`, and only the person changes that. Refused for a built-in plugin (`plugin.built-in`), and for one that is turned off, of a project that is not trusted or in `--safe-mode` (`plugin.not-now`, whose `fix` says who acts).

- Kind: acts: loads the code of a plugin again; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 256 KiB, 60 s.
- Since: 0.1.0.
- Errors: `plugin.not-found`, `plugin.built-in`, `plugin.not-now`.

Example: `webcyclone ctl plugins.reload --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "change": "5f2c0d1",
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 3,
      "code_microseconds": 610,
      "errors": 0,
      "memory_bytes": 1048576,
      "reloads": 1,
      "total_microseconds": 1840,
      "worst_microseconds": 1210
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count",
    "frozen": false,
    "id": "acme.word-count",
    "name": "Word Count",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "running",
    "version": "0.1.0"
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
      "description": "The id of a plugin.",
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
  "title": "PluginInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "A plugin after an action.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration, when files changed: what `changes.rollback` takes.",
      "type": [
        "string",
        "null"
      ]
    },
    "plugin": {
      "description": "As `plugins.list` gives it now.",
      "properties": {
        "account": {
          "description": "What the calls of the handlers of a plugin cost since it was registered in the project.",
          "properties": {
            "busiest_code_microseconds": {
              "description": "Of a third-party plugin: the most of `code_microseconds` within ten seconds since it was registered in the\nproject — the measure the threshold of a suggested port compares (`port.state` `suggested`).",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "calls": {
              "minimum": 0,
              "type": "integer"
            },
            "code_microseconds": {
              "description": "Of a third-party plugin: how long its instances ran, every version of its code together — its code, the values\nit passes converted, the services that answer at once —, without the waits for a service or for the\ninstance. What a faster form of the same code could win; `total_microseconds` has the waits too.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "errors": {
              "description": "The calls that ended with an error, a panic or a timeout.",
              "minimum": 0,
              "type": "integer"
            },
            "last_error": {
              "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "memory_bytes": {
              "description": "Of the instance of a third-party plugin whose code is loaded.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "reloads": {
              "description": "How many times a new version of its code replaced the one that answered.",
              "minimum": 0,
              "type": "integer"
            },
            "total_microseconds": {
              "minimum": 0,
              "type": "integer"
            },
            "worst_microseconds": {
              "minimum": 0,
              "type": "integer"
            }
          },
          "required": [
            "calls",
            "errors",
            "total_microseconds",
            "worst_microseconds",
            "reloads"
          ],
          "type": "object"
        },
        "asking": {
          "description": "A person is being asked about its permissions now.",
          "type": "boolean"
        },
        "draft_differs": {
          "description": "Frozen, and its sources were edited since.",
          "type": "boolean"
        },
        "error": {
          "description": "Why it failed, with the place in its files: for the state `failed`.",
          "properties": {
            "code": {
              "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
              "type": "string"
            },
            "expected": {
              "description": "What was expected instead.",
              "type": "string"
            },
            "fix": {
              "description": "How to fix it.",
              "type": "string"
            },
            "message": {
              "description": "What happened.",
              "type": "string"
            },
            "place": {
              "description": "Where it happened: `method plugins.reload, params.plugin`.",
              "type": "string"
            },
            "source": {
              "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
              "properties": {
                "path": {
                  "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                  "type": "string"
                },
                "position": {
                  "additionalProperties": false,
                  "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                  "properties": {
                    "character": {
                      "description": "UTF-16 code units from the start of the line.",
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "line": {
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    }
                  },
                  "required": [
                    "line",
                    "character"
                  ],
                  "type": "object"
                }
              },
              "required": [
                "path",
                "position"
              ],
              "type": [
                "object",
                "null"
              ]
            }
          },
          "required": [
            "code",
            "place",
            "message",
            "expected",
            "fix"
          ],
          "type": [
            "object",
            "null"
          ]
        },
        "folder": {
          "description": "The folder of a third-party plugin, absolute.",
          "type": [
            "string",
            "null"
          ]
        },
        "frozen": {
          "description": "It runs from its snapshot `frozen/`.",
          "type": "boolean"
        },
        "id": {
          "description": "`<author>.<name>` of a third-party plugin, one word of a built-in one.",
          "type": "string"
        },
        "name": {
          "description": "In the language of the interface; the id while its manifest is not read.",
          "type": "string"
        },
        "origin": {
          "description": "Where a plugin comes from.",
          "oneOf": [
            {
              "const": "built-in",
              "description": "A part of the application.",
              "type": "string"
            },
            {
              "const": "global",
              "description": "The folder of the settings: in every project.",
              "type": "string"
            },
            {
              "const": "project",
              "description": "`.webcyclone/plugins` of the project, while it is trusted.",
              "type": "string"
            }
          ]
        },
        "owner": {
          "description": "A plugin the application made for another one, such as the client of a language server a plugin\ndescribes: the id of that one.",
          "type": [
            "string",
            "null"
          ]
        },
        "permissions": {
          "description": "What a third-party plugin asks for, as the question to the person says it.",
          "items": {
            "description": "One thing a plugin asks to be allowed.",
            "properties": {
              "dangerous": {
                "description": "It reaches beyond the project or runs any code.",
                "type": "boolean"
              },
              "granted": {
                "description": "The person allowed it.",
                "type": "boolean"
              },
              "new": {
                "description": "The person has not answered for it yet.",
                "type": "boolean"
              },
              "text": {
                "description": "As the question says it: \"Read the files of the project\".",
                "type": "string"
              }
            },
            "required": [
              "text",
              "granted",
              "new",
              "dangerous"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "port": {
          "description": "What became of its version in Rust: a faster form of the same plugin, built from `rust/src/` of its folder and\nturned on only when it replays every recording of the plugin as its frozen TypeScript did.",
          "properties": {
            "reason": {
              "description": "Why, for `stale` — what changed since it was checked — and for `fell-back` — the error its call ended with,\nwith its place in `rust/src/` in `source` when there is one.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "state": {
              "description": "Where the port of a plugin to Rust is.",
              "oneOf": [
                {
                  "const": "none",
                  "description": "No port: no `rust/` in its folder. So are a built-in plugin and one whose folder is not read.",
                  "type": "string"
                },
                {
                  "const": "suggested",
                  "description": "No port yet, and its own code was busy: within some ten seconds it ran at least the milliseconds of the setting\n`plugins.port-threshold`, without the waits for services. A port would make it faster. Any frozen plugin may be\nported; this marks the ones it would help.",
                  "type": "string"
                },
                {
                  "const": "project",
                  "description": "`rust/` is in its folder, and no version in Rust runs: its TypeScript does.",
                  "type": "string"
                },
                {
                  "const": "active",
                  "description": "Its version in Rust runs in place of its TypeScript, which waits as the version to go back to.",
                  "type": "string"
                },
                {
                  "const": "stale",
                  "description": "Its version in Rust was checked against what the plugin is no more — another snapshot of the TypeScript,\nedited sources, another version of the contract: its TypeScript runs; `reason` says what changed.",
                  "type": "string"
                },
                {
                  "const": "fell-back",
                  "description": "Its version in Rust failed in its work and WebCyclone went back to its TypeScript by itself: `reason` is why.\nIt is not turned on again by itself, also after a restart.",
                  "type": "string"
                }
              ]
            }
          },
          "required": [
            "state"
          ],
          "type": "object"
        },
        "problems": {
          "description": "What is wrong while it works on: a new version that does not load while the one before answers, a\nhandler its contributions need that its code does not have.",
          "items": {
            "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
            "properties": {
              "code": {
                "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                "type": "string"
              },
              "expected": {
                "description": "What was expected instead.",
                "type": "string"
              },
              "fix": {
                "description": "How to fix it.",
                "type": "string"
              },
              "message": {
                "description": "What happened.",
                "type": "string"
              },
              "place": {
                "description": "Where it happened: `method plugins.reload, params.plugin`.",
                "type": "string"
              },
              "source": {
                "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                "properties": {
                  "path": {
                    "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                    "type": "string"
                  },
                  "position": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  }
                },
                "required": [
                  "path",
                  "position"
                ],
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "code",
              "place",
              "message",
              "expected",
              "fix"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "state": {
          "description": "Where a plugin is in its life.",
          "oneOf": [
            {
              "const": "found",
              "description": "Its folder is found; its manifest is being read.",
              "type": "string"
            },
            {
              "const": "sleeping",
              "description": "Registered; none of its code has run. The first event that needs it wakes it.",
              "type": "string"
            },
            {
              "const": "waits-for-window",
              "description": "Registered, and the window of the project has not drawn its first frame: no code of a third-party plugin\nruns before it, and a call that needs its code is refused with `plugin.not-now` after a few seconds. Call\nagain later; if it stays so, ask the person to show the window of the project.",
              "type": "string"
            },
            {
              "const": "running",
              "description": "Its code is loaded and answers.",
              "type": "string"
            },
            {
              "const": "waits-for-permissions",
              "description": "It asks for permissions and the person has not answered: nothing of it runs. Only a person answers, in\nWebCyclone.",
              "type": "string"
            },
            {
              "const": "failed",
              "description": "It cannot be registered or its code cannot be loaded: see `error`.",
              "type": "string"
            },
            {
              "const": "disabled",
              "description": "A person turned it off. Only a person turns it on.",
              "type": "string"
            },
            {
              "const": "safe-mode",
              "description": "WebCyclone runs with `--safe-mode`.",
              "type": "string"
            },
            {
              "const": "untrusted-project",
              "description": "A plugin of a project that is not trusted.",
              "type": "string"
            }
          ]
        },
        "version": {
          "description": "Absent while its manifest is not read.",
          "type": [
            "string",
            "null"
          ]
        }
      },
      "required": [
        "id",
        "name",
        "origin",
        "state",
        "frozen",
        "draft_differs",
        "problems",
        "permissions",
        "asking",
        "account",
        "port"
      ],
      "type": "object"
    }
  },
  "required": [
    "plugin"
  ],
  "title": "PluginAnswer",
  "type": "object"
}
```

### `plugins.freeze`

Freezes a global plugin: its draft, loaded without an error, becomes the snapshot it runs from.

Writes `frozen/` in its folder with the bytecode, the version of the API and its permissions; it runs from there until `plugins.unfreeze`. A draft with an error is not frozen: the error comes with its place. Only a global plugin: the folder of a plugin of a project is not in the repository of the configuration (`control.project-plugin`). The answer's `change` rolls it back.

- Kind: acts: the folder of a global plugin; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 256 KiB, 60 s.
- Since: 0.1.0.
- Errors: `plugin.not-found`, `plugin.built-in`, `control.project-plugin`, `plugin.not-now`, `plugin.already-frozen`, `plugin.freeze-failed` and the refusals of the repository.

Example: `webcyclone ctl plugins.freeze --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "change": "5f2c0d1",
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 3,
      "code_microseconds": 610,
      "errors": 0,
      "memory_bytes": 1048576,
      "reloads": 1,
      "total_microseconds": 1840,
      "worst_microseconds": 1210
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count",
    "frozen": true,
    "id": "acme.word-count",
    "name": "Word Count",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "running",
    "version": "0.1.0"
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
      "description": "The id of a plugin.",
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
  "title": "PluginInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "A plugin after an action.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration, when files changed: what `changes.rollback` takes.",
      "type": [
        "string",
        "null"
      ]
    },
    "plugin": {
      "description": "As `plugins.list` gives it now.",
      "properties": {
        "account": {
          "description": "What the calls of the handlers of a plugin cost since it was registered in the project.",
          "properties": {
            "busiest_code_microseconds": {
              "description": "Of a third-party plugin: the most of `code_microseconds` within ten seconds since it was registered in the\nproject — the measure the threshold of a suggested port compares (`port.state` `suggested`).",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "calls": {
              "minimum": 0,
              "type": "integer"
            },
            "code_microseconds": {
              "description": "Of a third-party plugin: how long its instances ran, every version of its code together — its code, the values\nit passes converted, the services that answer at once —, without the waits for a service or for the\ninstance. What a faster form of the same code could win; `total_microseconds` has the waits too.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "errors": {
              "description": "The calls that ended with an error, a panic or a timeout.",
              "minimum": 0,
              "type": "integer"
            },
            "last_error": {
              "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "memory_bytes": {
              "description": "Of the instance of a third-party plugin whose code is loaded.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "reloads": {
              "description": "How many times a new version of its code replaced the one that answered.",
              "minimum": 0,
              "type": "integer"
            },
            "total_microseconds": {
              "minimum": 0,
              "type": "integer"
            },
            "worst_microseconds": {
              "minimum": 0,
              "type": "integer"
            }
          },
          "required": [
            "calls",
            "errors",
            "total_microseconds",
            "worst_microseconds",
            "reloads"
          ],
          "type": "object"
        },
        "asking": {
          "description": "A person is being asked about its permissions now.",
          "type": "boolean"
        },
        "draft_differs": {
          "description": "Frozen, and its sources were edited since.",
          "type": "boolean"
        },
        "error": {
          "description": "Why it failed, with the place in its files: for the state `failed`.",
          "properties": {
            "code": {
              "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
              "type": "string"
            },
            "expected": {
              "description": "What was expected instead.",
              "type": "string"
            },
            "fix": {
              "description": "How to fix it.",
              "type": "string"
            },
            "message": {
              "description": "What happened.",
              "type": "string"
            },
            "place": {
              "description": "Where it happened: `method plugins.reload, params.plugin`.",
              "type": "string"
            },
            "source": {
              "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
              "properties": {
                "path": {
                  "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                  "type": "string"
                },
                "position": {
                  "additionalProperties": false,
                  "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                  "properties": {
                    "character": {
                      "description": "UTF-16 code units from the start of the line.",
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "line": {
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    }
                  },
                  "required": [
                    "line",
                    "character"
                  ],
                  "type": "object"
                }
              },
              "required": [
                "path",
                "position"
              ],
              "type": [
                "object",
                "null"
              ]
            }
          },
          "required": [
            "code",
            "place",
            "message",
            "expected",
            "fix"
          ],
          "type": [
            "object",
            "null"
          ]
        },
        "folder": {
          "description": "The folder of a third-party plugin, absolute.",
          "type": [
            "string",
            "null"
          ]
        },
        "frozen": {
          "description": "It runs from its snapshot `frozen/`.",
          "type": "boolean"
        },
        "id": {
          "description": "`<author>.<name>` of a third-party plugin, one word of a built-in one.",
          "type": "string"
        },
        "name": {
          "description": "In the language of the interface; the id while its manifest is not read.",
          "type": "string"
        },
        "origin": {
          "description": "Where a plugin comes from.",
          "oneOf": [
            {
              "const": "built-in",
              "description": "A part of the application.",
              "type": "string"
            },
            {
              "const": "global",
              "description": "The folder of the settings: in every project.",
              "type": "string"
            },
            {
              "const": "project",
              "description": "`.webcyclone/plugins` of the project, while it is trusted.",
              "type": "string"
            }
          ]
        },
        "owner": {
          "description": "A plugin the application made for another one, such as the client of a language server a plugin\ndescribes: the id of that one.",
          "type": [
            "string",
            "null"
          ]
        },
        "permissions": {
          "description": "What a third-party plugin asks for, as the question to the person says it.",
          "items": {
            "description": "One thing a plugin asks to be allowed.",
            "properties": {
              "dangerous": {
                "description": "It reaches beyond the project or runs any code.",
                "type": "boolean"
              },
              "granted": {
                "description": "The person allowed it.",
                "type": "boolean"
              },
              "new": {
                "description": "The person has not answered for it yet.",
                "type": "boolean"
              },
              "text": {
                "description": "As the question says it: \"Read the files of the project\".",
                "type": "string"
              }
            },
            "required": [
              "text",
              "granted",
              "new",
              "dangerous"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "port": {
          "description": "What became of its version in Rust: a faster form of the same plugin, built from `rust/src/` of its folder and\nturned on only when it replays every recording of the plugin as its frozen TypeScript did.",
          "properties": {
            "reason": {
              "description": "Why, for `stale` — what changed since it was checked — and for `fell-back` — the error its call ended with,\nwith its place in `rust/src/` in `source` when there is one.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "state": {
              "description": "Where the port of a plugin to Rust is.",
              "oneOf": [
                {
                  "const": "none",
                  "description": "No port: no `rust/` in its folder. So are a built-in plugin and one whose folder is not read.",
                  "type": "string"
                },
                {
                  "const": "suggested",
                  "description": "No port yet, and its own code was busy: within some ten seconds it ran at least the milliseconds of the setting\n`plugins.port-threshold`, without the waits for services. A port would make it faster. Any frozen plugin may be\nported; this marks the ones it would help.",
                  "type": "string"
                },
                {
                  "const": "project",
                  "description": "`rust/` is in its folder, and no version in Rust runs: its TypeScript does.",
                  "type": "string"
                },
                {
                  "const": "active",
                  "description": "Its version in Rust runs in place of its TypeScript, which waits as the version to go back to.",
                  "type": "string"
                },
                {
                  "const": "stale",
                  "description": "Its version in Rust was checked against what the plugin is no more — another snapshot of the TypeScript,\nedited sources, another version of the contract: its TypeScript runs; `reason` says what changed.",
                  "type": "string"
                },
                {
                  "const": "fell-back",
                  "description": "Its version in Rust failed in its work and WebCyclone went back to its TypeScript by itself: `reason` is why.\nIt is not turned on again by itself, also after a restart.",
                  "type": "string"
                }
              ]
            }
          },
          "required": [
            "state"
          ],
          "type": "object"
        },
        "problems": {
          "description": "What is wrong while it works on: a new version that does not load while the one before answers, a\nhandler its contributions need that its code does not have.",
          "items": {
            "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
            "properties": {
              "code": {
                "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                "type": "string"
              },
              "expected": {
                "description": "What was expected instead.",
                "type": "string"
              },
              "fix": {
                "description": "How to fix it.",
                "type": "string"
              },
              "message": {
                "description": "What happened.",
                "type": "string"
              },
              "place": {
                "description": "Where it happened: `method plugins.reload, params.plugin`.",
                "type": "string"
              },
              "source": {
                "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                "properties": {
                  "path": {
                    "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                    "type": "string"
                  },
                  "position": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  }
                },
                "required": [
                  "path",
                  "position"
                ],
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "code",
              "place",
              "message",
              "expected",
              "fix"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "state": {
          "description": "Where a plugin is in its life.",
          "oneOf": [
            {
              "const": "found",
              "description": "Its folder is found; its manifest is being read.",
              "type": "string"
            },
            {
              "const": "sleeping",
              "description": "Registered; none of its code has run. The first event that needs it wakes it.",
              "type": "string"
            },
            {
              "const": "waits-for-window",
              "description": "Registered, and the window of the project has not drawn its first frame: no code of a third-party plugin\nruns before it, and a call that needs its code is refused with `plugin.not-now` after a few seconds. Call\nagain later; if it stays so, ask the person to show the window of the project.",
              "type": "string"
            },
            {
              "const": "running",
              "description": "Its code is loaded and answers.",
              "type": "string"
            },
            {
              "const": "waits-for-permissions",
              "description": "It asks for permissions and the person has not answered: nothing of it runs. Only a person answers, in\nWebCyclone.",
              "type": "string"
            },
            {
              "const": "failed",
              "description": "It cannot be registered or its code cannot be loaded: see `error`.",
              "type": "string"
            },
            {
              "const": "disabled",
              "description": "A person turned it off. Only a person turns it on.",
              "type": "string"
            },
            {
              "const": "safe-mode",
              "description": "WebCyclone runs with `--safe-mode`.",
              "type": "string"
            },
            {
              "const": "untrusted-project",
              "description": "A plugin of a project that is not trusted.",
              "type": "string"
            }
          ]
        },
        "version": {
          "description": "Absent while its manifest is not read.",
          "type": [
            "string",
            "null"
          ]
        }
      },
      "required": [
        "id",
        "name",
        "origin",
        "state",
        "frozen",
        "draft_differs",
        "problems",
        "permissions",
        "asking",
        "account",
        "port"
      ],
      "type": "object"
    }
  },
  "required": [
    "plugin"
  ],
  "title": "PluginAnswer",
  "type": "object"
}
```

### `plugins.unfreeze`

Unfreezes a global plugin: it runs from its sources again and its snapshot is removed.

Removes `frozen/` from its folder; the sources, edited since or not, are loaded. Only a global plugin (`control.project-plugin`). The answer's `change` rolls it back, the snapshot with it. A version in Rust is turned off with the snapshot — `port.state` is `stale` —; its sources in `rust/src/` stay: after the edit, `plugins.port` — it freezes the draft —, `plugins.port-check` and `plugins.port-activate`, as often as needed.

- Kind: acts: the folder of a global plugin; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 256 KiB, 60 s.
- Since: 0.1.0.
- Errors: `plugin.not-found`, `plugin.built-in`, `control.project-plugin`, `plugin.not-now`, `plugin.not-frozen` and the refusals of the repository.

Example: `webcyclone ctl plugins.unfreeze --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "change": "5f2c0d1",
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 3,
      "code_microseconds": 610,
      "errors": 0,
      "memory_bytes": 1048576,
      "reloads": 1,
      "total_microseconds": 1840,
      "worst_microseconds": 1210
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count",
    "frozen": false,
    "id": "acme.word-count",
    "name": "Word Count",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "running",
    "version": "0.1.0"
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
      "description": "The id of a plugin.",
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
  "title": "PluginInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "A plugin after an action.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration, when files changed: what `changes.rollback` takes.",
      "type": [
        "string",
        "null"
      ]
    },
    "plugin": {
      "description": "As `plugins.list` gives it now.",
      "properties": {
        "account": {
          "description": "What the calls of the handlers of a plugin cost since it was registered in the project.",
          "properties": {
            "busiest_code_microseconds": {
              "description": "Of a third-party plugin: the most of `code_microseconds` within ten seconds since it was registered in the\nproject — the measure the threshold of a suggested port compares (`port.state` `suggested`).",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "calls": {
              "minimum": 0,
              "type": "integer"
            },
            "code_microseconds": {
              "description": "Of a third-party plugin: how long its instances ran, every version of its code together — its code, the values\nit passes converted, the services that answer at once —, without the waits for a service or for the\ninstance. What a faster form of the same code could win; `total_microseconds` has the waits too.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "errors": {
              "description": "The calls that ended with an error, a panic or a timeout.",
              "minimum": 0,
              "type": "integer"
            },
            "last_error": {
              "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "memory_bytes": {
              "description": "Of the instance of a third-party plugin whose code is loaded.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "reloads": {
              "description": "How many times a new version of its code replaced the one that answered.",
              "minimum": 0,
              "type": "integer"
            },
            "total_microseconds": {
              "minimum": 0,
              "type": "integer"
            },
            "worst_microseconds": {
              "minimum": 0,
              "type": "integer"
            }
          },
          "required": [
            "calls",
            "errors",
            "total_microseconds",
            "worst_microseconds",
            "reloads"
          ],
          "type": "object"
        },
        "asking": {
          "description": "A person is being asked about its permissions now.",
          "type": "boolean"
        },
        "draft_differs": {
          "description": "Frozen, and its sources were edited since.",
          "type": "boolean"
        },
        "error": {
          "description": "Why it failed, with the place in its files: for the state `failed`.",
          "properties": {
            "code": {
              "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
              "type": "string"
            },
            "expected": {
              "description": "What was expected instead.",
              "type": "string"
            },
            "fix": {
              "description": "How to fix it.",
              "type": "string"
            },
            "message": {
              "description": "What happened.",
              "type": "string"
            },
            "place": {
              "description": "Where it happened: `method plugins.reload, params.plugin`.",
              "type": "string"
            },
            "source": {
              "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
              "properties": {
                "path": {
                  "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                  "type": "string"
                },
                "position": {
                  "additionalProperties": false,
                  "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                  "properties": {
                    "character": {
                      "description": "UTF-16 code units from the start of the line.",
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "line": {
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    }
                  },
                  "required": [
                    "line",
                    "character"
                  ],
                  "type": "object"
                }
              },
              "required": [
                "path",
                "position"
              ],
              "type": [
                "object",
                "null"
              ]
            }
          },
          "required": [
            "code",
            "place",
            "message",
            "expected",
            "fix"
          ],
          "type": [
            "object",
            "null"
          ]
        },
        "folder": {
          "description": "The folder of a third-party plugin, absolute.",
          "type": [
            "string",
            "null"
          ]
        },
        "frozen": {
          "description": "It runs from its snapshot `frozen/`.",
          "type": "boolean"
        },
        "id": {
          "description": "`<author>.<name>` of a third-party plugin, one word of a built-in one.",
          "type": "string"
        },
        "name": {
          "description": "In the language of the interface; the id while its manifest is not read.",
          "type": "string"
        },
        "origin": {
          "description": "Where a plugin comes from.",
          "oneOf": [
            {
              "const": "built-in",
              "description": "A part of the application.",
              "type": "string"
            },
            {
              "const": "global",
              "description": "The folder of the settings: in every project.",
              "type": "string"
            },
            {
              "const": "project",
              "description": "`.webcyclone/plugins` of the project, while it is trusted.",
              "type": "string"
            }
          ]
        },
        "owner": {
          "description": "A plugin the application made for another one, such as the client of a language server a plugin\ndescribes: the id of that one.",
          "type": [
            "string",
            "null"
          ]
        },
        "permissions": {
          "description": "What a third-party plugin asks for, as the question to the person says it.",
          "items": {
            "description": "One thing a plugin asks to be allowed.",
            "properties": {
              "dangerous": {
                "description": "It reaches beyond the project or runs any code.",
                "type": "boolean"
              },
              "granted": {
                "description": "The person allowed it.",
                "type": "boolean"
              },
              "new": {
                "description": "The person has not answered for it yet.",
                "type": "boolean"
              },
              "text": {
                "description": "As the question says it: \"Read the files of the project\".",
                "type": "string"
              }
            },
            "required": [
              "text",
              "granted",
              "new",
              "dangerous"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "port": {
          "description": "What became of its version in Rust: a faster form of the same plugin, built from `rust/src/` of its folder and\nturned on only when it replays every recording of the plugin as its frozen TypeScript did.",
          "properties": {
            "reason": {
              "description": "Why, for `stale` — what changed since it was checked — and for `fell-back` — the error its call ended with,\nwith its place in `rust/src/` in `source` when there is one.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "state": {
              "description": "Where the port of a plugin to Rust is.",
              "oneOf": [
                {
                  "const": "none",
                  "description": "No port: no `rust/` in its folder. So are a built-in plugin and one whose folder is not read.",
                  "type": "string"
                },
                {
                  "const": "suggested",
                  "description": "No port yet, and its own code was busy: within some ten seconds it ran at least the milliseconds of the setting\n`plugins.port-threshold`, without the waits for services. A port would make it faster. Any frozen plugin may be\nported; this marks the ones it would help.",
                  "type": "string"
                },
                {
                  "const": "project",
                  "description": "`rust/` is in its folder, and no version in Rust runs: its TypeScript does.",
                  "type": "string"
                },
                {
                  "const": "active",
                  "description": "Its version in Rust runs in place of its TypeScript, which waits as the version to go back to.",
                  "type": "string"
                },
                {
                  "const": "stale",
                  "description": "Its version in Rust was checked against what the plugin is no more — another snapshot of the TypeScript,\nedited sources, another version of the contract: its TypeScript runs; `reason` says what changed.",
                  "type": "string"
                },
                {
                  "const": "fell-back",
                  "description": "Its version in Rust failed in its work and WebCyclone went back to its TypeScript by itself: `reason` is why.\nIt is not turned on again by itself, also after a restart.",
                  "type": "string"
                }
              ]
            }
          },
          "required": [
            "state"
          ],
          "type": "object"
        },
        "problems": {
          "description": "What is wrong while it works on: a new version that does not load while the one before answers, a\nhandler its contributions need that its code does not have.",
          "items": {
            "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
            "properties": {
              "code": {
                "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                "type": "string"
              },
              "expected": {
                "description": "What was expected instead.",
                "type": "string"
              },
              "fix": {
                "description": "How to fix it.",
                "type": "string"
              },
              "message": {
                "description": "What happened.",
                "type": "string"
              },
              "place": {
                "description": "Where it happened: `method plugins.reload, params.plugin`.",
                "type": "string"
              },
              "source": {
                "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                "properties": {
                  "path": {
                    "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                    "type": "string"
                  },
                  "position": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  }
                },
                "required": [
                  "path",
                  "position"
                ],
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "code",
              "place",
              "message",
              "expected",
              "fix"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "state": {
          "description": "Where a plugin is in its life.",
          "oneOf": [
            {
              "const": "found",
              "description": "Its folder is found; its manifest is being read.",
              "type": "string"
            },
            {
              "const": "sleeping",
              "description": "Registered; none of its code has run. The first event that needs it wakes it.",
              "type": "string"
            },
            {
              "const": "waits-for-window",
              "description": "Registered, and the window of the project has not drawn its first frame: no code of a third-party plugin\nruns before it, and a call that needs its code is refused with `plugin.not-now` after a few seconds. Call\nagain later; if it stays so, ask the person to show the window of the project.",
              "type": "string"
            },
            {
              "const": "running",
              "description": "Its code is loaded and answers.",
              "type": "string"
            },
            {
              "const": "waits-for-permissions",
              "description": "It asks for permissions and the person has not answered: nothing of it runs. Only a person answers, in\nWebCyclone.",
              "type": "string"
            },
            {
              "const": "failed",
              "description": "It cannot be registered or its code cannot be loaded: see `error`.",
              "type": "string"
            },
            {
              "const": "disabled",
              "description": "A person turned it off. Only a person turns it on.",
              "type": "string"
            },
            {
              "const": "safe-mode",
              "description": "WebCyclone runs with `--safe-mode`.",
              "type": "string"
            },
            {
              "const": "untrusted-project",
              "description": "A plugin of a project that is not trusted.",
              "type": "string"
            }
          ]
        },
        "version": {
          "description": "Absent while its manifest is not read.",
          "type": [
            "string",
            "null"
          ]
        }
      },
      "required": [
        "id",
        "name",
        "origin",
        "state",
        "frozen",
        "draft_differs",
        "problems",
        "permissions",
        "asking",
        "account",
        "port"
      ],
      "type": "object"
    }
  },
  "required": [
    "plugin"
  ],
  "title": "PluginAnswer",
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
            "maximum": 4294967295,
            "minimum": 0,
            "type": "integer"
          },
          "differences": {
            "description": "Each one, in the order found: at most 20 a recording and what fits into the answer, the one that says where the\nreplay stopped always; `not_shown` counts the rest. One difference does not hide the next.",
            "items": {
              "description": "Where the plugin did something other than the recording has.",
              "properties": {
                "call": {
                  "description": "The number of the call into the plugin in `calls` of the recording, from 0.",
                  "maximum": 4294967295,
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
                  "maximum": 4294967295,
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
                  "maximum": 4294967295,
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
            "maximum": 4294967295,
            "minimum": 0,
            "type": "integer"
          },
          "passed": {
            "type": "boolean"
          },
          "replayed": {
            "description": "The ones replayed: all of them, unless the replay stopped — then its last difference is `stopped`.",
            "maximum": 4294967295,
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

### `plugins.port`

Begins the port of a global plugin to Rust: freezes its draft, writes the start of `rust/src/`, answers the task.

A port is a version of the plugin in Rust that runs in place of its TypeScript — faster where the time is its own code — and only once it replays every recording of the plugin as the TypeScript did; the TypeScript stays the specification and the version to go back to. A draft is frozen first, as `plugins.freeze` does: a draft with an error is not, and the error comes with its place. Then `rust/src/lib.rs` of its folder gets the start of the port — a function for each handler its contributions reach, which answers `port.not-ported` until it is ported — unless it is there: a port again keeps the sources and writes only `rust/TASK.md` anew. The answer is the task, the text of `rust/TASK.md` too: the snapshot to port and its modules, the recordings to pass, the handlers and the ones no recording calls, where the sources go and the rules — a panic loses the instance and its memory, so an exception of the TypeScript becomes an `Err`, never an `unwrap`; the texts of the plugin's own errors are repeated word for word; the services are called in the same order. Write only `.rs` files into `rust/src/`: WebCyclone writes the rest of the build. `next` names the methods that come after, as far as this WebCyclone has them. Only a global plugin (`control.project-plugin`). The answer's `change` rolls it back.

- Kind: acts: the folder of a global plugin; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 256 KiB, 60 s.
- Since: 0.10.0.
- Errors: `plugin.not-found`, `plugin.built-in`, `control.project-plugin`, `plugin.not-now`, `plugin.freeze-failed`, `port.unwritable` and the refusals of the repository.

Example: `webcyclone ctl plugins.port --json '{"plugin":"acme.letters"}'` answers

```json
{
  "change": "ec21aac",
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 3,
      "code_microseconds": 640,
      "errors": 0,
      "memory_bytes": 1441792,
      "reloads": 1,
      "total_microseconds": 1200,
      "worst_microseconds": 1200
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.letters",
    "frozen": true,
    "id": "acme.letters",
    "name": "Letters",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "project"
    },
    "problems": [],
    "state": "running",
    "version": "0.1.0"
  },
  "task": {
    "handlers": [
      "command-handler.run",
      "settings-handler.changed"
    ],
    "modules": [
      "frozen/src/main.ts"
    ],
    "next": [
      "plugins.port-check",
      "plugins.port-activate"
    ],
    "recordings": [
      "/Users/me/Library/Application Support/webcyclone/plugins/acme.letters/recordings/counts.json"
    ],
    "rules": [
      "write only files `.rs` into `rust/src/`, `lib.rs` the root, other files modules of it; WebCyclone writes `Cargo.toml` and the rest of the build itself, in a copy of its own, and reads nothing else of `rust/`",
      "the crate has one dependency, `webcyclone_plugin_sdk`: no other crate, no build script, no procedural macro, no `unsafe`",
      "the version in Rust is the same plugin: the manifest, the permissions, the contributions and the texts of the snapshot are its own; it calls the same services, through `webcyclone_plugin_sdk::api`, and has no file, network, environment, program or thread but the ones the services give",
      "a panic ends the instance and loses its memory: an exception of the TypeScript becomes an `Err`, never an `unwrap`, an `expect` or an index that may be out of bounds",
      "the errors of the plugin itself — `throw new ApiError(…)` — are repeated with the same code, message, expected and fix, word for word: `webcyclone_plugin_sdk::error(code, message, fix)`, or an `ApiError { … }` of its own when the TypeScript gives `expected` too; the replay compares them",
      "the services are called in the order the TypeScript calls them, with the same arguments, and the arguments are computed in the same order: the replay compares the calls of each handler in order",
      "the answers of the handlers are compared as values, an error by its code and its texts, an error of the host by its code; places are not compared",
      "what the plugin reads of the clocks comes back from the recording, reading after reading of each clock in each call: read the time where and as often as the TypeScript reads `Date.now()` and `performance.now()`; past the readings of a call the clocks go on; what it makes of random numbers is not compared",
      "the strings and the positions of the services are in units of UTF-16, as in TypeScript: count and cut text where the TypeScript does with `encode_utf16`; a `Map` and a `Set` keep the order things were put in; sorting strings in TypeScript compares units of UTF-16",
      "the limit of a call is checked at every `.await`: long work without one is stopped by the host with `call.timeout` and ends the instance; while a handler waits at an `.await`, another call of the same instance may run, as in the engine of JavaScript: keep the state of the module in a `thread_local!` and hold no borrow of it across an `.await`",
      "a handler of the start answers `port.not-ported` until it is ported: replace each; you remove an event whose method the default export of the TypeScript does not have, with its line in `activate`",
      "the gate checks that a recording reaches every handler, not every branch of it: record every branch of the TypeScript the work of the plugin depends on — what no recording reaches is not checked"
    ],
    "snapshot": "/Users/me/Library/Application Support/webcyclone/plugins/acme.letters/frozen",
    "sources": "/Users/me/Library/Application Support/webcyclone/plugins/acme.letters/rust/src",
    "text": "Port the plugin Letters (acme.letters) to Rust: write `rust/src/` of its folder /Users/me/Library/Application Support/webcyclone/plugins/acme.letters so that the version in Rust does what the TypeScript of its snapshot `frozen/` does, as its recording shows. The task in full — the modules, the handlers, the recordings, the rules — is /Users/me/Library/Application Support/webcyclone/plugins/acme.letters/rust/TASK.md; `rust/src/lib.rs` has a function for each handler, which answers `port.not-ported` until it is ported. Check the sources with `plugins.port-check`: it compiles them as the build of the version in Rust does and answers each message of the compiler with its place in `rust/src/`; correct them until `passed` is true. Turn the version in Rust on with `plugins.port-activate`: it builds the module, replays every recording against it in an instance of its own and turns it on, in place of the TypeScript and without a restart, only when every handler of the start is called by a recording and none of them differs; otherwise `active` is false and `refused` says why, with the messages of the compiler or each difference and its place in the recording, and the TypeScript runs on. A refusal of the gate is an answer; an error of the call means it did not get as far.",
    "uncovered": [],
    "written": [
      "lib.rs"
    ]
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
      "description": "The id of a plugin.",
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
  "title": "PluginInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The port of a plugin to Rust begun: what to do, where and against what.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration — the snapshot of a draft frozen first, the start written\ninto `rust/src/`, `rust/TASK.md` —: what `changes.rollback` takes. Absent when nothing changed: the plugin was\nfrozen, its `rust/src/` was there and the task is the same.",
      "type": [
        "string",
        "null"
      ]
    },
    "plugin": {
      "description": "As `plugins.list` gives it now: frozen, with `port.state` `project`.",
      "properties": {
        "account": {
          "description": "What the calls of the handlers of a plugin cost since it was registered in the project.",
          "properties": {
            "busiest_code_microseconds": {
              "description": "Of a third-party plugin: the most of `code_microseconds` within ten seconds since it was registered in the\nproject — the measure the threshold of a suggested port compares (`port.state` `suggested`).",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "calls": {
              "minimum": 0,
              "type": "integer"
            },
            "code_microseconds": {
              "description": "Of a third-party plugin: how long its instances ran, every version of its code together — its code, the values\nit passes converted, the services that answer at once —, without the waits for a service or for the\ninstance. What a faster form of the same code could win; `total_microseconds` has the waits too.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "errors": {
              "description": "The calls that ended with an error, a panic or a timeout.",
              "minimum": 0,
              "type": "integer"
            },
            "last_error": {
              "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "memory_bytes": {
              "description": "Of the instance of a third-party plugin whose code is loaded.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "reloads": {
              "description": "How many times a new version of its code replaced the one that answered.",
              "minimum": 0,
              "type": "integer"
            },
            "total_microseconds": {
              "minimum": 0,
              "type": "integer"
            },
            "worst_microseconds": {
              "minimum": 0,
              "type": "integer"
            }
          },
          "required": [
            "calls",
            "errors",
            "total_microseconds",
            "worst_microseconds",
            "reloads"
          ],
          "type": "object"
        },
        "asking": {
          "description": "A person is being asked about its permissions now.",
          "type": "boolean"
        },
        "draft_differs": {
          "description": "Frozen, and its sources were edited since.",
          "type": "boolean"
        },
        "error": {
          "description": "Why it failed, with the place in its files: for the state `failed`.",
          "properties": {
            "code": {
              "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
              "type": "string"
            },
            "expected": {
              "description": "What was expected instead.",
              "type": "string"
            },
            "fix": {
              "description": "How to fix it.",
              "type": "string"
            },
            "message": {
              "description": "What happened.",
              "type": "string"
            },
            "place": {
              "description": "Where it happened: `method plugins.reload, params.plugin`.",
              "type": "string"
            },
            "source": {
              "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
              "properties": {
                "path": {
                  "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                  "type": "string"
                },
                "position": {
                  "additionalProperties": false,
                  "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                  "properties": {
                    "character": {
                      "description": "UTF-16 code units from the start of the line.",
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "line": {
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    }
                  },
                  "required": [
                    "line",
                    "character"
                  ],
                  "type": "object"
                }
              },
              "required": [
                "path",
                "position"
              ],
              "type": [
                "object",
                "null"
              ]
            }
          },
          "required": [
            "code",
            "place",
            "message",
            "expected",
            "fix"
          ],
          "type": [
            "object",
            "null"
          ]
        },
        "folder": {
          "description": "The folder of a third-party plugin, absolute.",
          "type": [
            "string",
            "null"
          ]
        },
        "frozen": {
          "description": "It runs from its snapshot `frozen/`.",
          "type": "boolean"
        },
        "id": {
          "description": "`<author>.<name>` of a third-party plugin, one word of a built-in one.",
          "type": "string"
        },
        "name": {
          "description": "In the language of the interface; the id while its manifest is not read.",
          "type": "string"
        },
        "origin": {
          "description": "Where a plugin comes from.",
          "oneOf": [
            {
              "const": "built-in",
              "description": "A part of the application.",
              "type": "string"
            },
            {
              "const": "global",
              "description": "The folder of the settings: in every project.",
              "type": "string"
            },
            {
              "const": "project",
              "description": "`.webcyclone/plugins` of the project, while it is trusted.",
              "type": "string"
            }
          ]
        },
        "owner": {
          "description": "A plugin the application made for another one, such as the client of a language server a plugin\ndescribes: the id of that one.",
          "type": [
            "string",
            "null"
          ]
        },
        "permissions": {
          "description": "What a third-party plugin asks for, as the question to the person says it.",
          "items": {
            "description": "One thing a plugin asks to be allowed.",
            "properties": {
              "dangerous": {
                "description": "It reaches beyond the project or runs any code.",
                "type": "boolean"
              },
              "granted": {
                "description": "The person allowed it.",
                "type": "boolean"
              },
              "new": {
                "description": "The person has not answered for it yet.",
                "type": "boolean"
              },
              "text": {
                "description": "As the question says it: \"Read the files of the project\".",
                "type": "string"
              }
            },
            "required": [
              "text",
              "granted",
              "new",
              "dangerous"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "port": {
          "description": "What became of its version in Rust: a faster form of the same plugin, built from `rust/src/` of its folder and\nturned on only when it replays every recording of the plugin as its frozen TypeScript did.",
          "properties": {
            "reason": {
              "description": "Why, for `stale` — what changed since it was checked — and for `fell-back` — the error its call ended with,\nwith its place in `rust/src/` in `source` when there is one.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "state": {
              "description": "Where the port of a plugin to Rust is.",
              "oneOf": [
                {
                  "const": "none",
                  "description": "No port: no `rust/` in its folder. So are a built-in plugin and one whose folder is not read.",
                  "type": "string"
                },
                {
                  "const": "suggested",
                  "description": "No port yet, and its own code was busy: within some ten seconds it ran at least the milliseconds of the setting\n`plugins.port-threshold`, without the waits for services. A port would make it faster. Any frozen plugin may be\nported; this marks the ones it would help.",
                  "type": "string"
                },
                {
                  "const": "project",
                  "description": "`rust/` is in its folder, and no version in Rust runs: its TypeScript does.",
                  "type": "string"
                },
                {
                  "const": "active",
                  "description": "Its version in Rust runs in place of its TypeScript, which waits as the version to go back to.",
                  "type": "string"
                },
                {
                  "const": "stale",
                  "description": "Its version in Rust was checked against what the plugin is no more — another snapshot of the TypeScript,\nedited sources, another version of the contract: its TypeScript runs; `reason` says what changed.",
                  "type": "string"
                },
                {
                  "const": "fell-back",
                  "description": "Its version in Rust failed in its work and WebCyclone went back to its TypeScript by itself: `reason` is why.\nIt is not turned on again by itself, also after a restart.",
                  "type": "string"
                }
              ]
            }
          },
          "required": [
            "state"
          ],
          "type": "object"
        },
        "problems": {
          "description": "What is wrong while it works on: a new version that does not load while the one before answers, a\nhandler its contributions need that its code does not have.",
          "items": {
            "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
            "properties": {
              "code": {
                "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                "type": "string"
              },
              "expected": {
                "description": "What was expected instead.",
                "type": "string"
              },
              "fix": {
                "description": "How to fix it.",
                "type": "string"
              },
              "message": {
                "description": "What happened.",
                "type": "string"
              },
              "place": {
                "description": "Where it happened: `method plugins.reload, params.plugin`.",
                "type": "string"
              },
              "source": {
                "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                "properties": {
                  "path": {
                    "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                    "type": "string"
                  },
                  "position": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  }
                },
                "required": [
                  "path",
                  "position"
                ],
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "code",
              "place",
              "message",
              "expected",
              "fix"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "state": {
          "description": "Where a plugin is in its life.",
          "oneOf": [
            {
              "const": "found",
              "description": "Its folder is found; its manifest is being read.",
              "type": "string"
            },
            {
              "const": "sleeping",
              "description": "Registered; none of its code has run. The first event that needs it wakes it.",
              "type": "string"
            },
            {
              "const": "waits-for-window",
              "description": "Registered, and the window of the project has not drawn its first frame: no code of a third-party plugin\nruns before it, and a call that needs its code is refused with `plugin.not-now` after a few seconds. Call\nagain later; if it stays so, ask the person to show the window of the project.",
              "type": "string"
            },
            {
              "const": "running",
              "description": "Its code is loaded and answers.",
              "type": "string"
            },
            {
              "const": "waits-for-permissions",
              "description": "It asks for permissions and the person has not answered: nothing of it runs. Only a person answers, in\nWebCyclone.",
              "type": "string"
            },
            {
              "const": "failed",
              "description": "It cannot be registered or its code cannot be loaded: see `error`.",
              "type": "string"
            },
            {
              "const": "disabled",
              "description": "A person turned it off. Only a person turns it on.",
              "type": "string"
            },
            {
              "const": "safe-mode",
              "description": "WebCyclone runs with `--safe-mode`.",
              "type": "string"
            },
            {
              "const": "untrusted-project",
              "description": "A plugin of a project that is not trusted.",
              "type": "string"
            }
          ]
        },
        "version": {
          "description": "Absent while its manifest is not read.",
          "type": [
            "string",
            "null"
          ]
        }
      },
      "required": [
        "id",
        "name",
        "origin",
        "state",
        "frozen",
        "draft_differs",
        "problems",
        "permissions",
        "asking",
        "account",
        "port"
      ],
      "type": "object"
    },
    "task": {
      "description": "The task of a port: the TypeScript to port, the recordings it must replay, where the sources go, the rules.",
      "properties": {
        "handlers": {
          "description": "The handlers of the start of the port, as the recordings name them (`command-handler.run`): the ones the\ncontributions of its manifest reach. Each one is ported — but an event the TypeScript does not listen to is\nremoved from the sources — and each one is called by a recording, an event too.",
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "modules": {
          "description": "The modules of the snapshot, relative to the folder of the plugin, in the order of their imports and the\nentry last: `frozen/src/main.ts`.",
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "next": {
          "description": "The methods to call once the sources are written, in order; empty while this WebCyclone has none for a port.",
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "recordings": {
          "description": "Its recordings, absolute: every one is replayed against the version in Rust before it is turned on. Empty:\nrecord its scenarios first.",
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "rules": {
          "description": "The rules of the port: what the build refuses and what the replay compares.",
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "snapshot": {
          "description": "The snapshot of its TypeScript, `frozen/` of its folder, absolute: the specification of the port. Read it; it\nis not changed.",
          "type": "string"
        },
        "sources": {
          "description": "Where the sources in Rust go, absolute: `rust/src/` of the folder of the plugin, files `.rs` only, `lib.rs`\nthe root. WebCyclone writes everything else of the build itself.",
          "type": "string"
        },
        "text": {
          "description": "The task in a few sentences: what an agent a person starts from WebCyclone for the port gets too.",
          "type": "string"
        },
        "uncovered": {
          "description": "The handlers of `handlers` no recording calls: record a scenario that reaches each — an event too, also one the\nTypeScript does not listen to: a change of the setting calls it all the same. A version in Rust is turned on\nonly when none is left.",
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "written": {
          "description": "The files written into `sources` as the start of the port, relative to it; empty when they were there.",
          "items": {
            "type": "string"
          },
          "type": "array"
        }
      },
      "required": [
        "text",
        "snapshot",
        "modules",
        "recordings",
        "handlers",
        "uncovered",
        "sources",
        "written",
        "rules",
        "next"
      ],
      "type": "object"
    }
  },
  "required": [
    "plugin",
    "task"
  ],
  "title": "PluginsPortAnswer",
  "type": "object"
}
```

### `plugins.port-check`

Compiles the sources in Rust of a plugin and answers the messages of the compiler with their places.

Compiles a copy of `rust/src/` of the folder of the plugin as the build of its version in Rust does, without making the module: in the sandbox of the system, without the network, with the compiler WebCyclone installed, stopped after 60 seconds of the processor, 1 GiB of memory or 10 minutes on the clock (`port.build-stopped`). The answer is `build`: `passed`, and each message with its level, its code (`E0308`), its place in the folder of the plugin (`rust/src/lib.rs`, line and column from 1), what it says at the place and its hints, with the text to put there when the compiler has one. Nothing is written, and the plugin runs on as it did. What the computer lacks is not installed through the control API: the compiler (`port.toolchain-missing`) waits for the person; without the sandbox of the system nothing is compiled (`port.no-sandbox`).

- Kind: acts: compiles the sources in Rust of a plugin in the sandbox of the system; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 1 MiB, 120 s.
- Since: 0.10.0.
- Errors: `plugin.not-found`, `plugin.built-in`, `plugin.not-now`, `port.no-project`, `port.toolchain-missing`, `port.no-sandbox`, `port.build-stopped`, `port.build-failed`.

Example: `webcyclone ctl plugins.port-check --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "build": {
    "messages": [
      {
        "code": "E0433",
        "hints": [
          {
            "level": "help",
            "message": "there is a crate or module with a similar name",
            "place": {
              "column": 9,
              "end_column": 21,
              "end_line": 17,
              "line": 17,
              "path": "rust/src/lib.rs"
            },
            "replacement": "notifications"
          }
        ],
        "level": "error",
        "message": "cannot find module or crate `notifcations` in this scope",
        "place": {
          "column": 9,
          "end_column": 21,
          "end_line": 17,
          "line": 17,
          "path": "rust/src/lib.rs"
        }
      }
    ],
    "passed": false
  },
  "plugin": "acme.word-count"
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "plugin": {
      "description": "The id of a plugin.",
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
  "title": "PluginInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "What the check of the sources found.",
  "properties": {
    "build": {
      "description": "What the compiler said of the sources in Rust of a plugin.",
      "properties": {
        "messages": {
          "description": "The messages of the compiler, the errors first, each in the order it said them; at most 50.",
          "items": {
            "description": "A message of the compiler of Rust.",
            "properties": {
              "code": {
                "description": "Its code, such as `E0308`; absent for a message without one.",
                "type": [
                  "string",
                  "null"
                ]
              },
              "hints": {
                "description": "Its notes and hints.",
                "items": {
                  "description": "A note or a hint of a message of the compiler.",
                  "properties": {
                    "level": {
                      "enum": [
                        "error",
                        "warning",
                        "note",
                        "help"
                      ],
                      "type": "string"
                    },
                    "message": {
                      "type": "string"
                    },
                    "place": {
                      "description": "A place in the sources of a plugin, as the compiler counts: lines and columns from 1, columns in characters.",
                      "properties": {
                        "column": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "end_column": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "end_line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "path": {
                          "description": "Relative to the folder of the plugin: `rust/src/lib.rs`.",
                          "type": "string"
                        }
                      },
                      "required": [
                        "path",
                        "line",
                        "column",
                        "end_line",
                        "end_column"
                      ],
                      "type": [
                        "object",
                        "null"
                      ]
                    },
                    "replacement": {
                      "description": "The text the compiler suggests putting in place of `place`.",
                      "type": [
                        "string",
                        "null"
                      ]
                    }
                  },
                  "required": [
                    "level",
                    "message"
                  ],
                  "type": "object"
                },
                "type": "array"
              },
              "label": {
                "description": "What the compiler says at the place: \"expected `u32`, found `String`\".",
                "type": [
                  "string",
                  "null"
                ]
              },
              "level": {
                "enum": [
                  "error",
                  "warning",
                  "note",
                  "help"
                ],
                "type": "string"
              },
              "message": {
                "type": "string"
              },
              "place": {
                "description": "Where, in the sources of the plugin; absent for a message of no place, such as a call of a function no file\ndefines.",
                "properties": {
                  "column": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "end_column": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "end_line": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "line": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "path": {
                    "description": "Relative to the folder of the plugin: `rust/src/lib.rs`.",
                    "type": "string"
                  }
                },
                "required": [
                  "path",
                  "line",
                  "column",
                  "end_line",
                  "end_column"
                ],
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "level",
              "message",
              "hints"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "not_shown": {
          "description": "The messages that are not in `messages`: past the limit of an answer.",
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        },
        "passed": {
          "description": "The sources compile: no message of the level `error`.",
          "type": "boolean"
        }
      },
      "required": [
        "passed",
        "messages"
      ],
      "type": "object"
    },
    "plugin": {
      "type": "string"
    }
  },
  "required": [
    "plugin",
    "build"
  ],
  "title": "PluginsPortCheckAnswer",
  "type": "object"
}
```

### `plugins.port-activate`

Builds the version in Rust of a plugin, replays every recording against it, turns it on only when all pass.

For a frozen global plugin with `rust/src/`. Builds the module as `plugins.port-check` compiles, then replays every recording of the plugin against it in a new instance, as `plugins.test` does. The version in Rust is turned on only when the module built, every handler of the start of the port — the ones its contributions reach — is called by a recording and no recording differs: then it runs in place of the TypeScript without a restart — the instance of the TypeScript ends first, so what the plugin keeps in memory starts anew — and the module and the mark of what was checked are written into its folder (`change`), for the person and for another computer: WebCyclone turns on only what its own gate passed, so a module brought from elsewhere is replayed again first. Every recording is replayed against the frozen TypeScript first: one it does not pass was made on other code than its snapshot and checks nothing. Otherwise `active` is false, `refused` says why and the TypeScript runs on: `port.build-failed` with the messages in `build`, `port.build-stopped`, `port.uncovered-handlers` with `uncovered`, `port.recording-of-other-code` with the replays of the frozen TypeScript in `recordings`, `port.replay-differs` with each difference in `recordings`, read as the ones of `plugins.test`, `plugin.module-refused`. Without recordings nothing is built (`recording.none`). The gate checks an honest port on the recorded scenarios, not a proof: what the version in Rust does on inputs no recording has, or otherwise when it is not replayed, is not checked — tell the person to read `rust/src/` when they did not write the port themselves. A module that failed in its work before is turned on again all the same, and `failed_before` says why it failed. The version in Rust runs until the plugin changes — its snapshot, its sources in Rust, the version of WebCyclone: `port.state` `stale` — or fails in its work: `fell-back`, and its TypeScript runs again by itself. `changes.rollback` of `change` turns it off. A refusal of the gate is an answer, never an error of the call: `active` is false and `refused` has the code. An error of the call means the gate did not get as far: the plugin (`plugin.not-found`, `plugin.not-frozen`, `control.project-plugin`, `port.no-project`), its recordings (`recording.*`), the computer (`port.toolchain-missing`, `port.no-sandbox`) or the disk of WebCyclone (`port.build-failed` that says so). The version in Rust is code you wrote: once it is on, the plugin no longer gets the clipboard and the secrets the person allowed it until they answer again, as after any change of its code by an agent.

- Kind: acts: compiles the sources in Rust of a plugin in the sandbox of the system, replays recordings in a new instance, the folder of a global plugin, loads the code of a plugin again; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 MiB, 360 s.
- Since: 0.10.0.
- Errors: `plugin.not-found`, `plugin.built-in`, `control.project-plugin`, `plugin.not-now`, `plugin.not-frozen`, `port.no-project`, `recording.none`, `recording.invalid`, `recording.other-version`, `recording.too-large`, `recording.outside`, `recording.too-many`, `port.toolchain-missing`, `port.no-sandbox`, `port.build-failed` and the refusals of the repository.

Example: `webcyclone ctl plugins.port-activate --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "active": false,
  "build": {
    "messages": [],
    "passed": true
  },
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 3,
      "code_microseconds": 610,
      "errors": 0,
      "memory_bytes": 1048576,
      "reloads": 1,
      "total_microseconds": 1840,
      "worst_microseconds": 1210
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count",
    "frozen": true,
    "id": "acme.word-count",
    "name": "Word Count",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "project"
    },
    "problems": [],
    "state": "running",
    "version": "0.1.0"
  },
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
  ],
  "refused": {
    "code": "port.replay-differs",
    "expected": "a version in Rust that does what the recordings have",
    "fix": "make the sources in Rust do what the TypeScript did at each difference, then turn it on again",
    "message": "the version in Rust differs from 1 recording of 1",
    "place": "plugin acme.word-count, recordings/count-words.json"
  },
  "uncovered": []
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "plugin": {
      "description": "The id of a plugin.",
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
  "title": "PluginInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "What became of turning the version in Rust of a plugin on.",
  "properties": {
    "active": {
      "description": "Its version in Rust runs now.",
      "type": "boolean"
    },
    "build": {
      "description": "What the compiler said when it built the module: the warnings too.",
      "properties": {
        "messages": {
          "description": "The messages of the compiler, the errors first, each in the order it said them; at most 50.",
          "items": {
            "description": "A message of the compiler of Rust.",
            "properties": {
              "code": {
                "description": "Its code, such as `E0308`; absent for a message without one.",
                "type": [
                  "string",
                  "null"
                ]
              },
              "hints": {
                "description": "Its notes and hints.",
                "items": {
                  "description": "A note or a hint of a message of the compiler.",
                  "properties": {
                    "level": {
                      "enum": [
                        "error",
                        "warning",
                        "note",
                        "help"
                      ],
                      "type": "string"
                    },
                    "message": {
                      "type": "string"
                    },
                    "place": {
                      "description": "A place in the sources of a plugin, as the compiler counts: lines and columns from 1, columns in characters.",
                      "properties": {
                        "column": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "end_column": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "end_line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "path": {
                          "description": "Relative to the folder of the plugin: `rust/src/lib.rs`.",
                          "type": "string"
                        }
                      },
                      "required": [
                        "path",
                        "line",
                        "column",
                        "end_line",
                        "end_column"
                      ],
                      "type": [
                        "object",
                        "null"
                      ]
                    },
                    "replacement": {
                      "description": "The text the compiler suggests putting in place of `place`.",
                      "type": [
                        "string",
                        "null"
                      ]
                    }
                  },
                  "required": [
                    "level",
                    "message"
                  ],
                  "type": "object"
                },
                "type": "array"
              },
              "label": {
                "description": "What the compiler says at the place: \"expected `u32`, found `String`\".",
                "type": [
                  "string",
                  "null"
                ]
              },
              "level": {
                "enum": [
                  "error",
                  "warning",
                  "note",
                  "help"
                ],
                "type": "string"
              },
              "message": {
                "type": "string"
              },
              "place": {
                "description": "Where, in the sources of the plugin; absent for a message of no place, such as a call of a function no file\ndefines.",
                "properties": {
                  "column": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "end_column": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "end_line": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "line": {
                    "maximum": 4294967295,
                    "minimum": 0,
                    "type": "integer"
                  },
                  "path": {
                    "description": "Relative to the folder of the plugin: `rust/src/lib.rs`.",
                    "type": "string"
                  }
                },
                "required": [
                  "path",
                  "line",
                  "column",
                  "end_line",
                  "end_column"
                ],
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "level",
              "message",
              "hints"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "not_shown": {
          "description": "The messages that are not in `messages`: past the limit of an answer.",
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        },
        "passed": {
          "description": "The sources compile: no message of the level `error`.",
          "type": "boolean"
        }
      },
      "required": [
        "passed",
        "messages"
      ],
      "type": "object"
    },
    "change": {
      "description": "The change of the repository of the configuration — the module and the mark of what was checked, written into\nits folder —: what `changes.rollback` takes, and the TypeScript runs again. Absent when nothing was written.",
      "type": [
        "string",
        "null"
      ]
    },
    "failed_before": {
      "description": "When it was turned on: this same module failed in its work before and its TypeScript ran again (`fell-back`) —\nwhy, as `port.reason` said it. Its sources did not change since: it may fail again the same way. Absent otherwise.",
      "properties": {
        "code": {
          "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
          "type": "string"
        },
        "expected": {
          "description": "What was expected instead.",
          "type": "string"
        },
        "fix": {
          "description": "How to fix it.",
          "type": "string"
        },
        "message": {
          "description": "What happened.",
          "type": "string"
        },
        "place": {
          "description": "Where it happened: `method plugins.reload, params.plugin`.",
          "type": "string"
        },
        "source": {
          "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
          "properties": {
            "path": {
              "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
              "type": "string"
            },
            "position": {
              "additionalProperties": false,
              "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
              "properties": {
                "character": {
                  "description": "UTF-16 code units from the start of the line.",
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                },
                "line": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                }
              },
              "required": [
                "line",
                "character"
              ],
              "type": "object"
            }
          },
          "required": [
            "path",
            "position"
          ],
          "type": [
            "object",
            "null"
          ]
        }
      },
      "required": [
        "code",
        "place",
        "message",
        "expected",
        "fix"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "plugin": {
      "description": "As `plugins.list` gives it now: `port.state` is `active` when it was turned on.",
      "properties": {
        "account": {
          "description": "What the calls of the handlers of a plugin cost since it was registered in the project.",
          "properties": {
            "busiest_code_microseconds": {
              "description": "Of a third-party plugin: the most of `code_microseconds` within ten seconds since it was registered in the\nproject — the measure the threshold of a suggested port compares (`port.state` `suggested`).",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "calls": {
              "minimum": 0,
              "type": "integer"
            },
            "code_microseconds": {
              "description": "Of a third-party plugin: how long its instances ran, every version of its code together — its code, the values\nit passes converted, the services that answer at once —, without the waits for a service or for the\ninstance. What a faster form of the same code could win; `total_microseconds` has the waits too.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "errors": {
              "description": "The calls that ended with an error, a panic or a timeout.",
              "minimum": 0,
              "type": "integer"
            },
            "last_error": {
              "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "memory_bytes": {
              "description": "Of the instance of a third-party plugin whose code is loaded.",
              "minimum": 0,
              "type": [
                "integer",
                "null"
              ]
            },
            "reloads": {
              "description": "How many times a new version of its code replaced the one that answered.",
              "minimum": 0,
              "type": "integer"
            },
            "total_microseconds": {
              "minimum": 0,
              "type": "integer"
            },
            "worst_microseconds": {
              "minimum": 0,
              "type": "integer"
            }
          },
          "required": [
            "calls",
            "errors",
            "total_microseconds",
            "worst_microseconds",
            "reloads"
          ],
          "type": "object"
        },
        "asking": {
          "description": "A person is being asked about its permissions now.",
          "type": "boolean"
        },
        "draft_differs": {
          "description": "Frozen, and its sources were edited since.",
          "type": "boolean"
        },
        "error": {
          "description": "Why it failed, with the place in its files: for the state `failed`.",
          "properties": {
            "code": {
              "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
              "type": "string"
            },
            "expected": {
              "description": "What was expected instead.",
              "type": "string"
            },
            "fix": {
              "description": "How to fix it.",
              "type": "string"
            },
            "message": {
              "description": "What happened.",
              "type": "string"
            },
            "place": {
              "description": "Where it happened: `method plugins.reload, params.plugin`.",
              "type": "string"
            },
            "source": {
              "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
              "properties": {
                "path": {
                  "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                  "type": "string"
                },
                "position": {
                  "additionalProperties": false,
                  "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                  "properties": {
                    "character": {
                      "description": "UTF-16 code units from the start of the line.",
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "line": {
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    }
                  },
                  "required": [
                    "line",
                    "character"
                  ],
                  "type": "object"
                }
              },
              "required": [
                "path",
                "position"
              ],
              "type": [
                "object",
                "null"
              ]
            }
          },
          "required": [
            "code",
            "place",
            "message",
            "expected",
            "fix"
          ],
          "type": [
            "object",
            "null"
          ]
        },
        "folder": {
          "description": "The folder of a third-party plugin, absolute.",
          "type": [
            "string",
            "null"
          ]
        },
        "frozen": {
          "description": "It runs from its snapshot `frozen/`.",
          "type": "boolean"
        },
        "id": {
          "description": "`<author>.<name>` of a third-party plugin, one word of a built-in one.",
          "type": "string"
        },
        "name": {
          "description": "In the language of the interface; the id while its manifest is not read.",
          "type": "string"
        },
        "origin": {
          "description": "Where a plugin comes from.",
          "oneOf": [
            {
              "const": "built-in",
              "description": "A part of the application.",
              "type": "string"
            },
            {
              "const": "global",
              "description": "The folder of the settings: in every project.",
              "type": "string"
            },
            {
              "const": "project",
              "description": "`.webcyclone/plugins` of the project, while it is trusted.",
              "type": "string"
            }
          ]
        },
        "owner": {
          "description": "A plugin the application made for another one, such as the client of a language server a plugin\ndescribes: the id of that one.",
          "type": [
            "string",
            "null"
          ]
        },
        "permissions": {
          "description": "What a third-party plugin asks for, as the question to the person says it.",
          "items": {
            "description": "One thing a plugin asks to be allowed.",
            "properties": {
              "dangerous": {
                "description": "It reaches beyond the project or runs any code.",
                "type": "boolean"
              },
              "granted": {
                "description": "The person allowed it.",
                "type": "boolean"
              },
              "new": {
                "description": "The person has not answered for it yet.",
                "type": "boolean"
              },
              "text": {
                "description": "As the question says it: \"Read the files of the project\".",
                "type": "string"
              }
            },
            "required": [
              "text",
              "granted",
              "new",
              "dangerous"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "port": {
          "description": "What became of its version in Rust: a faster form of the same plugin, built from `rust/src/` of its folder and\nturned on only when it replays every recording of the plugin as its frozen TypeScript did.",
          "properties": {
            "reason": {
              "description": "Why, for `stale` — what changed since it was checked — and for `fell-back` — the error its call ended with,\nwith its place in `rust/src/` in `source` when there is one.",
              "properties": {
                "code": {
                  "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                  "type": "string"
                },
                "expected": {
                  "description": "What was expected instead.",
                  "type": "string"
                },
                "fix": {
                  "description": "How to fix it.",
                  "type": "string"
                },
                "message": {
                  "description": "What happened.",
                  "type": "string"
                },
                "place": {
                  "description": "Where it happened: `method plugins.reload, params.plugin`.",
                  "type": "string"
                },
                "source": {
                  "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                  "properties": {
                    "path": {
                      "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                      "type": "string"
                    },
                    "position": {
                      "additionalProperties": false,
                      "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                      "properties": {
                        "character": {
                          "description": "UTF-16 code units from the start of the line.",
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "maximum": 4294967295,
                          "minimum": 0,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "line",
                        "character"
                      ],
                      "type": "object"
                    }
                  },
                  "required": [
                    "path",
                    "position"
                  ],
                  "type": [
                    "object",
                    "null"
                  ]
                }
              },
              "required": [
                "code",
                "place",
                "message",
                "expected",
                "fix"
              ],
              "type": [
                "object",
                "null"
              ]
            },
            "state": {
              "description": "Where the port of a plugin to Rust is.",
              "oneOf": [
                {
                  "const": "none",
                  "description": "No port: no `rust/` in its folder. So are a built-in plugin and one whose folder is not read.",
                  "type": "string"
                },
                {
                  "const": "suggested",
                  "description": "No port yet, and its own code was busy: within some ten seconds it ran at least the milliseconds of the setting\n`plugins.port-threshold`, without the waits for services. A port would make it faster. Any frozen plugin may be\nported; this marks the ones it would help.",
                  "type": "string"
                },
                {
                  "const": "project",
                  "description": "`rust/` is in its folder, and no version in Rust runs: its TypeScript does.",
                  "type": "string"
                },
                {
                  "const": "active",
                  "description": "Its version in Rust runs in place of its TypeScript, which waits as the version to go back to.",
                  "type": "string"
                },
                {
                  "const": "stale",
                  "description": "Its version in Rust was checked against what the plugin is no more — another snapshot of the TypeScript,\nedited sources, another version of the contract: its TypeScript runs; `reason` says what changed.",
                  "type": "string"
                },
                {
                  "const": "fell-back",
                  "description": "Its version in Rust failed in its work and WebCyclone went back to its TypeScript by itself: `reason` is why.\nIt is not turned on again by itself, also after a restart.",
                  "type": "string"
                }
              ]
            }
          },
          "required": [
            "state"
          ],
          "type": "object"
        },
        "problems": {
          "description": "What is wrong while it works on: a new version that does not load while the one before answers, a\nhandler its contributions need that its code does not have.",
          "items": {
            "description": "An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same\n`ApiError` as in the contract of plugins.",
            "properties": {
              "code": {
                "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
                "type": "string"
              },
              "expected": {
                "description": "What was expected instead.",
                "type": "string"
              },
              "fix": {
                "description": "How to fix it.",
                "type": "string"
              },
              "message": {
                "description": "What happened.",
                "type": "string"
              },
              "place": {
                "description": "Where it happened: `method plugins.reload, params.plugin`.",
                "type": "string"
              },
              "source": {
                "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
                "properties": {
                  "path": {
                    "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                    "type": "string"
                  },
                  "position": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  }
                },
                "required": [
                  "path",
                  "position"
                ],
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "code",
              "place",
              "message",
              "expected",
              "fix"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "state": {
          "description": "Where a plugin is in its life.",
          "oneOf": [
            {
              "const": "found",
              "description": "Its folder is found; its manifest is being read.",
              "type": "string"
            },
            {
              "const": "sleeping",
              "description": "Registered; none of its code has run. The first event that needs it wakes it.",
              "type": "string"
            },
            {
              "const": "waits-for-window",
              "description": "Registered, and the window of the project has not drawn its first frame: no code of a third-party plugin\nruns before it, and a call that needs its code is refused with `plugin.not-now` after a few seconds. Call\nagain later; if it stays so, ask the person to show the window of the project.",
              "type": "string"
            },
            {
              "const": "running",
              "description": "Its code is loaded and answers.",
              "type": "string"
            },
            {
              "const": "waits-for-permissions",
              "description": "It asks for permissions and the person has not answered: nothing of it runs. Only a person answers, in\nWebCyclone.",
              "type": "string"
            },
            {
              "const": "failed",
              "description": "It cannot be registered or its code cannot be loaded: see `error`.",
              "type": "string"
            },
            {
              "const": "disabled",
              "description": "A person turned it off. Only a person turns it on.",
              "type": "string"
            },
            {
              "const": "safe-mode",
              "description": "WebCyclone runs with `--safe-mode`.",
              "type": "string"
            },
            {
              "const": "untrusted-project",
              "description": "A plugin of a project that is not trusted.",
              "type": "string"
            }
          ]
        },
        "version": {
          "description": "Absent while its manifest is not read.",
          "type": [
            "string",
            "null"
          ]
        }
      },
      "required": [
        "id",
        "name",
        "origin",
        "state",
        "frozen",
        "draft_differs",
        "problems",
        "permissions",
        "asking",
        "account",
        "port"
      ],
      "type": "object"
    },
    "recordings": {
      "description": "Each recording replayed against the version in Rust, as `plugins.test` gives them; with\n`port.recording-of-other-code`, the ones its frozen TypeScript does not pass, replayed against it; empty when it\ndid not get as far.",
      "items": {
        "description": "One recording replayed against the current code of the plugin.",
        "properties": {
          "calls": {
            "description": "The calls into the plugin the recording has, `activate` and `reload` too.",
            "maximum": 4294967295,
            "minimum": 0,
            "type": "integer"
          },
          "differences": {
            "description": "Each one, in the order found: at most 20 a recording and what fits into the answer, the one that says where the\nreplay stopped always; `not_shown` counts the rest. One difference does not hide the next.",
            "items": {
              "description": "Where the plugin did something other than the recording has.",
              "properties": {
                "call": {
                  "description": "The number of the call into the plugin in `calls` of the recording, from 0.",
                  "maximum": 4294967295,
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
                  "maximum": 4294967295,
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
                  "maximum": 4294967295,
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
            "maximum": 4294967295,
            "minimum": 0,
            "type": "integer"
          },
          "passed": {
            "type": "boolean"
          },
          "replayed": {
            "description": "The ones replayed: all of them, unless the replay stopped — then its last difference is `stopped`.",
            "maximum": 4294967295,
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
    },
    "refused": {
      "description": "Why it was not turned on, absent when it was: `port.build-failed` — the messages are in `build` —,\n`port.build-stopped`, `port.uncovered-handlers` — the handlers are in `uncovered` —,\n`port.recording-of-other-code` — the recordings its frozen TypeScript does not pass are in `recordings` —,\n`port.replay-differs` — the differences are in `recordings` —, `plugin.module-refused`, `port.stale` when the\nplugin changed while it was checked. Its TypeScript runs then.",
      "properties": {
        "code": {
          "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
          "type": "string"
        },
        "expected": {
          "description": "What was expected instead.",
          "type": "string"
        },
        "fix": {
          "description": "How to fix it.",
          "type": "string"
        },
        "message": {
          "description": "What happened.",
          "type": "string"
        },
        "place": {
          "description": "Where it happened: `method plugins.reload, params.plugin`.",
          "type": "string"
        },
        "source": {
          "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
          "properties": {
            "path": {
              "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
              "type": "string"
            },
            "position": {
              "additionalProperties": false,
              "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
              "properties": {
                "character": {
                  "description": "UTF-16 code units from the start of the line.",
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                },
                "line": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                }
              },
              "required": [
                "line",
                "character"
              ],
              "type": "object"
            }
          },
          "required": [
            "path",
            "position"
          ],
          "type": [
            "object",
            "null"
          ]
        }
      },
      "required": [
        "code",
        "place",
        "message",
        "expected",
        "fix"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "uncovered": {
      "description": "The handlers of the start of its port — the ones its contributions reach, as `plugins.port` names them — that no\nrecording calls.",
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "plugin",
    "active",
    "build",
    "uncovered",
    "recordings"
  ],
  "title": "PluginsPortActivateAnswer",
  "type": "object"
}
```

### `plugins.port-info`

The port of a plugin in detail: its state and why, what was checked, handlers no recording calls, the computer.

What `plugins.list` says of the port of the plugin, and more: `rust/src/` of its folder; what the gate checked when it turned the version in Rust on last — the fingerprints of the snapshot and of the sources, the module, the versions of the contract and of the compiler, the recordings —; the handlers of the start of the port that no recording calls, which keep the version in Rust off; what the computer has for a port: the compiler of WebCyclone and the sandbox of the system. What is missing only the person installs, in WebCyclone. Reading changes nothing.

- Kind: reads the process, the plugins, the recordings of a plugin.
- Scope: of a project.
- Limits: request 4 KiB, answer 64 KiB, 10 s.
- Since: 0.10.0.
- Errors: `plugin.not-found`, `plugin.built-in`.

Example: `webcyclone ctl plugins.port-info --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "checked": {
    "compiler": "1.100.0",
    "contract": "0.4.3",
    "module": "5e0f7c1d9a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5",
    "recordings": [
      "count-words"
    ],
    "snapshot": "9c1f0e2b7a3d4c55",
    "sources": "41aa07e9c2d3b810"
  },
  "machine": {
    "compiler": "installed",
    "sandbox": true
  },
  "plugin": "acme.word-count",
  "port": {
    "reason": {
      "code": "plugin.trap",
      "expected": "a call that returns",
      "fix": "return an error instead of the panic",
      "message": "panicked at rust/src/lib.rs:33:32: index out of bounds",
      "place": "plugin acme.word-count, command acme.word-count.count",
      "source": {
        "path": "rust/src/lib.rs",
        "position": {
          "character": 31,
          "line": 32
        }
      }
    },
    "state": "fell-back"
  },
  "sources": "/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count/rust/src",
  "uncovered": []
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "plugin": {
      "description": "The id of a plugin.",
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
  "title": "PluginInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The port of one plugin in detail.",
  "properties": {
    "checked": {
      "description": "What was checked when its version in Rust was turned on last; absent before.",
      "properties": {
        "compiler": {
          "description": "The version of the compiler of Rust that built it.",
          "type": "string"
        },
        "contract": {
          "description": "The version of the contract of plugins it was built for.",
          "type": "string"
        },
        "module": {
          "description": "The sha256 of the module, in hex.",
          "type": "string"
        },
        "recordings": {
          "description": "The recordings it replayed, by name.",
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "snapshot": {
          "description": "The fingerprint of the snapshot of the TypeScript it was compared with.",
          "type": "string"
        },
        "sources": {
          "description": "The fingerprint of the sources in `rust/src/` it was built from.",
          "type": "string"
        }
      },
      "required": [
        "snapshot",
        "sources",
        "module",
        "contract",
        "compiler",
        "recordings"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "machine": {
      "description": "What this computer has for a port.",
      "properties": {
        "compiler": {
          "description": "The compiler of Rust that WebCyclone builds ports with.",
          "oneOf": [
            {
              "enum": [
                "installed"
              ],
              "type": "string"
            },
            {
              "const": "missing",
              "description": "Not installed: it is downloaded once, when a person allows it.",
              "type": "string"
            },
            {
              "const": "downloading",
              "description": "Being downloaded now.",
              "type": "string"
            }
          ]
        },
        "sandbox": {
          "description": "The sandbox of the system that every build runs in works.",
          "type": "boolean"
        }
      },
      "required": [
        "compiler",
        "sandbox"
      ],
      "type": "object"
    },
    "plugin": {
      "type": "string"
    },
    "port": {
      "description": "As `plugins.list` gives it.",
      "properties": {
        "reason": {
          "description": "Why, for `stale` — what changed since it was checked — and for `fell-back` — the error its call ended with,\nwith its place in `rust/src/` in `source` when there is one.",
          "properties": {
            "code": {
              "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
              "type": "string"
            },
            "expected": {
              "description": "What was expected instead.",
              "type": "string"
            },
            "fix": {
              "description": "How to fix it.",
              "type": "string"
            },
            "message": {
              "description": "What happened.",
              "type": "string"
            },
            "place": {
              "description": "Where it happened: `method plugins.reload, params.plugin`.",
              "type": "string"
            },
            "source": {
              "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
              "properties": {
                "path": {
                  "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
                  "type": "string"
                },
                "position": {
                  "additionalProperties": false,
                  "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                  "properties": {
                    "character": {
                      "description": "UTF-16 code units from the start of the line.",
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "line": {
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": "integer"
                    }
                  },
                  "required": [
                    "line",
                    "character"
                  ],
                  "type": "object"
                }
              },
              "required": [
                "path",
                "position"
              ],
              "type": [
                "object",
                "null"
              ]
            }
          },
          "required": [
            "code",
            "place",
            "message",
            "expected",
            "fix"
          ],
          "type": [
            "object",
            "null"
          ]
        },
        "state": {
          "description": "Where the port of a plugin to Rust is.",
          "oneOf": [
            {
              "const": "none",
              "description": "No port: no `rust/` in its folder. So are a built-in plugin and one whose folder is not read.",
              "type": "string"
            },
            {
              "const": "suggested",
              "description": "No port yet, and its own code was busy: within some ten seconds it ran at least the milliseconds of the setting\n`plugins.port-threshold`, without the waits for services. A port would make it faster. Any frozen plugin may be\nported; this marks the ones it would help.",
              "type": "string"
            },
            {
              "const": "project",
              "description": "`rust/` is in its folder, and no version in Rust runs: its TypeScript does.",
              "type": "string"
            },
            {
              "const": "active",
              "description": "Its version in Rust runs in place of its TypeScript, which waits as the version to go back to.",
              "type": "string"
            },
            {
              "const": "stale",
              "description": "Its version in Rust was checked against what the plugin is no more — another snapshot of the TypeScript,\nedited sources, another version of the contract: its TypeScript runs; `reason` says what changed.",
              "type": "string"
            },
            {
              "const": "fell-back",
              "description": "Its version in Rust failed in its work and WebCyclone went back to its TypeScript by itself: `reason` is why.\nIt is not turned on again by itself, also after a restart.",
              "type": "string"
            }
          ]
        }
      },
      "required": [
        "state"
      ],
      "type": "object"
    },
    "sources": {
      "description": "`rust/src/` of its folder, absolute; absent without a port.",
      "type": [
        "string",
        "null"
      ]
    },
    "uncovered": {
      "description": "The handlers of the start of its port that no recording calls, as `plugins.port` says them: its version in Rust\nis not turned on while one is. Empty for a plugin that is not frozen.",
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "plugin",
    "port",
    "uncovered",
    "machine"
  ],
  "title": "PluginsPortInfoAnswer",
  "type": "object"
}
```

### `tool-windows.content`

What a tool window of a third-party plugin shows the person: its elements, lines, rows or form.

Asks the plugin for the content as the window does when it draws it — `treeChildren`, `listItems`, `text`, `tableRows` or `form` of its `toolWindowHandler`, with the same limits — and answers what the window would show: labels on one line and cut past 500 UTF-16 code units, numbers of a table written as the window writes them, texts of `title-key` and labels of the plugin's strings in English, the selection of the person. Also in a window of a project the screen does not draw, where the window itself asks nothing. A tree is read a level at a time: `parent` names the node; a table, a list, a level and a text are read from `first`, `count` at a time; `truncated` says how many are left. When the window has nothing, `message` is what the person reads (`elements`, `rows` or `lines` empty); when the handler throws, `plugin_error` is its error and `message` what the window says. The window must be open: the window in front of its place (`tool-windows.hidden` names the command that shows it). Only a window of a third-party plugin of the project: the windows of WebCyclone are `plugin.built-in`. The handler runs as your call: it gets neither the clipboard nor the secrets, so a handler that reads them answers you other than it draws for the person. The content is asked anew: a plugin that changed its data without `toolWindows.refresh` answers the new one while the window still shows the old. A plugin that waits for permissions, for the window or loads is refused as its command is (`plugin.not-now`, `plugin.loading`); a handler past its 5 s or that traps is refused with its code. Reading shows, focuses, selects and scrolls nothing.

- Kind: reads what the third-party plugins show the person.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 MiB, 30 s.
- Since: 0.8.0.
- Errors: `tool-windows.unknown`, `tool-windows.hidden`, `tool-windows.wrong-content`, `plugin.built-in`, `plugin.not-now`, `plugin.loading`, `call.timeout`, `control.answer-too-large`.

Example: `webcyclone ctl tool-windows.content --json '{"window":"acme.sizes.table","count":2}'` answers

```json
{
  "columns": [
    {
      "id": "file",
      "kind": "text",
      "sortable": false,
      "title": "File"
    },
    {
      "id": "lines",
      "kind": "number",
      "sortable": true,
      "title": "Lines"
    }
  ],
  "first": 0,
  "kind": "table",
  "plugin": "acme.sizes",
  "rows": [
    {
      "cells": [
        {
          "text": "src/cart.ts"
        },
        {
          "text": "1,204"
        }
      ],
      "id": "src/cart.ts"
    },
    {
      "cells": [
        {
          "text": "src/index.ts"
        },
        {
          "text": "8"
        }
      ],
      "id": "src/index.ts"
    }
  ],
  "selected": "src/cart.ts",
  "sort": {
    "by": "lines",
    "descending": true
  },
  "title": "Sizes",
  "total": 3,
  "truncated": 1,
  "window": "acme.sizes.table"
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "count": {
      "default": null,
      "description": "How many to give from `first` on, 1 to 1000: 100 without it.",
      "maximum": 1000,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    },
    "first": {
      "default": null,
      "description": "The first element, row or line to give, from 0: 0 without it.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    },
    "parent": {
      "default": null,
      "description": "Of a tree: the id of the node whose children to read; without it, the top level. Only a tree has nodes with\nchildren.",
      "type": [
        "string",
        "null"
      ]
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "sort": {
      "additionalProperties": false,
      "default": null,
      "description": "Of a table: the rows in the order a click on the title of a sortable column gives. Without it, the order\nthe window shows now — the one the person chose, or the plugin's own.",
      "properties": {
        "by": {
          "description": "The id of a sortable column.",
          "type": "string"
        },
        "descending": {
          "type": "boolean"
        }
      },
      "required": [
        "by",
        "descending"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "window": {
      "description": "The id of the tool window: `id` of its `[[tool-window]]`, such as `acme.tasks.list`.",
      "type": "string"
    }
  },
  "required": [
    "window"
  ],
  "title": "ToolWindowsContentInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "What the window shows: one of `elements` (a tree or a list), `lines` (a text), `rows` with `columns` (a table),\n`form` (a form) — or, when there is nothing or the handler of the plugin failed, `message`, the text the person\nreads in the window instead, and `plugin_error`.",
  "properties": {
    "columns": {
      "description": "Of a table: its columns, in their order.",
      "items": {
        "description": "A column of a table.",
        "properties": {
          "id": {
            "type": "string"
          },
          "kind": {
            "enum": [
              "text",
              "number",
              "check",
              "icon"
            ],
            "type": "string"
          },
          "sortable": {
            "description": "A click on its title sorts by it.",
            "type": "boolean"
          },
          "title": {
            "description": "Its title in the language of the interface.",
            "type": "string"
          }
        },
        "required": [
          "id",
          "title",
          "kind",
          "sortable"
        ],
        "type": "object"
      },
      "type": [
        "array",
        "null"
      ]
    },
    "elements": {
      "description": "Of a tree or a list: the elements from `first` on, in the order the window shows them.",
      "items": {
        "description": "A tree node or a list item as the window shows it.",
        "properties": {
          "busy": {
            "description": "Something goes on: the window shows a busy mark instead of the icon.",
            "type": "boolean"
          },
          "check": {
            "description": "A check box before the label, and whether it is checked.",
            "type": [
              "boolean",
              "null"
            ]
          },
          "detail": {
            "description": "The gray text after the label.",
            "type": [
              "string",
              "null"
            ]
          },
          "expandable": {
            "description": "A tree node that may have children: read them with `parent`.",
            "type": "boolean"
          },
          "expanded": {
            "description": "The node is shown expanded: as the plugin asked, or as the person left it.",
            "type": "boolean"
          },
          "icon": {
            "description": "What the icon stands for: `file:<name>`, `directory`, `symbol:<kind>`, `severity:<severity>`, `action:<name>`.",
            "type": [
              "string",
              "null"
            ]
          },
          "id": {
            "type": "string"
          },
          "label": {
            "description": "On one line; of more than 500 UTF-16 code units a part around the first match, the rest `…`.",
            "type": "string"
          },
          "matches": {
            "description": "The parts of `label` in bold, in UTF-16 code units of the label as shown.",
            "items": {
              "description": "From `start` up to and not including `end`, in UTF-16 code units.",
              "properties": {
                "end": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                },
                "start": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                }
              },
              "required": [
                "start",
                "end"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "path": {
            "description": "The file or directory the node stands for.",
            "type": [
              "string",
              "null"
            ]
          }
        },
        "required": [
          "id",
          "label",
          "expandable",
          "expanded",
          "busy"
        ],
        "type": "object"
      },
      "type": [
        "array",
        "null"
      ]
    },
    "first": {
      "description": "The index of the first one given, from 0.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "form": {
      "description": "Of a form: its fields as the plugin gave them, and its button.",
      "properties": {
        "command": {
          "description": "The command the button runs with the fields.",
          "type": "string"
        },
        "fields": {
          "items": {
            "properties": {
              "choices": {
                "description": "Of a choice: the values and what the person reads for each.",
                "items": {
                  "properties": {
                    "label": {
                      "type": "string"
                    },
                    "value": {
                      "type": "string"
                    }
                  },
                  "required": [
                    "value",
                    "label"
                  ],
                  "type": "object"
                },
                "type": "array"
              },
              "description": {
                "type": [
                  "string",
                  "null"
                ]
              },
              "error": {
                "description": "Why the plugin did not take the value, under the field.",
                "type": [
                  "string",
                  "null"
                ]
              },
              "id": {
                "description": "The name of the argument of the command.",
                "type": "string"
              },
              "integer": {
                "description": "A number field of whole numbers only.",
                "type": "boolean"
              },
              "kind": {
                "enum": [
                  "text",
                  "number",
                  "check",
                  "choice"
                ],
                "type": "string"
              },
              "label": {
                "type": "string"
              },
              "max": {
                "type": [
                  "number",
                  "null"
                ]
              },
              "min": {
                "type": [
                  "number",
                  "null"
                ]
              },
              "placeholder": {
                "description": "The text in an empty text field.",
                "type": [
                  "string",
                  "null"
                ]
              },
              "required": {
                "type": "boolean"
              },
              "value": {
                "description": "The text of a text field, a number as typed, `true`/`false` of a check box, the value of a choice; absent when\nempty.",
                "type": [
                  "string",
                  "null"
                ]
              }
            },
            "required": [
              "id",
              "label",
              "required",
              "kind"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "submit": {
          "description": "The title of the button.",
          "type": "string"
        }
      },
      "required": [
        "fields",
        "submit",
        "command"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "kind": {
      "description": "The `content` of a `[[tool-window]]`.",
      "enum": [
        "tree",
        "list",
        "text",
        "table",
        "form"
      ],
      "type": "string"
    },
    "lines": {
      "description": "Of a text: its lines from `first` on.",
      "items": {
        "type": "string"
      },
      "type": [
        "array",
        "null"
      ]
    },
    "message": {
      "description": "What the person reads in the window instead of the content: that it is empty, or why it failed.",
      "type": [
        "string",
        "null"
      ]
    },
    "parent": {
      "description": "Of a tree: the node whose children `elements` are; absent for the top level.",
      "type": [
        "string",
        "null"
      ]
    },
    "plugin": {
      "description": "The id of the plugin of the window.",
      "type": "string"
    },
    "plugin_error": {
      "description": "The error the handler of the plugin answered, which the window shows instead of the content; `source` is the\nplace in the code of the plugin. Not `error`: a refusal of `ctl` is an object with `error`.",
      "properties": {
        "code": {
          "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
          "type": "string"
        },
        "expected": {
          "description": "What was expected instead.",
          "type": "string"
        },
        "fix": {
          "description": "How to fix it.",
          "type": "string"
        },
        "message": {
          "description": "What happened.",
          "type": "string"
        },
        "place": {
          "description": "Where it happened: `method plugins.reload, params.plugin`.",
          "type": "string"
        },
        "source": {
          "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
          "properties": {
            "path": {
              "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
              "type": "string"
            },
            "position": {
              "additionalProperties": false,
              "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
              "properties": {
                "character": {
                  "description": "UTF-16 code units from the start of the line.",
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                },
                "line": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                }
              },
              "required": [
                "line",
                "character"
              ],
              "type": "object"
            }
          },
          "required": [
            "path",
            "position"
          ],
          "type": [
            "object",
            "null"
          ]
        }
      },
      "required": [
        "code",
        "place",
        "message",
        "expected",
        "fix"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "rows": {
      "description": "Of a table: its rows from `first` on.",
      "items": {
        "description": "A row of a table: a cell for each column, in the order of the columns.",
        "properties": {
          "cells": {
            "items": {
              "description": "A cell as the window draws it: `text` for a text, a number as the window writes it (`12,345.5`) or the label of an\nicon; `check` for a check box. A cell of another kind than its column is drawn empty: neither.",
              "properties": {
                "check": {
                  "type": [
                    "boolean",
                    "null"
                  ]
                },
                "icon": {
                  "description": "Of a cell of an icon: what the icon stands for, as for an element.",
                  "type": [
                    "string",
                    "null"
                  ]
                },
                "text": {
                  "type": [
                    "string",
                    "null"
                  ]
                }
              },
              "type": "object"
            },
            "type": "array"
          },
          "id": {
            "type": "string"
          }
        },
        "required": [
          "id",
          "cells"
        ],
        "type": "object"
      },
      "type": [
        "array",
        "null"
      ]
    },
    "selected": {
      "description": "The id of the element or row the person selected, as the window has it; absent when nothing is selected or\nthe window has not shown its content yet.",
      "type": [
        "string",
        "null"
      ]
    },
    "sort": {
      "additionalProperties": false,
      "description": "Of a table: the order of `rows`; absent: the plugin's own.",
      "properties": {
        "by": {
          "description": "The id of a sortable column.",
          "type": "string"
        },
        "descending": {
          "type": "boolean"
        }
      },
      "required": [
        "by",
        "descending"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "title": {
      "description": "The title of the window, as its title and its button at the edge of the window show it.",
      "type": "string"
    },
    "total": {
      "description": "How many elements of the level or of the list, lines of the text or rows of the table there are in all.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    },
    "truncated": {
      "description": "How many after the ones given were left out: past `count`, or past the size of an answer (4 MiB). Read them\nwith a later `first`.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "window": {
      "type": "string"
    }
  },
  "required": [
    "window",
    "plugin",
    "title",
    "kind",
    "first",
    "truncated"
  ],
  "title": "ToolWindowsContentAnswer",
  "type": "object"
}
```

### `tool-windows.event`

Tells the plugin of a tool window what a person does with an element: Enter, a selection, a node opened, a check box.

Calls `event` of the `toolWindowHandler` of the plugin as the window calls it when a person acts on an element: `activated` — Enter or a double click —, `selected` — the selection moved to it —, `expanded` — a node of a tree opened —, `checked` — a check box, with `checked` and, in a table, `cell` —, with the limit of an event, 50 ms. `element` is the id of an element, a row or a node as `tool-windows.content` gives it; it is passed as it is. The handler runs as your call, as a command of the plugin you run with `commands.execute`: it gets neither the clipboard nor the secrets, asks the person nothing and opens no file for them — a service that would is refused (`dialogs.not-asked`) — and what it starts is yours too. A recording of the plugin holds the call: this is how a recording reaches the events of a window that otherwise only a person makes. The window must be open, as for `tool-windows.content`; nothing in it is selected, opened or scrolled. When the handler answers an error, `plugin_error` is that error and the event was told all the same; a plugin that waits for permissions, for the window or loads is refused as its command is (`plugin.not-now`, `plugin.loading`), a handler past its limit or that traps with its code.

- Kind: acts: tells the plugin of a tool window what a person does with an element; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 16 KiB, 15 s.
- Since: 0.10.0.
- Errors: `tool-windows.unknown`, `tool-windows.hidden`, `tool-windows.wrong-content`, `control.invalid-params`, `plugin.built-in`, `plugin.not-now`, `plugin.loading`, `call.timeout`.

Example: `webcyclone ctl tool-windows.event --json '{"window":"acme.sizes.table","event":"activated","element":"src/cart.ts"}'` answers

```json
{
  "element": "src/cart.ts",
  "event": "activated",
  "milliseconds": 2,
  "plugin": "acme.sizes",
  "window": "acme.sizes.table"
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "description": "`tool-windows.event`: what a person does with an element of a tool window, told to its plugin.",
  "properties": {
    "cell": {
      "default": null,
      "description": "Of `checked` in a table: the id of the column of the check box; absent for a tree or a list.",
      "type": [
        "string",
        "null"
      ]
    },
    "checked": {
      "default": null,
      "description": "Of `checked`, and only of it: whether the box is checked now.",
      "type": [
        "boolean",
        "null"
      ]
    },
    "element": {
      "description": "The id of the element, the row or the node, as `tool-windows.content` gives it.",
      "type": "string"
    },
    "event": {
      "description": "What the person would do: `activated` — Enter or a double click —, `selected` — the selection moved to it —,\n`expanded` — a node of a tree opened —, `checked` — its check box checked or cleared.",
      "enum": [
        "activated",
        "selected",
        "expanded",
        "checked"
      ],
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "window": {
      "description": "The id of the tool window: `id` of its `[[tool-window]]`, such as `acme.tasks.list`.",
      "type": "string"
    }
  },
  "required": [
    "window",
    "event",
    "element"
  ],
  "title": "ToolWindowsEventInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The plugin was told; what its handler answered.",
  "properties": {
    "element": {
      "type": "string"
    },
    "event": {
      "description": "What a person does with an element of a tool window, as its plugin is told it (`event` of `toolWindowHandler`).",
      "enum": [
        "activated",
        "selected",
        "expanded",
        "checked"
      ],
      "type": "string"
    },
    "milliseconds": {
      "description": "How long the handler took, from the call to its answer.",
      "minimum": 0,
      "type": "integer"
    },
    "plugin": {
      "description": "The id of the plugin of the window.",
      "type": "string"
    },
    "plugin_error": {
      "description": "The error the handler of the plugin answered; `source` is the place in its code. The event was told all the\nsame, and a recording has it. Not `error`: a refusal of `ctl` is an object with `error`.",
      "properties": {
        "code": {
          "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
          "type": "string"
        },
        "expected": {
          "description": "What was expected instead.",
          "type": "string"
        },
        "fix": {
          "description": "How to fix it.",
          "type": "string"
        },
        "message": {
          "description": "What happened.",
          "type": "string"
        },
        "place": {
          "description": "Where it happened: `method plugins.reload, params.plugin`.",
          "type": "string"
        },
        "source": {
          "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
          "properties": {
            "path": {
              "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
              "type": "string"
            },
            "position": {
              "additionalProperties": false,
              "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
              "properties": {
                "character": {
                  "description": "UTF-16 code units from the start of the line.",
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                },
                "line": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                }
              },
              "required": [
                "line",
                "character"
              ],
              "type": "object"
            }
          },
          "required": [
            "path",
            "position"
          ],
          "type": [
            "object",
            "null"
          ]
        }
      },
      "required": [
        "code",
        "place",
        "message",
        "expected",
        "fix"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "window": {
      "type": "string"
    }
  },
  "required": [
    "window",
    "plugin",
    "event",
    "element",
    "milliseconds"
  ],
  "title": "ToolWindowsEventAnswer",
  "type": "object"
}
```

### `search.results`

Finds files, symbols and text in a project, or asks a search source of a third-party plugin.

Asks the source for `text` as Search Everywhere does on the tab of its kind (Find in Files for the kind `text`, with its options) — `search` of its `searchHandler`, with `limit` results at most — and answers the results in the order the palette shows them: the bigger `rank` first, labels cut past 500 UTF-16 code units. `target` is what choosing the result does — the file, the place in it, or the command with its arguments — as data: nothing is opened or run. The code of the source searches up to `seconds`; one still searching then is cancelled, as when the person types on, and `ended` is false. `plugin_error` is the error the source ended with; the results before it are kept, as the palette keeps them. The sources of WebCyclone that look through the project are `search.files` (files by a part of their names), `lsp.symbols` (functions, classes and other names of the whole project, by the language server) and `search.text` (lines of the files); a file outside of the project, or with passwords and keys, is not among their results. Its other sources are `plugin.built-in`. The search runs as your call: the code gets neither the clipboard nor the secrets. A plugin that waits for permissions, for the window or loads is refused as its command is (`plugin.not-now`, `plugin.loading`). Opens no palette and changes nothing.

- Kind: reads what the third-party plugins show the person, the code of the project.
- Scope: of a project.
- Limits: request 4 KiB, answer 1 MiB, 70 s.
- Since: 0.8.0.
- Errors: `search.unknown`, `plugin.built-in`, `plugin.not-now`, `plugin.loading`, `project.outside-root`.

Example: `webcyclone ctl search.results --json '{"source":"acme.scripts.find","text":"bui"}'` answers

```json
{
  "ended": true,
  "kind": "symbols",
  "plugin": "acme.scripts",
  "results": [
    {
      "detail": "package.json",
      "label": "build",
      "matches": [
        {
          "end": 3,
          "start": 0
        }
      ],
      "rank": 0,
      "target": {
        "kind": "location",
        "path": "package.json",
        "range": {
          "end": {
            "character": 10,
            "line": 4
          },
          "start": {
            "character": 5,
            "line": 4
          }
        }
      }
    }
  ],
  "source": "acme.scripts.find"
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "directory": {
      "default": null,
      "description": "For a source of the kind `text`, as Find in Files asks: only inside this directory of the project.",
      "type": [
        "string",
        "null"
      ]
    },
    "files": {
      "default": null,
      "description": "Masks of file names, such as `*.ts`; one that starts with `!` leaves files out.",
      "items": {
        "type": "string"
      },
      "type": [
        "array",
        "null"
      ]
    },
    "limit": {
      "default": null,
      "description": "How many results the source is asked for, 1 to 100: 100 without it, as on the tab of its kind; the tab \"All\"\nasks 8.",
      "maximum": 100,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    },
    "match_case": {
      "default": null,
      "type": [
        "boolean",
        "null"
      ]
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "regular_expression": {
      "default": null,
      "type": [
        "boolean",
        "null"
      ]
    },
    "seconds": {
      "default": null,
      "description": "How long the code of the source may search, 1 to 60 seconds: 10 without it. A source that has not ended by\nthen is cancelled, and the answer has what it gave, with `ended: false`.",
      "maximum": 60,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    },
    "source": {
      "description": "The id of the search source: `id` of its `[[search-source]]`, such as `acme.scripts.find`.",
      "type": "string"
    },
    "text": {
      "description": "What the person would type: not empty — for a source of the kind `text` it may be spaces.",
      "type": "string"
    },
    "whole_word": {
      "default": null,
      "type": [
        "boolean",
        "null"
      ]
    }
  },
  "required": [
    "source",
    "text"
  ],
  "title": "SearchResultsInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "What the source found, as the palette shows it.",
  "properties": {
    "ended": {
      "description": "The source ended within `seconds`.",
      "type": "boolean"
    },
    "kind": {
      "description": "The `kind` of the source: the tab of Search Everywhere that shows it, or Find in Files for `text`.",
      "enum": [
        "files",
        "symbols",
        "actions",
        "text"
      ],
      "type": "string"
    },
    "plugin": {
      "description": "The id of the plugin of the source.",
      "type": "string"
    },
    "plugin_error": {
      "description": "Why the source did not find everything: the error it ended with, which the palette notes under the results. Not\n`error`: a refusal of `ctl` is an object with `error`.",
      "properties": {
        "code": {
          "description": "`<area>.<reason>`, stable, never given to another error: `plugin.not-found`.",
          "type": "string"
        },
        "expected": {
          "description": "What was expected instead.",
          "type": "string"
        },
        "fix": {
          "description": "How to fix it.",
          "type": "string"
        },
        "message": {
          "description": "What happened.",
          "type": "string"
        },
        "place": {
          "description": "Where it happened: `method plugins.reload, params.plugin`.",
          "type": "string"
        },
        "source": {
          "description": "Where in the files of a third-party plugin: absent for an error of the control API itself.",
          "properties": {
            "path": {
              "description": "Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.",
              "type": "string"
            },
            "position": {
              "additionalProperties": false,
              "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
              "properties": {
                "character": {
                  "description": "UTF-16 code units from the start of the line.",
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                },
                "line": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                }
              },
              "required": [
                "line",
                "character"
              ],
              "type": "object"
            }
          },
          "required": [
            "path",
            "position"
          ],
          "type": [
            "object",
            "null"
          ]
        }
      },
      "required": [
        "code",
        "place",
        "message",
        "expected",
        "fix"
      ],
      "type": [
        "object",
        "null"
      ]
    },
    "results": {
      "description": "The bigger `rank` first; of equal ones, the one the source added first.",
      "items": {
        "description": "One result.",
        "properties": {
          "detail": {
            "type": [
              "string",
              "null"
            ]
          },
          "icon": {
            "description": "What the icon stands for: `file:<name>`, `directory`, `symbol:<kind>`, `severity:<severity>`, `action:<name>`.",
            "type": [
              "string",
              "null"
            ]
          },
          "label": {
            "description": "Of more than 500 UTF-16 code units a part around the first match, the rest `…`.",
            "type": "string"
          },
          "matches": {
            "description": "The parts of `label` that match, in UTF-16 code units.",
            "items": {
              "description": "From `start` up to and not including `end`, in UTF-16 code units.",
              "properties": {
                "end": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                },
                "start": {
                  "maximum": 4294967295,
                  "minimum": 0,
                  "type": "integer"
                }
              },
              "required": [
                "start",
                "end"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "rank": {
            "maximum": 2147483647,
            "minimum": -2147483648,
            "type": "integer"
          },
          "target": {
            "description": "What choosing it does.",
            "properties": {
              "arguments": {
                "items": {
                  "properties": {
                    "name": {
                      "type": "string"
                    },
                    "value": {
                      "anyOf": [
                        {
                          "type": "boolean"
                        },
                        {
                          "type": "integer"
                        },
                        {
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
                    }
                  },
                  "required": [
                    "name",
                    "value"
                  ],
                  "type": "object"
                },
                "type": "array"
              },
              "command": {
                "type": [
                  "string",
                  "null"
                ]
              },
              "kind": {
                "enum": [
                  "file",
                  "location",
                  "command"
                ],
                "type": "string"
              },
              "path": {
                "type": [
                  "string",
                  "null"
                ]
              },
              "range": {
                "additionalProperties": false,
                "description": "From `start` up to and not including `end`.",
                "properties": {
                  "end": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  },
                  "start": {
                    "additionalProperties": false,
                    "description": "A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.\nA person reads one more of each.",
                    "properties": {
                      "character": {
                        "description": "UTF-16 code units from the start of the line.",
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "maximum": 4294967295,
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "line",
                      "character"
                    ],
                    "type": "object"
                  }
                },
                "required": [
                  "start",
                  "end"
                ],
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "kind"
            ],
            "type": "object"
          }
        },
        "required": [
          "label",
          "rank",
          "target"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "source": {
      "type": "string"
    }
  },
  "required": [
    "source",
    "plugin",
    "kind",
    "results",
    "ended"
  ],
  "title": "SearchResultsAnswer",
  "type": "object"
}
```

### `notifications.list`

The notifications the person was shown about the third-party plugins of a project, the latest first.

What the plugins showed with `notifications.show`, and what WebCyclone showed about them — that a version of a plugin or its files do not work as they are set up ("Something does not work as it is set up", with the place and what to do), that plugins ask for permissions and wait for the person, that a plugin is recorded — each with its text as the person reads it, its severity, the time it was shown, whether it is still on the screen (`shown`), and its buttons by their titles with their commands. The history: also what was closed, hidden, gone by itself or taken back when a later version loaded without the error (100 of the plugins' and 100 of WebCyclone's). Only what is about third-party plugins of the project — a button may run a command only the person runs (`commands.list` says `closed`). The notifications of WebCyclone about anything else — files, version control, the project — are not given, and `plugin` naming a built-in plugin is `plugin.built-in`. Shows, hides and presses nothing.

- Kind: reads what the third-party plugins show the person.
- Scope: of a project.
- Limits: request 4 KiB, answer 1 MiB, 2 s.
- Since: 0.8.0.
- Errors: `plugin.not-found`, `plugin.built-in`.

Example: `webcyclone ctl notifications.list --json '{"plugin":"acme.word-count"}'` answers

```json
{
  "notifications": [
    {
      "actions": [],
      "by": "plugin",
      "id": "acme.word-count.counted",
      "plugins": [
        "acme.word-count"
      ],
      "severity": "information",
      "shown": false,
      "text": "The file has 120 words",
      "time": "2026-12-09T10:15:02Z"
    },
    {
      "actions": [],
      "by": "webcyclone",
      "plugins": [
        "acme.word-count"
      ],
      "severity": "error",
      "shown": false,
      "text": "plugin acme.word-count, src/main.ts: Expected ';' Correct the syntax at the place.",
      "time": "2026-12-09T10:14:40Z",
      "title": "Something does not work as it is set up"
    },
    {
      "actions": [
        {
          "command": "app.plugin-permissions",
          "title": "Review…"
        }
      ],
      "by": "webcyclone",
      "id": "app.plugins-ask",
      "plugins": [
        "acme.word-count"
      ],
      "severity": "information",
      "shown": true,
      "text": "Plugins ask for permissions: Word Count (acme.word-count, made by an agent)",
      "time": "2026-12-09T10:14:31Z"
    }
  ],
  "truncated": 0
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "count": {
      "default": null,
      "description": "The latest ones, at most this many, 1 to 200: 50 without it.",
      "maximum": 200,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    },
    "plugin": {
      "default": null,
      "description": "The id of a third-party plugin of the project: only what is about it. Without it: about every third-party\nplugin of the project.",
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
  "title": "NotificationsListInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "notifications": {
      "description": "The latest first.",
      "items": {
        "description": "A notification as the person saw it.",
        "properties": {
          "actions": {
            "description": "The buttons, the main one first: what the person reads, and the command a press runs.",
            "items": {
              "properties": {
                "command": {
                  "type": "string"
                },
                "title": {
                  "type": "string"
                }
              },
              "required": [
                "title",
                "command"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "by": {
            "description": "`plugin`: the plugin showed it (`notifications.show`); `webcyclone`: WebCyclone showed it about the plugin.",
            "enum": [
              "plugin",
              "webcyclone"
            ],
            "type": "string"
          },
          "id": {
            "description": "The id of the `[[notification]]` of the plugin, or of the notification of WebCyclone; absent for an error\nWebCyclone showed in its card of what does not work.",
            "type": [
              "string",
              "null"
            ]
          },
          "plugins": {
            "description": "The plugins it is about: the one that showed it, or the ones WebCyclone names in it.",
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "severity": {
            "enum": [
              "error",
              "warning",
              "information",
              "hint"
            ],
            "type": "string"
          },
          "shown": {
            "description": "It is on the screen now: not closed by the person, not hidden by the plugin, not gone by itself, not taken\nback by WebCyclone because a later version loaded without the error.",
            "type": "boolean"
          },
          "text": {
            "description": "The text as the person reads it, with its arguments.",
            "type": "string"
          },
          "time": {
            "description": "When it was shown: UTC, RFC 3339, to the second.",
            "type": "string"
          },
          "title": {
            "description": "The title of the card, when it has one.",
            "type": [
              "string",
              "null"
            ]
          }
        },
        "required": [
          "plugins",
          "by",
          "severity",
          "text",
          "time",
          "shown",
          "actions"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "truncated": {
      "description": "How many older ones were left out by `count`.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "notifications",
    "truncated"
  ],
  "title": "NotificationsListAnswer",
  "type": "object"
}
```

### `status-bar.items`

The items of the status bar of the third-party plugins of a project: what each shows and what a click runs.

What the status bar of the window of the project draws for the `[[status-item]]` of each third-party plugin: its text, tooltip and level as the person reads them, whether it shows anything now (`visible`) — its `initial` status from plugin.toml until the plugin calls `statusBar.update`, then what it gave; hidden when it gave nothing —, and the command a click runs with its title. The items of WebCyclone and of the built-in plugins — the document, the branch — are not given, and `plugin` naming a built-in plugin is `plugin.built-in`. No code of a plugin runs: an item shows what its plugin gave last. Changes nothing.

- Kind: reads what the third-party plugins show the person.
- Scope: of a project.
- Limits: request 4 KiB, answer 256 KiB, 2 s.
- Since: 0.8.0.
- Errors: `plugin.not-found`, `plugin.built-in`.

Example: `webcyclone ctl status-bar.items --json '{"plugin":"acme.changed"}'` answers

```json
{
  "items": [
    {
      "command": {
        "id": "acme.changed.refresh",
        "title": "Changed Files: Count Again"
      },
      "id": "acme.changed.count",
      "level": "normal",
      "order": 5,
      "plugin": "acme.changed",
      "side": "right",
      "text": "Uncommitted: 2",
      "tooltip": "Files changed since the last commit",
      "visible": true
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
      "description": "The id of a third-party plugin of the project: only its items. Without it: the items of every third-party\nplugin of the project.",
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
  "title": "StatusBarItemsInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "items": {
      "description": "Of the left side, then of the right one; on a side from the edge of the window.",
      "items": {
        "description": "An item of the status bar.",
        "properties": {
          "command": {
            "description": "What a click runs.",
            "properties": {
              "id": {
                "type": "string"
              },
              "title": {
                "type": [
                  "string",
                  "null"
                ]
              }
            },
            "required": [
              "id"
            ],
            "type": [
              "object",
              "null"
            ]
          },
          "icon": {
            "description": "What the icon before the text stands for: `file:<name>`, `directory`, `symbol:<kind>`, `severity:<severity>`,\n`action:<name>`.",
            "type": [
              "string",
              "null"
            ]
          },
          "id": {
            "description": "The id of its `[[status-item]]`.",
            "type": "string"
          },
          "level": {
            "enum": [
              "normal",
              "busy",
              "warning",
              "error",
              null
            ],
            "type": [
              "string",
              "null"
            ]
          },
          "order": {
            "maximum": 2147483647,
            "minimum": -2147483648,
            "type": "integer"
          },
          "plugin": {
            "type": "string"
          },
          "side": {
            "enum": [
              "left",
              "right"
            ],
            "type": "string"
          },
          "text": {
            "description": "The text as the person reads it.",
            "type": [
              "string",
              "null"
            ]
          },
          "tooltip": {
            "description": "Shown when the pointer is over the item.",
            "type": [
              "string",
              "null"
            ]
          },
          "visible": {
            "description": "It shows something now: its `initial` status before the plugin said otherwise, or what the plugin gave with\n`statusBar.update`. Not visible: the plugin gave nothing, or hid it.",
            "type": "boolean"
          }
        },
        "required": [
          "id",
          "plugin",
          "side",
          "order",
          "visible"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "items"
  ],
  "title": "StatusBarItemsAnswer",
  "type": "object"
}
```

### `window.elements`

The window of a project as the person sees it: every element on the screen with its role, name, text, place and state.

What the window of the project drew last, as a screen reader is told of it: the buttons, tabs, rows, dialogs, cards, fields and texts that are on the screen now, each with its role, its name, the text drawn, its rectangle and its states. Use it to check what the person sees after a change: whether a tool window, a card or a dialog is there and what it says. What is scrolled away or in a closed place is not given. The document in an editor is one `textbox` with the path as its name: read its text with documents.text. The terminal, the texts a person typed into fields and what a plugin drew that may show the person what your calls are refused (closed.md, the services of a plugin in your calls) are `withheld`: the element is there, its content is not. The content of a tool window of a plugin, scrolled away or not, is tool-windows.content, which answers for such a plugin too. For a large window ask by parts with `under`, or `first` and `count`. Runs no code of a plugin and changes nothing.

- Kind: reads the window as the person sees it.
- Scope: of a project.
- Limits: request 4 KiB, answer 2 MiB, 5 s.
- Since: 0.11.0.
- Errors: `window.unknown-element`.

Example: `webcyclone ctl window.elements --json '{"under":"editor-tabs"}'` answers

```json
{
  "elements": [
    {
      "depth": 0,
      "id": "editor-tabs",
      "name": "Editor tabs",
      "rect": [
        43,
        35,
        1234,
        36
      ],
      "role": "tablist"
    },
    {
      "depth": 1,
      "id": "tab-1",
      "name": "src/main.ts",
      "rect": [
        51,
        39,
        84,
        28
      ],
      "role": "tab",
      "states": [
        "selected"
      ]
    },
    {
      "depth": 2,
      "rect": [
        59,
        45,
        44,
        16
      ],
      "role": "text",
      "text": "main.ts"
    },
    {
      "depth": 2,
      "id": "close-tab-1",
      "name": "Close main.ts",
      "rect": [
        109,
        44,
        18,
        18
      ],
      "role": "button"
    }
  ],
  "size": [
    1280,
    820
  ],
  "total": 4,
  "truncated": 0,
  "visible": true
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "count": {
      "default": null,
      "description": "The most elements to give, 500 without it.",
      "maximum": 5000,
      "minimum": 1,
      "type": [
        "integer",
        "null"
      ]
    },
    "first": {
      "default": null,
      "description": "The first element to give, 0 without it.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "under": {
      "default": null,
      "description": "The `id` of an element of an answer before: only it and what is in it. Without it: the whole window.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "title": "WindowElementsInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "elements": {
      "description": "In the order of the window, each after the one it is in.",
      "items": {
        "description": "An element the person sees: one that says something, or that the person acts on.",
        "properties": {
          "depth": {
            "description": "How deep it is among the elements given; the one it is in is the nearest before it with a smaller depth.",
            "maximum": 4294967295,
            "minimum": 0,
            "type": "integer"
          },
          "description": {
            "type": [
              "string",
              "null"
            ]
          },
          "id": {
            "description": "Names it in `under`. Several elements may have one; the first on the screen is meant.",
            "type": [
              "string",
              "null"
            ]
          },
          "name": {
            "description": "The name a screen reader says.",
            "type": [
              "string",
              "null"
            ]
          },
          "rect": {
            "description": "The part on the screen: left, top, width, height in points from the corner of the window.",
            "items": {
              "maximum": 2147483647,
              "minimum": -2147483648,
              "type": "integer"
            },
            "maxItems": 4,
            "minItems": 4,
            "type": "array"
          },
          "role": {
            "description": "What it is, as a screen reader says it: `button`, `tab`, `textbox`, `dialog`, `option`, `text`…",
            "type": "string"
          },
          "states": {
            "description": "`focused`, `selected`, `disabled`, `busy`, `expanded`, `collapsed`; `checked`, `unchecked`: a check box, a button\nthat stays pressed; `withheld`: it shows what an agent does not read — the terminal, a text the person typed, what\na plugin drew that may show the person what your calls are refused.",
            "items": {
              "enum": [
                "focused",
                "selected",
                "disabled",
                "busy",
                "expanded",
                "collapsed",
                "checked",
                "unchecked",
                "withheld"
              ],
              "type": "string"
            },
            "type": "array"
          },
          "text": {
            "description": "The text drawn, when the name does not say it.",
            "type": [
              "string",
              "null"
            ]
          }
        },
        "required": [
          "depth",
          "role",
          "rect"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "size": {
      "description": "The width and the height of the window in points.",
      "items": {
        "maximum": 2147483647,
        "minimum": -2147483648,
        "type": "integer"
      },
      "maxItems": 2,
      "minItems": 2,
      "type": "array"
    },
    "total": {
      "description": "How many elements there are from the first of all.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "truncated": {
      "description": "How many after the last given are left out: ask from `first` plus the number given.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "visible": {
      "description": "Whether any of the window is on the screen. Not visible: the elements are the ones of its last frame, and what\nchanged since is not in them.",
      "type": "boolean"
    }
  },
  "required": [
    "size",
    "visible",
    "elements",
    "total",
    "truncated"
  ],
  "title": "WindowElementsAnswer",
  "type": "object"
}
```

### `window.picture`

A picture of the window of a project, or of one of its elements, as a PNG file.

The next frame of the window of the project as the person sees it — the colors, the fonts, what covers what —, written as a PNG file into the data directory of WebCyclone; the answer names the file, and an agent opens it with its own tools. Only the window of WebCyclone is in it, never what is over it on the screen. What window.elements says is `withheld` — the terminal, the texts a person typed into fields — is painted over, with what lies on it, and `withheld` says where. A window the system draws no frames of — minimized, hidden, covered whole — is `window.not-seen`: window.elements answers for it. Prefer window.elements to learn what is written; take a picture to see how it looks. Runs no code of a plugin, moves no window and no focus.

- Kind: reads the window as the person sees it.
- Scope: of a project.
- Limits: request 4 KiB, answer 64 KiB, 15 s.
- Since: 0.11.0.
- Errors: `window.not-seen`, `window.no-picture`, `window.unknown-element`.

Example: `webcyclone ctl window.picture --json '{"under":"status-bar"}'` answers

```json
{
  "file": "/Users/ann/Library/Application Support/webcyclone-data/pictures/window-1766400000000.png",
  "height": 52,
  "origin": [
    0,
    794
  ],
  "scale": 2.0,
  "width": 2560,
  "withheld": []
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "under": {
      "default": null,
      "description": "The `id` of an element of window.elements: a picture of the part of the window it takes. Without it: the whole\nwindow.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "title": "WindowPictureInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "file": {
      "description": "The picture, a PNG file only the user reads. WebCyclone keeps the last 20 pictures: copy one to keep it.",
      "type": "string"
    },
    "height": {
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "origin": {
      "description": "The left and the top of the picture in the window, in points: `rect` of an element less this, times `scale`, is\nits place in the picture.",
      "items": {
        "maximum": 2147483647,
        "minimum": -2147483648,
        "type": "integer"
      },
      "maxItems": 2,
      "minItems": 2,
      "type": "array"
    },
    "scale": {
      "description": "Pixels a point.",
      "type": "number"
    },
    "width": {
      "description": "In pixels.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "withheld": {
      "description": "The parts of the window painted over, as `rect` of an element: what window.elements says is `withheld`.",
      "items": {
        "items": {
          "maximum": 2147483647,
          "minimum": -2147483648,
          "type": "integer"
        },
        "maxItems": 4,
        "minItems": 4,
        "type": "array"
      },
      "type": "array"
    }
  },
  "required": [
    "file",
    "width",
    "height",
    "scale",
    "origin",
    "withheld"
  ],
  "title": "WindowPictureAnswer",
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
          "keys": "ctrl-alt-g",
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
                  "maximum": 4294967295,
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

The command runs in the window of the project with `arguments`, and the answer comes when it ends: its error is the error of this method. Refused before it runs, with what to do instead: the commands only a person runs (`control.person-only`: permissions, trust, turning plugins on and off, rolling back as the person), the answers of confirmations (`commands.confirmation-only`), the clipboard (`control.clipboard`), and with `dialogs.not-asked` the commands that open a window where a person chooses, types or confirms (closing a tab while a document is not saved too) and the ones that would change the text, the files, the branch or the commits of the project or start a program of it without a question: the methods code.rename, code.format, code.check, runs.start and tests.run ask the person. `commands.list` names them in `closed`. A command of a plugin an agent started shows no dialog, does not move the focus and reaches neither the clipboard nor the secrets; what it runs is the agent's as well. A command that changes the settings or the keymap is a change of the configuration: `change` rolls it back. A command of a plugin that is not registered — it waits for the person's answer about its permissions, is turned off, failed to load — is `plugin.not-now` with that state and who acts; an unknown id is `commands.unknown` with the nearest ids; a command not available here is `commands.unavailable` (a command of the editor: open a file with `editor.open-file` first).

- Kind: acts: runs a command; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 64 KiB, answer 4 KiB, 15 s.
- Since: 0.1.0.
- Errors: `commands.unknown`, `plugin.not-now`, `commands.unavailable`, `commands.invalid-arguments`, `control.person-only`, `commands.confirmation-only`, `control.clipboard`, `dialogs.not-asked`, `call.too-many` and the refusals of the repository.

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
            "type": "integer"
          },
          {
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

### `settings.list`

The settings of a project: kinds, defaults, values in force, choices, who contributes them.

Every setting the core and the plugins of the project contribute, with the value in force and the layer that gives it: the default, `settings.toml` of the user or the file of the project. `settings.set` changes the user's file; a setting with `closed` only a person changes.

- Kind: reads the registry of the project.
- Scope: of a project.
- Limits: request 4 KiB, answer 4 MiB, 2 s.
- Since: 0.1.0.
- Errors: only the ones of every method.

Example: `webcyclone ctl settings.list --json '{"prefix":"ui.double-tap"}'` answers

```json
{
  "file": "/Users/me/Library/Application Support/webcyclone/settings.toml",
  "settings": [
    {
      "choices": [],
      "default": 500,
      "description": "How fast a modifier has to be pressed twice for a shortcut such as Shift Shift: milliseconds from the first press to the second release, from 100 to 2000",
      "key": "ui.double-tap-interval",
      "kind": "integer",
      "origin": "user",
      "plugin": "ui",
      "value": 400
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
    "prefix": {
      "default": null,
      "description": "Only the keys that start with it: `editor.`. Without it: every one.",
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
  "title": "SettingsListInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "The settings.",
  "properties": {
    "file": {
      "description": "`settings.toml` of the user, absolute: what `settings.set` writes.",
      "type": [
        "string",
        "null"
      ]
    },
    "settings": {
      "description": "By key.",
      "items": {
        "description": "A setting a plugin or the core contributes.",
        "properties": {
          "choices": {
            "description": "The values it may have; empty: any of its kind.",
            "items": {
              "description": "A value a setting may have.",
              "properties": {
                "title": {
                  "description": "In the language of the interface.",
                  "type": "string"
                },
                "value": {
                  "anyOf": [
                    {
                      "type": "boolean"
                    },
                    {
                      "type": "integer"
                    },
                    {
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
                }
              },
              "required": [
                "value",
                "title"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "closed": {
            "description": "The code `settings.set` and `settings.reset` refuse it with: `control.person-only`, only a person changes it.\nAbsent: an agent may change it (since 0.5.0).",
            "type": [
              "string",
              "null"
            ]
          },
          "default": {
            "anyOf": [
              {
                "type": "boolean"
              },
              {
                "type": "integer"
              },
              {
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
          "description": {
            "description": "In the language of the interface.",
            "type": "string"
          },
          "key": {
            "description": "Also the place in the file: `themes.current` is `current` in the table `[themes]`.",
            "type": "string"
          },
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
          "origin": {
            "description": "Which layer gives `value`.",
            "oneOf": [
              {
                "enum": [
                  "default"
                ],
                "type": "string"
              },
              {
                "const": "user",
                "description": "`settings.toml` of the user.",
                "type": "string"
              },
              {
                "const": "project",
                "description": "`.webcyclone/settings.toml` of the project: stronger than the user's.",
                "type": "string"
              }
            ]
          },
          "plugin": {
            "description": "The plugin that contributes it.",
            "type": "string"
          },
          "value": {
            "anyOf": [
              {
                "type": "boolean"
              },
              {
                "type": "integer"
              },
              {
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
            "description": "In force now."
          }
        },
        "required": [
          "key",
          "kind",
          "default",
          "value",
          "origin",
          "description",
          "choices",
          "plugin"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "settings"
  ],
  "title": "SettingsListAnswer",
  "type": "object"
}
```

### `settings.set`

Sets a setting in the settings file of the user; the rest of the file stays as it is.

The value is checked first: of the kind of the setting (`settings.wrong-kind`) and one of its choices (`settings.not-a-choice`); an integer is taken where a number is expected. It has an effect at once in every project; a value in the file of a project still wins there (see `origin`). The answer comes when the file is written and committed: `change` rolls it back. Only a person changes `app.control-api`, `terminal.programs-write-the-clipboard` and the settings that name a program WebCyclone or a plugin starts — `git.path`, `terminal.shell-path`, `terminal.shell-arguments`, `lsp.node`: `closed` in `settings.list` (`control.person-only`).

- Kind: acts: the settings file of the user; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 64 KiB, answer 64 KiB, 15 s.
- Since: 0.1.0.
- Errors: `settings.unknown`, `control.person-only`, `settings.wrong-kind`, `settings.not-a-choice`, `settings.no-file`, `settings.unwritable-file`, `settings.invalid-file`, `settings.conflict` and the refusals of the repository.

Example: `webcyclone ctl settings.set --json '{"key":"ui.double-tap-interval","value":400}'` answers

```json
{
  "change": "9a41be7",
  "key": "ui.double-tap-interval",
  "origin": "user",
  "value": 400
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "key": {
      "description": "A key from `settings.list`.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "value": {
      "anyOf": [
        {
          "type": "boolean"
        },
        {
          "type": "integer"
        },
        {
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
      "description": "Of the kind of the setting, one of its choices when it has them."
    }
  },
  "required": [
    "key",
    "value"
  ],
  "title": "SettingsSetInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "A setting after the change.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration: what `changes.rollback` takes. Absent when the file\nalready said so.",
      "type": [
        "string",
        "null"
      ]
    },
    "key": {
      "type": "string"
    },
    "origin": {
      "description": "The layer that gives a value, the weakest first.",
      "oneOf": [
        {
          "enum": [
            "default"
          ],
          "type": "string"
        },
        {
          "const": "user",
          "description": "`settings.toml` of the user.",
          "type": "string"
        },
        {
          "const": "project",
          "description": "`.webcyclone/settings.toml` of the project: stronger than the user's.",
          "type": "string"
        }
      ]
    },
    "value": {
      "anyOf": [
        {
          "type": "boolean"
        },
        {
          "type": "integer"
        },
        {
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
      "description": "In force in the project now: a value of the project's own file wins over the user's."
    }
  },
  "required": [
    "key",
    "value",
    "origin"
  ],
  "title": "SettingsChangeAnswer",
  "type": "object"
}
```

### `settings.reset`

Removes a setting from the settings file of the user: the default counts again.

The line goes from `settings.toml` of the user, the rest of the file stays. A setting the file does not have is not an error and changes nothing (no `change`). The answer gives the value in force now.

- Kind: acts: the settings file of the user; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 64 KiB, 15 s.
- Since: 0.1.0.
- Errors: `settings.unknown`, `control.person-only`, `settings.no-file`, `settings.unwritable-file`, `settings.invalid-file`, `settings.conflict` and the refusals of the repository.

Example: `webcyclone ctl settings.reset --json '{"key":"ui.double-tap-interval"}'` answers

```json
{
  "change": "c3d09e2",
  "key": "ui.double-tap-interval",
  "origin": "default",
  "value": 500
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "key": {
      "description": "A key from `settings.list`.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "key"
  ],
  "title": "SettingsResetInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "A setting after the change.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration: what `changes.rollback` takes. Absent when the file\nalready said so.",
      "type": [
        "string",
        "null"
      ]
    },
    "key": {
      "type": "string"
    },
    "origin": {
      "description": "The layer that gives a value, the weakest first.",
      "oneOf": [
        {
          "enum": [
            "default"
          ],
          "type": "string"
        },
        {
          "const": "user",
          "description": "`settings.toml` of the user.",
          "type": "string"
        },
        {
          "const": "project",
          "description": "`.webcyclone/settings.toml` of the project: stronger than the user's.",
          "type": "string"
        }
      ]
    },
    "value": {
      "anyOf": [
        {
          "type": "boolean"
        },
        {
          "type": "integer"
        },
        {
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
      "description": "In force in the project now: a value of the project's own file wins over the user's."
    }
  },
  "required": [
    "key",
    "value",
    "origin"
  ],
  "title": "SettingsChangeAnswer",
  "type": "object"
}
```

### `keymap.bind`

Binds keys to an action in the keymap file of the user.

Adds a binding to `keymap.toml` of the user: the strongest layer, so it wins over the default keymap and the plugins. The keys are checked (`keymap.invalid-keys`), the command must be an action (`keymap.not-an-action`), the context must parse (`conditions.syntax`). `notes` names conflicts and keys the system takes: such a binding is written but may not run. `change` rolls it back. Keys for a command closed to an agent (`closed` in `commands.list`) must be free: no binding in force, and none of the default keymap or of a plugin, also one taken away by `keymap.unbind` (closed.md).

- Kind: acts: the keymap file of the user; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 64 KiB, 15 s.
- Since: 0.1.0.
- Errors: `commands.unknown`, `keymap.not-an-action`, `keymap.invalid-keys`, `conditions.syntax`, `keymap.invalid-file`, `keymap.unreadable-file`, `paths.no-config-directory` and the refusals of the repository.

Example: `webcyclone ctl keymap.bind --json '{"command":"acme.hello.say-hello","keys":"ctrl-alt-g"}'` answers

```json
{
  "change": "0b7e113",
  "command": "acme.hello.say-hello",
  "keys": [
    {
      "keys": "ctrl-alt-g",
      "layer": "user",
      "line": 4
    }
  ],
  "notes": []
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "command": {
      "description": "An action: a command of `commands.list` with `action`.",
      "type": "string"
    },
    "context": {
      "default": null,
      "description": "When the binding works, in the syntax of conditions: `editor && !read-only`. Without it: everywhere.",
      "type": [
        "string",
        "null"
      ]
    },
    "keys": {
      "description": "`cmd-shift-a`; a sequence is separated by a space, `cmd-k cmd-s`.",
      "type": "string"
    },
    "platforms": {
      "default": null,
      "description": "Where it works. Without it: on every platform.",
      "items": {
        "enum": [
          "macos",
          "linux",
          "windows"
        ],
        "type": "string"
      },
      "type": [
        "array",
        "null"
      ]
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "command",
    "keys"
  ],
  "title": "KeymapBindInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "A command and its keys after the change.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration: what `changes.rollback` takes.",
      "type": "string"
    },
    "command": {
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
            "maximum": 4294967295,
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
    "notes": {
      "description": "What the keymap says about the keys now: another command that the same keys run where both work, keys the\nsystem or typing takes. In English.",
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "command",
    "keys",
    "notes",
    "change"
  ],
  "title": "KeymapAnswer",
  "type": "object"
}
```

### `keymap.unbind`

Takes keys away from a command in the keymap file of the user.

A binding of the user is removed from `keymap.toml`; a binding of the default keymap or of a plugin is removed by an `[[unbind]]` entry there. Keys that do not run the command are `keymap.invalid-keys`. `change` rolls it back.

- Kind: acts: the keymap file of the user; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 64 KiB, 15 s.
- Since: 0.1.0.
- Errors: `commands.unknown`, `keymap.invalid-keys`, `keymap.invalid-file`, `keymap.unreadable-file`, `paths.no-config-directory` and the refusals of the repository.

Example: `webcyclone ctl keymap.unbind --json '{"command":"project-tree.toggle","keys":"cmd-1"}'` answers

```json
{
  "change": "41aa0c2",
  "command": "project-tree.toggle",
  "keys": [],
  "notes": []
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "command": {
      "description": "The command the keys run.",
      "type": "string"
    },
    "keys": {
      "description": "The keys, as `commands.list` gives them.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "required": [
    "command",
    "keys"
  ],
  "title": "KeymapUnbindInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "A command and its keys after the change.",
  "properties": {
    "change": {
      "description": "The change of the repository of the configuration: what `changes.rollback` takes.",
      "type": "string"
    },
    "command": {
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
            "maximum": 4294967295,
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
    "notes": {
      "description": "What the keymap says about the keys now: another command that the same keys run where both work, keys the\nsystem or typing takes. In English.",
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "command",
    "keys",
    "notes",
    "change"
  ],
  "title": "KeymapAnswer",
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
      "subject": "set ui.double-tap-interval to 400",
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
            "description": "What changed, in a line: `set editor.autosave to false`, `created the plugin acme.word-count`, or the message of\n`changes.commit`.",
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
- Errors: `changes.nothing`, `changes.not-configuration`, `changes.nested-repository`, `changes.too-big`, `plugin.not-found`, `control.project-plugin`, `control.person-only` and the refusals of the repository.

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
- Errors: `changes.unknown-change`, `changes.not-rollable`, `changes.already-rolled-back`, `changes.nothing-to-roll-back`, `changes.rollback-conflict`, `changes.changed-meanwhile`, `control.person-only` and the refusals of the repository.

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

The plugin is loaded again, and from its new instance on every call of the plugin in the project is recorded: what its module did when it loaded (`activate`), what it got, what it answered, its calls of the host with their answers, refusals too, in the order its code ran. Secrets and the clipboard — its own and the ones any plugin got while a recording runs —, what a person types into its windows and the contents of files outside of the project, by their real paths, are kept out: placeholders and marks. Run the plugin (for example with `commands.execute`), then `recording.stop`. The person sees a notification while it is being recorded. The file keeps what the plugin read with the permissions a person gave it — texts of files of the project among it — where you read it: a recording gives you nothing the plugin was not given. What the plugin made of a secret by itself (a part of it, another case) is not caught. A plugin already being recorded is `recording.already-on`; a name a recording of the plugin has is `recording.exists`; a plugin of a project is `control.project-plugin`. A change of the code of the plugin ends the recording and keeps it; so does quitting WebCyclone.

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

The recording is kept in `recordings/<name>.json` of the folder of the plugin, written when it ends and never over another one: a file of that name that came meanwhile gives the recording the name `<name>-2`, which the answer says. `plugins.test` replays it. A plugin that is not being recorded is `recording.not-on`. The file is JSON to read and edit: each call into the plugin with the calls of services its code made, the values as `webcyclone.d.ts` declares them — bytes are a string when they are UTF-8 text and `{"base64": "…"}` when not; the recipe record-and-test describes it whole.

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
          "minimum": 0,
          "type": "integer"
        },
        "calls": {
          "description": "The calls of the plugin it has.",
          "maximum": 4294967295,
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
            "minimum": 0,
            "type": "integer"
          },
          "calls": {
            "description": "The calls of the plugin it has.",
            "maximum": 4294967295,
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

### `runs.list`

The runs that the project has a name for: scripts, files, tests, commands.

The ones of the window Run/Debug Configurations, also the ones that WebStorm keeps in the project. Give a name to runs.start. The values of the variables of a run are not given. Reading changes nothing.

- Kind: reads the runs of the project.
- Scope: of a project.
- Limits: request 1 KiB, answer 256 KiB, 2 s.
- Since: 0.14.0.
- Errors: `project.opening`.

Example: `webcyclone ctl runs.list --json '{}'` answers

```json
{
  "runs": [
    {
      "kind": "npm",
      "name": "dev",
      "running": false,
      "selected": true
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
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    }
  },
  "title": "RunsListInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "runs": {
      "description": "In the order of the window.",
      "items": {
        "description": "A run that the project has.",
        "properties": {
          "kind": {
            "description": "`node` runs a file, `npm` a script of a package.json, `tests` tests, `command` a line of the shell, `compound` several\nof the others.",
            "type": "string"
          },
          "name": {
            "type": "string"
          },
          "running": {
            "description": "It goes on now.",
            "type": "boolean"
          },
          "selected": {
            "description": "The one that the button Run of the window starts.",
            "type": "boolean"
          }
        },
        "required": [
          "name",
          "kind",
          "selected",
          "running"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "runs"
  ],
  "title": "RunsListAnswer",
  "type": "object"
}
```

### `runs.start`

Starts a run of the project, after the person agrees in WebCyclone.

As the button Run: the run with the programs that stand before it. WebCyclone shows the person every command whole and waits for the answer up to four minutes, each time: tell the person before you call. Nothing starts without it: `control.person-refused`, `control.person-silent`. `control.changed-meanwhile`: a command, a script of a package.json or the run is another one than the person read. The program runs in the window Run, where the person sees and stops it; its output is not given, so run a program whose output you need yourself. A run that goes on already is ended first, unless it may repeat. The answer comes when the program has ended or after `wait` seconds, with `running` then: a server goes on. The project has to be trusted.

- Kind: acts: runs a program of the project when the person agrees; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 2 MiB, 600 s.
- Since: 0.14.0.
- Errors: `control.person-refused`, `control.person-silent`, `control.changed-meanwhile`, `project.untrusted`, `project.outside-root`, `project.invalid-path`, `project.opening`, `processes.cannot-start`.

Example: `webcyclone ctl runs.start --json '{"name":"build","wait":60}'` answers

```json
{
  "started": [
    {
      "code": 0,
      "name": "build",
      "running": false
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
    "name": {
      "description": "The name of a run of runs.list.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "wait": {
      "default": null,
      "description": "How many seconds to wait for the end of it: 20 without it, 0 to 300. A server has none.",
      "maximum": 300,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    }
  },
  "required": [
    "name"
  ],
  "title": "RunsStartInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "properties": {
    "started": {
      "description": "One, or the ones of a compound.",
      "items": {
        "description": "A run that was started.",
        "properties": {
          "code": {
            "description": "The code of its program; absent while it runs, and when it was stopped or did not start.",
            "maximum": 2147483647,
            "minimum": -2147483648,
            "type": [
              "integer",
              "null"
            ]
          },
          "name": {
            "type": "string"
          },
          "running": {
            "description": "It has not ended yet: it goes on in the window.",
            "type": "boolean"
          },
          "tests": {
            "description": "Of a run of tests.",
            "properties": {
              "failed": {
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              },
              "failures": {
                "description": "At most 100.",
                "items": {
                  "description": "A test that failed, or something that went wrong outside of the tests.",
                  "properties": {
                    "file": {
                      "description": "Relative to the root of the project with `/`; absent: it is of no file.",
                      "type": [
                        "string",
                        "null"
                      ]
                    },
                    "line": {
                      "description": "From one, as the framework counts.",
                      "maximum": 4294967295,
                      "minimum": 0,
                      "type": [
                        "integer",
                        "null"
                      ]
                    },
                    "message": {
                      "type": "string"
                    },
                    "names": {
                      "description": "The suites and the test, the outermost first.",
                      "items": {
                        "type": "string"
                      },
                      "type": "array"
                    }
                  },
                  "required": [
                    "names",
                    "message"
                  ],
                  "type": "object"
                },
                "type": "array"
              },
              "ignored": {
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              },
              "output": {
                "description": "The last 200 lines that the program wrote.",
                "type": "string"
              },
              "passed": {
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              },
              "running": {
                "description": "They go on.",
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              },
              "stopped": {
                "description": "The run was over before them.",
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              }
            },
            "required": [
              "passed",
              "failed",
              "ignored",
              "stopped",
              "running",
              "failures",
              "output"
            ],
            "type": [
              "object",
              "null"
            ]
          }
        },
        "required": [
          "name",
          "running"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "started"
  ],
  "title": "RunsStartAnswer",
  "type": "object"
}
```

### `tests.run`

Runs tests of the project and gives their results, after the person agrees in WebCyclone.

Vitest, Jest, Mocha, Playwright or the tests of Node.js, whichever the project has: of a file, of a directory, of the test at a `line` of a file, or all. WebCyclone shows the person the whole command and waits for the answer up to four minutes, each time: tell the person before you call. Nothing starts without it: `control.person-refused`, `control.person-silent`. The results are in the window Tests too. The answer has the tests that failed with their messages, and the end of the output. After `wait` seconds it comes with `running`, and the tests go on in the window. Save the files first: the tests read the disk. The project has to be trusted.

- Kind: acts: runs a program of the project when the person agrees; refused in `--safe-mode`.
- Scope: of a project.
- Limits: request 4 KiB, answer 2 MiB, 600 s.
- Since: 0.14.0.
- Errors: `control.person-refused`, `control.person-silent`, `control.changed-meanwhile`, `project.untrusted`, `project.outside-root`, `project.invalid-path`, `project.opening`, `processes.cannot-start`.

Example: `webcyclone ctl tests.run --json '{"path":"src/total.test.ts","line":4}'` answers

```json
{
  "code": 1,
  "name": "adds",
  "running": false,
  "tests": {
    "failed": 1,
    "failures": [
      {
        "file": "src/total.test.ts",
        "line": 5,
        "message": "expected 3 to be 4",
        "names": [
          "total",
          "adds"
        ]
      }
    ],
    "ignored": 0,
    "output": "",
    "passed": 0,
    "running": 0,
    "stopped": 0
  }
}
```

Parameters:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "additionalProperties": false,
  "properties": {
    "line": {
      "default": null,
      "description": "Only the test or the suite at this line of the file, from zero.",
      "maximum": 4294967295,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    },
    "path": {
      "default": "",
      "description": "A file with tests or a directory, relative to the root of the project with `/`, or absolute; empty: all of the tests of\nthe project.",
      "type": "string"
    },
    "project": {
      "description": "The root of an open project, as app.info lists it. Without it: the only open project.",
      "type": "string"
    },
    "wait": {
      "default": null,
      "description": "How many seconds to wait for the end of them: 300 without it, 0 to 300.",
      "maximum": 300,
      "minimum": 0,
      "type": [
        "integer",
        "null"
      ]
    }
  },
  "title": "TestsRunInput",
  "type": "object"
}
```

Answer:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "description": "A run that was started.",
  "properties": {
    "code": {
      "description": "The code of its program; absent while it runs, and when it was stopped or did not start.",
      "maximum": 2147483647,
      "minimum": -2147483648,
      "type": [
        "integer",
        "null"
      ]
    },
    "name": {
      "type": "string"
    },
    "running": {
      "description": "It has not ended yet: it goes on in the window.",
      "type": "boolean"
    },
    "tests": {
      "description": "Of a run of tests.",
      "properties": {
        "failed": {
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        },
        "failures": {
          "description": "At most 100.",
          "items": {
            "description": "A test that failed, or something that went wrong outside of the tests.",
            "properties": {
              "file": {
                "description": "Relative to the root of the project with `/`; absent: it is of no file.",
                "type": [
                  "string",
                  "null"
                ]
              },
              "line": {
                "description": "From one, as the framework counts.",
                "maximum": 4294967295,
                "minimum": 0,
                "type": [
                  "integer",
                  "null"
                ]
              },
              "message": {
                "type": "string"
              },
              "names": {
                "description": "The suites and the test, the outermost first.",
                "items": {
                  "type": "string"
                },
                "type": "array"
              }
            },
            "required": [
              "names",
              "message"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "ignored": {
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        },
        "output": {
          "description": "The last 200 lines that the program wrote.",
          "type": "string"
        },
        "passed": {
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        },
        "running": {
          "description": "They go on.",
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        },
        "stopped": {
          "description": "The run was over before them.",
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        }
      },
      "required": [
        "passed",
        "failed",
        "ignored",
        "stopped",
        "running",
        "failures",
        "output"
      ],
      "type": [
        "object",
        "null"
      ]
    }
  },
  "required": [
    "name",
    "running"
  ],
  "title": "StartedRun",
  "type": "object"
}
```
