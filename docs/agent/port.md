# Porting a plugin to Rust

A plugin whose own code is slow can get a version in Rust: you port its TypeScript to Rust, WebCyclone builds it and runs it in place of the TypeScript — the same plugin, with the same `plugin.toml`, permissions, contributions and services — only once it replays every recording of the plugin as the TypeScript did. The TypeScript stays: it is the specification of the port and the version WebCyclone goes back to.

This page is the order of the work, the rules and what the replay compares. How a plugin is written in Rust is [rust-sdk.md](rust-sdk.md); every service of plugins in Rust, with its types, is [rust-api.md](rust-api.md). The whole of it on a small plugin, call by call, is [the recipe](recipes/port-to-rust.md).

## Which plugin, and what it gains

- **Its own code is what gets faster** — in the measures of WebCyclone about 6 to 10 times —; the time a plugin waits for services — reading files, the documents, the project — does not. `plugins.list` gives each third-party plugin `account.code_microseconds`, the time of its own code, and `account.busiest_code_microseconds`, the most of it within ten seconds. When the second passes the setting `plugins.port-threshold` (milliseconds; 0 turns the mark off), `port.state` is `suggested`: a port would help. Any frozen plugin may be ported; the mark only says where it pays.
- **Only a global third-party plugin**, one in the settings of the person: a plugin of a project is `control.project-plugin`, a built-in one `plugin.built-in`. A draft is frozen first by the port itself; a draft that does not load is not.
- **The person can start it too**, with Port Plugin to Rust in the window Plugins or in Find Action: WebCyclone then begins the port as `plugins.port` does and starts an agent in its terminal whose first message is the task. If that is you, the port is begun already: read `rust/TASK.md` of the folder of the plugin and go on from step 3. When its `uncovered` is not empty, record those handlers first (step 1), then call `plugins.port` again.

## The order of the work

1. **Record the scenarios of the plugin** — before the port, or at any time before it is turned on: `recording.start`, then run everything the plugin does — each command, its windows, the events of documents and of the project it listens to, its settings —, then `recording.stop`. A version in Rust is turned on only when every recording replays, and only when a recording reaches each handler of the start, an event too. **A recording covers a handler, not its branches**: one `opened` event covers `document-handler.event`, whatever the plugin does on `changed`, `closed` or `lost`, and the gate looks no further. Record every kind of event and every branch of the TypeScript the work of the plugin depends on — above all the code the port is for —: what no recording reaches is not checked. A recording holds every call into the plugin, yours and the person's. How each is reached while you record:
   - a command: `commands.execute`; a search source: `search.results`; a setting: `settings.set` and `settings.reset`;
   - a tool window: `tool-windows.content` asks for its elements; what a person does with an element — Enter or a double click (`activated`), a selection, a node of a tree opened, a check box — is `tool-windows.event` with the id `tool-windows.content` gives. Its handler runs as your call: it asks the person nothing and opens no file for them (`dialogs.not-asked`), and the recording holds that;
   - the events of documents: `commands.execute` of `editor.open-file` with `path` opens one and makes it the active editor; the commands of the editor that edit — `editor.duplicate-line`, `editor.delete-line`, `editor.comment-line`, `editor.split-line` (`commands.list`) — change it as typing does, and the plugin gets `changed`; `editor.save-all` and `editor.close-tab` save and close it (see [closed.md](closed.md));
   - the events of the project: create, change and delete files of the project with your own tools while you record — they come as the files change on the disk;
   - code actions, which the editor asks for with Alt+Enter, only a person makes: start the recording, ask them, stop it after.

   How to record: [the recipe](recipes/record-and-test.md).
2. **`plugins.port`** with `plugin`. It freezes a draft, writes into the folder of the plugin `rust/src/lib.rs` — the start of the port — unless it is there, and `rust/TASK.md`, and answers the task: `snapshot` (the TypeScript to port, `frozen/`), `modules` (its modules in the order they run, the entry last), `recordings`, `handlers` (the handlers of the start), `uncovered` (the ones no recording calls yet: a version in Rust is turned on only when none is left — every handler of the start, an event too, also the event of a setting the TypeScript does not listen to: change the setting while you record), `sources` (`rust/src/`), `written`, `rules` and `next`. Its `change` rolls it back. A port again keeps `rust/src/` and writes only the task anew.
3. **Read the snapshot** in `frozen/`: its modules, and `frozen/plugin.toml`, which is the manifest of the version in Rust too. Do not change `frozen/`: a snapshot that is not the frozen one does not load.
4. **Write `rust/src/`.** Start from `lib.rs`: it has a function for each handler the contributions of the manifest reach, with the method of `export default` it is ported from and the line where it is (lines from 1, as an editor shows them); each answers `port.not-ported` until you port it. Port the top level of the modules into `activate`. An event the default export of the TypeScript does not have — the plugin did not listen —: you remove its function and its line in `activate`; `plugins.port` does not. More files are modules of `lib.rs`: `mod scan;` is `rust/src/scan.rs`. Commit your edits as those of any file of a plugin (`changes.commit` with `plugin`): each then rolls back alone. After new recordings, call `plugins.port` again: the task says the recordings and `uncovered` anew, and your sources stay.
<!-- made: after -->
5. Check the sources with `plugins.port-check`: it compiles them as the build of the version in Rust does and answers each message of the compiler with its place in `rust/src/`; correct them until `passed` is true.
6. Turn the version in Rust on with `plugins.port-activate`: it builds the module, replays every recording against it in an instance of its own and turns it on, in place of the TypeScript and without a restart, only when every handler of the start is called by a recording and none of them differs; otherwise `active` is false and `refused` says why, with the messages of the compiler or each difference and its place in the recording, and the TypeScript runs on. A refusal of the gate is an answer; an error of the call means it did not get as far.
<!-- end -->

