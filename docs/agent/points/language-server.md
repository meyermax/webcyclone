# `language-server`: contribution

A contribution: an array of tables `[[language-server]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "language servers": a server of the Language Server Protocol for some languages, which the built-in client of the core starts, talks to and stops. The plugin describes it with data; no code of the plugin takes part, and the core asks it as a language provider of the same plugin. Open to third-party plugins: the server is a program of the system with the rights of the user, so it needs the permission `processes` with its program, and one with a download needs `network` with the host of its address; a server of the project starts only while the project is trusted.

## `[[language-server]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `title-key` (string, required): Key of its name in the string resources: the status bar and the errors say it.
- `languages` (array of: string): At least one, see `documents`: a built-in language or one of a `language` contribution.
- `program` (one of `{ command = … }`, `{ download = … }`, required): Where the program of a server comes from.
  - `command = …` (table)
    - `program` (string, required): A name looked for in `PATH` or an absolute path (`system`), a path relative to the folder of the plugin (`plugin`) or to the root of the project (`project`), `/` between the names, without `..` (`language-servers.invalid-program`).
    - `place` (one of `"system"`, `"plugin"`, `"project"`, required): `project`: Only while the project is trusted.
    - `arguments` (array of: string): Such as `--stdio`.
  - `download = …` (table): Pinned: the address and the checksum are in the manifest.
    - `url` (string, required): Starts with `https://`.
    - `sha512` (string, required): Of the file, in base64, as npm writes it: 88 characters.
    - `content` (one of `"file"`, `"tar-gz"`, required): `file`: Stays as it is.

      `tar-gz`: Is unpacked.
    - `file` (string, required): The file in what was downloaded, relative to it, `/` between the names, without `..` (`language-servers.invalid-program`): the program, or what `runner` runs.
    - `runner` (string): The program that runs `file`, as `server-command.program` with the place `system`, such as `node` for a server in JavaScript; it needs the permission `processes` too. Absent: `file` is the program.
    - `arguments` (array of: string): After `file`.
- `initialization` (string): `initializationOptions` of the request `initialize`: JSON, the text of an object. In the contract JSON is text.
- `settings` (string): What the server gets for `workspace/configuration` and `workspace/didChangeConfiguration`: JSON, the text of an object whose keys are the sections, such as `{"json": {"schemas": []}}`.
- `features` (array of: one of `"completion"`, `"hover"`, `"signatures"`, `"declaration"`, `"implementation"`, `"type-definition"`, `"usages"`, `"rename"`, `"code-actions"`, `"formatting"`, `"document-symbols"`, `"line-marks"`, `"document-highlights"`, `"completion-stops"`, `"inlay-hints"`, `"call-hierarchy"`, `"type-hierarchy"`, `"code-action-previews"`, `"members"`, `"source-definitions"`): What the core may ask it, see `language-provider.features`: the client asks only what the server says it can.
- `completion-triggers` (array of: string): See `language-provider.completion-triggers`.
- `signature-triggers` (array of: string): See `language-provider.signature-triggers`.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `language-servers.invalid-program`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `language-server` and does something a person sees: every file of its folder, [`examples/language-server`](../examples/language-server/). A plugin is a folder named by its id, here `author.marksman`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A language server without code: the core starts `marksman server` for Markdown documents and asks it for completions,
# hover, definitions and the rest it says it can. The program is one that a person allows (`processes`) and is
# installed on the machine.
id = "author.marksman"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"

[permissions]
processes = ["marksman"]

[[language-server]]
id = "author.marksman.server"
title-key = "servers.marksman"
languages = ["markdown"]
program = { command = { program = "marksman", place = "system", arguments = ["server"] } }
features = ["completion", "hover", "declaration", "usages", "rename", "document-symbols"]
```

### `strings/en.toml`

```toml
name = "Marksman"

[servers]
marksman = "Marksman"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

## JSON Schema of an entry of `[[language-server]]`

```json
{
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    },
    "title-key": {
      "description": "Key of its name in the string resources: the status bar and the errors say it.",
      "type": "string"
    },
    "languages": {
      "description": "At least one, see `documents`: a built-in language or one of a `language` contribution.",
      "type": "array",
      "items": {
        "type": "string"
      }
    },
    "program": {
      "description": "Where the program of a server comes from.",
      "oneOf": [
        {
          "type": "object",
          "properties": {
            "command": {
              "type": "object",
              "properties": {
                "program": {
                  "description": "A name looked for in `PATH` or an absolute path (`system`), a path relative to the folder of the plugin (`plugin`) or to the root of the project (`project`), `/` between the names, without `..` (`language-servers.invalid-program`).",
                  "type": "string"
                },
                "place": {
                  "description": "`project`: Only while the project is trusted.",
                  "type": "string",
                  "enum": [
                    "system",
                    "plugin",
                    "project"
                  ]
                },
                "arguments": {
                  "description": "Such as `--stdio`.",
                  "type": "array",
                  "items": {
                    "type": "string"
                  }
                }
              },
              "required": [
                "program",
                "place"
              ],
              "additionalProperties": false
            }
          },
          "required": [
            "command"
          ],
          "additionalProperties": false
        },
        {
          "description": "Pinned: the address and the checksum are in the manifest.",
          "type": "object",
          "properties": {
            "download": {
              "type": "object",
              "properties": {
                "url": {
                  "description": "Starts with `https://`.",
                  "type": "string"
                },
                "sha512": {
                  "description": "Of the file, in base64, as npm writes it: 88 characters.",
                  "type": "string"
                },
                "content": {
                  "description": "`file`: Stays as it is.\n\n`tar-gz`: Is unpacked.",
                  "type": "string",
                  "enum": [
                    "file",
                    "tar-gz"
                  ]
                },
                "file": {
                  "description": "The file in what was downloaded, relative to it, `/` between the names, without `..` (`language-servers.invalid-program`): the program, or what `runner` runs.",
                  "type": "string"
                },
                "runner": {
                  "description": "The program that runs `file`, as `server-command.program` with the place `system`, such as `node` for a server in JavaScript; it needs the permission `processes` too. Absent: `file` is the program.",
                  "type": "string"
                },
                "arguments": {
                  "description": "After `file`.",
                  "type": "array",
                  "items": {
                    "type": "string"
                  }
                }
              },
              "required": [
                "url",
                "sha512",
                "content",
                "file"
              ],
              "additionalProperties": false
            }
          },
          "required": [
            "download"
          ],
          "additionalProperties": false
        }
      ]
    },
    "initialization": {
      "description": "`initializationOptions` of the request `initialize`: JSON, the text of an object. In the contract JSON is text.",
      "type": "string"
    },
    "settings": {
      "description": "What the server gets for `workspace/configuration` and `workspace/didChangeConfiguration`: JSON, the text of an object whose keys are the sections, such as `{\"json\": {\"schemas\": []}}`.",
      "type": "string"
    },
    "features": {
      "description": "What the core may ask it, see `language-provider.features`: the client asks only what the server says it can.",
      "type": "array",
      "items": {
        "description": "What a provider can be asked, a function of `language-handler` each.\n\n`completion`: `complete` and `resolve-completion`\n\n`signatures`: `signatures`\n\n`declaration`: `locate` with `declaration`\n\n`implementation`: `locate` with `implementation`\n\n`type-definition`: `locate` with `type-definition`\n\n`usages`: `locate` with `usages`\n\n`rename`: `prepare-rename` and `rename`\n\n`code-actions`: `code-actions` and `resolve-code-action`\n\n`formatting`: `format`\n\n`document-symbols`: `document-symbols`\n\n`line-marks`: `line-marks`. A provider with it has `implementation` too: a click on a mark of what is below asks `locate` with `implementation`.\n\n`document-highlights`: The uses of a name in its document. Built-in plugins only, in a `language-server` too: the client of the servers asks every server that knows them.\n\n`completion-stops`: The places that a completion leaves to fill in. Built-in plugins only, as `document-highlights`.\n\n`inlay-hints`: The names of parameters and the types that the editor may show between the words. Built-in plugins only, as `document-highlights`.\n\n`call-hierarchy`: Who calls a function and whom it calls. Built-in plugins only, as `document-highlights`.\n\n`type-hierarchy`: What a type inherits from and what inherits from it. Built-in plugins only, as `document-highlights`.\n\n`code-action-previews`: What an action of `code-actions` would change, before it is chosen. Built-in plugins only, as `document-highlights`.\n\n`members`: The members of the types of a document, also the inherited ones. Built-in plugins only, as `document-highlights`.\n\n`source-definitions`: The code behind a name whose declaration has none. Built-in plugins only, as `document-highlights`.",
        "type": "string",
        "enum": [
          "completion",
          "hover",
          "signatures",
          "declaration",
          "implementation",
          "type-definition",
          "usages",
          "rename",
          "code-actions",
          "formatting",
          "document-symbols",
          "line-marks",
          "document-highlights",
          "completion-stops",
          "inlay-hints",
          "call-hierarchy",
          "type-hierarchy",
          "code-action-previews",
          "members",
          "source-definitions"
        ]
      }
    },
    "completion-triggers": {
      "description": "See `language-provider.completion-triggers`.",
      "type": "array",
      "items": {
        "type": "string"
      }
    },
    "signature-triggers": {
      "description": "See `language-provider.signature-triggers`.",
      "type": "array",
      "items": {
        "type": "string"
      }
    }
  },
  "required": [
    "id",
    "title-key",
    "program"
  ],
  "additionalProperties": false
}
```

