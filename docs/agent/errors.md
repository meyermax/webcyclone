# Error codes

<!-- Generated from the codes of WebCyclone; do not edit. -->

Every error an agent meets has a `code` that never changes its meaning, and with it `place` — where it happened —, `message`, `expected` and `fix`. An error in the files of a plugin also has `source`: the path from the folder of the plugin and the position, line and character from zero. The control API gives the error as `error.data` of JSON-RPC, as `{"error": {…}}` from `webcyclone ctl` (exit code 1) and as the text of a failed tool in MCP; a plugin gets it as the `ApiError` a service throws. Act on `code` and `fix`: the `fix` of the error itself is usually more precise than the one below.

The list is every code the control API, the core, the host and the engine of plugins, the converter of TypeScript, the application and its built-in plugins give. A plugin may throw codes of its own, which are not here. What an agent may not do at all, and the codes it gets then, is in [closed.md](closed.md).

Areas: `agent`, `app`, `background`, `bookmarks`, `call`, `changes`, `clipboard`, `commands`, `conditions`, `contract`, `contribution`, `control`, `debugger`, `decorations`, `diagnostics`, `dialogs`, `docker`, `docs`, `documents`, `downloads`, `editor`, `endpoints`, `file-templates`, `git`, `grammar`, `host`, `icons`, `keymap`, `language-servers`, `languages`, `lsp`, `manifest`, `markdown`, `native-views`, `navigation`, `notifications`, `packages`, `paths`, `permissions`, `plugin`, `plugins`, `port`, `processes`, `project`, `project-tree`, `recording`, `replay`, `runs`, `scratches`, `search`, `secrets`, `service-tree`, `settings`, `shell`, `status-bar`, `storage`, `strings`, `styles`, `system`, `terminal`, `terminals`, `themes`, `todo`, `tool-windows`, `trust`, `typescript`, `ui`, `vcs`, `window`.

## `agent` — Agents started from WebCyclone

- `agent.control-api-off`: the person asked WebCyclone to start an agent in its terminal, and its control API does not run: the setting `app.control-api` is false, or the API could not start, so the agent could not reach WebCyclone. Fix: the person turns `app.control-api` on in the settings of WebCyclone, or acts on the message about the API, then starts the agent again.
- `agent.session-not-written`: the folder WebCyclone writes for the session of an agent it starts — the skill, the pages, the server of MCP — could not be written in its data directory. Fix: the person acts on what the message says about the disk, then starts the agent again; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error, and the person starts the agent again in a minute.
- `agent.unexpected-call`: the built-in plugin Agent was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `app` — The application

- `app.directory-late`: a directory WebCyclone was asked to open was not looked at in time. Fix: ask the person to open it again.
- `app.project-gone`: a project that was open at the last quit is no longer on the disk, so it was not opened again. Fix: nothing to do; ask the person to open the project from its new place.
- `app.project-late`: the directory of a project was not looked at in time, so the project waits in its window. Fix: call the method again in a moment.
- `app.project-renamed`: the directory being opened is an open project that was renamed or moved while it was open. Fix: use the root app.info lists now.
- `app.quitting`: WebCyclone quits: no new call starts, calls in flight end with this. Where: any method. Fix: wait for the person to start WebCyclone again.
- `app.recent-unwritable`: the list of recent projects could not be written. Fix: ask the person to check the free space and the permissions of the data directory of WebCyclone.
- `app.session-kept`: another running WebCyclone keeps the list of open projects, so this one does not. Fix: nothing to do; app.info of each process lists its projects.
- `app.session-late`: the list of the projects open at the last quit was not read in time at the start. Fix: nothing to do; ask the person to open the projects again if they are missing.
- `app.session-newer`: a newer WebCyclone wrote the list of the projects open at the last quit, so this one did not read it. Fix: ask the person to open the projects again or to use the newer WebCyclone.
- `app.session-unreadable`: the list of the projects open at the last quit could not be read, so they were not opened again. Fix: ask the person to open the projects again.
- `app.session-unwritable`: the projects that are open could not be remembered for the next start. Fix: ask the person to check the free space and the permissions of the data directory of WebCyclone.
- `app.settings-late`: the settings were not read in time at the start, so WebCyclone started with the defaults. Fix: read the values with settings.list; ask the person to start WebCyclone again if they are wrong.

## `background` — Background work

- `background.unknown`: no background task with this id is registered; background tasks are for built-in plugins only. Fix: report it: it is a mistake of WebCyclone.

## `bookmarks` — Bookmarks

- `bookmarks.newer`: a newer WebCyclone wrote the bookmarks of the project, so this one neither shows nor changes them. Fix: ask the person to open the project with the newer WebCyclone.
- `bookmarks.unexpected-call`: the bookmarks were called for something they do not contribute. Fix: report it: it is a mistake of WebCyclone.

## `call` — Calls of plugins and their limits

- `call.busy`: the handler was not started: earlier events of the plugin are not handled yet, too many wait, or its handlers do not give their threads back. Fix: return from event handlers quickly and do the long work in one command; until the stuck handlers return, only a restart of WebCyclone helps.
- `call.cancelled`: the call ended without an answer: nobody waits for it any more, its plugin was removed before it started, or the window of the project closed. Fix: repeat the call if it is still needed; nothing to do when WebCyclone quits or the project is closed.
- `call.panic`: a built-in command or handler panicked. Fix: report it: it is a mistake of WebCyclone; call again.
- `call.timeout`: a handler of a plugin or a method did not answer within its limit and was stopped: 50 ms for an event, 5 s for a command or the content of a window. Fix: do less in the handler and move longer work into a command started with `commands.execute`; after a method, check what was done before repeating it.
- `call.too-big`: a value the plugin returned to WebCyclone is bigger than 16 MiB. Fix: give less at once: fewer items, shorter texts, smaller pages of a table.
- `call.too-many`: the plugin started too many commands: more than 1000 not ended, more than 64 in flight, or chains deeper than 8, such as a window that refreshes itself. Fix: collect the work of events and do it in one command; refresh a window from a command or an event, not from its content.

## `changes` — The repository of the configuration and its rollback

- `changes.already-rolled-back`: the change is rolled back already; `rolled_back_by` in changes.list names the rollback. Where: changes.rollback. Fix: roll back the rollback to bring it back.
- `changes.broken-repository`: the repository cannot be read: HEAD or its objects are broken; nothing was written. Where: the repository of the configuration. Fix: ask the person to move its directory away: the next change makes a new one, the files stay.
- `changes.busy`: another process of WebCyclone changes the repository and did not finish in 10 s. Where: the repository of the configuration. Fix: call again a little later.
- `changes.changed-meanwhile`: a file changed on the disk while the rollback wrote it; nothing was written. Where: changes.rollback. Fix: call again.
- `changes.foreign-repository`: the directory of the settings has a `.git` of the person: WebCyclone writes nothing into it. Where: the repository of the configuration. Fix: ask the person; their repository is theirs.
- `changes.git-failed`: `git` failed where it must not; its words are in the message. Where: the repository of the configuration. Fix: read the message; nothing was rolled back halfway.
- `changes.git-timeout`: `git` did not end in 10 s and was ended. Where: the repository of the configuration. Fix: call again; a busy disk or a security agent may slow it down.
- `changes.in-the-middle`: a merge, rebase, cherry-pick, revert or bisect of somebody else is not finished; reading works. Where: the repository of the configuration. Fix: ask the person to finish or abort it with the command the message names.
- `changes.index-locked`: `index.lock` is there: a git of somebody else works in the repository, or one was killed; the message says how old it is. Where: the repository of the configuration. Fix: ask the person to remove the file if no git runs; WebCyclone does not remove it.
- `changes.nested-repository`: the folder of the plugin is a git repository of its own: its files cannot be in the repository of the configuration. Where: changes.commit: `plugin`. Fix: commit it in its own repository; or remove its `.git`.
- `changes.no-git`: no `git` 2.41.0 or newer that can write is found: methods that change files are refused, reading works. Where: every method that changes the configuration, changes.*. Fix: ask the person to install the developer tools (`xcode-select --install`) or git, or to set `git.path`.
- `changes.not-configuration`: the path is not configuration: only `settings.toml`, `keymap.toml` and the folders of global plugins are. Where: changes.commit: `paths`. Fix: name files of the configuration only.
- `changes.not-rollable`: the change is not one an agent rolls back: edits found on the disk, the first snapshot. Where: changes.rollback. Fix: roll back a change of an agent; found edits are the person's.
- `changes.nothing`: nothing of the scope you named changed since the last commit; the message names files a person saved there. Where: changes.commit. Fix: check the paths; nothing has to be done when you changed nothing.
- `changes.nothing-to-roll-back`: no change of an agent is in force. Where: changes.rollback without `change`. Fix: nothing to do.
- `changes.outside`: the file is a symbolic link out of the directory of the settings: a change there would not roll back; nothing was written. Where: methods that change files of the configuration. Fix: ask the person; links to their dotfiles stay theirs.
- `changes.rollback-conflict`: lines of the change were changed later: the rollback would take those along; nothing was written; the message names the paths and the later changes. Where: changes.rollback. Fix: roll back the later changes first, or change the files yourself and commit them.
- `changes.too-big`: a file is bigger than 32 MiB, the limit of a change. Where: methods that change files of the configuration. Fix: keep big data out of the folder of the plugin.
- `changes.unknown-change`: no change has this id. Where: changes.rollback: `change`, `since`. Fix: call changes.list.

## `clipboard` — The clipboard (service of plugins)

