# WebCyclone for agents

What an agent can do with a running WebCyclone and how: connect to it, read the IDE, write plugins, check them, and roll every change back.

Read this page first. Every other page stands alone; this one says which to read next.

## What WebCyclone is

- WebCyclone is an IDE for JavaScript and TypeScript. A person works in its windows; you work through its **control API**.
- Through the API you read what the IDE has — open documents and their selection, diagnostics, commands and their keys, settings, plugins with their state and log, what plugins show the person in their windows, search results, notifications and the status bar, the elements of the window on the screen and a picture of it — and act: run commands, change settings and keys, create, edit, reload, freeze, record and test plugins.
- A **plugin** is a folder with `plugin.toml`, texts and TypeScript code. Its code runs in a sandbox and reaches the IDE only through the services of the contract of plugins and only with the permissions a person allowed.
- Every change you make to the configuration — settings, keys, plugins — is a commit of a repository WebCyclone keeps for it, and rolls back with one call. The person sees each change in a notification and can undo it too.
- Some things only the person does: allow permissions, trust a project, turn a plugin back on, answer questions. You see that a plugin waits for them and tell the person; see [closed.md](closed.md). The code of a plugin that your methods make run — a command you execute, its load after a reload, its handler of a setting you set — is your call: it gets neither the clipboard nor the secrets, whatever the person allowed; and a plugin whose code you changed loses them until the person answers again. What the person allowed is for the code they saw: a changed file of the plugin takes all of it away until they answer again, unless they said that the answer holds for its later code. The settings that name a program WebCyclone starts (`git.path`, `terminal.shell-path`, `terminal.shell-arguments`, `lsp.node`) only the person changes: `settings.list` marks them `closed`.

## Connect

**Started from WebCyclone.** If the person started you with the command Agent: Start Claude Code of WebCyclone, you are connected already and need to configure nothing: the server of MCP `webcyclone` of your session is the bridge of this WebCyclone for this project, the command `webcyclone` in your `PATH` is `ctl` of this WebCyclone, your name in its history is `claude-code`, and these pages are files in the folder of the plugin of your session. Both ways are allowed to you without a question. Start with `app.info`.

WebCyclone must be running; the API does not start it. Each method is reachable three ways, with the same names, parameters, answers and errors:

| Way | How | A call |
| --- | --- | --- |
| MCP | Run `webcyclone ctl mcp` as a server of MCP on the standard streams. Each method is a tool of the same name; each page of this documentation is a resource `webcyclone://docs/<path>` | The tool `plugins.reload` with the arguments `{"plugin": "acme.hello"}` |
| `webcyclone ctl` | A command: prints the answer as one line of JSON | `webcyclone ctl plugins.reload --json '{"plugin": "acme.hello"}'` |
| The socket | JSON-RPC 2.0, one message per line, on `<data directory>/control/<pid>.sock` | `{"jsonrpc": "2.0", "id": 1, "method": "plugins.reload", "params": {"plugin": "acme.hello"}}` |

A client of MCP is configured like this (the name after `--agent` is how the person sees you):

```json
{"mcpServers": {"webcyclone": {"command": "webcyclone", "args": ["ctl", "--agent", "my-agent", "mcp"]}}}
```

- **Which WebCyclone.** `ctl` and the bridge of MCP find the running process themselves. With several, choose with `--pid <pid>` or `--project <root>` before the method (`webcyclone ctl --project /path/to/project app.info`), or run `ctl` inside the directory of a project. `WEBCYCLONE_CONFIG_DIR`, when the person set it for WebCyclone, must be the same for `ctl`. Without a running WebCyclone the answer is `control.not-running`.
- **Names of tools.** The bridge names each tool as the method: `plugins.reload`. A client may show it otherwise — with `_` for `.` and `-` (`plugins_reload`), with the name of the server before it — and calls the same tool.
- **Which project.** Call `app.info` first: it names the process, the versions and the roots of the open projects. A method of a project takes `project` — one of those roots; with one project open it may be left out. `project.opening` means the project is still opening: call again in a moment.
- **Trust.** `trusted` of `app.info` names the open projects the person trusts. In a project that is not trusted no plugin runs a program (`processes.untrusted`) and the plugins of the project are not read (`untrusted-project`). Only the person trusts a project: when your task needs a program, tell them to trust it.
- **Who you are.** `--agent <name>` of `ctl` (or `$WEBCYCLONE_AGENT`); in MCP the name the client gives, or `--agent` of the bridge. One printable line, at most 64 characters.
- **Answers and errors.** An answer is a JSON object. An error has `code`, `place`, `message`, `expected` and `fix` — act on `code` and `fix`; an error in the files of a plugin also has `source`, the path and position in them. `ctl` prints the error of JSON-RPC, `{"error": {"code": -32000, "message": "<code>: …", "data": {…the error…}}}` — `-32000` when the method refused, another class when the request did not fit (see [methods.md](methods.md)) — and exits with 1 (2: a wrong command line, 3: no WebCyclone or no connection); MCP gives a failed tool with the same text. Every code is in [errors.md](errors.md).
- **Positions** are lines and UTF-16 code units, both from zero.
- In `--safe-mode` the API only reads: a method that acts is `control.safe-mode`.

