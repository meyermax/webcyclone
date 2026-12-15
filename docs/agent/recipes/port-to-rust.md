# Recipe: porting a plugin to Rust

A small plugin in TypeScript, recorded, then ported to Rust: the task `plugins.port` gives, the sources in Rust, `plugins.port-check` with a mistake of the compiler and after it is corrected, and the version in Rust turned on with `plugins.port-activate` and serving the command. The order of a port, its rules and what the replay compares are [port.md](../port.md); the SDK is [rust-sdk.md](../rust-sdk.md), the services in Rust [rust-api.md](../rust-api.md).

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

A version in Rust is turned on only when it replays every recording of the plugin, and only when a recording reaches each handler of its start — an event too. Record what the plugin does: its command, and a change of its setting, which calls the event of the settings although the TypeScript does not listen to it.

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
webcyclone ctl settings.set --json '{"key": "acme.letters.word", "value": "añb 😀"}'
```

```json
{
  "change": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
  "key": "acme.letters.word",
  "origin": "user",
  "value": "añb 😀"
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
  "change": "25abd781a150c231f73c88a5718ecff58b577498",
  "plugin": "acme.letters",
  "recording": {
    "bytes": 1534,
    "calls": 4,
    "ended": "2026-12-06T10:00:00Z",
    "name": "counts"
  }
}
```

## 3. The port begun

`plugins.port` freezes the draft — the snapshot in `frozen/` is the TypeScript to port —, writes the start `rust/src/lib.rs` and the task `rust/TASK.md`, and answers the task. `handlers` has `settings-handler.changed` too: the plugin has a setting, so the start has its event; the TypeScript does not listen to it, so we remove it from the sources in section 4: `plugins.port` writes a function for every handler of the start and removes nothing. The recording calls it all the same — it changed the setting —, so `uncovered` is empty.

```sh
webcyclone ctl plugins.port --json '{"plugin": "acme.letters"}'
```

```json
{
  "change": "ec21aacac30b18dfde57edef450cd92e8125566e",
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

The start it wrote, `rust/src/lib.rs`: a function for each handler of the start, with the method of the TypeScript it is ported from and its line, each answering `port.not-ported` until it is ported. `rust/TASK.md` is the task of the answer above in Markdown.

```rust
//! The version in Rust of the plugin `acme.letters`, ported from the snapshot of its TypeScript in `frozen/`.
//!
//! WebCyclone wrote this start when the port began: a function for each handler the contributions of
//! `frozen/plugin.toml` reach, each answering `port.not-ported` until it does what the TypeScript does. The task is
//! `rust/TASK.md`. Write only files `.rs` into `rust/src/`: WebCyclone writes the rest of the build.

use webcyclone_plugin_sdk::{Handlers, Plugin, api, api::errors::ApiError};

struct Letters;

impl Plugin for Letters {
    /// The top level of the modules of the TypeScript, in the order they run: `frozen/src/main.ts`. It gives the
    /// handlers the host may call.
    async fn activate() -> Result<Handlers, ApiError> {
        Ok(Handlers::new()
            .command_run(command_run)
            .settings_changed(settings_changed))
    }
}

webcyclone_plugin_sdk::export!(Letters);

/// Runs a command of this plugin. Reached by command acme.letters.count.
///
/// Port it from `commandHandler.run` of the default export of `frozen/src/main.ts`, at line 5.
async fn command_run(_command: String, _args: Vec<api::commands::Argument>) -> Result<(), ApiError> {
    Err(not_ported("command-handler.run"))
}

/// Event: the value of a setting of this plugin changed. Reached by setting acme.letters.word.
///
/// Port it from `settingsHandler.changed` of the default export of the entry module `frozen/src/main.ts`. An event:
/// when the default export of the TypeScript has no such method, the plugin did not listen — remove this function and
/// its line in `activate`.
async fn settings_changed(_key: String, _value: api::values::Value) -> Result<(), ApiError> {
    Err(not_ported("settings-handler.changed"))
}

/// What a handler answers until it is ported: `port.not-ported`. Remove this function when none calls it.
fn not_ported(handler: &str) -> ApiError {
    webcyclone_plugin_sdk::error(
        "port.not-ported",
        format!("the handler {handler} of the version in Rust is not ported yet"),
        "port it from the snapshot of the TypeScript, as its comment in rust/src/lib.rs says",
    )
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

Commit the sources, as any edit of the files of a plugin: each edit then rolls back alone. They are your code: once the version in Rust is on, a plugin that uses the clipboard or the secrets no longer gets them until the person answers again — this one uses neither.

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.letters", "message": "the port of acme.letters to Rust"}'
```

```json
{
  "change": "c96a828d20bf12de39a6be15c1971b7b73ee1750",
  "found": [],
  "paths": [
    "plugins/acme.letters/rust/src/lib.rs"
  ]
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

Commit the sources, as any edit of the files of a plugin: each edit then rolls back alone. They are your code: once the version in Rust is on, a plugin that uses the clipboard or the secrets no longer gets them until the person answers again — this one uses neither.

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.letters", "message": "the count of acme.letters as a text"}'
```

```json
{
  "change": "a2491c91b79d20b1b8b5336efacc16b0a53b703b",
  "found": [],
  "paths": [
    "plugins/acme.letters/rust/src/lib.rs"
  ]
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

## 6. Turned on

`plugins.port-activate` builds the module as the check compiled it, replays the recording against it in an instance of its own and, as nothing differs and the recording calls every handler of the start, turns it on: the version in Rust serves the plugin now, in place of the TypeScript, without a restart. Its `change` rolls it back to the TypeScript.

```sh
webcyclone ctl plugins.port-activate --json '{"plugin": "acme.letters"}'
```

```json
{
  "active": true,
  "build": {
    "messages": [],
    "passed": true
  },
  "change": "2f7a37f15eb652944168a385edaf1b3109aaf3a5",
  "plugin": {
    "account": {
      "busiest_code_microseconds": 420,
      "calls": 3,
      "code_microseconds": 640,
      "errors": 0,
      "memory_bytes": 1441792,
      "reloads": 2,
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
      "state": "active"
    },
    "problems": [],
    "state": "running",
    "version": "0.1.0"
  },
  "recordings": [
    {
      "calls": 4,
      "differences": [],
      "name": "counts",
      "passed": true,
      "replayed": 4
    }
  ],
  "uncovered": []
}
```

The command, served by the version in Rust. `notifications.list` has its notification first, then the two the TypeScript gave while it was recorded: the same text, the length in units of UTF-16 — 6 for "añb 😀", which has 5 characters and 9 bytes.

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
webcyclone ctl notifications.list --json '{"plugin": "acme.letters"}'
```

```json
{
  "notifications": [
    {
      "actions": [],
      "by": "plugin",
      "id": "acme.letters.counted",
      "plugins": [
        "acme.letters"
      ],
      "severity": "information",
      "shown": true,
      "text": "añb 😀 is 6 long",
      "time": "2026-12-06T10:00:01Z"
    },
    {
      "actions": [],
      "by": "plugin",
      "id": "acme.letters.counted",
      "plugins": [
        "acme.letters"
      ],
      "severity": "information",
      "shown": false,
      "text": "añb 😀 is 6 long",
      "time": "2026-12-06T10:00:00Z"
    },
    {
      "actions": [],
      "by": "plugin",
      "id": "acme.letters.counted",
      "plugins": [
        "acme.letters"
      ],
      "severity": "information",
      "shown": false,
      "text": "héllo 😀 is 8 long",
      "time": "2026-12-06T10:00:00Z"
    }
  ],
  "truncated": 0
}
```

`plugins.port-info` says what the gate checked when it turned the port on: the fingerprints of the snapshot and of the sources, the module, the versions of the contract and of the compiler, the recordings. An edit of `rust/src/` or of the snapshot since makes the port `stale`, and the TypeScript runs until it is turned on again.

```sh
webcyclone ctl plugins.port-info --json '{"plugin": "acme.letters"}'
```

```json
{
  "checked": {
    "compiler": "1.100.0",
    "contract": "0.4.2",
    "module": "a540e34167bf08dbfa2f4c585c5acae1295525d38a98aaa73d0a35e28f525b31",
    "recordings": [
      "counts"
    ],
    "snapshot": "b85a2b15154cc950acc09f6d19535b4fd0c2e445effd557b257904c29b22a8cd",
    "sources": "eb3dda68bf8414c102b892efd56cc36800aafc90a0122cd454d07342c604be35"
  },
  "machine": {
    "compiler": "installed",
    "sandbox": true
  },
  "plugin": "acme.letters",
  "port": {
    "state": "active"
  },
  "sources": "/Users/me/Library/Application Support/webcyclone/plugins/acme.letters/rust/src",
  "uncovered": []
}
```