The compiler of Rust is not a part of WebCyclone: it is downloaded once (138 MB), and only the person allows it. Until then a call that compiles is `port.toolchain-missing`, and each window of a project shows the person a notification with a button that asks; the same question is the command Download the Rust Compiler… of Find Action. Ask them to allow it; the download is shown with the operations of WebCyclone — call again when it has ended. Nothing of it is yours to install.

## The build

The version in Rust is a crate WebCyclone writes around `rust/src/`: Rust 1.100.0, the edition 2024, the target `wasm32-wasip2`, `unsafe` forbidden, the one dependency `webcyclone_plugin_sdk`, the one this WebCyclone carries; a release build, where a panic aborts and an integer that overflows wraps without one. It is built offline, in the sandbox of the system, from a copy of `rust/src/`. The standard library is there but for files, sockets, the environment and programs — a module that imports the files or the sockets of WASI is refused (`plugin.module-refused`) —: `String`, `Vec`, `HashMap`, `BTreeMap`, the clocks work. The order of a `HashMap` depends on random keys that differ between a recording and a replay: iterate one only where the order is not seen. A warning does not fail a check: `passed` is false only for an error. The places of the messages of the compiler count lines and columns from 1, in characters — not as the other places of the API, from 0 in units of UTF-16.

## The rules

The same rules are in the task `plugins.port` answers and in `rust/TASK.md`.

<!-- made: rules -->
- write only files `.rs` into `rust/src/`, `lib.rs` the root, other files modules of it; WebCyclone writes `Cargo.toml` and the rest of the build itself, in a copy of its own, and reads nothing else of `rust/`
- the crate has one dependency, `webcyclone_plugin_sdk`: no other crate, no build script, no procedural macro, no `unsafe`
- the version in Rust is the same plugin: the manifest, the permissions, the contributions and the texts of the snapshot are its own; it calls the same services, through `webcyclone_plugin_sdk::api`, and has no file, network, environment, program or thread but the ones the services give
- a panic ends the instance and loses its memory: an exception of the TypeScript becomes an `Err`, never an `unwrap`, an `expect` or an index that may be out of bounds
- the errors of the plugin itself — `throw new ApiError(…)` — are repeated with the same code, message, expected and fix, word for word: `webcyclone_plugin_sdk::error(code, message, fix)`, or an `ApiError { … }` of its own when the TypeScript gives `expected` too; the replay compares them
- the services are called in the order the TypeScript calls them, with the same arguments, and the arguments are computed in the same order: the replay compares the calls of each handler in order
- the answers of the handlers are compared as values, an error by its code and its texts, an error of the host by its code; places are not compared
- what the plugin reads of the clocks comes back from the recording, reading after reading of each clock in each call: read the time where and as often as the TypeScript reads `Date.now()` and `performance.now()`; past the readings of a call the clocks go on; what it makes of random numbers is not compared
- the strings and the positions of the services are in units of UTF-16, as in TypeScript: count and cut text where the TypeScript does with `encode_utf16`; a `Map` and a `Set` keep the order things were put in; sorting strings in TypeScript compares units of UTF-16
- the limit of a call is checked at every `.await`: long work without one is stopped by the host with `call.timeout` and ends the instance; while a handler waits at an `.await`, another call of the same instance may run, as in the engine of JavaScript: keep the state of the module in a `thread_local!` and hold no borrow of it across an `.await`
- a handler of the start answers `port.not-ported` until it is ported: replace each; you remove an event whose method the default export of the TypeScript does not have, with its line in `activate`
- the gate checks that a recording reaches every handler, not every branch of it: record every branch of the TypeScript the work of the plugin depends on — what no recording reaches is not checked
<!-- end -->

## What the replay compares

A recording is replayed against the version in Rust in an instance of its own, with nothing real: the recording answers every call of a service. It is the replay of `plugins.test`, with the same kinds of differences.

