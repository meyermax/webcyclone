# Recipe: porting a plugin to Rust

A small plugin in TypeScript, recorded, then ported to Rust: the task `plugins.port` gives, the sources in Rust, and `plugins.port-check` with a mistake of the compiler and after it is corrected. The order of a port, its rules and what the replay compares are [port.md](../port.md); the SDK is [rust-sdk.md](../rust-sdk.md), the services in Rust [rust-api.md](../rust-api.md).

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. The plugin in TypeScript

A command that says how long the word of its setting is. `word.length` in TypeScript counts units of UTF-16 — the emoji of the default word counts two —, which the port has to repeat.

```sh
webcyclone ctl plugins.create --json '{"id": "acme.letters", "name": "Letters"}'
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
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.letters",
  "id": "acme.letters"
}
```

```toml plugin.toml
id = "acme.letters"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.letters.count"
title-key = "commands.count"

[[setting]]
key = "acme.letters.word"
kind = "text"
default = "héllo 😀"
description-key = "settings.word"

[[notification]]
id = "acme.letters.counted"
severity = "information"
text-key = "notifications.counted"
```

```toml strings/en.toml
name = "Letters"

[commands]
count = "Letters: Count"

[settings]
word = "The word whose length the command says"

[notifications]
counted = "%{word} is %{count} long"
```

```ts src/main.ts
import { ApiError, notifications, settings, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command !== "acme.letters.count") {
        throw new ApiError({
          code: "acme.letters.unknown-command",
          message: `the plugin has no code for the command ${command}`,
          fix: "handle the command in src/main.ts",
        });
      }
      const value = settings.get("acme.letters.word");
      const word = value.tag === "text" ? value.val : "";
      notifications.show("acme.letters.counted", [
        { name: "word", value: word },
        { name: "count", value: String(word.length) },
      ]);
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.letters", "message": "the length of a word"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "found": [],
  "paths": [
    "plugins/acme.letters/plugin.toml",
    "plugins/acme.letters/src/main.ts",
    "plugins/acme.letters/strings/en.toml"
  ]
}
```

## 2. Its scenario, recorded

A version in Rust is turned on only when it replays every recording of the plugin, and only when a recording reaches each of its handlers. Record what the plugin does: here, its command.

```sh
webcyclone ctl recording.start --json '{"plugin": "acme.letters", "name": "counts"}'
```

```json
{
  "plugin": "acme.letters",
  "recording": "counts"
}
```

```sh
webcyclone ctl commands.execute --json '{"command": "acme.letters.count"}'
```

```json
{
  "command": "acme.letters.count",
  "milliseconds": 3
}
```

```sh
webcyclone ctl recording.stop --json '{"plugin": "acme.letters"}'
```

```json
{
  "change": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
  "plugin": "acme.letters",
  "recording": {
    "bytes": 890,
    "calls": 2,
    "ended": "2026-12-06T10:00:00Z",
    "name": "counts"
  }
}
```

## 3. The port begun

`plugins.port` freezes the draft — the snapshot in `frozen/` is the TypeScript to port —, writes the start `rust/src/lib.rs` and the task `rust/TASK.md`, and answers the task. `handlers` has `settings-handler.changed` too: the plugin has a setting, so the start has its event; the TypeScript does not listen to it, so the port removes it. `uncovered` is empty: the recording calls the command, the one handler a contribution of this plugin needs — the event of a setting is not needed.

```sh
webcyclone ctl plugins.port --json '{"plugin": "acme.letters"}'
```

```json
{
  "change": "25abd781a150c231f73c88a5718ecff58b577498",
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 1,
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
      "plugins.port-check"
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
      "what the plugin reads of the clocks comes back from the recording: read the time where the TypeScript reads `Date.now()`; what it makes of random numbers is not compared",
      "the strings and the positions of the services are in units of UTF-16, as in TypeScript: count and cut text where the TypeScript does with `encode_utf16`; a `Map` and a `Set` keep the order things were put in; sorting strings in TypeScript compares units of UTF-16",
      "the limit of a call is checked at every `.await`: long work without one is stopped by the host and ends the instance; keep the state of the module in a `thread_local!` and hold no borrow of it across an `.await`",
      "a handler of the start answers `port.not-ported` until it is ported: replace each; an event whose method the default export of the TypeScript does not have is removed, with its line in `activate`"
    ],
    "snapshot": "/Users/me/Library/Application Support/webcyclone/plugins/acme.letters/frozen",
    "sources": "/Users/me/Library/Application Support/webcyclone/plugins/acme.letters/rust/src",
    "text": "Port the plugin Letters (acme.letters) to Rust: write `rust/src/` of its folder /Users/me/Library/Application Support/webcyclone/plugins/acme.letters so that the version in Rust does what the TypeScript of its snapshot `frozen/` does, as its recording shows. The task in full — the modules, the handlers, the recordings, the rules — is /Users/me/Library/Application Support/webcyclone/plugins/acme.letters/rust/TASK.md; `rust/src/lib.rs` has a function for each handler, which answers `port.not-ported` until it is ported. Check the sources with `plugins.port-check`: it compiles them as the build of the version in Rust does and answers each message of the compiler with its place in `rust/src/`; correct them until `passed` is true. This WebCyclone does not turn a version in Rust on yet: a port ends at a passing check, and a later version of WebCyclone replays the recordings against it and turns it on.",
    "uncovered": [],
    "written": [
      "lib.rs"
    ]
  }
}
```