- `clipboard.too-big`: `clipboard.writeText` got a text bigger than 4 MiB. Fix: copy less text.
- `clipboard.unavailable`: the window that reaches the clipboard is closed. Fix: try again in an open project.

## `commands` — Commands

- `commands.confirmation-only`: the command is the answer of a confirmation: it runs only when a person presses the button of the question. Fix: a plugin asks with `dialogs.confirm` in a command the person runs, and the person answers; an agent asks the person to run that command and to answer it.
- `commands.duplicate-parameter`: a `[[command]]` in plugin.toml lists two parameters with the same name. Fix: rename or remove one of them in `parameters` of the command.
- `commands.invalid-arguments`: the arguments do not fit the parameters of the command: one given twice, one the command has not, a value of another kind, or a required one missing. Fix: pass the arguments the message lists, by name and of their kind; commands.list gives the parameters of every command.
- `commands.invalid-parameter`: a parameter of a `[[command]]` in plugin.toml has no name. Fix: give every entry of `parameters` of the command a `name`.
- `commands.unavailable`: the `condition` of the command does not hold where the focus is now, so the command is not available here. Fix: a command of the editor needs an editor with the focus: open a file with the command `editor.open-file` and run it again; for another condition run it where the condition holds, or ask the person to move the focus there.
- `commands.unknown`: no command with this id is registered in the project: a typo, or its plugin is off, not loaded or failed. The control API says `plugin.not-now` instead when the id is of a plugin that is not registered. Fix: take the id from commands.list — the `fix` of the error names the nearest ids.

## `conditions` — Conditions of keys and contributions

- `conditions.syntax`: a condition does not parse: `context` of keymap.bind or of a `[[key-binding]]`, `condition` of a `[[command]]`, or one in `keymap.toml`. Fix: correct it at the place named: context keys with `==` or `!=`, joined with `&&`, `||`, `!` and parentheses, such as `editor && !read-only`.

## `contract` — The extension points (`contract.*`)

- `contract.unknown-point`: the contract has no extension point with this name. Where: contract.get: `name`. Fix: call contract.list.

## `contribution` — Contributions of `plugin.toml`

- `contribution.duplicate`: another plugin already contributes this id to the same extension point. Fix: choose another id for the contribution in plugin.toml.
- `contribution.foreign-command`: a key binding, menu item, button or `initial` of a status item in plugin.toml names a command of another plugin, which no permission allows. Fix: contribute a command of the plugin that runs the other one with `commands.execute`, and ask for it in `commands` of `[permissions]`.
- `contribution.foreign-id`: the id of a contribution does not start with the id of its plugin, or a pick list is shown over a status item of another plugin. Fix: name every contribution `<plugin id>.<name>`, and show a pick list over a status item of the same plugin or in the middle.
- `contribution.invalid-id`: the id of a contribution in plugin.toml is not an id: segments of lowercase letters, digits and single dashes joined with dots. Fix: correct the id; the id of a contribution starts with the id of the plugin, such as `acme.hello.greet`.
- `contribution.only-one`: the extension point takes one contribution in the whole application, such as the terminal or version control, and another plugin has it. Fix: report it: it is a mistake of WebCyclone.
- `contribution.too-many`: plugin.toml contributes more of a kind than a person can use, or a contribution has a longer list than that: 5 status items, 10 windows, 30 items in one menu, 200 notifications, 1000 commands, 4 buttons of a notification; the plugin is not registered. Fix: keep the ones people use; what depends on data is an item of a list or a row of a window, not a contribution.
- `contribution.trust`: the plugin contributes to an extension point closed to its trust level, such as background tasks, downloads, editor views, native windows or version control for a third-party plugin. Fix: remove the contribution from plugin.toml: the point is not open to third-party plugins.
- `contribution.unknown`: the call names a pick list, text prompt, confirmation, decoration source or other contribution that is not registered. Fix: correct the id, or add the contribution (`[[pick-list]]`, `[[text-prompt]]`, `[[confirmation]]`, `[[decoration-source]]`) to plugin.toml.

## `control` — The control API itself

- `control.answer-too-large`: the answer is longer than the limit of the method. Where: any method: its answer. Fix: ask for less: a `limit`, a `path`, a `prefix`, a narrower filter.
- `control.batch`: batches of JSON-RPC are not taken. Where: the socket: a JSON array. Fix: send the requests one per line: they run at once anyway.
- `control.cancelled`: the method ended without an answer; what had not started is not done. Where: any method: cancelled by `rpc.cancel` or by closing the connection. Fix: call it again if you still need it.
- `control.changed-meanwhile`: what the person agreed to is not what is there now: a file or a command changed after the question, so nothing was done. Where: a method that asks the person first, such as code.rename. Fix: call again: the person is asked about how it is now.
- `control.clipboard`: the command, or the plugin in a command an agent started, reads or writes the clipboard of the system, which the control API does not touch. Where: commands.execute: `command`; a call of the clipboard by a plugin in a command an agent started. Fix: change texts with the files or the commands of the editor instead.
- `control.disconnected`: the connection ended before the answer came: the process quit or crashed. Where: `ctl`, the bridge of MCP. Fix: check with app.info that WebCyclone runs, then call again.
- `control.duplicate-id`: a request in flight on this connection has the same id. Where: the socket: `id`. Fix: give every request its own id.
- `control.foreign-user`: the process on the other end runs as another user of the system. Where: the socket: connecting. Fix: run the agent as the user who runs WebCyclone.
- `control.internal`: a mistake of WebCyclone: an answer that does not serialize, a method that ended without an answer. Where: any method. Fix: report it; call again.
- `control.invalid-agent`: the name of the agent is not one line of printable characters of at most 64. Where: the socket, `ctl`, the bridge of MCP: the name of the agent. Fix: give another name; WebCyclone shows it to the person and in the history of the configuration.
- `control.invalid-message`: the line is not JSON, or not a request of JSON-RPC 2.0. Where: the socket: any message. Fix: send one request per line; the connection keeps working.
- `control.invalid-params`: the parameters are not an object, lack a required field, have a field the method does not know or a value of another type. Where: any method: `params`. Fix: read the schema in `webcyclone ctl <method> --help`, the tool of MCP or the page methods.md (`docs.get`).
- `control.many-processes`: several WebCyclone processes run and none was named. Where: `ctl`, the bridge of MCP. Fix: add --pid or --project; the message lists the processes with their projects.
- `control.name-taken`: the new name meets another thing with this name, and the code would mean something else. Where: code.rename: `to`. Fix: choose another name.
- `control.no-such-process`: no running WebCyclone has this id or this project open. Where: `ctl --pid`, `ctl --project`. Fix: run `webcyclone ctl app.info` without them to see the processes.
- `control.not-running`: no WebCyclone of this user runs; `ctl` starts nothing. Where: `ctl`, the bridge of MCP. Fix: ask the person to start WebCyclone.
- `control.path-too-long`: no path for the socket fits the 103 bytes of the system. Where: WebCyclone at start. Fix: set WEBCYCLONE_CONFIG_DIR to a shorter path.
- `control.person-only`: the command or the setting gives or takes permissions or the trust, turns plugins or the control API on or off, answers or rolls back for the person; or a plugin reached its secrets in a command an agent started: only a person does it. Where: commands.execute: `command`; settings.set, settings.reset: `key`; a call of the secrets by a plugin in a command an agent started. Fix: ask the person to do it in WebCyclone; no setting allows it through the API.
- `control.person-refused`: the person read the question in WebCyclone and pressed Deny: nothing was changed or run. Where: a method that asks the person first, such as code.rename. Fix: do not call again with the same input; ask the person in words what should be done instead.
- `control.person-silent`: nobody answered the question in WebCyclone in time: nothing was changed or run. Where: a method that asks the person first, such as code.rename. Fix: tell the person that WebCyclone will ask, then call again when they are there.
- `control.project-plugin`: the plugin is a plugin of a project: its folder is in the repository of the project, not of the configuration, and a change there would not roll back. Where: methods that change a plugin: `plugin`. Fix: change a plugin of a project with your own tools in the project; or create a global one with plugins.create.
- `control.safe-mode`: WebCyclone runs with --safe-mode: the control API only reads. Where: any method that acts. Fix: ask the person to start WebCyclone without --safe-mode.
- `control.socket-unavailable`: the socket of the control API could not be made or reached. Where: WebCyclone at start, `ctl`. Fix: see the message; the rest of WebCyclone works without the API.
- `control.too-large`: the request was skipped without being read. Where: the socket: a request longer than the limit of its method or than 1 MiB. Fix: send less: fewer paths, a shorter value.
- `control.too-many`: more requests wait for their answers than a connection may have, or the answers that wait for their clients to read them hold more bytes than the process or the connection may keep. Where: the socket: requests of one connection in flight. Fix: read the answers before sending more, and ask for less at once.
- `control.too-many-connections`: the process has as many connections as it takes. Where: the socket: connecting. Fix: close connections you do not use; try again.
- `control.too-slow`: the connection is closed. Where: the socket: a message that did not end within 10 s. Fix: write the request in one go and connect again.
- `control.unknown-error`: the error has no ApiError in `data`: the other end is not WebCyclone. Where: `ctl`, the bridge of MCP: reading a response. Fix: check that the socket is the one of WebCyclone.
- `control.unknown-method`: no method with this name answers in this version. Where: the socket: `method`. Fix: list the methods with `webcyclone ctl --help` or the tools of MCP.
- `control.usage`: the command line is not one `ctl` understands. Where: `ctl`: the command line. Fix: see `webcyclone ctl --help`.

