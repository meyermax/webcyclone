# The SDK of a plugin in Rust

How the version in Rust of a plugin is written: the crate `webcyclone_plugin_sdk`, the plugin and its handlers, the errors, the log, the limits, and what differs from TypeScript. The services it calls are [rust-api.md](rust-api.md); the order of a port and its rules are [port.md](port.md).

<!-- Made from the SDK of this WebCyclone (`webcyclone_plugin_sdk` 0.1.0, the contract of plugins 0.4.3); do not edit. -->

A plugin of WebCyclone is written in TypeScript. When it is frozen, it may get a version in Rust, ported from its
snapshot: the same plugin — the same `plugin.toml`, permissions, contributions and recordings — whose code is a
WASM component instead of JavaScript. The host calls it as it calls the TypeScript: the same services, the same
limits, the same checks of each call, the same recordings.

## A plugin

What `export default { … }` is in TypeScript is `Handlers`: the plugin names the methods it has, each a function
that returns a future of `Result<T, ApiError>`. What the top level of the modules of the TypeScript does is
`Plugin::activate`: it runs once when an instance is made, may call services, and gives the handlers.

```rust
use webcyclone_plugin_sdk::{Handlers, Plugin, api, api::errors::ApiError};

struct Hello;

impl Plugin for Hello {
    async fn activate() -> Result<Handlers, ApiError> {
        Ok(Handlers::new().command_run(run))
    }
}

async fn run(command: String, _args: Vec<api::commands::Argument>) -> Result<(), ApiError> {
    webcyclone_plugin_sdk::log(&format!("{command} ran"));
    Ok(())
}

webcyclone_plugin_sdk::export!(Hello);
```

## From TypeScript to Rust

- The services of `webcyclone:plugin` are the modules of `api`: `documents.read(path)` is
  `api::documents::read(path.clone()).await`, a service that is not `async` in the contract is a plain function. A
  function that is `async` takes its strings and lists owned (`String`, `Vec<T>`); one that answers at once borrows
  them (`&str`, `&[T]`, `Option<&T>`). Their types are the ones of the contract with names in Rust:
  `tool-windows.list-item` is `api::tool_windows::ListItem`.
- `throw new ApiError({ code, message, fix })` is `return Err(webcyclone_plugin_sdk::error(code, message, fix))`; an
  error of a service is returned as it came, with `?`.
- `console.log`, `console.warn`, `console.error`, `console.debug` are `log`, `log_warn`, `log_error`,
  `log_debug`.
- The state of the module of a plugin is kept in `thread_local!` or in an `Rc<RefCell<…>>` the handlers share: an
  instance runs on one thread.
- A handler the plugin does not have answers `plugin.missing-handler`, as in TypeScript; an event it does not
  listen to is nothing.

## What differs from TypeScript

- **A panic ends the instance and its memory**: the call ends with `plugin.trap`, its place in the source is in the
  error, and the next call makes a new instance, whose `activate` runs again. Return `Err` instead: no `unwrap`, no
  `expect`, no indexing that may be out of bounds where an exception of the TypeScript was caught.
- **The limit of a call is checked at every `.await`**: a call whose time is over is dropped there and ends with
  `call.timeout`, the instance lives on. Code that does not reach an `.await` is stopped by the host at the hard limit
  of the call: the call ends with `call.timeout` too, and the instance with it — a replay says `stopped`, and in its
  work the plugin goes back to its TypeScript.
- **No file, network, environment, program or thread**: the standard library has none of them here — the host
  gives the module no directory, no socket, no variable and no argument, and a module that imports the interfaces
  of files or sockets of WASI is refused (`plugin.module-refused`). What a plugin reads and does goes through the
  services, which check its permissions. `std::env::temp_dir()` panics.
- **No `unsafe`**: the crate of a plugin forbids it; no dependency but this SDK.

## How the calls run

Every call does what the engine of JavaScript does for the host: it asks the host which call it is, then whether
its time is over before any code of the plugin runs — where its limit starts and its entry of a recording is placed
— and again at every poll of its future, that is after every `.await`.

An instance runs the code of one call at a time, but calls interleave where they wait, as in the engine of
JavaScript: while a handler waits at an `.await`, the host may start another call of the same instance. A borrow
of the state held across an `.await` is then borrowed twice, and panics.

## The items of the crate

### `api`

```rust
pub use bindings::webcyclone::plugin as api;
```

The services of the contract `webcyclone:plugin` and their types, one module per interface: `api::documents::read`,
`api::commands::execute`, `api::errors::ApiError`. Each function and type has the text of the contract.

### `VERSION`

```rust
pub const VERSION: &str = "0.1.0";
```

The version of this crate.

### `Answer`

```rust
pub type Answer<T> = Pin<Box<dyn Future<Output = Result<T, ApiError>>>>;
```

The future of the answer of a handler.

### `Plugin`

