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
  "api_version": "0.2.0",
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
  "description": "No parameters.",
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
              "format": "uint32",
              "minimum": 0,
              "type": "integer"
            },
            "line": {
              "format": "uint32",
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
                  "format": "uint32",
                  "minimum": 0,
                  "type": "integer"
                },
                "line": {
                  "format": "uint32",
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
                  "format": "uint32",
                  "minimum": 0,
                  "type": "integer"
                },
                "line": {
                  "format": "uint32",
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
          "format": "uint32",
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
            "format": "uint32",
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

The text as the editor has it, what is not saved too (`modified`), with its `version`. Line breaks are `\n` whatever the file has; the positions of the other answers count lines and UTF-16 code units of this text. Only a document of the project, by its real path: a file outside of its root, or a link of the project that leads out of it, is `project.outside-root`. A path that is not open is `documents.not-open`: read a closed file from the disk. A text whose answer would be over 16 MiB is `control.answer-too-large` with its size: read a saved file from the disk (the editor opens files of at most 32 MiB). Reading changes nothing: not the focus, not the selection.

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
      "format": "uint32",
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

What the window Problems and the editor show, by file and provider, the ranges in lines and UTF-16 code units from zero of the version of the document named (`version`; without it, of the file on the disk). A file with nothing to say is not listed. The files of the project only: what a provider published about a file outside of its root, or behind a link of the project that leads out of it, is not given, and such a `path` is `project.outside-root`. `limit` is 1 to 10000; `truncated` says that it, or the size of the answer (16 MiB), cut the list: narrow it with `path` or `severity`. The diagnostics of a plugin under development appear when its provider publishes them for an open document. Reading changes nothing.

- Kind: reads the diagnostics.
- Scope: of a project.
- Limits: request 4 KiB, answer 16 MiB, 5 s.
- Since: 0.1.0.
- Errors: `project.outside-root`, `project.invalid-path`.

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
      "format": "uint32",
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
                          "format": "uint32",
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "format": "uint32",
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
                          "format": "uint32",
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "format": "uint32",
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
                                "format": "uint32",
                                "minimum": 0,
                                "type": "integer"
                              },
                              "line": {
                                "format": "uint32",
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
                                "format": "uint32",
                                "minimum": 0,
                                "type": "integer"
                              },
                              "line": {
                                "format": "uint32",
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
            "format": "uint32",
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

### `plugins.list`

The plugins of a project with their state, what they ask for, the costs of their calls.

What the window Plugins shows: built-in plugins, global plugins (the folder of the settings) and the plugins of the project. A plugin that `failed` has `error` with the place in its files. `waits-for-permissions`, `disabled` and `untrusted-project` wait for a person: the control API cannot grant permissions, turn a plugin on or trust a project, so tell the person what the plugin needs. `account` is per project: calls, errors, time in microseconds, memory. A plugin whose calls are being recorded is in `recording.list` with a recording without `ended`. A project the person does not trust is read as they see it: its plugins are `untrusted-project`. Reading changes nothing.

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
        "calls": 0,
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
  "description": "No parameters.",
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
              "calls": {
                "format": "uint64",
                "minimum": 0,
                "type": "integer"
              },
              "errors": {
                "description": "The calls that ended with an error, a panic or a timeout.",
                "format": "uint64",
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
                            "format": "uint32",
                            "minimum": 0,
                            "type": "integer"
                          },
                          "line": {
                            "format": "uint32",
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
                "format": "uint64",
                "minimum": 0,
                "type": [
                  "integer",
                  "null"
                ]
              },
              "reloads": {
                "description": "How many times a new version of its code replaced the one that answered.",
                "format": "uint64",
                "minimum": 0,
                "type": "integer"
              },
              "total_microseconds": {
                "format": "uint64",
                "minimum": 0,
                "type": "integer"
              },
              "worst_microseconds": {
                "format": "uint64",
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
                        "format": "uint32",
                        "minimum": 0,
                        "type": "integer"
                      },
                      "line": {
                        "format": "uint32",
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
                          "format": "uint32",
                          "minimum": 0,
                          "type": "integer"
                        },
                        "line": {
                          "format": "uint32",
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
          "account"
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
      "format": "uint32",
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