## `debugger` — The debugger of Node.js

- `debugger.cannot-start`: the debugger has no folder for its session, so the program was not started. Fix: free some room on the disk, then ask the person to debug again.
- `debugger.newer`: a newer WebCyclone wrote the breakpoints of the project, so this one neither shows nor changes them. Fix: ask the person to open the project with the newer WebCyclone.
- `debugger.no-value`: the program that stood under the debugger has gone on, so the value cannot be read. Fix: ask the person to stop the program again.
- `debugger.not-trusted`: the debugger was asked to attach to a program in a project that the person does not trust. Fix: ask the person to trust the project.
- `debugger.unexpected-call`: the debugger was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `decorations` — Decorations

- `decorations.too-many`: the decoration source would keep decorations of more than 2000 files or more than 200000 in all. Fix: decorate only the files a person works with, and take the rest back with `decorations.set` of an empty list.

## `diagnostics` — Diagnostics

- `diagnostics.too-many`: the provider would keep diagnostics of more than 5000 files or 32 MiB of text. Fix: publish only about the files a person works with, and take the rest back with `diagnostics.publish` of an empty list.

## `dialogs` — Dialogs and questions to the person

- `dialogs.invalid-confirmation`: the `command` of a `[[confirmation]]` is not a command of the plugin. Fix: add the command that does what the person confirms to plugin.toml, or correct its id.
- `dialogs.invalid-prompt`: the `command` of a `[[text-prompt]]` is not a command of the plugin with the parameter `text` of the kind text. Fix: add the command with a parameter `text` of the kind `text` to plugin.toml, or correct its id in the prompt.
- `dialogs.not-asked`: a dialog, a pick list or a move of the focus was asked while no person waits: not within 5 s of their command or action, or in a command an agent started. Fix: show a notification with a button that runs a command of the plugin, and ask in that command; an agent asks the person to do it in WebCyclone.

## `docker` — Other

- `docker.refused`: docker did not do what it was asked, or is not running; the message is its own. Fix: start Docker, or read what it says.
- `docker.unexpected-call`: the plugin Docker was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `docs` — This documentation (`docs.*`)

- `docs.not-found`: there is no page with this path. Where: docs.get: `path`. Fix: call docs.list.

## `documents` — Documents

- `documents.busy`: the person is composing a character with an input method, and the editor cannot be changed meanwhile. Fix: repeat the call in a moment.
- `documents.no-letter`: the text has a letter that the encoding of the file, such as windows-1251, has no byte for; the file was not written. Fix: leave the letter out, or ask the person to convert the file to UTF-8 by its encoding in the status bar.
- `documents.not-found`: there is no file at this path: it was removed or renamed. Fix: read the directory again with `project.readDirectory` and pass a path it gives.
- `documents.not-open`: no document with this path is open in the project. Where: documents.text: `path`. Fix: read a file that is not open from the disk.
- `documents.not-saved`: `documents.save` could not write a document: the file changed on the disk meanwhile, or the system refused; the other documents were written. Fix: ask the person to save the document in the editor and see what it says.
- `documents.not-text`: the file is not text the editor reads: a directory, not a regular file, neither UTF-8 nor UTF-16 with a byte order mark nor in the encoding the settings name, or a link out of the project. Fix: pass the path of a text file of the project; name its encoding in the setting `editor.file-encodings`, or convert the file to UTF-8.
- `documents.overlapping-edits`: edits of one `documents.apply` overlap each other, or a file is listed twice; nothing was changed. Fix: join the overlapping edits into one and list each file once.
- `documents.stale`: the edits were made for another text: the document has a new version, was closed, has unsaved changes, or the file changed on the disk; nothing was changed. Fix: read the text again with `documents.text` or `documents.read` and make the edits for it, with its `version`.
- `documents.too-big`: the file is bigger than 32 MiB, the most a document may have. Fix: leave the file to another program, or split it.
- `documents.unreadable`: the system cannot read the file. Fix: check the permissions of the file and the disk it is on.
- `documents.unwritable`: the file cannot be written: the disk is full or read-only, or the directory may not be written; `documents.apply` changed none of the files. Fix: do what `fix` of the error says (room on the disk, the rights of the directory), then apply the edits again; when a program that protects the computer did not answer in time or refused, apply them again in a minute.

## `downloads` — Downloads

- `downloads.checksum`: the downloaded file does not have the sha512 the manifest pins, so it is not used. Fix: check that the address and `sha512` of the download name the same file: `sha512` is `dist.integrity` of the npm package without `sha512-`.
- `downloads.failed`: a file, such as a language server, could not be downloaded or unpacked: no network, a refused address, a full disk. Fix: check the network and the disk, then repeat; for a `[[language-server]]` of your plugin, check the address of its download.
- `downloads.invalid`: a download in a manifest is not pinned: its address is not https, or its sha512 is not one; downloads are for built-in plugins only. Fix: report it: it is a mistake of WebCyclone.
- `downloads.unknown`: no download with this id is registered. Fix: report it: it is a mistake of WebCyclone.

## `editor` — The editor

- `editor.exists`: `editor.create-file`, `editor.create-directory` or `editor.copy-file` was given the path of a file or a directory the project has: nothing is written over. Fix: choose another path; project.readDirectory lists what a directory has.
- `editor.into-itself`: a directory is not copied or moved into itself or into a directory it has. Fix: choose a place outside of the directory.
- `editor.no-window`: the editor command needs a window of the project, and there is none. Fix: call again when the project is open in a window; app.info lists the open projects.
- `editor.not-renamed`: Rename did nothing: the place says no name that the project declares, or the language server refused the new one. Fix: put the caret on the name of something the project declares, or give another new name.
- `editor.not-trashed`: the file or the directory did not go to the Trash of the system, so it is where it was: the system has no Trash there or refused. Fix: delete it in the Finder, or with the shell when the disk has no Trash.
- `editor.nothing-to-undo`: no Replace in Files of this window is left to take back. Fix: replace something first; an edit of an agent goes back with edits of its own.
- `editor.partly-done`: a directory was copied in part: the message says how much is there and why the rest is not; what is there stays. Fix: look at the copy, delete what is not needed and copy again when the reason is gone.
- `editor.preview-not-written`: a file that a person edits beside a list was changed by something else meanwhile, so what was typed is not in it. Fix: nothing to do for an agent: the person sees the file as it is now and types again.
- `editor.project-root`: the root of the project is not moved, renamed, deleted or copied: the command was given the empty path. Fix: pass the path of a file or a directory inside the project.
- `editor.undo-incomplete`: an undo could not take back every edit of the step. Fix: read the document with documents.text and correct what is left.
- `editor.unexpected-call`: the editor was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.
- `editor.usages-not-known`: a refactoring needs everybody who uses the name, and no language server says it: nothing was changed. Fix: wait until the language server is ready, then run the refactoring again; without a server edit the files yourself.

## `endpoints` — Other

- `endpoints.unexpected-call`: the window Endpoints was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `file-templates` — Templates of files

- `file-templates.unexpected-call`: the templates of files were called for something they do not contribute. Fix: report it: it is a mistake of WebCyclone.

## `git` — The built-in git

- `git.binary`: the file is binary, so git has no lines of history for it. Fix: name a text file.
- `git.blame-failed`: git could not give the history of the lines of the file. Fix: read the message of git; check the repository with git yourself.
- `git.changed-meanwhile`: the file changed after the view of changes read it, so nothing was reverted. Fix: look at the file again and run the command again.
- `git.no-conflict`: git keeps no conflict of the file, so there is nothing to merge in the window of a merge. Fix: look for marks of a conflict in the file itself.
- `git.no-repository`: the project is not in a repository of git, or the repository is gone. Fix: run the command in a project with a repository of git.
- `git.no-views`: this build of WebCyclone has no views of the built-in plugin git. Fix: report it: it is a mistake of WebCyclone.
- `git.no-working-file`: Jump to Source of a difference found no file of the project in the working tree for its side. Fix: the file was deleted or is outside of the project: open the revision with git yourself.
- `git.not-committed`: the file is not in the last commit, so it has no history yet. Fix: commit the file first.
- `git.outside`: the file is not in the working tree of the repository. Fix: name a file of the repository of the project.
- `git.search-failed`: the branches, the tags or the commits could not be read for the search. Fix: check the repository of the project with git yourself, then search again.
- `git.timeout`: git took longer than its time limit. Fix: call again; a large repository may need the command run by git itself.
- `git.unexpected-call`: the built-in plugin git was called for a command it does not have. Fix: report it: it is a mistake of WebCyclone.
- `git.unreadable`: git could not read what the command needs: the branches, the stashes, a file of the last commit or its history. Fix: check the repository of the project with git yourself, then run the command again.

## `grammar` — Grammars of languages

- `grammar.failed`: the grammar stopped or refused before it answered. Fix: build the module of the grammar again; if it keeps failing, report it.
- `grammar.imports`: the module of a grammar imports more than the system interface it may use. Fix: build the module of the grammar again with the tool of the SDK for grammars, without other imports.
- `grammar.invalid-module`: the module of a grammar is not a valid module of WebAssembly with a grammar. Fix: build the module of the grammar again with the tool of the SDK for grammars.
- `grammar.invalid-query`: a query file of a grammar is not UTF-8 or does not parse. Fix: correct the query at the place the error names.
- `grammar.too-big`: the files of a grammar, its memory or the text it was given are past a limit. Fix: use a smaller module of the grammar or smaller queries.
- `grammar.too-deep`: the grammar ran out of stack on the text. Fix: simplify the grammar: fewer nested rules.
- `grammar.too-slow`: the grammar did not answer within its time limit. Fix: simplify the grammar or its queries.
- `grammar.unreadable`: the module of a grammar or a file of its queries could not be read. Fix: check that the files the `grammar` of the language names exist in the folder of the plugin.

