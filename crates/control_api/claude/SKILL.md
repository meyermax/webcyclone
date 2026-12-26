---
name: plugins
description: Make, change, check and port to Rust plugins of WebCyclone, the IDE that started this session - a command, a tool window, a setting, a key binding, a status item, a notification, a search source. Use it whenever the person asks for a plugin, a command, a window, a setting or keys in WebCyclone, asks why a plugin of WebCyclone does not work, or asks to port a plugin to Rust.
---

# Plugins of WebCyclone

WebCyclone started this session in a tab of its terminal, in the root of its project, and connected it to its control API in two ways, both allowed without a question:

- the MCP server `webcyclone` of this plugin: each method of the API is a tool of the same name, with `_` for the dot (`app.info` is `app_info`);
- the command `webcyclone ctl <method> --json '{…}'` in Bash: the same methods.

Both reach this WebCyclone and this project. Configure no other server.

## The work

1. `app.info`: the versions, the open project, and whether the person trusts it.
2. `plugins.create`: the folder of a new plugin from a template, in the settings of the person, not in the project.
3. Edit its files with your own tools; `webcyclone.d.ts` in it declares what its code can call.
4. `changes.commit` after each edit, before you load or run it: each edit then rolls back alone.
5. `plugins.reload`, then check what it does: `commands.execute`, `plugins.log`, `plugins.list`, and what the person sees — `tool-windows.content`, `notifications.list`, `status-bar.items`, `search.results`.
6. Tell the person what you made, how you checked it, what only they can do, and that `changes.rollback` takes it all back.

## The code of the project

Ask WebCyclone about names instead of looking for them in the text: it knows imports, types and names that are called the same.

- `search.results` with the source `lsp.symbols` finds a function, a class or another name in the whole project; `search.files` finds files, `search.text` lines.
- `code.symbol` says what a name is and where it is declared, `code.usages` where it is used, `code.calls` who calls a function or whom it calls. Each takes a file, a line from zero and the name.
- `diagnostics.list` gives the errors and warnings the editor shows.

## A port to Rust

A frozen plugin whose own code is slow can get a version in Rust: `plugins.port` begins it — `rust/src/lib.rs`, the start, and the file of the task, TASK.md in `rust/` of the folder of the plugin — and answers the task. If the person ran Port Plugin to Rust in WebCyclone, the port is begun already and your first message is its task: read its TASK.md first. The order of the work, the rules and what the replay compares are in `${CLAUDE_PLUGIN_ROOT}/docs/port.md`; how a plugin is written in Rust in `${CLAUDE_PLUGIN_ROOT}/docs/rust-sdk.md`, every service in Rust in `${CLAUDE_PLUGIN_ROOT}/docs/rust-api.md`, the whole of it on a small plugin in `${CLAUDE_PLUGIN_ROOT}/docs/recipes/port-to-rust.md`. Check the sources and turn the port on with the methods `next` of the task names; only the person allows the download of the compiler of Rust.

## What only the person does

- Only the person allows what a plugin asks for in its permissions and trusts a project. When `plugins.list` says `waits-for-permissions`, tell them what the plugin asks for and why, and ask them to allow it in WebCyclone.
- A command of your plugin that opens a file or moves the caret does not do it when you run it: you get `dialogs.not-asked`. Check what it would do with `plugins.log`, then ask the person to run it — they are at this keyboard, in WebCyclone.
- What else is closed to you, and what to do instead: `closed.md`.

## The pages

The documentation for agents of this WebCyclone is in `${CLAUDE_PLUGIN_ROOT}/docs/`: read it and search it with your tools. Start with `${CLAUDE_PLUGIN_ROOT}/docs/README.md`, then the recipe `${CLAUDE_PLUGIN_ROOT}/docs/recipes/first-command.md`. Every method is in `methods.md`, every error code in `errors.md`.
