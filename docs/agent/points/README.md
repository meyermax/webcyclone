# Extension points of the contract 0.4.3

What a plugin of WebCyclone can use, a page each. <!-- Generated from the contract of plugins; do not edit. --> The same data comes from the control API: `contract.list` and `contract.get`.

A plugin uses three kinds of points. A **contribution** is an array of tables in its `plugin.toml` that declares something: a command, a window, a setting. A **handler** is what its code exports and the core calls: the command runs, the window asks for its content. A **service** is what its code imports from `webcyclone:plugin` and calls: show a notification, read a document. A command is all three: [`command`](command.md), [`command-handler`](command-handler.md), [`commands`](commands.md).

Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

| Point | Kind | What it is | Example |
| --- | --- | --- | --- |
| [`command`](command.md) | contribution | Extension point "commands": actions with a stable id that Find Action, shortcuts and other plugins run. | [`author.hello`](../examples/command/) |
| [`key-binding`](key-binding.md) | contribution | Extension point "key bindings": shortcuts of commands. | [`author.keys`](../examples/key-binding/) |
| [`setting`](setting.md) | contribution | Extension point "settings": the schema of what a plugin lets its user configure. | [`author.salute`](../examples/setting/) |
| [`tool-window`](tool-window.md) | contribution | Extension point "tool windows": panels around the editor. | [`author.notes`](../examples/tool-window/) |
| [`theme`](theme.md) | contribution | Extension point "themes": a color theme is data. | [`author.dusk`](../examples/theme/) |
| [`menu-item`](menu-item.md) | contribution | Extension point "menu items": commands in the menus that the right button opens, and in the one of the button "⋮" in the title of a tool window. | [`author.menu`](../examples/menu-item/) |
| [`document-listener`](document-listener.md) | contribution | The plugin is told about the documents of some languages: opened, changed, saved, closed (`document-handler.event`). | [`author.opened`](../examples/document-listener/) |
| [`project-listener`](project-listener.md) | contribution | The plugin is told about the project: that it is trusted or not any more, which files changed on the disk (with `file-changes`), what to look at again (`project-handler.event`). | [`author.changes`](../examples/project-listener/) |
| [`language-provider`](language-provider.md) | contribution | What a plugin knows about the code in some languages; the core asks it with the functions of `language-handler` that its features name. | [`author.todos`](../examples/language-provider/) |
| [`search-source`](search-source.md) | contribution | Extension point "search sources": where the results of Search Everywhere and of Find in Files come from. | [`author.bookmarks`](../examples/search-source/) |
| [`status-item`](status-item.md) | contribution | Extension point "status items": texts in the status bar. | [`author.ready`](../examples/status-item/) |
| [`notification`](notification.md) | contribution | Extension point "notifications": messages that the user can act on. | [`author.greeting`](../examples/notification/) |
| [`process`](process.md) | contribution | Extension point "processes": other programs, such as a linter or a script that a task runs. | [`author.system`](../examples/process/) |
| [`pick-list`](pick-list.md) | contribution | Extension point "pick lists": a short list of choices with a field to filter it, such as the branches of the repository. | [`author.colors`](../examples/pick-list/) |
| [`text-prompt`](text-prompt.md) | contribution | A field where the user types one line, such as the name of a new branch: `ask-text` shows it, and Enter runs a command of the plugin with what the user typed. | [`author.ask`](../examples/text-prompt/) |
| [`confirmation`](confirmation.md) | contribution | A question whether to do something that cannot be undone, such as deleting a stash: `confirm` shows it, and its button runs a command of the plugin. | [`author.reset`](../examples/confirmation/) |
| [`language`](language.md) | contribution | A language of documents that the core does not have, such as TOML. | [`author.ini`](../examples/language/) |
| [`language-server`](language-server.md) | contribution | Extension point "language servers": a server of the Language Server Protocol for some languages, which the built-in client of the core starts, talks to and stops. | [`author.marksman`](../examples/language-server/) |
| [`decoration-source`](decoration-source.md) | contribution | Extension point "decoration sources": how a plugin marks the text in the editor beyond diagnostics, such as the lines a test covers or a value next to its name. | [`author.notes-marks`](../examples/decoration-source/) |
| [`command-handler`](command-handler.md) | handler | What a plugin with commands implements. | [`author.counter`](../examples/command-handler/) |
| [`settings-handler`](settings-handler.md) | handler | What a plugin that reacts to changes of its settings implements. | [`author.speed`](../examples/settings-handler/) |
| [`tool-window-handler`](tool-window-handler.md) | handler | What a plugin with tool windows implements. | [`author.fruits`](../examples/tool-window-handler/) |
| [`document-handler`](document-handler.md) | handler | What a plugin with a `document-listener` implements. | [`author.words`](../examples/document-handler/) |
| [`project-handler`](project-handler.md) | handler | What a plugin with a `project-listener` implements. | [`author.trusted`](../examples/project-handler/) |
| [`language-handler`](language-handler.md) | handler | What a plugin with a `language-provider` implements: the functions of the features of its providers; it answers the other ones with an error. | [`author.spelling`](../examples/language-handler/) |
| [`search-handler`](search-handler.md) | handler | What a plugin with search sources implements. | [`author.glossary`](../examples/search-handler/) |
| [`pick-list-handler`](pick-list-handler.md) | handler | What a plugin with a `pick-list` implements. | [`author.pets`](../examples/pick-list-handler/) |
| [`documents`](documents.md) | service | The files that are open in the editor and the texts of files. | [`author.open-files`](../examples/documents/) |
| [`diagnostics`](diagnostics.md) | service | What is wrong with the code. | [`author.long-lines`](../examples/diagnostics/) |
| [`commands`](commands.md) | service | Extension point "commands": actions with a stable id that Find Action, shortcuts and other plugins run. | [`author.chain`](../examples/commands/) |
| [`settings`](settings.md) | service | Extension point "settings": the schema of what a plugin lets its user configure. | [`author.margin`](../examples/settings/) |
| [`tool-windows`](tool-windows.md) | service | Extension point "tool windows": panels around the editor. | [`author.clock-window`](../examples/tool-windows/) |
| [`project`](project.md) | service | The open project. | [`author.where`](../examples/project/) |
| [`search`](search.md) | service | Extension point "search sources": where the results of Search Everywhere and of Find in Files come from. | [`author.find-todo`](../examples/search/) |
| [`status-bar`](status-bar.md) | service | Extension point "status items": texts in the status bar. | [`author.busy`](../examples/status-bar/) |
| [`notifications`](notifications.md) | service | Extension point "notifications": messages that the user can act on. | [`author.reminder`](../examples/notifications/) |
| [`processes`](processes.md) | service | Extension point "processes": other programs, such as a linter or a script that a task runs. | [`author.line-count`](../examples/processes/) |
| [`pick-lists`](pick-lists.md) | service | Extension point "pick lists": a short list of choices with a field to filter it, such as the branches of the repository. | [`author.mood`](../examples/pick-lists/) |
| [`dialogs`](dialogs.md) | service | Extension points "text prompts" and "confirmations": a field where the user types one line, such as the name of a new branch, and a question whether to do something that cannot be undone, such as deleting a stash. | [`author.new-note`](../examples/dialogs/) |
| [`terminals`](terminals.md) | service | Extension point "terminal providers": a program in a tab of the terminal, such as a script of `package.json` that the user watches and answers. | [`author.tests`](../examples/terminals/) |
| [`system`](system.md) | service | The operating system, and what the sandbox of a third-party plugin has of it. | [`author.docs-link`](../examples/system/) |
| [`storage`](storage.md) | service | The data of a plugin: values by keys that the plugin keeps between the runs of the application, such as the mode of a view or the last query. | [`author.visits`](../examples/storage/) |
| [`clipboard`](clipboard.md) | service | Text on the clipboard of the system. | [`author.copy-path`](../examples/clipboard/) |
| [`secrets`](secrets.md) | service | The plugin's own secrets, such as a token of a service, in the keychain of the system: never in a file of the plugin, of the settings or of the project, never in a recording of calls. | [`author.token`](../examples/secrets/) |
| [`leaving`](leaving.md) | service | Something of the plugin would be lost if its project closed or the application quit now, such as a program that runs in the foreground of a terminal. | [`author.upload`](../examples/leaving/) |
| [`decorations`](decorations.md) | service | Extension point "decoration sources": how a plugin marks the text in the editor beyond diagnostics, such as the lines a test covers or a value next to its name. | [`author.underline`](../examples/decorations/) |

Only the plugins built into WebCyclone use the other points of the contract: `background-task`, `download`, `editor-view`, `vcs-provider`, `terminal-provider`, `background-handler`, `vcs-handler`, `terminal-handler`, `background`, `downloads`, `native-views`, `vcs`, `plugins`. A plugin that declares or calls one is refused (`contribution.trust`, `permissions.not-granted`).