## `host` — The host of plugins

- `host.not-connected`: the service is not in this build of WebCyclone, or it was called through a host that belongs to no plugin. Fix: report it: it is a mistake of WebCyclone.

## `icons` — Other

- `icons.invalid-picture`: a `picture` of plugin.toml is not a file `.svg` in the folder `icons` of the plugin, or a file there is not a picture of shapes: it has a script, a link, a style or a text, or is larger than 16 KiB; or, while the plugin works, the window cannot draw it: it has no `viewBox`, is too large or has too many shapes. Fix: put the file into `icons/` and name it `icons/<name>.svg`; keep only `svg`, `g`, `path`, `rect`, `circle`, `ellipse`, `line`, `polyline` and `polygon` in it, and a `viewBox` of 1 to 4096 a side.

## `keymap` — Keys and the keymap

- `keymap.invalid-file`: the keymap file of the user, `keymap.toml`, has errors, or is laid out so that the change would touch more than one entry. Fix: correct the file at the place named, with each `[[bindings]]` and `[[unbind]]` entry a table of its own, then repeat.
- `keymap.invalid-keys`: the keys are not written as keys, do not run the command (keymap.unbind), or are keys a person would press for something else on a command closed to agents. Fix: write lowercase modifiers and a key joined with dashes, sequences separated by spaces (`cmd-k cmd-s`); for keymap.unbind take `keys` from commands.list.
- `keymap.not-an-action`: the command has required parameters, so keys have nothing to pass to it. Fix: bind a command that commands.list marks as `action`: one without required parameters.
- `keymap.taken`: a `[[key-binding]]` takes keys of the core or of a built-in plugin, or keys that type text outside a window of the plugin; it is not used, the rest of the plugin is. Fix: choose other keys with Cmd or Ctrl, or limit the binding with `context = "tool-window == <its id>"`; a person may bind the keys in their keymap.
- `keymap.too-many`: the plugin has more than 200 key bindings; the ones past the limit are not used. Fix: keep the bindings of the commands people use most; a person binds the others in their keymap.
- `keymap.unreadable-file`: the keymap file of the user cannot be read. Fix: ask the person to fix the file or its permissions: it must be text in UTF-8, or absent.
- `keymap.unwritable-file`: the keymap file of the user could not be written. Fix: ask the person to correct the permissions of `keymap.toml` and of its directory, then repeat; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error: repeat in a minute.

## `language-servers` — Language servers

- `language-servers.invalid-program`: the program, runner or arguments of a `[[language-server]]` are not a program of their place, or cannot be shown to a person. Fix: name a program of the system (a name in PATH or an absolute path) or a path in the folder of the plugin, of printable characters on one line.
- `language-servers.invalid-server`: a `[[language-server]]` is not valid: it has no languages, a trigger is not one character, or its download is not pinned by https and sha512. Fix: correct the server as the message says; a download needs an `https://` address and a sha512 of 88 characters of base64.

## `languages` — Languages

- `languages.invalid-grammar`: a file of the `grammar` of a `[[language]]` is not a `.wasm` module or `.scm` query in the folder of the plugin. Fix: build the grammar with the SDK into the folder of the plugin, or correct `module`, `highlights` or `folds`.
- `languages.invalid-language`: a `[[language]]` in plugin.toml is not valid: its id is not one segment, an extension or a file name is wrong, or a comment or pair of delimiters is empty. Fix: correct the language as the message says, such as `id = "toml"` and `extensions = ["toml"]` without the dot.
- `languages.invalid-provider`: a `[[language-provider]]` is inconsistent: the feature `line-marks` without `implementation`, or a trigger that is not one character. Fix: correct the features or the triggers of the provider as the message says.
- `languages.no-provider`: no plugin gives this feature, such as symbols or completion, for the language of the document. Fix: turn on or add a plugin or a language server with the feature for the language; nothing to do if none is needed.
- `languages.taken`: the name, an extension or a file name of a `[[language]]` belongs to a built-in language or to another plugin. Fix: take another name, or leave the extension to the language that has it.
- `languages.unknown`: plugin.toml names a language that is neither built in nor contributed by a plugin. Fix: correct the name of the language, or contribute it with a `[[language]]`.
- `languages.unknown-provider`: no language provider with this id is registered. Fix: correct the provider in `diagnostics.publish`, or add the `[[language-provider]]` to plugin.toml.

## `lsp` — The built-in language servers and Prettier

- `lsp.checks-failed`: ESLint or Prettier of the project did not answer: the process of Node.js ended, was too slow, or the project is not trusted. Fix: do what the message names; `lsp.node` names the program node.
- `lsp.not-inspected`: ESLint of the project did not look at the files: the project has none or is not trusted, or ESLint failed. Fix: do what the message names, then run lsp.inspect-code with an empty `paths` for the whole project and `again` = true.
- `lsp.not-running`: the language server needed for the command is not running. Fix: open a file of its language and call again in a moment; diagnostics.list shows when it works.
- `lsp.prettier-failed`: Prettier did not format the file: it ended with an error or was stopped. Fix: read the message for the line Prettier stopped at; correct the syntax of the file and format again.
- `lsp.prettier-skipped`: Prettier was asked for by its name about a file that it does not know, or that .prettierignore or .gitignore leaves out. Fix: leave the file as it is, or take it out of the file that leaves it out.
- `lsp.project-not-checked`: TypeScript did not check the whole project for errors: it is turned off, absent, has no configuration, or its check failed. Fix: do what the message names, then run lsp.check-project.
- `lsp.server-error`: the language server answered the request with an error. Fix: read the message of the server; correct the file it is about or call again.
- `lsp.too-old`: the package of a linter of the project is of a version that is not a language server yet. Fix: update the package that the message names.
- `lsp.unexpected-call`: the built-in plugin of language servers was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.
- `lsp.unknown-folder`: the plugin that describes a language server has no folder WebCyclone knows, or it is frozen, so its program does not start. Fix: unfreeze the plugin or reload it with plugins.reload.
- `lsp.unusable-answer`: the language server answered a rename with edits WebCyclone cannot apply to the files of the project. Fix: rename by editing the files yourself.

## `manifest` — `plugin.toml` and the strings of a plugin

- `manifest.activation-without-implementation`: plugin.toml has `activation` but no `implementation`: a plugin without code has nothing to wake. Fix: add `implementation = "ts"`, or remove `activation`.
- `manifest.built-in-fields`: the manifest of a built-in plugin names `implementation`, `main`, `activation` or `permissions`, which only third-party plugins have. Fix: report it: it is a mistake of WebCyclone.
- `manifest.invalid-activation`: a `project-file` of `activation` in plugin.toml is not a path in the project. Fix: write a path relative to the root of the project without `.`, `..` and patterns, such as `{ project-file = "package.json" }`.
- `manifest.invalid-locale`: a file in `strings/` is not named after a language. Fix: name it after the language of its texts: `strings/en.toml`, `strings/ru.toml`, `strings/pt-BR.toml`.
- `manifest.invalid-path`: `main` in plugin.toml is not a path of a file in the folder of the plugin. Fix: write `main` relative to the folder of the plugin with `/` and without `.` and `..`, such as `src/main.ts`.
- `manifest.main-without-implementation`: plugin.toml has `main` but no `implementation`, so the plugin has no code to start. Fix: add `implementation = "ts"`, or remove `main`.
- `manifest.missing-key`: a required key is missing in a table of plugin.toml, such as `id` of a `[[command]]`. Fix: add the key the message names to that table.
- `manifest.missing-main`: the plugin has code but names no file it starts from. Fix: name the entry file in `main`, such as `main = "src/main.ts"`.
- `manifest.not-a-file`: plugin.toml or a file of texts is a symbolic link, a directory, a device or a pipe. Fix: put the file itself into the folder of the plugin.
- `manifest.not-utf8`: plugin.toml or a file of texts is not UTF-8; the place is the first wrong byte. Fix: save the file as UTF-8.
- `manifest.syntax`: plugin.toml or a file `strings/<language>.toml` is not valid TOML; the error names the line and the column. Fix: correct the syntax at that place.
- `manifest.too-big`: plugin.toml or a file of texts is bigger than 1 MiB, or the texts of all languages together are bigger than 2 MiB. Fix: keep only the manifest and the texts the plugin shows in these files.
- `manifest.unknown-key`: plugin.toml has a key the manifest does not know, often a typo that would lose a permission or a contribution. Fix: correct the name of the key or remove it; the message lists the keys of that table.
- `manifest.unknown-value`: a value in plugin.toml is not one of the cases its key takes. Fix: write one of the values the message lists, such as `location = "bottom"`.
- `manifest.unsupported-implementation`: `implementation` names a language WebCyclone does not run plugins in yet. Fix: write the plugin in TypeScript with `implementation = "ts"`.
- `manifest.wrong-type`: a value in plugin.toml is of another type than its key takes, an integer is out of range, or a case lacks the value it needs. Fix: write the value the message expects, such as a string, an array or `{ case = … }`.

## `markdown` — Markdown

- `markdown.unexpected-call`: the help in Markdown was asked for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `native-views` — Views of built-in plugins