## 4. The sources in Rust

The port of `src/main.ts`, in place of the start: the same command, the same error word for word, the same calls of services in the same order, and the length counted in units of UTF-16. The first try has a mistake.

```rust rust/src/lib.rs
use webcyclone_plugin_sdk::{Handlers, Plugin, api, api::errors::ApiError};

use api::{notifications, settings, texts::MessageArgument, values::Value};

struct Letters;

impl Plugin for Letters {
    async fn activate() -> Result<Handlers, ApiError> {
        Ok(Handlers::new().command_run(command_run))
    }
}

webcyclone_plugin_sdk::export!(Letters);

async fn command_run(command: String, _args: Vec<api::commands::Argument>) -> Result<(), ApiError> {
    if command != "acme.letters.count" {
        return Err(webcyclone_plugin_sdk::error(
            "acme.letters.unknown-command",
            format!("the plugin has no code for the command {command}"),
            "handle the command in src/main.ts",
        ));
    }
    let word = match settings::get("acme.letters.word")? {
        Value::Text(word) => word,
        _ => String::new(),
    };
    let count = word.encode_utf16().count();
    notifications::show(
        "acme.letters.counted",
        &[
            MessageArgument { name: "word".into(), value: word },
            MessageArgument { name: "count".into(), value: count },
        ],
    )
}
```

## 5. The check

The compiler of Rust is not a part of WebCyclone. The first check says that it is missing; only the person allows its download, in WebCyclone.

```sh
webcyclone ctl plugins.port-check --json '{"plugin": "acme.letters"}'
```

```json
{
  "error": {
    "code": -32000,
    "data": {
      "code": "port.toolchain-missing",
      "expected": "the compiler of Rust installed by WebCyclone",
      "fix": "ask the person to allow the download of the compiler of Rust in the window of WebCyclone, then repeat",
      "message": "it is not installed, and only a person allows WebCyclone to download it",
      "place": "the compiler of Rust 1.100.0"
    },
    "message": "port.toolchain-missing: it is not installed, and only a person allows WebCyclone to download it"
  }
}
```

<!-- person: allow the compiler of Rust -->

Once it is installed, the check compiles the sources and answers each message of the compiler with its place in `rust/src/`.

```sh
webcyclone ctl plugins.port-check --json '{"plugin": "acme.letters"}'
```

```json
{
  "build": {
    "messages": [
      {
        "code": "E0308",
        "hints": [
          {
            "level": "help",
            "message": "try using a conversion method",
            "place": {
              "column": 65,
              "end_column": 65,
              "end_line": 32,
              "line": 32,
              "path": "rust/src/lib.rs"
            },
            "replacement": ".to_string()"
          }
        ],
        "label": "expected `String`, found `usize`",
        "level": "error",
        "message": "mismatched types",
        "place": {
          "column": 60,
          "end_column": 65,
          "end_line": 32,
          "line": 32,
          "path": "rust/src/lib.rs"
        }
      }
    ],
    "passed": false
  },
  "plugin": "acme.letters"
}
```

The value of an argument of a message is a text: the count becomes one with `to_string()`, as `String(word.length)` in the TypeScript.

```rust rust/src/lib.rs
use webcyclone_plugin_sdk::{Handlers, Plugin, api, api::errors::ApiError};

use api::{notifications, settings, texts::MessageArgument, values::Value};

struct Letters;

impl Plugin for Letters {
    async fn activate() -> Result<Handlers, ApiError> {
        Ok(Handlers::new().command_run(command_run))
    }
}

webcyclone_plugin_sdk::export!(Letters);

async fn command_run(command: String, _args: Vec<api::commands::Argument>) -> Result<(), ApiError> {
    if command != "acme.letters.count" {
        return Err(webcyclone_plugin_sdk::error(
            "acme.letters.unknown-command",
            format!("the plugin has no code for the command {command}"),
            "handle the command in src/main.ts",
        ));
    }
    let word = match settings::get("acme.letters.word")? {
        Value::Text(word) => word,
        _ => String::new(),
    };
    // `word.length` of TypeScript counts units of UTF-16, not bytes nor characters.
    let count = word.encode_utf16().count();
    notifications::show(
        "acme.letters.counted",
        &[
            MessageArgument { name: "word".into(), value: word },
            MessageArgument { name: "count".into(), value: count.to_string() },
        ],
    )
}
```

```sh
webcyclone ctl plugins.port-check --json '{"plugin": "acme.letters"}'
```

```json
{
  "build": {
    "messages": [],
    "passed": true
  },
  "plugin": "acme.letters"
}
```

The sources compile. `plugins.port-check` writes nothing and changes nothing: the plugin runs its TypeScript as before, and `port.state` of `plugins.list` is `project` — the port is begun.