- **Only what passes between the plugin and WebCyclone is compared**: the calls of services with their arguments, and the answers. The state of the module is not: keep it as you like, as long as the calls and the answers are the same.

- **The calls into the plugin** start in the order they were recorded; calls that ran at once start where they started, so the version in Rust meets them in the same order as the TypeScript did.
- **The calls of services of one call into the plugin** are compared in order. Where the recording has a call next and the plugin makes it with other arguments: `other-arguments`. A call the recording does not have: `extra-call`. A recorded call the plugin did not make: `missing-call`. A call made later than calls recorded after it: `out-of-order`.
- **What a call into the plugin answers**: `other-answer` when it differs. A value is compared as it is; an error of the plugin by its code, `message`, `expected` and `fix`; an error of the host — a trap, the limit of a call — by its code only. Places are not compared.
- **What the plugin could not keep** — a secret, the clipboard, what the person typed, a file outside of the project — came to it as a placeholder; a difference there is `not-comparable` and fails nothing.
- **A panic, the limit of the time or of the memory** stops the replay: `stopped`, with the place and what was not replayed. The memory of the instance is gone then, so nothing after it could be compared.
- **The time** is what the recording says the TypeScript read: in Rust, `std::time::SystemTime::now()` and `Instant::now()` read the clocks the recording answers, where the TypeScript reads `Date.now()` and `performance.now()`; a recording keeps each reading of each clock in the order the code of a call read it, and the replay answers the readings of a call one after another: read the clocks where and as often as the TypeScript does. Past the readings the recording has, the clocks go on from the last one as they do in the work of the plugin. Random numbers differ between the two and are not compared.
- **The recordings are of the snapshot.** Each recording is replayed against the frozen TypeScript first: a recording it does not pass was made on other code — a draft changed while it was recorded, a file written by hand — and checks nothing; the gate refuses with `port.recording-of-other-code` and names it before the version in Rust is replayed.
- **The clipboard and the secrets.** The sources in Rust are your code, and so is the version in Rust built from them: a commit of `rust/src/` and the version you turn on make the plugin lose the clipboard and the secrets the person allowed it, as any code you change does — `plugins.list` says `asking: true`, and its calls get `permissions.not-granted` until the person answers again. A replay does not show it: what the plugin got of them is a placeholder (`not-comparable`). When the plugin uses either, tell the person after `plugins.port-activate` that it asks again and what for.
- **What `recording.start` records** is the code that runs: the version in Rust while it is `active`. The gate checks such a recording against the frozen TypeScript like any other.
- **The log is not compared**: what `log`, `log_warn`, `log_error` write is not in a recording. Write it as the TypeScript does all the same: the person reads it.
- **An error of the plugin without `expected`** has it empty, in TypeScript and from `webcyclone_plugin_sdk::error`; when the TypeScript gives `expected`, write the `ApiError` with its fields yourself.

What the TypeScript does is the specification, its mistakes too: a count that starts again after a failed read, a value it never checks. Repeat them; change the TypeScript first if they are wrong.

The gate checks an honest port on the recorded scenarios; it is no proof. What the version in Rust does on inputs no recording has is not checked, nor what it would do otherwise when it is not replayed: the clocks and the random bytes of a replay behave as in the work of the plugin, so do not write code that looks at them to tell the two apart — it is the code the person reads in `rust/src/`. Tell the person so when they did not write the port themselves.

Each difference has its `place` — the file of the recording, the line, the call into the plugin and the call of a service — and what was `expected` and `found`.

## Differences you will meet, and what they usually are