- `native-views.not-open`: the command works on a natively drawn view, a tool window or a tab, that is not open in this window. Fix: open the tool window or the tab of the view first, then run the command.
- `native-views.unknown`: the natively drawn views of a built-in plugin do not match its contributions, or no editor view has this id. Fix: report it: it is a mistake of WebCyclone.

## `navigation` — Navigation

- `navigation.unexpected-call`: navigation was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `notifications` — Notifications

- `notifications.unknown`: no notification with this id is registered. Fix: correct the id in `notifications.show` or `notifications.hide`, or add the `[[notification]]` to plugin.toml.

## `packages` — The packages of `package.json`

- `packages.unexpected-call`: the packages of `package.json` were asked for something they do not contribute. Fix: report it: it is a mistake of WebCyclone.

## `paths` — Directories of WebCyclone

- `paths.data-not-moved`: a file an older WebCyclone kept could not move to the current data directory, so it is not used. Fix: ask the person to do what `fix` of the error says and start WebCyclone again, or to move the file while WebCyclone is not running; when a program that protects the computer did not answer in time or refused, the next start moves it by itself.
- `paths.no-config-directory`: there is no directory of the settings: the home directory is not known and WEBCYCLONE_CONFIG_DIR is not set. Fix: ask the person to start WebCyclone with a home directory, or with WEBCYCLONE_CONFIG_DIR set to a directory.

## `permissions` — Permissions of plugins

- `permissions.foreign-contribution`: the call names a contribution of another plugin (a window, status item, notification, provider…) or a number of a process, run or search the plugin did not get. Fix: name only the plugin's own contributions and the numbers its own calls returned.
- `permissions.foreign-setting`: `settings.get` asked for a setting of another plugin. Fix: read only the plugin's own settings and the ones of the core.
- `permissions.invalid-command`: an entry of `commands` in `[permissions]` is not the id of a command, or names a command only a person runs, which no plugin is allowed. Fix: remove it, or write the id of a command of another plugin or of the core, such as `git.fetch`.
- `permissions.invalid-host`: an entry of `network` in `[permissions]` is not a host name. Fix: write the host alone, such as `registry.npmjs.org` or `*.example.com`, without a scheme, a port or a path.
- `permissions.invalid-path`: a place in `files` of `[permissions]` is not `project`, an absolute path or one that starts with `~/`, or it cannot be shown to a person. Fix: write `"project"` or `{ path = "~/notes" }`: a full path without `.` and `..`, of printable characters on one line.
- `permissions.invalid-program`: an entry of `processes` in `[permissions]` is not a program that can be shown to a person. Fix: name the program as the plugin starts it: `eslint` from PATH, `node_modules/.bin/eslint` in the project, or an absolute path, on one line.
- `permissions.not-granted`: the plugin may not do this: plugin.toml does not ask for the permission, a person has not allowed it yet, or no permission allows it to a third-party plugin. Fix: add the line `fix` names under `[permissions]` in plugin.toml, then ask the person to allow it; when the line is there already, ask the person to answer.
- `permissions.unknown-file`: the real path of the file cannot be found: its directory does not exist, or the path has `..`. Fix: name a file, or a new file in a directory that exists, without `..`.
- `permissions.unreadable`: the file of the answers about the permissions of plugins cannot be read, so nothing is allowed, or cannot be written, so an answer lasts until WebCyclone quits. Fix: ask the person to remove the file and answer the questions again, or to check the rights of the data directory; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself, and the person answers again in a minute.

## `plugin` — Plugins: loading, running, freezing

- `plugin.already-frozen`: the plugin is frozen already: it runs from its snapshot. Fix: call plugins.unfreeze first to freeze its current sources.
- `plugin.broken-bytecode`: the compiled code of a frozen plugin kept by WebCyclone could not be read; it is made again from the snapshot. Fix: call the plugin again; if it keeps failing, unfreeze it with plugins.unfreeze and freeze it again with plugins.freeze.
- `plugin.built-in`: the plugin named is built into WebCyclone: it is not reloaded, frozen, unfrozen or recorded, and what it shows — its tool windows, search sources, notifications, items of the status bar — is not read. Fix: name a third-party plugin: one whose `origin` in plugins.list is `global` or `project`.
- `plugin.converter-failed`: the converter of TypeScript itself failed or did not start: a defect of WebCyclone, not of the plugin. Fix: call plugins.reload once; if it fails again, report it: it is a mistake of WebCyclone.
- `plugin.duplicate`: another plugin with the same id is registered, or a global plugin has the id of this plugin of the project and is used instead. Fix: remove one of them, or change `id` in plugin.toml together with the name of its folder.
- `plugin.engine`: the engine that runs plugins failed to start or to make a value: a defect of WebCyclone or of its installation. Fix: call plugins.reload once; if it fails again, ask the person to reinstall WebCyclone and report it.
- `plugin.exception`: the code of the plugin threw something that is not an `ApiError`, such as a TypeError; the place is the top frame of the stack. Fix: correct the code at the place, the stack is in plugins.log; throw `ApiError` for a failure the plugin expects.
- `plugin.exists`: the folder of the plugins already has a folder with this id. Where: plugins.create: `id`. Fix: choose another id, or edit the plugin that is there.
- `plugin.folder-mismatch`: the name of the folder of the plugin is not the `id` in its plugin.toml. Fix: rename the folder after the id, or correct `id` in plugin.toml.
- `plugin.freeze-failed`: the plugin could not be frozen: it is not registered (failed, off, waiting for permissions), plugin.toml changed meanwhile, or `frozen/` could not be written. Fix: fix what the message and the state in plugins.list say, then call plugins.freeze again.
- `plugin.frozen-mismatch`: the snapshot in `frozen/` does not match its fingerprint in `frozen.toml`, its files were edited, so it is not loaded. Fix: call plugins.unfreeze to run the sources, then plugins.freeze again; never edit the files of `frozen/`.
- `plugin.frozen-unsupported`: `frozen/frozen.toml` is of a format or a version of the API this build of WebCyclone does not understand. Fix: call plugins.unfreeze to run the sources with this build, then plugins.freeze again.
- `plugin.incompatible-api`: the plugin is written for an `api-version` this application cannot run: a newer one, or an older minor version, which breaks before 1.0. Fix: adapt the code to the API of the application, then set `api-version` in plugin.toml to `contract_version` of app.info.
- `plugin.invalid-id`: the id of the plugin is not an id: segments of lowercase letters, digits and single dashes joined with dots. Fix: use an id such as `acme.hello` in `id` of plugin.toml and as the name of its folder, or in `id` of plugins.create.
- `plugin.invalid-name`: the name of the plugin cannot be shown in the questions of WebCyclone: not one line of printable characters, longer than 64, or it says WebCyclone. Fix: write the name as people should see it, in `name` of plugins.create or in the text `name-key` names in `strings/en.toml`.
- `plugin.invalid-version`: `version` or `api-version` in plugin.toml is not a semver version. Fix: write a version such as `0.1.0`; `api-version` is `contract_version` of app.info.
- `plugin.loading`: the code of the plugin is still being loaded — the engine of plugins compiled the first time, its TypeScript converted, the top level of its modules run — and the call did not wait longer: the loading goes on without it. Not an error of the plugin, and not in the limit of its handler. Fix: run the call again in a moment: a call after the loading finds the code loaded.
- `plugin.missing-file`: a file the plugin needs is not there or cannot be read: plugin.toml, `strings/en.toml`, the file of `main`, a file an `import` names, or the target of a link. Fix: create the file, or correct the path in `main` or in the `import`.
- `plugin.missing-handler`: a contribution needs a handler that the default export of the entry module lacks, such as `commandHandler.run` for a `[[command]]`; the rest of the plugin works. Fix: add the method the message names to the object of `export default { … } satisfies Plugin`, or remove the contribution from plugin.toml.
- `plugin.module-refused`: the compiled module of the version in Rust of the plugin does not fit this WebCyclone: it is damaged, was changed after the build, or is not a module of a plugin; the plugin runs its TypeScript. Fix: turn the version in Rust on again with plugins.port-activate: it builds the module anew from the sources in `rust/src/` and replays the recordings against it.
- `plugin.namespace`: the id of the plugin continues the id of another plugin or the other way round (`acme.hello` and `acme.hello.extra`), so the ids of their contributions could clash. Fix: change `id` in plugin.toml and the name of its folder so that neither id starts with the other, or remove the other plugin.
- `plugin.no-default-export`: the entry file of the plugin exports no object by default, so it has no handlers. Fix: end `src/main.ts` with `export default { … } satisfies Plugin;` holding the handlers its contributions need.
- `plugin.not-found`: no third-party plugin with this id is found in the project, or the folder of the settings has no global plugin with this id. Fix: take the id from plugins.list: it is the name of the folder of the plugin.
- `plugin.not-frozen`: the plugin is not frozen: it runs from its sources. Fix: nothing to unfreeze; freeze it with plugins.freeze first if that was meant.
- `plugin.not-installed`: a folder a person chose is not installed as a plugin: it has no plugin.toml, more than a plugin, a link out of it, or changed while it was copied. Fix: ask the person to choose the folder of the plugin alone; plugins.create makes a new plugin.
- `plugin.not-now`: the plugin cannot be reloaded, frozen, tested or recorded now, or its command run: safe mode, an untrusted project or it is off; to be frozen, tested, recorded or run, also when it waits for permissions, failed to load or has no code. `plugins.reload` of a plugin that waits for permissions or failed is not refused: it answers that state. Fix: do what the `fix` of the error says for the state it names: a person answers the question about the permissions, turns the plugin on, trusts the project or starts WebCyclone without --safe-mode — an agent asks them to; a failed plugin is fixed in its files.
- `plugin.not-removed`: the folder of a plugin that a person removes did not go to the Trash: it is where it was. Fix: ask the person to turn the plugin off, or to delete its folder in the Finder.
- `plugin.not-text`: a file of the plugin is not UTF-8 text, or it holds the character NUL. Fix: save the file as UTF-8 text without NUL at the place the error names.
- `plugin.npm-import`: the plugin imports a package of npm, a module of Node.js or a URL; a plugin has no npm packages. Fix: copy the code you need into the folder of the plugin and import it with a relative path, such as `./marks.ts`.
- `plugin.out-of-memory`: the plugin used all of its memory; its instance is gone and the next call starts a new one. Fix: keep less in memory at the place the error names: smaller lists, no growing caches, read files in parts.
- `plugin.outside`: a path of the plugin leads outside of its folder: an absolute import, an import with too many `..`, or a symbolic link out. Fix: keep every file of the plugin inside its folder, import it with `./` or `../`, and copy linked files in instead of linking them.
- `plugin.panic`: a built-in plugin panicked while it was created. Fix: report it: it is a mistake of WebCyclone.
- `plugin.reads-no-files`: a document listener, a listener of file changes or a language provider belongs to a plugin that asks to read no files, so it hears of none. Fix: add `files = { read = ["project"] }` under `[permissions]` in plugin.toml; the person must then allow it.
- `plugin.reserved-id`: the first segment of the id is a name of the core or of a built-in plugin, such as `git`, `editor` or `webcyclone`, or starts with `lsp-`. Fix: start the id with the name of the author, such as `acme.git-tools`.
- `plugin.safe-mode`: the application runs with --safe-mode: third-party plugins are not looked for and do not run. Fix: ask the person to start WebCyclone without --safe-mode.
- `plugin.short-id`: the id of a third-party plugin has one segment. Fix: name it `<author>.<name>`, such as `acme.hello`, in `id` of plugin.toml and in the name of its folder.
- `plugin.stack-overflow`: the code of the plugin called itself too deeply: its stack ran out and its instance is gone. Fix: find the recursion at the place the error names and make it a loop or give it an end.
- `plugin.too-big`: a file of the plugin, the plugin or the number of its files is past a limit, or converting a file needs more memory than the plugin has. Fix: make the file or the plugin smaller: split a large file into modules, remove generated or bundled code.
- `plugin.too-deep`: the source is nested deeper than the converter of TypeScript can follow. Fix: flatten the expression or the code at the place: fewer nested calls, brackets or literals.
- `plugin.too-slow`: converting the plugin took longer than its limit; or the events of a running plugin ended at their time limit five times in a row, so it lags behind the edits. Fix: make the code smaller, or make the event handlers do less: collect the work of events and do it in one command of the plugin.
- `plugin.trap`: the instance of the plugin stopped in the middle of a call; the next call starts a new instance. Fix: in a version in Rust it is usually a panic of its own code — an `unwrap`, an `expect`, an index or a slice out of bounds, a `RefCell` borrowed twice —: `source` is the place in `rust/src/`; return an `Err` there, as the TypeScript threw. Otherwise read plugins.log for the last lines before it; if the plugin did nothing unusual, report it: it is a mistake of WebCyclone.
- `plugin.unhandled-rejection`: a promise of the plugin was rejected and nothing awaited or caught it; the log of the plugin has `Uncaught (in promise)` with the stack. Fix: `await` the promise or add `.catch(…)` at the place; read the stack with plugins.log.
- `plugin.unknown`: no plugin with this id is registered in the project. Fix: take the id from plugins.list: it is the name of the folder of the plugin.
- `plugin.unreadable-file`: a file or a folder of the plugin could not be read. Fix: check that the file at the place exists and is readable by the user, then call plugins.reload.
- `plugin.unsupported-syntax`: the TypeScript has syntax that cannot just be erased: an `enum`, a namespace with values, parameter properties of a constructor, a decorator, `import x = require(…)`. Fix: rewrite it with plain types and values, such as a union of strings for an enum; `erasableSyntaxOnly` in tsconfig.json shows the places.
- `plugin.untrusted-project`: the plugin belongs to a project that is not trusted, and plugins of a project run only in a trusted one. Fix: ask the person to trust the project, or make the plugin global with plugins.create.
- `plugin.wrong-value`: a handler of the plugin returned a value that is not of the type its declaration says. Fix: return what `webcyclone.d.ts` declares for the handler at the place; check the field names and types.