Every method, with its parameters, answer, limits and errors, is in [methods.md](methods.md); `webcyclone ctl <method> --help` and the tools of MCP say the same.

## A plugin

A plugin you make is global: it is in every project the person opens. `plugins.create` makes its folder from a template and answers where it is: `<settings directory>/plugins/<id>/`.

| File | What it is |
| --- | --- |
| `plugin.toml` | The manifest: `id`, `name-key`, `version`, `api-version` (the `contract_version` of `app.info`), `implementation = "ts"`, `main = "src/main.ts"`, then what it contributes — each kind an array of tables: `[[command]]`, `[[key-binding]]`, `[[setting]]`, `[[tool-window]]`, `[[status-item]]`, `[[notification]]`… — and `[permissions]`. An unknown key is an error with its line, so a typo never drops a contribution silently |
| `strings/en.toml` | The texts the `*-key` fields name: `title-key = "commands.hello"` is `hello` under `[commands]` |
| `src/main.ts` | The code: `import { … } from "webcyclone:plugin";` and `export default { commandHandler: { run(command, args) { … } }, … } satisfies Plugin;` — a handler object for each kind of contribution that needs one |
| `webcyclone.d.ts`, `tsconfig.json` | The declarations of every service and handler, and the settings of TypeScript: read `webcyclone.d.ts` for what you can call |

- **The id** is `<author>.<name>`: lowercase Latin letters, digits and single dashes; the first part is not a name of WebCyclone or of its built-in plugins (`plugin.reserved-id`). The ids of its contributions start with it: `acme.hello.greet`.
- **The code** is TypeScript whose types can be erased: no `enum`, no namespaces with values, no decorators; no packages of npm — modules of the plugin import each other with relative paths. Services are objects of `webcyclone:plugin` (`documents`, `notifications`, `statusBar`, `toolWindows`, `settings`, `storage`…); one that refuses throws `ApiError` with a code. `console.log` writes the log of the plugin, which `plugins.log` reads: it is how you see what your plugin did.
- **Limits.** An event handler has 50 ms, a command and the contents of a window 5 s, counted from the start of its code; code past its limit is stopped (`call.timeout`), the next call works. Loading the code — the first command after WebCyclone starts also compiles the engine of plugins — is not in that limit: a loading longer than 5 s ends the call with `plugin.loading`, and goes on; run the call again. Neither is the wait for the code of another call of the same plugin — its instance runs the code of one call at a time, and another call may begin while one waits for a service —: an event of documents, of the project or of a setting whose code does not start within 2 s is told later, once that call ends, as `lost`, `rescan` or the value of the setting.
- **The sandbox** is JavaScript without a browser and without Node: no `fetch`, no `Intl`; bytes are `Uint8Array`, and `TextEncoder` and `TextDecoder` turn a text into bytes of UTF-8 and back. `Date` is the real time in UTC: `new Date().getTimezoneOffset()` is `0` and `getHours()` is the hour in UTC, whatever zone the person is in, so a plugin cannot show the local time by itself — ask the person for their offset in a setting of the plugin, or show UTC and say so. See [the service `system`](points/system.md).
- **Its life.** A plugin found in the folder is registered at once — its commands, windows and settings exist — and sleeps: none of its code runs until something needs it (its command runs, its window shows, a document of its language opens). Every save of its files is a new version within a second, without a restart; a version that fails keeps the one before answering and shows the error. `plugins.reload` reads its files again, loads its code again when it was loaded, and answers its state: `found`, `sleeping`, `waits-for-window`, `running`, `failed` (with `error`), `waits-for-permissions`, `disabled`, `safe-mode`, `untrusted-project`. Code that never ran is read when it is first needed, so a mistake in it shows when you run its command. When a later version loads without the error of the one before, that error leaves the person's screen and `problems`.
- **The window.** No code of a plugin runs before the window of its project draws its first frame: until then `plugins.list` says `waits-for-window`, and a call that needs its code — a command, a freeze — waits up to 3 s for it, then is refused with `plugin.not-now` that says so. Call again in a moment; if it stays so, ask the person to show the window of the project. A window that the screen does not show at all — covered by others, on another Space, the display asleep, a tab behind another — lets its plugins run a second after it opens.
- **Permissions.** Whatever a plugin does beyond its own contributions — read or write the files of the project, run programs, reach the network, use other plugins' commands — it asks for in `[permissions]` of `plugin.toml`, and **only the person allows it** in WebCyclone. A plugin that asks before the person ever answered does not run (`waits-for-permissions`), and its commands, windows and settings are not there: `commands.execute` of one says so. One that asks for more runs with what was allowed and shows `asking: true`. A call that reads or writes a file, a directory, a program or the network without its permission throws `permissions.not-granted` (`documents.read`, `project.readDirectory`, `processes.start`…). What only looks at the open documents — `documents.openDocuments`, `documents.active`, `documents.text`, the events of documents — shows only the files the plugin may read: until the person allowed reading them (`files.read`, or `files.write`, which includes reading) it is empty or `undefined` instead of an error. Each function says on its page which it does. Editing `plugin.toml` allows nothing. An answer is for the files the person was asked about: after an edit of any file of the plugin it runs with no permission and shows `asking: true`, with what it had `granted: false`, until the person answers again. While you write a plugin that needs permissions, tell them that the question has a check box “Also for its later code”. Why it needs a permission it says in the table `[permissions]` of `strings/en.toml`, with the keys `files-read`, `files-write`, `network`, `processes`, `clipboard-read`, `clipboard-write`, `secrets` and `commands`: the question shows it as the words of the plugin.
- **Waking it.** Its contributions say what wakes it — its command runs, its window shows, a document of the languages of its `[[document-listener]]` opens, a search of its source begins. Anything else is `activation` at the top of `plugin.toml`, an array: `activation = [{ language = "toml" }, { project-file = "package.json" }]` — a document of the language opens, or the project has the file or directory at that path from its root. Events of the project, such as files that change, do not wake a plugin that sleeps.
- **Frozen.** `plugins.freeze` makes a snapshot the plugin runs from, so that edits of its sources no longer change it; `plugins.unfreeze` returns to the sources.
- **Ported to Rust.** A frozen plugin whose own code is slow can get a version in Rust that runs in place of its TypeScript once it replays every recording of the plugin: `plugins.port` begins it and answers the task. The order, the rules and the SDK: [port.md](port.md).