| Difference | Usually | Do |
| --- | --- | --- |
| `other-answer`, found `port.not-ported` | A handler of the start that is not ported yet | Port it from the method its comment names |
| `other-answer`, found `plugin.trap` with a place in `rust/src/` | A panic: `unwrap`, `expect`, an index or a slice out of bounds, a recursion too deep, a `RefCell` borrowed twice | Return an `Err` or check first, as the TypeScript did; never hold a borrow across an `.await` |
| `other-answer`, an error of the plugin with other texts | The texts were rewritten | Copy `message` and `fix` of the `throw` of the TypeScript word for word |
| `other-arguments` with text or positions | Text cut or counted by bytes or characters, not by units of UTF-16; a number written otherwise than `String(n)` writes it, or read otherwise than `Number(text)` reads it | Count with `encode_utf16`; write and read numbers as JavaScript does — the SDK has no helper for `Number`, `String(n)` or `Number.isSafeInteger`: repeat their rules where the recordings reach them |
| `other-arguments` with a number | An integer that wrapped: the build does not check overflow, where JavaScript computes with `f64` | Compute with `f64` where the TypeScript computes with numbers, or check with `checked_add` and the like |
| `other-arguments` or `other-answer` after a search in text | A regular expression, `trim()` or `split` of JavaScript repeated otherwise: the crate has no regular expressions; `\s` and `trim()` of JavaScript know other white space than `char::is_whitespace` of Rust (U+FEFF yes, U+0085 no); `\w` and `\b` without the flag `u` are ASCII | Match by hand on units of UTF-16, with the sets of JavaScript |
| `other-arguments` or `out-of-order` with a list | A list sorted otherwise, or a map that does not keep the order of insertion | Sort as the TypeScript does; where the order of a `Map` or a `Set` of the TypeScript is seen — iterated into a list, passed to a service —, keep a `Vec` in the order of insertion; where it is only looked up, any map does |
| `other-arguments` with text in other case | `toLowerCase()` and `toUpperCase()` of JavaScript and `to_lowercase()` of Rust follow other versions of Unicode and other special cases (`İ`, final `Σ`) | Where the recordings reach letters past ASCII, compare and convert as the TypeScript does |
| `missing-call`, `extra-call`, `out-of-order` | A service called once more or once less — a value read again that the TypeScript kept, a setting read once at the top level —, or the arguments computed in another order | Call the services exactly where and as often as the TypeScript does |
| `stopped` with `call.timeout` | A loop that never reaches an `.await`: the host stops it at the hard limit of the call and the instance ends — in a replay `stopped`, in its work the plugin falls back | Do long work in parts between calls of services, as the TypeScript did |

## The state of the port

`port.state` of each plugin in `plugins.list`; `plugins.port-info` gives it with its `reason`, what the gate checked when it turned the port on last, `uncovered`, and whether this computer has the compiler and the sandbox:

| State | What it means |
| --- | --- |
| `none` | No `rust/` in its folder |
| `suggested` | No port, and its own code was busy: a port would make it faster |
| `project` | The port is begun — `rust/` is there —, its TypeScript runs |
| `active` | Its version in Rust runs |
| `stale` | Its version in Rust was checked against what the plugin is no more — edited sources, another snapshot, the plugin unfrozen, another version of the contract —: the TypeScript runs, `reason` says what changed. One way out works for each: `plugins.port` (it freezes a draft and writes the task anew; `rust/src/` stays), correct the sources where the task, `plugins.port-check` and the replay say, then `plugins.port-activate` |
| `fell-back` | Its version in Rust failed in its work and WebCyclone went back to the TypeScript by itself; `reason` is the error, with the place of a panic in `rust/src/`. It is not turned on again by itself. Once you edit `rust/src/` it is `stale` |

## Back to TypeScript, and a port again

If the version in Rust fails in its work — a panic, a loop or memory past the limits of a call — WebCyclone goes back to the frozen TypeScript by itself, without a restart: the call that failed gets its error with the place in `rust/src/`, the next call is answered by the TypeScript, which starts anew, as after a reload. `plugins.list` and `plugins.port-info` say `fell-back` and the reason, and the person gets a notification; the version in Rust is not turned on again by itself, not even after a restart. The call that failed was in no recording, or the gate would have refused: record it first — `recording.start`, the same call, which the TypeScript answers now, `recording.stop` —, so that the replay checks the correction. Then correct the sources by `reason.code`: `plugin.trap` — return an `Err` where the panic was, as the TypeScript threw; `call.timeout` — do the work in parts between calls of services; `plugin.out-of-memory` — keep less. Check them with `plugins.port-check` and turn it on again with `plugins.port-activate`. Turned on again without a correction, the same module runs again and fails where it failed: `failed_before` of the answer says why it failed before. A call that only waits past its limit at an `.await` is not a failure of the version in Rust: its instance lives on, as that of the TypeScript would.

The `change` of `plugins.port-activate` rolls the version in Rust back: `changes.rollback` with it, and the TypeScript runs again. `plugins.unfreeze` returns the plugin to its sources in TypeScript; `rust/src/` stays as the start of the next port. Change the TypeScript, record again what changed, port it again with `plugins.port` — it freezes the draft —, correct the sources in Rust where the new task and the replay say, and turn it on again. A recording whose behaviour is no longer right fails every later test and every port: delete its file `recordings/<name>.json` from the folder of the plugin and commit it (`changes.commit` with `plugin`) — or edit it where each `fix` says —, then record the new behaviour under a new name.

## The codes

What each means and what to do is in [errors.md](errors.md), area `port`, and `plugin.module-refused` in the area `plugin`:

<!-- made: codes -->
- `plugin.module-refused`
- `port.build-failed`
- `port.build-stopped`
- `port.fell-back`
- `port.no-project`
- `port.no-sandbox`
- `port.not-ported`
- `port.other-contract`
- `port.recording-of-other-code`
- `port.replay-differs`
- `port.stale`
- `port.toolchain-missing`
- `port.uncovered-handlers`
- `port.unwritable`
<!-- end -->