## `plugins` — The built-in plugin Plugins

- `plugins.unexpected-call`: the built-in plugin Plugins was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `port` — Porting a plugin to Rust

- `port.build-failed`: the sources in Rust of the plugin do not compile — the messages of the compiler are in the answer, with their places in `rust/src/` —, or, as an error of the call, the build could not run: the disk or the data directory of WebCyclone. Fix: correct the sources at the places the messages of the compiler name, then check them again with plugins.port-check; as an error of the call, check the disk and repeat.
- `port.build-stopped`: the build of the sources in Rust used more than 60 seconds of the processor or 1 GiB of memory, or ran 10 minutes on the clock, and was stopped; the message says which: past the processor or the memory it is usually a macro that expands without end or a loop in a constant. Fix: past the processor or the memory: find the recursion of macros or the loop in a constant in `rust/src/` and remove it, then check the sources again with plugins.port-check; past the clock: the computer is busy, repeat later.
- `port.fell-back`: the version in Rust of the plugin failed in its work — a panic, the limit of the time or of the memory of a call — and WebCyclone went back to its TypeScript by itself, without a restart; what the plugin kept in memory is lost, and the version in Rust is not turned on again by itself. Fix: read the reason in `port.reason` of plugins.list or plugins.port-info, with its place in `rust/src/`. The call that failed was in no recording, or the gate would have refused it: record it first — recording.start, the same call, which the TypeScript answers now, recording.stop. Then by the code of the reason: `plugin.trap` — return an `Err` where the panic was; `call.timeout` — do the work in parts between calls of services; `plugin.out-of-memory` — keep less. Check with plugins.port-check and turn it on with plugins.port-activate; until then the port is `fell-back`, and `stale` once `rust/src/` changed.
- `port.no-project`: the plugin has no `rust/` in its folder: it was never ported, so there are no sources in Rust to check or to turn on. Fix: port the plugin first with plugins.port: it writes the start of its version in Rust into `rust/src/` and gives the task of the port.
- `port.no-sandbox`: the sandbox of the system that every build of a port runs in is missing or refused its rules, so nothing was compiled: without it the sources of a port could read the files of the person while they compile. Fix: nothing to correct in the plugin: it runs its TypeScript, and no plugin is ported on this computer until the sandbox works; tell the person, who may report it.
- `port.not-ported`: a handler of the version in Rust of the plugin is still the start WebCyclone wrote into `rust/src/lib.rs` when the port began: it answers this instead of doing what the handler of the TypeScript does, so a replay that reaches it differs. Fix: port the handler the message names from the snapshot of the TypeScript in `frozen/` — the comment above it says where it is —, or remove it and its line in `activate` when the default export of the TypeScript has no such method.
- `port.other-contract`: the version in Rust was built for another version of the contract of plugins than this WebCyclone takes: it does not run, the TypeScript does. Fix: call plugins.port — it freezes a draft and writes the task anew; the sources in `rust/src/` stay —, correct the sources where the task, plugins.port-check and the replay say, then turn the version in Rust on with plugins.port-activate; this works whatever changed: the sources, the snapshot, the plugin unfrozen, the version of the contract.
- `port.recording-of-other-code`: the frozen TypeScript of the plugin, the specification of its version in Rust, does not replay a recording as it was recorded: the recording was made on other code than this snapshot — a draft changed for it, a file written by hand —, and nothing is checked against it: the version in Rust is not replayed nor turned on, the TypeScript runs. Fix: `plugins.test` shows where the frozen TypeScript differs from each recording `refused` names; if the recording is of behaviour the plugin no longer has, delete its file `recordings/<name>.json` from the folder of the plugin and commit it (`changes.commit` with `plugin`), then record the scenario again on this snapshot; then turn the version in Rust on again.
- `port.replay-differs`: the version in Rust was built, and its replay of the recordings of the plugin differs from them: it is not turned on, the TypeScript runs. Fix: read each difference — `place` names the file of the recording, the call into the plugin and the call of a service — and make the sources in Rust do what the TypeScript did there; repeat the texts of the plugin's own errors word for word; then turn the version in Rust on again.
- `port.stale`: the version in Rust was checked against another snapshot of the TypeScript, or its sources were edited since: it does not run, the TypeScript does. Fix: call plugins.port — it freezes a draft and writes the task anew; the sources in `rust/src/` stay —, correct the sources where the task, plugins.port-check and the replay say, then turn the version in Rust on with plugins.port-activate; this works whatever changed: the sources, the snapshot, the plugin unfrozen, the version of the contract.
- `port.toolchain-missing`: the compiler of Rust that WebCyclone builds ports with is not installed: it is downloaded once, only when a person allows it in WebCyclone, and the control API cannot allow it. Fix: ask the person to allow the download in WebCyclone and call again when it has ended; the plugin runs its TypeScript meanwhile.
- `port.uncovered-handlers`: no recording of the plugin calls a handler of its code, so no replay shows that its version in Rust does there what its TypeScript does; the version in Rust is not turned on, the TypeScript runs. Fix: record a scenario that reaches every handler the message names, with recording.start and recording.stop — a command with commands.execute, what a person does in a tool window with tool-windows.event, an event of the project by changing its files with your own tools; code actions only a person makes —, then turn the version in Rust on again. A recording covers a handler, not its branches: record every branch the work of the plugin depends on.
- `port.unwritable`: the project of the port could not be written into `rust/` of the folder of the plugin: the disk refused, or `rust` or `rust/src` there is a file or a link and not a folder of the plugin's own; nothing of the sources that were there was changed. Fix: make `rust/` and `rust/src/` folders of the plugin — remove a link or a file of that name — and ask the person to check that the folder can be written, then port the plugin again; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error: port it again in a minute.