```rust
pub trait Plugin {
    /// The top level of the plugin, what the top level of the modules of its TypeScript does: it runs once when an
    /// instance is made — the entry `activate` of a recording —, may call services, and gives the handlers the host may
    /// call. An error ends the load: no handler runs, and the error is the one of the call that needed the plugin.
    fn activate() -> impl Future<Output = Result<Handlers, ApiError>>;
}
```

A plugin: what its top level does, and the handlers it has. `export!` makes the module of the type that implements
it.

### `export!`

```rust
webcyclone_plugin_sdk::export!(MyPlugin);
```

Exports the plugin: `webcyclone_plugin_sdk::export!(Todo);`, once in the crate, with the type that implements
`Plugin`.

### `log`

```rust
pub fn log(message: &str);
```

A line of the log of the plugin, what `console.log` writes in TypeScript.

### `log_warn`

```rust
pub fn log_warn(message: &str);
```

What `console.warn` writes.

### `log_error`

```rust
pub fn log_error(message: &str);
```

What `console.error` writes.

### `log_debug`

```rust
pub fn log_debug(message: &str);
```

What `console.debug` writes.

### `error`

```rust
pub fn error(code: &str, message: impl Into<String>, fix: &str) -> ApiError;
```

An error of the plugin, what `throw new ApiError({ code, message, fix })` is in TypeScript: `code` is
`<area>.<reason>` of the plugin, `fix` says what to do. The host adds where it happened.

### `limits`

```rust
pub fn limits() -> Option<Limits>;
```

The limits the host gave the instance before its plugin was loaded; `None` before. The time of a call and the size
of an answer are checked by the host, not here.

## The handlers

`Handlers::new()` and one method a handler give the handlers of a plugin: `Handlers::new().command_run(run).tool_window_list_items(items)`. A handler is a function of the arguments of the contract that returns a future of `Result<T, ApiError>` — an `async fn` like the one in the table. The host calls only the handlers the contributions of `plugin.toml` need; one they need and the plugin does not give ends with `plugin.missing-handler`, and an event the plugin does not listen to is nothing. `api` in the table is `webcyclone_plugin_sdk::api`.