Each kind of contribution and service, with a minimal working plugin, is a page of [the extension points](points/README.md); `contract.list` and `contract.get` give the same as data.

## The work cycle

| Step | Call | What you get |
| --- | --- | --- |
| Create | `plugins.create` with `id` and `name` | `folder`, `files`, `change` |
| Edit | Write the files in `folder` with your own tools | — |
| Commit | `changes.commit` with `plugin` and `message` | `change`: your edit, which now rolls back |
| Load | `plugins.reload` with `plugin` | The plugin: `running` or `sleeping`, or `failed` with `error.source` — the file and position to fix |
| Check | `commands.execute` with its command, then `plugins.log`, `plugins.list`, `documents.text`, and what the person sees: `tool-windows.content`, `search.results`, `notifications.list`, `status-bar.items`, and the window itself: `window.elements`, `window.picture` | What it did, what it wrote and what it showed |
| Test | `recording.start`, run it, `recording.stop`; later `plugins.test` | A recording, replayed against the current code: `passed`, or each difference with its place |
| Undo | `changes.rollback` with `change` (that change) or `since` (every change of an agent after that one, not that one itself) | The files as they were; plugins follow |

**Commit before you run.** Call `changes.commit` after each edit of the files of your plugin, before you load it, run its command or test it: each edit is then a change of its own in the history, and rolls back alone. An edit you have not committed is still yours, in a plugin you made or changed last: running, reloading or testing the plugin leaves it as it is, `changes.commit` takes it, and a rollback of a change of that plugin takes it along. A file of it the person saved in WebCyclone is theirs, and no rollback of yours takes their lines: `changes.rollback-conflict` then says which edit stops it and what to do.

`changes.list` shows the history: your changes, the person's edits found on the disk, rollbacks. A change of a setting or a key with `settings.set`, `keymap.bind` or `commands.execute` is a change too, and its answer names it; what a command does outside of the configuration — a file of the project, a branch of git — is not a change and does not roll back. To take back everything you did, call `changes.rollback` with `since` the change right before your first one in `changes.list` — the change of kind `initial` when nothing came before.