## `processes` — Programs a plugin runs

- `processes.cannot-start`: the program could not be started: it is not in the PATH of the shell of the person, its name is empty, or the system refused. Fix: install the program or name it by its path; a directory the files of the shell add to PATH counts after WebCyclone starts again.
- `processes.ended`: `processes.read` was called after it gave `exited`: everything the process wrote was read. Fix: stop reading when `processes.read` gives `exited`.
- `processes.forbidden-environment`: the command sets a variable the core gives the program itself (`HOME`, `PATH`, `LC_*`…) or one that changes what it runs or loads (`NODE_OPTIONS`, `DYLD_*`, `GIT_*`…). Fix: leave those variables out of `environment`; the ones the core gives may only be removed.
- `processes.not-a-terminal`: `processes.resize` or `processes.foreground` was called for a process started without a pseudoterminal. Fix: start the program with a `terminal` in its command to resize it or to ask what runs in it.
- `processes.not-running`: the process has ended, or the number is not one `processes.start` gave. Fix: pass the number `processes.start` returned; start the process again when it has ended.
- `processes.outside-project`: the directory of `processes.start` or `terminals.run` is not in the project by its real path, or has `..`. Fix: run the program in the root of the project or a directory in it, without `..` and links that lead out.
- `processes.queue-full`: more than 16 MiB wait to be written to the process: it does not read its input. Fix: kill the process with `processes.kill` and start it again, or write less.
- `processes.too-many`: the plugin runs 16 programs with `processes.start` already, or 8 in the terminal, or started 20 in the terminal within a minute. Fix: wait for the end of one — read it to `exited` or end it with `processes.kill` — before the next is started.
- `processes.unknown`: `processes.start` names a process that is not a registered `[[process]]`. Fix: add the `[[process]]` with this id to plugin.toml, or correct the id.
- `processes.untrusted`: the project is not trusted, so a third-party plugin runs no program in it, nor a program inside the project. Fix: ask the person to trust the project if they trust its code: only a person can, with the command Trust Project (`app.trust-project`); `trusted` of app.info says which open projects are trusted.

## `project` — Projects and their files

- `project.access-denied`: the system does not let WebCyclone read the directory. Fix: ask the person to give the user or WebCyclone the permission to read the directory.
- `project.ambiguous`: several projects are open and none was named. Where: any method of a project: `project` left out. Fix: pass `project`; the message lists the open ones.
- `project.closed`: the project closed while the method ran. Where: any method of a project. Fix: call app.info for the open projects.
- `project.invalid-path`: the path is not names joined with `/`: it has `..`, `.`, a zero byte or an empty name. Fix: name a file relative to the root of the project with `/` (the root is the empty string), or by its absolute path inside the project.
- `project.invalid-root`: the path of the project has no absolute form. Fix: give the absolute path of the directory of the project.
- `project.not-a-directory`: the path is a file, not a directory: a project and `project.readDirectory` need a directory. Fix: pass an entry of the kind `directory`, or open the directory of the project rather than a file in it.
- `project.not-found`: the directory does not exist: it was removed or renamed, or the project was opened with a path that is not there. Fix: read the parent directory again with `project.readDirectory` and pass an entry it gives, or open a directory that exists.
- `project.not-open`: no project with this root is open in this process, or none is open at all. Where: any method of a project: `project`. Fix: pass a root app.info lists, or ask the person to open the project.
- `project.opening`: the project is being put together: the documents of a project of the last run are opening again, or its language servers are starting, one at a time in WebCyclone. Where: documents.list, documents.text, diagnostics.list: `project`. Fix: call again in a moment.
- `project.outside-root`: the path, or the real path of the document, leads out of the root of the project. Fix: name a file inside the project; documents.list and diagnostics.list name the ones there are.
- `project.unreadable`: the system cannot read the directory, or cannot show the dialog that asks for a project. Fix: check the disk the directory is on; ask the person to open the project by its path.
- `project.untrusted`: the person has not said that they trust the project, so nothing of it is run or changed for an agent. Where: the methods that change or run the code of a project: `project`. Fix: ask the person to trust the project in WebCyclone.

## `project-tree` — The project tree

- `project-tree.unexpected-call`: the built-in project tree was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `recording` — Recordings of the calls of a plugin

- `recording.already-on`: the plugin is being recorded in this project already. Where: recording.start. Fix: stop it with recording.stop first.
- `recording.exists`: the plugin has a recording of this name: it is never written over. Where: recording.start: `name`. Fix: give the recording another name.
- `recording.invalid`: the recording cannot be replayed: not JSON, a call that is not of the contract, a value not of its type; nothing of it ran. Where: plugins.test: the file and line of the recording. Fix: correct the place the message names, or record the scenario again.
- `recording.invalid-name`: the name cannot be the name of the file of a recording. Where: recording.start: `name`. Fix: name the recording like `count-words`, or leave the name out.
- `recording.none`: the plugin has no recordings to replay. Where: plugins.test. Fix: record its calls with recording.start and recording.stop first.
- `recording.not-found`: the plugin has no recording with this name. Where: plugins.test: `recordings`. Fix: call recording.list.
- `recording.not-on`: the plugin is not being recorded in this project. Where: recording.stop. Fix: start a recording first.
- `recording.other-version`: the recording is of another format or of another contract than this application; nothing of it ran. Where: plugins.test: the file of the recording. Fix: record the scenario again.
- `recording.outside`: the recording is a link, or its folder leads out of the folder of the plugin; it was not read. Where: plugins.test: the file of the recording. Fix: put the recording itself into `recordings/` of the plugin.
- `recording.too-large`: the file is larger than a recording can be; it was not read. Where: plugins.test: the file of the recording. Fix: record a shorter scenario.
- `recording.too-many`: more recordings, or more bytes of them, than one call replays; nothing was replayed. Where: plugins.test: `recordings`. Fix: name fewer recordings with `recordings`.
- `recording.unwritable`: the recording could not be written into the folder of the plugin; it is lost. Where: recording.stop. Fix: check the permissions and the free space of the disk, then record again.

## `replay` — Replays of recordings (`plugins.test`)

- `replay.not-recorded`: in a replay the plugin called a service that the recording has no call of at this point; a replay runs nothing real. Fix: add the call with its answer to the recording, or record the scenario again with recording.start and recording.stop.

## `runs` — Other

- `runs.newer`: a newer version of the program wrote the runs of the project: this one neither shows nor changes them. Fix: open the project with the newer version.

## `scratches` — Scratch files

- `scratches.unexpected-call`: the scratch files were called for something they do not contribute. Fix: report it: it is a mistake of WebCyclone.

## `search` — Search

- `search.invalid-expression`: the text of a search is not a valid regular expression. Fix: correct the regular expression, or search for the text as it is.
- `search.too-many-results`: `search.add` got more than 1000 results at once. Fix: add the results in parts of at most 1000.
- `search.unexpected-call`: the built-in search was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.
- `search.unknown`: search.results names a search source no third-party plugin of the project has. Fix: take the id from `[[search-source]]` of plugin.toml — the `fix` of the error names the nearest —, or add the `[[search-source]]`.

## `secrets` — Secrets of plugins

- `secrets.failed`: the keychain failed, or the thread for its calls has ended. Fix: ask the person to check the keychain in Keychain Access, or to start WebCyclone again.
- `secrets.invalid-name`: the name of a secret is empty, longer than 128 bytes or has a control character. Fix: use a name of 1 to 128 bytes without control characters.
- `secrets.no-access`: the keychain refused: it is locked, or does not let WebCyclone in. Fix: ask the person to unlock the keychain and allow WebCyclone when the system asks.
- `secrets.timeout`: the keychain did not answer within 120 s, often because the system waits for the person in its own window. Fix: ask the person to answer the window of the system or unlock the keychain, then try again.
- `secrets.too-big`: the secret is bigger than 16 KiB. Fix: keep big data elsewhere, such as in `storage`, and only its key in `secrets`.
- `secrets.unsupported`: this build of WebCyclone keeps no secrets: there is no keychain it can use. Fix: ask the person for the secret each time it is needed, for example with `dialogs.askText`.

## `service-tree` — Other

- `service-tree.unexpected-call`: the built-in window Services was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `settings` — Settings