| In `export default` of TypeScript | The method of `Handlers` | The handler in Rust | Without it | What it is |
| --- | --- | --- | --- | --- |
| `commandHandler.run` | `command_run` | `async fn command_run(command: String, args: Vec<api::commands::Argument>) -> Result<(), ApiError>` | `plugin.missing-handler` | Runs a command of this plugin. |
| `settingsHandler.changed` | `settings_changed` | `async fn settings_changed(key: String, value: api::values::Value) -> Result<(), ApiError>` | the plugin does not listen | Event: the value of a setting of this plugin changed. |
| `toolWindowHandler.treeChildren` | `tool_window_tree_children` | `async fn tool_window_tree_children(window: String, parent: Option<String>) -> Result<Vec<api::tool_windows::TreeNode>, ApiError>` | `plugin.missing-handler` | The children of a tree node in the order they are shown; without `parent` the top level. |
| `toolWindowHandler.listItems` | `tool_window_list_items` | `async fn tool_window_list_items(window: String) -> Result<Vec<api::tool_windows::ListItem>, ApiError>` | `plugin.missing-handler` | The items of a list in the order they are shown. |
| `toolWindowHandler.text` | `tool_window_text` | `async fn tool_window_text(window: String) -> Result<String, ApiError>` | `plugin.missing-handler` | The text of the window; 100 000 lines are shown, and 5000 characters of a line. |
| `toolWindowHandler.tableRows` | `tool_window_table_rows` | `async fn tool_window_table_rows(window: String, sort: Option<api::tool_windows::TableSort>, first: u32, count: u32) -> Result<api::tool_windows::TablePage, ApiError>` | `plugin.missing-handler` | At most `count` rows of a table from the row `first` on, counted from zero, in the order of `sort`, absent: the plugin's own. |
| `toolWindowHandler.form` | `tool_window_form` | `async fn tool_window_form(window: String) -> Result<api::tool_windows::FormContent, ApiError>` | `plugin.missing-handler` | The fields of a form, with their values. |
| `toolWindowHandler.event` | `tool_window_event` | `async fn tool_window_event(window: String, event: api::tool_windows::ToolWindowEvent) -> Result<(), ApiError>` | the plugin does not listen | Event: the user did something in the window. |
| `documentHandler.event` | `document_event` | `async fn document_event(event: api::documents::DocumentEvent) -> Result<(), ApiError>` | the plugin does not listen | Event: something happened to a document in one of the languages of the listener. |
| `projectHandler.event` | `project_event` | `async fn project_event(event: api::project::ProjectEvent) -> Result<(), ApiError>` | the plugin does not listen | Event: something happened to the project. |
| `languageHandler.complete` | `language_complete` | `async fn language_complete(provider: String, place: api::languages::Place, trigger: Option<String>) -> Result<api::languages::CompletionList, ApiError>` | `plugin.missing-handler` | `trigger` is the character that the user typed; absent when the user asked or goes on typing a word. |
| `languageHandler.resolveCompletion` | `language_resolve_completion` | `async fn language_resolve_completion(provider: String, document: api::documents::Document, data: String) -> Result<api::languages::CompletionDetails, ApiError>` | `plugin.missing-handler` | `data` is the one of an item of the last answer to `complete`. |
| `languageHandler.hover` | `language_hover` | `async fn language_hover(provider: String, place: api::languages::Place) -> Result<Option<api::languages::HoverText>, ApiError>` | `plugin.missing-handler` |  |
| `languageHandler.signatures` | `language_signatures` | `async fn language_signatures(provider: String, place: api::languages::Place, reason: api::languages::SignatureReason) -> Result<Option<api::languages::SignatureHelp>, ApiError>` | `plugin.missing-handler` |  |
| `languageHandler.locate` | `language_locate` | `async fn language_locate(provider: String, place: api::languages::Place, target: api::languages::Target) -> Result<Vec<api::languages::Location>, ApiError>` | `plugin.missing-handler` | The usages include the declaration. |
| `languageHandler.prepareRename` | `language_prepare_rename` | `async fn language_prepare_rename(provider: String, place: api::languages::Place) -> Result<Option<api::languages::RenameCheck>, ApiError>` | `plugin.missing-handler` | Absent if there is nothing with a name. |
| `languageHandler.rename` | `language_rename` | `async fn language_rename(provider: String, place: api::languages::Place, new_name: String) -> Result<api::languages::RenameAnswer, ApiError>` | `plugin.missing-handler` |  |
| `languageHandler.codeActions` | `language_code_actions` | `async fn language_code_actions(provider: String, document: api::documents::Document, range: api::text::Range, kind: Option<api::languages::CodeActionKind>) -> Result<Vec<api::languages::CodeAction>, ApiError>` | `plugin.missing-handler` | What can be done about the range; `kind` limits it to one kind. |
| `languageHandler.resolveCodeAction` | `language_resolve_code_action` | `async fn language_resolve_code_action(provider: String, document: api::documents::Document, data: String) -> Result<Vec<api::documents::DocumentEdits>, ApiError>` | `plugin.missing-handler` | The edits of an action of the last answer to `code-actions`. |
| `languageHandler.format` | `language_format` | `async fn language_format(provider: String, document: api::documents::Document, range: Option<api::text::Range>) -> Result<Option<Vec<api::text::TextEdit>>, ApiError>` | `plugin.missing-handler` | The edits that format the document or a range of it, possibly none. |
| `languageHandler.documentSymbols` | `language_document_symbols` | `async fn language_document_symbols(provider: String, document: api::documents::Document) -> Result<Vec<api::languages::DocumentSymbol>, ApiError>` | `plugin.missing-handler` |  |
| `languageHandler.lineMarks` | `language_line_marks` | `async fn language_line_marks(provider: String, document: api::documents::Document, lines: api::text::Range) -> Result<Vec<api::languages::LineMark>, ApiError>` | `plugin.missing-handler` | The marks of the declarations whose names start in `lines`, in the order of the lines; several on a line are possible, one of a kind. |
| `searchHandler.search` | `search` | `async fn search(source: String, query: api::search::SearchQuery) -> Result<(), ApiError>` | `plugin.missing-handler` | Looks for the query and adds the results with `search.add` as it finds them. |
| `backgroundHandler.run` | `background_run` | `async fn background_run(task: String) -> Result<(), ApiError>` | `plugin.missing-handler` | Runs a task. |
| `vcsHandler.base` | `vcs_base` | `async fn vcs_base(provider: String, path: String) -> Result<Option<api::vcs::FileBase>, ApiError>` | `plugin.missing-handler` | The base of a file of the project; absent when there are no marks for it: not in the repository, ignored, binary. |
| `vcsHandler.annotations` | `vcs_annotations` | `async fn vcs_annotations(provider: String, path: String) -> Result<Vec<api::vcs::Annotation>, ApiError>` | `plugin.missing-handler` | Who last changed each line of the base of a file, for the column of annotations. |
| `vcsHandler.event` | `vcs_event` | `async fn vcs_event(provider: String, event: api::vcs::VcsEvent) -> Result<(), ApiError>` | the plugin does not listen | Event: something changed in the watched directories. |
| `pickListHandler.items` | `pick_list_items` | `async fn pick_list_items(list: String, context: Option<String>) -> Result<Vec<api::pick_lists::PickItem>, ApiError>` | `plugin.missing-handler` | The items of a list in the order they are shown; of more than 10 000 the first ones are kept. |
| `terminalHandler.run` | `terminal_run` | `async fn terminal_run(provider: String, run: u32, title: String, command: api::processes::ProcessCommand) -> Result<(), ApiError>` | `plugin.missing-handler` | Opens a tab and starts the program of `terminals.run` in it, with the number of the run; the core has checked the trust. |
| `terminalHandler.stop` | `terminal_stop` | `async fn terminal_stop(provider: String, run: u32) -> Result<(), ApiError>` | `plugin.missing-handler` | Ends the program of a run. |