## Check what the person sees

Two ways, for two questions. Each only reads: it shows, closes, focuses, selects, scrolls and presses nothing.

**What is on the screen now** — the whole window of the project, what WebCyclone itself shows too, as it was drawn last:

| Call | What you get |
| --- | --- |
| `window.elements` | What a screen reader is told: every button, tab, row, dialog, card, field and text on the screen, each with its role, name, text, place and states (`focused`, `selected`, `checked`, `expanded`, `disabled`…). `under` with the `id` of an element gives only it and what is in it. What is scrolled away is not there. It answers for a window nobody sees too: `visible` is then `false`, and the elements are the ones drawn last |
| `window.picture` | A PNG file of the window, or of one element with `under`: the colors, the icons, the layout, what covers what. Open the file with your own tools; WebCyclone keeps the last 20. A window that is minimized, hidden or covered whole has no picture (`window.not-seen`) |

Ask `window.elements` for what is written and whether something is there; take a picture for how it looks. Neither runs code of a plugin. Three things are not given: the terminal, what the person typed into fields, and what a plugin with the permission `secrets` or `clipboard = ["read"]` draws — its window, its results, its questions —, because it may show the person what your calls are refused; read the window of such a plugin with `tool-windows.content`. In the elements they are `withheld`, in the picture they are painted over with gray — a card that lies on them too —, and `withheld` says where. An open document is one `textbox` with its path as the name: read its text with `documents.text`.

**What your plugin gives** — whole, on the screen or not, as data. Only what third-party plugins show: naming a window, a source or a plugin of WebCyclone itself is `plugin.built-in`.

| What the person sees | Call | What you get |
| --- | --- | --- |
| A tool window | `tool-windows.content` with `window` | What the window draws: the elements of a list or of one level of a tree (`parent` names the node), the lines of a text, the columns and rows of a table (`first`, `count`, `sort`), the fields of a form with the values the plugin gave; what the person selected; `message`, the text they read when it is empty or failed, with `plugin_error`. Also when the screen does not draw the window of the project. The window must be open: `tool-windows.hidden` names the command that shows it |
| A search source | `search.results` with `source` and `text` | The results Search Everywhere shows for that text, the best first, and what choosing each would open — a file, a place in it, a command — as data |
| Notifications | `notifications.list` | What the plugin showed, and what WebCyclone showed about it — an error of a version or of its files, the question about its permissions —, with the time, whether it is still on the screen and the buttons; what was closed or taken back too |
| The status bar | `status-bar.items` | What each item of the plugin shows, whether it is visible, and the command a click runs |

The code these reads make run — the handler of the rows of a window, the search of a source — runs as your call: it gets neither the clipboard nor the secrets, so a plugin that shows them answers you otherwise than the person sees it. A plugin that waits for permissions, for the window or loads is refused as its command is (`plugin.not-now`, `plugin.loading`); a handler past its limit is `call.timeout`.

Only the person sees the rest: what is in the terminal; what they type into a field or a form; a dialog or a pick list a plugin opens — they are not opened in your calls; and what a click does until it is done — run the command yourself with `commands.execute`. The diagnostics behind the marks in the text are data too: `diagnostics.list`.

## Where next

- [Recipes](#recipes): whole tasks, call by call, with the answers WebCyclone gave — the tests of WebCyclone run each page.
- [port.md](port.md): porting a plugin to Rust; [rust-sdk.md](rust-sdk.md) and [rust-api.md](rust-api.md): its SDK and the services in Rust.
- [The extension points](points/README.md): every kind of contribution and service, each with a minimal plugin.
- [methods.md](methods.md): every method of the control API.
- [errors.md](errors.md): every error code, what happened and what to do.
- [closed.md](closed.md): what an agent may not do, and what to do instead.

### Recipes

1. [A first plugin with a command](recipes/first-command.md)
2. [A setting of a plugin](recipes/plugin-setting.md)
3. [Keys for a command](recipes/key-binding.md)
4. [A tool window with a list](recipes/tool-window.md)
5. [Reading the selection and editing a document](recipes/document-edit.md)
6. [A plugin that asks for permissions](recipes/permissions.md)
7. [Finding a mistake in a plugin](recipes/plugin-error.md)
8. [Recording a plugin and testing it](recipes/record-and-test.md)
9. [Rolling changes back](recipes/roll-back.md)
10. [Settings and keys of the IDE](recipes/ide-settings.md)
11. [Porting a plugin to Rust](recipes/port-to-rust.md)