- `settings.conflict`: something in the settings file is in the way of the key: a value where a table must be, or a table where the value must be. Fix: remove or rename what is in the way at the line the error names in `settings.toml`, then call settings.set again.
- `settings.default-kind`: the `default` of a `[[setting]]` in plugin.toml is not of its `kind`. Fix: make `kind` and `default` agree: `text` a string, `integer` an integer, `number` a number, `boolean` true or false, `texts` an array of strings.
- `settings.invalid-choices`: the `choices` of a `[[setting]]` in plugin.toml are wrong: of another kind than the setting, listed twice, or without the `default`. Fix: make the choices of the kind of the setting, each once, with the default among them.
- `settings.invalid-file`: a settings file, `settings.toml` of the user or of the project, is not valid TOML; the values from before the error are used. Fix: correct the syntax at the line the error names, then repeat the change.
- `settings.no-file`: the layer has no settings file to write into: there is no place for the files of the user. Fix: set the value in another layer, or ask the person to start WebCyclone with WEBCYCLONE_CONFIG_DIR set to a directory.
- `settings.not-a-choice`: the value is not one of the choices of the setting; in a settings file the value of the next layer is used instead. Fix: pass one of the choices settings.list gives for the key.
- `settings.unknown`: no setting with this key is registered: a typo, or the plugin that contributes it is off or not loaded. The control API says `plugin.not-now` instead when the key is of a plugin that is not registered. Fix: take the key from settings.list — the `fix` of the error names the nearest keys.
- `settings.unreadable-file`: a settings file cannot be read: it is not a file, is bigger than 1 MiB, is not UTF-8, or the system refuses; the values from before are used. Fix: make it a readable UTF-8 file of at most 1 MiB, then repeat the change.
- `settings.unwritable-file`: the settings file could not be written: the disk is full or read-only, the file or its directory may not be written, or the system refused. Fix: do what `fix` of the error says (room on the disk, the rights of the file), then repeat; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error: repeat in a minute, and ask the person only if it is refused again and again.
- `settings.value-refused`: the value is of the right kind but out of what the setting takes, such as a size out of its range or a font family the computer does not have; in a settings file the value of the next layer is used instead. Fix: pass a value of what the error names as expected.
- `settings.wrong-kind`: the value is not of the kind of the setting; in a settings file the value of the next layer is used instead. Fix: pass or write a value of the kind settings.list gives for the key; an integer is taken where a number is expected.

## `shell` — Scripts of the shell

- `shell.not-formatted`: shfmt did not format a script of the shell, or is not installed; the message is its own. Fix: mend what the message says, or ask the person to install shfmt.
- `shell.unexpected-call`: the help in scripts of the shell was asked for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `status-bar` — The status bar

- `status-bar.unknown`: no status item with this id is registered. Fix: correct the id in `statusBar.update` or in the anchor of `pickLists.show`, or add the `[[status-item]]` to plugin.toml.

## `storage` — The storage of a plugin

- `storage.invalid-key`: the key of `storage.set` is empty, longer than 256 bytes or has a control character. Fix: use a key of 1 to 256 bytes without control characters.
- `storage.not-read`: the store of the plugin is still being read from the disk, at the start of the plugin. Fix: await `storage.flush(store)` before the first read of the store at the start of the plugin.
- `storage.too-big`: the value is bigger than 1 MiB, or the store would be bigger than 8 MiB. Fix: keep less: remove the keys that are not needed with `storage.set(store, key, undefined)`.
- `storage.unreadable`: the file of the data of the plugin cannot be read or is not the one WebCyclone writes; it is not written over. Fix: ask the person to correct or delete the file the error names, then open the project again.
- `storage.unwritable`: the data of the plugin could not be written to the disk, or WebCyclone stopped writing it; the changes stay in memory. Fix: do what `fix` of the error says (room on the disk, the rights of the directory); the changes are written with the next one; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error.

## `strings` — Texts of plugins

- `strings.invalid-resource`: a file `strings/<language>.toml` of the plugin is not valid: not TOML, a value that is not a string, a text given twice, or a language given twice. Fix: keep only tables and strings in the file, one text per key; a quoted key with dots is the same as a table.
- `strings.invalid-title`: the text of a `title-key`, a `name-key` or another title of plugin.toml has a line break, a control character or a mark of direction, or is longer than 200 characters. Fix: write a short title of one line in every language; what needs more words is a description or the text of a notification.
- `strings.missing-text`: a `*-key` in plugin.toml names a text that `strings/en.toml` lacks, or one that is empty in a language. Fix: add the text under that key to `strings/en.toml` and the other languages, or correct the key in plugin.toml.

## `styles` — Style sheets

- `styles.unexpected-call`: the help in style sheets was asked for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `system` — The system

- `system.cannot-open`: the system has no application to open the link, or it refused. Fix: ask the person to install or choose an application for links of this kind, then repeat.
- `system.unsupported-url`: `system.openUrl` got a link that is not http, https or mailto, or that has spaces. Fix: encode spaces as %20; open a file with the command `editor.open-file` instead.

## `terminal` — The built-in terminal

- `terminal.not-one-line`: the text for the program of a tab has a line break or another control character, which would do more than write. Fix: take the control characters out of the text.
- `terminal.unexpected-call`: the built-in plugin Terminal was called for a command it does not have. Fix: report it: it is a mistake of WebCyclone.

## `terminals` — Terminals for plugins

- `terminals.no-provider`: this build of WebCyclone has no terminal to run the program in. Fix: use a build that has the terminal, or run the program with `processes.start`.
- `terminals.unknown-run`: `terminals.wait` or `terminals.stop` got a number that `terminals.run` did not give. Fix: pass the number `terminals.run` returned.
- `terminals.untrusted`: `terminals.run` was called in a project that is not trusted: a plugin runs nothing in it. Fix: ask the person to trust the project if they trust its code: only a person can, with the command Trust Project (`app.trust-project`); `trusted` of app.info says which open projects are trusted.

## `themes` — Themes

- `themes.unexpected-call`: the built-in plugin of themes was called for a command it does not have. Fix: report it: it is a mistake of WebCyclone.

## `todo` — TODO items

- `todo.unexpected-call`: the list of the TODO items was called for something it does not contribute. Fix: report it: it is a mistake of WebCyclone.

## `tool-windows` — Tool windows

- `tool-windows.hidden`: the tool window is registered but not open: its place is closed or another window of its side is in front of it, so the person does not see it and WebCyclone asks its plugin for nothing. Where: tool-windows.content: `window`. Fix: show it with the command its `fix` names (commands.execute), then read it again.
- `tool-windows.invalid-form`: the answer of `form` does not fit the command of its button: fields without ids of their own or not its parameters, a required one missing, a wrong choice or number. Fix: correct `form` of `toolWindowHandler` or the parameters of the command, as the message says.
- `tool-windows.invalid-key-context`: the context key of a natively drawn tool window is not a valid name, or is a key of the core such as `editor`. Fix: report it: it is a mistake of WebCyclone.
- `tool-windows.invalid-table`: a table window has no columns or columns without ids of their own in plugin.toml, or `tableRows` answered another page than was asked. Fix: give the `[[tool-window]]` columns with ids of their own; answer `tableRows` from `first`, at most `count` rows, a cell per column, an id per row.
- `tool-windows.toggle-command`: `toggle-command` of a `[[tool-window]]` names no command of the plugin, or one with required parameters. Fix: add a `[[command]]` without required parameters that shows and hides the window, and name it in `toggle-command`.
- `tool-windows.unknown`: no tool window with this id is registered — for tool-windows.content, none of a third-party plugin of the project. Fix: correct the id in `toolWindows.show`, `toggle`, `refresh`, `select` or tool-windows.content — its `fix` names the nearest —, or add the `[[tool-window]]` to plugin.toml.
- `tool-windows.wrong-content`: the call does not fit the `content` of the tool window: a `parent` for a window that is not a tree, or content asked of a window drawn natively. Fix: refresh a list, text, table or form window without `parent`, and implement the method of `toolWindowHandler` that its `content` needs.

## `trust` — Trust of projects

- `trust.unreadable-file`: the list of trusted projects cannot be read. Fix: ask the person to correct or delete the file the error names, then trust the project again.
- `trust.unwritable-file`: the project cannot be remembered as trusted: the list of trusted projects cannot be written, so the trust lasts until WebCyclone quits. Fix: ask the person to do what `fix` of the error says (room on the disk, the rights of the directory), then trust the project again; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error, and the person trusts the project again in a minute.

## `typescript` — TypeScript of a plugin

- `typescript.syntax`: a TypeScript file of the plugin does not parse; the error names the file, the line and the column. Fix: correct the syntax at that place; `tsc -p .` in the folder of the plugin finds the same.

## `ui` — The window

- `ui.invalid-arguments`: `ui.select-theme` was run without the argument `theme`. Fix: pass `theme` with the id of a registered theme in `arguments` of commands.execute.
- `ui.no-window`: the command needs a window of the project, and there is none. Fix: call again when the project is open in a window.
- `ui.unknown-command`: the window was asked to run a command it does not know. Fix: take the id of the command from commands.list.
- `ui.unknown-theme`: no registered theme has the id given to `ui.select-theme`. Fix: pass the id of a theme a plugin contributes; an empty id selects the default theme.
- `ui.window-not-opened`: the system opened no window for a tool window that is shown in one of its own, so it is in its place again. Fix: leave the tool window in its place, or ask the person to choose View Mode again.

## `vcs` — Version control

- `vcs.invalid-provider`: a provider of version control has an invalid pattern of a path or names a command without the parameters it needs; it is for built-in plugins only. Fix: report it: it is a mistake of WebCyclone.

## `window` — Other

- `window.no-picture`: the system did not give the pixels of the frame, or the picture could not be written. Where: window.picture. Fix: call it again; if it fails again, call window.elements.
- `window.not-seen`: the window is minimized, hidden or covered whole: the system draws no frame of it, so there is no picture to take. Where: window.picture. Fix: call window.elements, which answers for a window nobody sees; for a picture ask the person to show the window.
- `window.unknown-element`: no element of the window with this id is on the screen now. Where: window.elements, window.picture: `under`. Fix: call window.elements without `under` and take an `id` from its answer.
