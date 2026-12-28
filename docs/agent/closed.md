# What is closed to an agent

<!-- Generated from the rules of the control API; do not edit. -->

An agent changes the files of the configuration, runs commands, creates, reloads, freezes, records and tests plugins. What changes the configuration — settings, keys, the folders of plugins, recordings — is a change that rolls back with `changes.rollback`; what a command does outside of it — a file of the project, a branch of git — is not. What a person must decide stays the person's: no method does it, and the commands that would are refused on every way in (the socket, `webcyclone ctl` and MCP) before they run, with the code and a `fix` that says what to do instead.

## What no method does

The control API has no method that does these, and none can be added without a decision of the people who make WebCyclone. Tell the person what is needed; they do it in WebCyclone.

| Not given | What you see instead | What to do |
| --- | --- | --- |
| Allow a permission a plugin asks for | `plugins.list`: the plugin `waits-for-permissions` (it never ran), or `asking: true` with the new permission `granted: false, new: true` (it runs with what was allowed before); its call without the permission throws `permissions.not-granted` | Tell the person which plugin asks for what: they answer in the window Plugins |
| Trust a project | `plugins.list`: the plugins of the project are `untrusted-project`; `plugins.reload` of one is `plugin.not-now` | Ask the person to trust the project |
| Turn on a plugin the person turned off | `plugins.list`: `disabled`; `plugins.reload` is `plugin.not-now` | Ask the person to turn it on in the window Plugins |
| Answer a question or a confirmation | `commands.confirmation-only` for the command of an answer; a question a plugin asks in a call of an agent is `dialogs.not-asked` | Ask the person to run the command that asks, and to answer it |
| Read a secret or the clipboard | `control.person-only` and `control.clipboard`; no method reads them, and a plugin gets the same refusals in a call an agent started. A plugin whose code you changed — `plugins.create`, `changes.commit` of its files, a rollback to your code — loses the clipboard and the secrets the person allowed it until they answer again: `plugins.list` says `asking: true`, and its call gets `permissions.not-granted` | Pass values in parameters and files |
| Change what the control API may do | `settings.set` of `app.control-api` is `control.person-only` | Ask the person |

The person sees each change of an agent in a notification with Undo, named by the name of the agent (`--agent` of `webcyclone ctl`, the name of the client of MCP).

## Commands `commands.execute` refuses

`commands.list` names each with `closed`: the code below.

### Only a person runs them: `control.person-only`

| Command | What it does | What to do instead |
| --- | --- | --- |
| `app.plugin-permissions` | shows the question about the permissions of a plugin, which only a person answers | tell the person what the plugin asks for: plugins.list says `waits-for-permissions` |
| `app.revoke-plugin-permissions` | takes back what a person allowed a plugin | ask the person to do it in WebCyclone |
| `app.trust-project` | asks the person to trust the project | ask the person to do it in WebCyclone |
| `plugins.reload` | is the button Reload of the window Plugins | call the method plugins.reload |
| `plugins.disable` | turns a plugin off | ask the person to do it in WebCyclone |
| `plugins.enable` | turns a plugin on | ask the person to do it in WebCyclone |
| `plugins.freeze` | is the button Freeze of the window Plugins | call the method plugins.freeze: its change rolls back |
| `plugins.unfreeze` | asks the person to unfreeze a plugin | call the method plugins.unfreeze: its change rolls back |
| `plugins.unfreeze-confirmed` | is the answer of the question of Unfreeze | call the method plugins.unfreeze |
| `plugins.review-permissions` | shows the question about the permissions of a plugin | read them in plugins.list |
| `plugins.revoke-permissions` | takes back what a person allowed a plugin | ask the person to do it in WebCyclone |
| `plugins.revoke-confirmed` | is the answer of the question of Revoke | ask the person to do it in WebCyclone |
| `plugins.show-folder` | opens the folder of a plugin in the system | plugins.list gives the folder |
| `app.install-plugin` | asks the person for a folder and installs the plugin in it | plugins.create makes a new plugin; ask the person to install one that is there |
| `plugins.remove` | asks the person to remove a plugin | ask the person to do it in WebCyclone |
| `plugins.remove-confirmed` | is the answer of the question of Remove | ask the person to do it in WebCyclone |
| `app.remove-plugin` | moves the folder of a plugin to the Trash | ask the person to do it in WebCyclone |
| `app.roll-back-agent-change` | rolls back as the person | call changes.rollback |
| `app.undo-agent-changes` | rolls back as the person | call changes.rollback with `since` |
| `app.redo-agent-changes` | rolls back a rollback of the person | call changes.rollback with the change of a rollback of an agent |
| `plugins.record` | is the command Record of a person | call recording.start |
| `plugins.stop-recording` | is the command Stop Recording of a person | call recording.stop |
| `agent.start-claude-code` | starts Claude Code, a program, in a tab of the terminal: an agent would start another agent | you are connected already; ask the person if another session is needed |
| `agent.open-claude-code` | starts Claude Code, or takes the focus of the person to it | you are connected already; ask the person if another session is needed |
| `agent.insert-reference` | writes into the prompt of Claude Code, where a person writes | documents.list says which file and lines the person is at |
| `git.write-commit-message` | asks an agent something in the name of the person | you are an agent: do it yourself, or ask the person |
| `agent.start-an-agent` | opens a list where a person chooses | you are an agent: do it yourself, or ask the person |
| `agent.start-other` | starts an agent, a program, in a tab of the terminal | you are an agent: do it yourself, or ask the person |
| `app.copy-mcp-settings` | writes the clipboard of the system | docs.get with port.md says how an agent is connected |
| `app.accept-agent-edit` | answers a question of an agent as the person | ask the person to do it in WebCyclone |
| `app.reject-agent-edit` | answers a question of an agent as the person | ask the person to do it in WebCyclone |
| `app.reject-agent-edit-with` | opens a field where a person types | ask the person to do it in WebCyclone |
| `app.reject-agent-edit-saying` | answers a question of an agent as the person | ask the person to do it in WebCyclone |
| `agent.open-session` | starts Claude Code, or takes the focus of the person to it | you are connected already; ask the person if another session is needed |
| `agent.forget-session` | is about the list of the person | ask the person to do it in WebCyclone |
| `agent.start-in-worktree` | opens a field where a person types | you are an agent: do it yourself, or ask the person |
| `agent.begin-in-directory` | starts Claude Code, a program, in a tab of the terminal: an agent would start another agent | you are an agent: do it yourself, or ask the person |
| `git.new-worktree-for-an-agent` | opens a field where a person types | you are an agent: do it yourself, or ask the person |
| `agent.actions` | opens a list where a person chooses | you are an agent: do it yourself, or ask the person |
| `agent.ask` | asks an agent something in the name of the person | you are an agent: do it yourself, or ask the person |
| `agent.fix-problem` | asks an agent something in the name of the person | you are an agent: do it yourself, or ask the person |
| `agent.explain-output` | asks an agent something in the name of the person | you are an agent: do it yourself, or ask the person |
| `terminal.explain-with-ai` | asks an agent something in the name of the person | you are an agent: do it yourself, or ask the person |
| `agent.tell` | asks an agent something in the name of the person | you are an agent: do it yourself, or ask the person |
| `git.send-notes-to-the-agent` | asks an agent something in the name of the person | you are an agent: do it yourself, or ask the person |
| `agent.edit-here` | opens a field where a person types | you are an agent: do it yourself, or ask the person |
| `agent.edit-here-as` | asks an agent something in the name of the person | you are an agent: do it yourself, or ask the person |
| `agent.accept-edit` | answers a question of an agent as the person | ask the person to do it in WebCyclone |
| `agent.discard-edit` | answers a question of an agent as the person | ask the person to do it in WebCyclone |
| `agent.ask-for-the-edit-again` | opens a field where a person types | you are an agent: do it yourself, or ask the person |
| `agent.stop-edit` | stops what the person asked an agent for | ask the person to do it in WebCyclone |
| `app.download-rust-compiler` | asks the person to allow the download of the compiler of Rust, which only a person allows | ask the person to allow the download of the compiler of Rust in WebCyclone |
| `app.create-launcher` | puts the command `webcyclone` into a directory where the shell of the person looks for programs | ask the person to choose Create Command-Line Launcher in WebCyclone |
| `plugins.port` | is Port Plugin to Rust of the window Plugins and of Find Action: it starts Claude Code with the task of the port | call the method plugins.port: you get the task, and its change rolls back |
| `app.port-plugin` | begins the port of a plugin for the person and starts Claude Code with its task in the terminal | call the method plugins.port: you get the task, and its change rolls back |
| `plugins.turn-on-rust` | is the button Turn On the Rust Version of the window Plugins: what it writes into the folder is the person's | call the method plugins.port-activate: it answers what the gate found, and its change rolls back |
| `app.port-activate-plugin` | turns the version in Rust of a plugin on for the person, who is told what became of it | call the method plugins.port-activate: it answers what the gate found, and its change rolls back |
| `editor.move-file` | moves or renames a file or a directory of the project, which only a person decides | ask the person to move it in the window Project |
| `editor.rename-symbol` | gives what the code declares another name in all the project, as the dialog Rename of a person says | edit the files yourself |
| `editor.rename-file` | asks the person for a new name of a file or a directory of the project | ask the person to rename it in the window Project |
| `editor.move` | asks the person where a file or a directory of the project goes | ask the person to move it in the window Project |
| `editor.do-refactor` | is the button of the preview of a refactoring that a person looks at | edit the files yourself |
| `editor.cancel-refactoring` | is the button of the preview of a refactoring that a person looks at | leave the preview to the person |
| `editor.delete-file` | asks the person whether to move a file or a directory of the project to the Trash | ask the person to delete it in the window Project |
| `scratches.rename-as` | gives a scratch file of the person another name | ask the person to do it in WebCyclone |
| `scratches.move-as` | makes a scratch file of the person a file of the project | ask the person to do it in WebCyclone |
| `scratches.delete` | asks the person whether to move a scratch file to the Trash | ask the person to do it in WebCyclone |
| `file-templates.delete` | asks the person whether to move a template of theirs to the Trash | ask the person to do it in WebCyclone |
| `local-history.revert` | writes over the files of the project with what they were | write the text you want into the file |
| `local-history.undo-change` | writes over the files of the project with what they were | write the text you want into the file |
| `local-history.undo-turn` | writes over the files of the project with what they were | write the text you want into the file |
| `local-history.do-revert` | is the button of a question to the person | ask the person to do it in WebCyclone |
| `local-history.clear` | asks the person whether to delete what the files were | ask the person to do it in WebCyclone |
| `local-history.do-clear` | is the button of a question to the person | ask the person to do it in WebCyclone |
| `editor.safe-delete` | asks the person whether to delete what the code declares at the caret | edit the files yourself |
| `navigation.structure-safe-delete` | asks the person whether to delete the symbol of a row | edit the files yourself |
| `editor.safe-delete-file` | asks the person whether to delete a file or a directory of the project that nothing uses | ask the person to delete it in the window Project |
| `editor.delete-symbol` | deletes what the code declares, as the dialog Safe Delete of a person says | edit the files yourself |
| `editor.change-export` | makes a default export a named one or back in all the project, as Refactor This of a person says | edit the files yourself |
| `editor.change-parameters` | makes one object of the parameters of a function in all of its calls, as Refactor This of a person says | edit the files yourself |
| `editor.change-function` | gives a function another signature and its calls other arguments, as the dialog Change Signature of a person says | edit the files yourself |
| `editor.extract-class-interface` | extracts an interface of a class and puts it where the class stood in all the project, as the dialog Extract Interface of a person says | edit the files yourself |
| `editor.move-declarations` | moves what a file declares to another file and corrects the imports of the project, as the dialog Move of a person says | edit the files yourself |
| `project-tree.cut` | is Cut of the window Project: Paste moves what it took | ask the person to move it in the window Project |
| `project-tree.paste` | is Paste of the window Project: it moves what Cut took | copy the file yourself |
| `project-tree.paste-as` | is the answer of the field of a name of Paste | copy the file yourself |
| `editor.paste-files` | copies the files that the person has on the clipboard into the project, from any place of the disk | copy the file yourself |
| `editor.paste-file-as` | is the answer of the field of a name of Paste, for a file of any place of the disk | copy the file yourself |
| `project-tree.rename` | asks the person for a new name of a file or a directory of the project | ask the person to rename it in the window Project |
| `project-tree.move` | asks the person where a file or a directory of the project goes | ask the person to move it in the window Project |
| `project-tree.delete` | is Delete… of the window Project: it asks the person whether to delete | ask the person to delete it in the window Project |
| `project-tree.safe-delete` | is Safe Delete… of the window Project: it asks the person whether to delete | ask the person to delete it in the window Project |
| `terminal.new-shell-session` | starts the program it is given in a tab of the terminal | run the program yourself, or ask the person for what needs a terminal |
| `terminal.new-ssh-session` | connects to a server with the keys of the person | run the program yourself, or ask the person for what needs a terminal |
| `terminal.show-run` | takes the focus of the person to a program | run the program yourself and look through what it writes |
| `terminal.type-into-run` | writes to a program that the person works with | run the program yourself, or ask the person for what needs a terminal |
| `docker.build-image` | runs the instructions of a file on this computer | run the program yourself, or ask the person for what needs a terminal |
| `docker.compose-up` | runs the services of a file on this computer | run the program yourself, or ask the person for what needs a terminal |
| `docker.start` | starts a container | run the program yourself, or ask the person for what needs a terminal |
| `docker.stop` | stops a container | run the program yourself, or ask the person for what needs a terminal |
| `docker.restart` | starts a container again | run the program yourself, or ask the person for what needs a terminal |
| `docker.open-terminal` | opens a terminal in a container | run the program yourself, or ask the person for what needs a terminal |
| `docker.delete` | deletes from Docker | run the program yourself, or ask the person for what needs a terminal |
| `docker.delete-now` | deletes from Docker | run the program yourself, or ask the person for what needs a terminal |
| `editor.open-in-finder` | starts another application on the computer of the person | ask the person to do it in WebCyclone |
| `editor.open-in-associated-application` | starts another application on the computer of the person | ask the person to do it in WebCyclone |
| `editor.open-in-browser` | starts another application on the computer of the person | ask the person to do it in WebCyclone |
| `editor.open-on-hosting` | opens a page in the browser of the person | ask the person to do it in WebCyclone |
| `packages.install` | runs the package manager of the project in a terminal of the person, and with it the scripts of the packages | run the package manager yourself |
| `packages.install-types` | runs the package manager of the project in a terminal of the person, and with it the scripts of the packages | run the package manager yourself |
| `editor.open-in-external-editor` | starts another application on the computer of the person | ask the person to do it in WebCyclone |
| `editor.toggle-read-only` | changes whether a file may be written | ask the person to do it in WebCyclone |
| `editor.http-send` | sends a request with the values and the secrets of the person | run `curl` yourself, or ask the person to send the request |
| `editor.http-send-all` | sends a request with the values and the secrets of the person | run `curl` yourself, or ask the person to send the request |

And every command `external-tools.run-…`: it starts a program that the person wrote into the file of their external tools. Run the program yourself.

### The clipboard of the system: `control.clipboard`

| Command | What it does | What to do instead |
| --- | --- | --- |
| `project-tree.copy` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `project-tree.copy-path` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `project-tree.copy-relative-path` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.cut` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.paste` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `terminal.copy` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `terminal.paste` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `terminal.copy-output` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `terminal.copy-command` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `terminal.analyze-stack-trace` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.console-copy` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.log-copy-path` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.log-copy-revision` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.copy-selected-path` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.copy-selected-relative-path` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.copy-as-patch` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.copy-patch-of-file` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.copy-patch-of-commit` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.apply-patch-from-clipboard` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.compare-with-clipboard` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.diff-paste` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.copy-hosting-link` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.log-copy-link` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `debugger.copy-value` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `debugger.copy-name` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `endpoints.copy-path` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `docker.copy-name` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.branch-copy-name` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `git.review-copy-url` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.paste-from-history` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.http-copy-as-curl` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy-files` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy-path` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy-file-name` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy-path-from-content-root` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy-path-from-repository-root` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy-reference` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy-hosting-link` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy-path-or-reference` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |
| `editor.copy-problems` | reads or writes the clipboard of the system | change texts in the files, or with the commands of the editor that do not use the clipboard |

### A window where a person chooses, types or confirms: `dialogs.not-asked`

Nothing is chosen or confirmed for the person, and no window jumps up in front of them because of an agent.

| Command | What it does | What to do instead |
| --- | --- | --- |
| `git.open-on-hosting` | opens a page in the browser of the person | tell the person the address of the page |
| `git.open-issue-of-revision` | opens a page in the browser of the person | tell the person the address of the page |
| `git.open-revision-in-browser` | opens a page in the browser of the person | tell the person the address of the page |
| `git.log-view-in-browser` | opens a page in the browser of the person | tell the person the address of the page |
| `runs.run` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.debug` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.start` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.rerun` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.run-at-caret` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.debug-at-caret` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.cover-at-caret` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.run-row` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.debug-row` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.cover-row` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.stop` | ends a program that the person runs | ask the person to do it in WebCyclone |
| `runs.edit-configurations` | opens a field where a person types | write a file into `.webcyclone/runs` of the project |
| `runs.modify-at-caret` | opens a field where a person types | write a file into `.webcyclone/runs` of the project |
| `runs.modify-row` | opens a field where a person types | write a file into `.webcyclone/runs` of the project |
| `runs.run-anything` | opens a list where a person chooses | run the program yourself, or ask the person for what needs a terminal |
| `runs.run-script` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.run-line` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `runs.choose-and-run` | opens a list where a person chooses | run the program yourself, or ask the person for what needs a terminal |
| `runs.choose-and-debug` | opens a list where a person chooses | run the program yourself, or ask the person for what needs a terminal |
| `runs.show-running` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `runs.choose-runtime` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `runs.use-runtime` | says which program runs the files of the person | ask the person to do it in WebCyclone |
| `runs.use-manager` | says which program runs the scripts of the person | ask the person to do it in WebCyclone |
| `service-tree.start` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `service-tree.debug` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `service-tree.restart` | runs a program of the project in the window of the person | run the program yourself, or ask the person for what needs a terminal |
| `service-tree.stop` | ends a program that the person runs | ask the person to do it in WebCyclone |
| `service-tree.edit-configuration` | opens a field where a person types | write a file into `.webcyclone/runs` of the project |
| `tests.run-at-caret` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.run-file` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.run-all` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.cover-at-caret` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.rerun` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.rerun-failed` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.rerun-selected` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.debug-at-caret` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.debug-failed` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.debug-selected` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.update-snapshots` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.toggle-auto-test` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `tests.show-report` | opens the browser of the person | ask the person to do it in WebCyclone |
| `tests.show-trace` | opens the browser of the person | ask the person to do it in WebCyclone |
| `tests.stop` | stops the tests that the person runs | ask the person to do it in WebCyclone |
| `terminal.find` | opens a field where a person types | run the program yourself and look through what it writes |
| `terminal.find-next` | opens a field where a person types | run the program yourself and look through what it writes |
| `terminal.find-previous` | opens a field where a person types | run the program yourself and look through what it writes |
| `terminal.rename-tab` | opens a field where a person types | terminal.rename-tab-to with `text`, the name |
| `terminal.complete` | opens a list where a person chooses | run the program yourself, or ask the person for what needs a terminal |
| `terminal.new-predefined-session` | opens a list where a person chooses | run the program yourself, or ask the person for what needs a terminal |
| `terminal.start-ssh-session` | opens a field where a person types | run the program yourself, or ask the person for what needs a terminal |
| `ui.find-action` | opens a list where a person chooses | find the command in commands.list (its `id`, `title` and `available`) and run it with commands.execute |
| `ui.search-everywhere` | opens a field where a person types | read the files of the project yourself; editor.open-file opens one. To see what a search source of a third-party plugin gives Search Everywhere, and what each result opens, call search.results |
| `ui.go-to-file` | opens a field where a person types | editor.open-file with `path` opens a file |
| `ui.go-to-class` | opens a field where a person types | read the files of the project yourself; editor.open-file with `line` opens one at a place |
| `ui.go-to-symbol` | opens a field where a person types | read the files of the project yourself; editor.open-file with `line` opens one at a place |
| `ui.go-to-text` | opens a field where a person types | read the files of the project yourself; editor.open-file with `line` opens one at a place |
| `ui.find-in-files` | opens a field where a person types | read the files of the project yourself. To see what a search source of a third-party plugin of the kind `text` gives Find in Files, call search.results with its options |
| `navigation.recent-files` | opens a list where a person chooses | documents.list names the open documents; editor.open-file opens one |
| `navigation.recently-changed-files` | opens a list where a person chooses | documents.list names the open documents; editor.open-file opens one |
| `navigation.recent-locations` | opens a list where a person chooses | read the files yourself; editor.open-file with `line` opens one at a place |
| `navigation.switcher` | opens a list where a person chooses | documents.list names the open documents; editor.open-file opens one |
| `navigation.file-structure` | opens a list where a person chooses | read the file yourself; editor.open-file with `line` opens it at a place |
| `navigation.structure-view-options` | opens a list where a person chooses | read the file yourself: the menu sorts what a person sees in the window Structure |
| `navigation.structure-rename` | opens a field where a person types the new name | edit the files yourself |
| `navigation.structure-refactor-this` | opens the list of the refactorings, in which a person chooses one | edit the files yourself |
| `navigation.structure-toggle-bookmark` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `navigation.structure-run` | runs the tests of the project in the window of the person | run the tests yourself, with the framework that package.json names |
| `navigation.select-in` | opens a list where a person chooses | project-tree.select-path with `path` shows a file in the tree |
| `bookmarks.show` | opens a list where a person chooses | editor.open-file with `line` opens a file at a place |
| `bookmarks.toggle-with-mnemonic` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `bookmarks.move-to` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `bookmarks.edit-description` | opens a field where a person types | ask the person to do it in WebCyclone |
| `bookmarks.new-list` | opens a field where a person types | ask the person to do it in WebCyclone |
| `bookmarks.toggle` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-row` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.open-tabs` | opens a field where a person types | ask the person to do it in WebCyclone |
| `bookmarks.open-tabs-as` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-0` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-1` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-2` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-3` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-4` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-5` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-6` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-7` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-8` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.toggle-9` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.delete` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.make-default` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.move-up` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.move-down` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.sort` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.group-by-file` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.describe-as` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.add-list-as` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.rename-list-as` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `bookmarks.move-to-list` | changes the bookmarks of the person | ask the person to do it in WebCyclone |
| `debugger.toggle-breakpoint` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.toggle-temporary-breakpoint` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.toggle-breakpoint-enabled` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.add-conditional-breakpoint` | opens a field where a person types | ask the person to do it in WebCyclone |
| `debugger.add-logging-breakpoint` | opens a field where a person types | ask the person to do it in WebCyclone |
| `debugger.breakpoints` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.restore-breakpoint` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.mute-breakpoints` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.remove-all-breakpoints` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.remove-breakpoints-in-file` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.set-condition` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.set-expression` | changes the breakpoints of the person | ask the person to do it in WebCyclone |
| `debugger.set-value` | opens a field where a person types | ask the person to do it in WebCyclone |
| `debugger.set-value-to` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.evaluate-expression` | opens a field where a person types | ask the person to do it in WebCyclone |
| `debugger.quick-evaluate` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.show-console` | opens a field where a person types | ask the person to do it in WebCyclone |
| `debugger.add-to-watches` | changes the watches of the person | ask the person to do it in WebCyclone |
| `debugger.new-watch` | opens a field where a person types | ask the person to do it in WebCyclone |
| `debugger.add-inline-watch` | opens a field where a person types | ask the person to do it in WebCyclone |
| `debugger.edit-watch` | opens a field where a person types | ask the person to do it in WebCyclone |
| `debugger.set-watch` | changes the watches of the person | ask the person to do it in WebCyclone |
| `debugger.remove-watch` | changes the watches of the person | ask the person to do it in WebCyclone |
| `debugger.remove-all-watches` | changes the watches of the person | ask the person to do it in WebCyclone |
| `debugger.move-watch-up` | changes the watches of the person | ask the person to do it in WebCyclone |
| `debugger.move-watch-down` | changes the watches of the person | ask the person to do it in WebCyclone |
| `debugger.pause-watches` | changes the watches of the person | ask the person to do it in WebCyclone |
| `debugger.debug-file` | works with the program that the person debugs | run the program yourself, or ask the person for what needs a terminal |
| `debugger.attach-to-process` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `debugger.attach-to-another-port` | opens a field where a person types | ask the person to do it in WebCyclone |
| `debugger.attach-to` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.stop` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.resume` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.pause` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.step-over` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.step-into` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.step-out` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.smart-step-into` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.force-step-into` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.force-step-over` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.run-to-cursor` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `debugger.force-run-to-cursor` | works with the program that the person debugs | ask the person to do it in WebCyclone |
| `scratches.new` | opens a list where a person chooses | write a file where you need it and show it with editor.open-file |
| `scratches.make` | makes a scratch file of the person | write a file where you need it and show it with editor.open-file |
| `scratches.show` | opens a list where a person chooses | editor.open-file opens a file by its path |
| `scratches.rename` | opens a field where a person types | ask the person to do it in WebCyclone |
| `scratches.move-to-project` | opens a field where a person types | ask the person to do it in WebCyclone |
| `file-templates.new-file` | opens a list where a person chooses | write a file where you need it and show it with editor.open-file |
| `file-templates.ask-name` | opens a field where a person types | write a file where you need it and show it with editor.open-file |
| `file-templates.make` | opens a field where a person types | write a file where you need it and show it with editor.open-file |
| `file-templates.show` | opens a list where a person chooses | editor.open-file opens a file by its path |
| `file-templates.new-template` | opens a field where a person types | ask the person to do it in WebCyclone |
| `file-templates.save-file` | opens a field where a person types | ask the person to do it in WebCyclone |
| `file-templates.save-as` | makes a template of the person | ask the person to do it in WebCyclone |
| `local-history.put-label` | opens a field where a person types | local-history.put-label-as takes the name of the moment |
| `todo.filter` | opens a list where a person chooses | look for the notes with a search in the files |
| `todo.choose-scope` | opens a list where a person chooses | look for the notes with a search in the files |
| `endpoints.filter` | opens a list where a person chooses | look for the routes with a search in the files |
| `endpoints.new-request` | makes a file for the person to write requests in | write a file `.http` in the project and open it with editor.open-file |
| `endpoints.open-request` | makes a file for the person to write requests in | write a file `.http` in the project and open it with editor.open-file |
| `docker.show-log` | opens a tab of the terminal for the person | run the program yourself, or ask the person for what needs a terminal |
| `docker.inspect` | opens a tab of the terminal for the person | run the program yourself, or ask the person for what needs a terminal |
| `docker.open-in-browser` | opens the browser of the person | ask the person to do it in WebCyclone |
| `shell.explain` | opens the browser of the person | ask the person to do it in WebCyclone |
| `app.open` | opens the window of the system where a person chooses a file or a directory | ask the person to do it in WebCyclone |
| `app.open-project` | opens the window of the system where a person chooses a directory | ask the person to do it in WebCyclone |
| `app.recent-projects` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `app.new-project` | opens a field where a person types | make the files yourself, then ask the person to open the directory |
| `app.save-as-template` | opens a field where a person types | ask the person to do it in WebCyclone |
| `app.save-as-template-called` | makes a template of the project in the settings of the person | ask the person to do it in WebCyclone |
| `app.rename-project` | opens a field where a person types | ask the person to do it in WebCyclone |
| `app.rename-project-to` | changes what the person calls the project | ask the person to do it in WebCyclone |
| `app.clone-repository` | opens a field where a person types | run `git clone` yourself, then ask the person to open the directory |
| `app.quit` | ends WebCyclone, asking the person about unsaved documents and work that is not finished | ask the person to do it in WebCyclone |
| `app.close-project` | closes the project, asking the person about unsaved documents and work that is not finished | ask the person to do it in WebCyclone |
| `app.close-all-projects` | closes every project, asking the person about unsaved documents and work that is not finished | ask the person to do it in WebCyclone |
| `app.close-other-projects` | closes the other projects, asking the person about unsaved documents and work that is not finished | ask the person to do it in WebCyclone |
| `ui.status-bar-widgets` | opens a list where a person chooses | settings.set of `ui.hidden-status-widgets` |
| `ui.set-background-picture` | opens a list where a person chooses | settings.set of `ui.background-picture` |
| `own-menus.new-list` | opens a field where a person types | settings.set of `ui.quick-lists` |
| `own-menus.make-list` | opens a list where a person chooses | settings.set of `ui.quick-lists` |
| `own-menus.add-to-list` | opens a list where a person chooses | settings.set of `ui.quick-lists` |
| `own-menus.choose-action` | opens a list where a person chooses | settings.set of `ui.quick-lists` |
| `own-menus.put` | opens a list where a person chooses | settings.set of `ui.quick-lists` |
| `own-menus.add-to-toolbar` | opens a list where a person chooses | settings.set of `ui.toolbar-items` |
| `own-menus.add-to-menu` | opens a list where a person chooses | settings.set of `ui.added-menu-items` |
| `own-menus.hide-item` | opens a list where a person chooses | settings.set of `ui.hidden-menu-items` |
| `own-menus.toggle-item` | opens a list where a person chooses | settings.set of `ui.hidden-menu-items` |
| `ui.quick-switch-scheme` | opens a list where a person chooses | ui.select-theme for the theme, settings.set of `ui.zoom` for the size of the window |
| `ui.open-settings` | opens the window Settings for a person | settings.list and settings.set |
| `ui.export-settings` | asks the person where the file with their settings goes | settings.list |
| `ui.import-settings` | asks the person for a file with settings, which take the place of theirs | settings.set |
| `ui.import-vscode-settings` | asks the person which settings of VS Code they want here | settings.set |
| `ui.restore-default-settings` | asks the person before their settings go back to the standard | settings.reset |
| `ui.open-settings-file` | opens the settings file of the user in the editor for a person, making it if there is none | settings.set, or edit the file yourself and call changes.commit |
| `ui.show-changed-settings` | opens the settings window for a person | settings.list says which layer a value comes from |
| `ui.keymap-sheet` | opens the browser of the person | commands.list says the keys of every command |
| `ui.open-keymap-file` | opens the keymap file of the user in the editor for a person, making it if there is none | keymap.bind and keymap.unbind, or edit the file yourself and call changes.commit |
| `editor.go-to-line` | opens a field where a person types | editor.open-file with `path` and `line` |
| `editor.find` | opens a field where a person types | read the file yourself |
| `editor.replace` | opens a field where a person types | edit the file yourself |
| `editor.open-file-path` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `editor.new-in-project` | opens a list where a person chooses | make the file or the directory yourself |
| `project-tree.new` | opens a field where a person types | make the file or the directory yourself |
| `project-tree.new-directory` | opens a field where a person types | make the file or the directory yourself |
| `project-tree.new-typescript` | opens a field where a person types | make the file or the directory yourself |
| `project-tree.new-tsx` | opens a field where a person types | make the file or the directory yourself |
| `project-tree.new-javascript` | opens a field where a person types | make the file or the directory yourself |
| `project-tree.new-html` | opens a field where a person types | make the file or the directory yourself |
| `project-tree.new-stylesheet` | opens a field where a person types | make the file or the directory yourself |
| `project-tree.new-json` | opens a field where a person types | make the file or the directory yourself |
| `editor.file-nesting` | opens the window Settings for a person | settings.set of `project-tree.file-nesting` and `project-tree.nesting-rules` |
| `editor.speed-search` | opens a field where a person types | tool-windows.content reads the rows of a tool window |
| `editor.rename` | opens a field where a person types the new name | edit the files yourself |
| `editor.refactor-this` | opens the list of the refactorings, in which a person chooses one | edit the files yourself |
| `editor.introduce-variable` | asks which expression gets a name, which a person types | edit the file yourself |
| `editor.introduce-constant` | asks which expression becomes a constant, whose name a person types | edit the file yourself |
| `editor.introduce-field` | asks which expression becomes a field, whose name a person types | edit the file yourself |
| `editor.introduce-parameter` | asks which expression becomes a parameter, whose name a person types | edit the file yourself |
| `editor.extract-method` | asks where the selected code goes, and a person types the name of the function | edit the file yourself |
| `editor.extract-type-alias` | asks which type gets a name, which a person types | edit the file yourself |
| `editor.extract-interface` | asks which members an interface has, and a person types its name | edit the file yourself |
| `editor.copy-to` | asks the person for the name and the directory of a copy | copy the file yourself |
| `project-tree.copy-to` | asks the person for the name and the directory of a copy | copy the file yourself |
| `editor.inline` | asks which of the usages get the value of the name at the caret | edit the file yourself |
| `editor.change-signature` | asks for the name, the type and the parameters of the function at the caret | edit the files yourself |
| `editor.update-usages` | asks what the calls give for the parameters that were written into a function | edit the files yourself |
| `editor.move-symbol` | asks where what the file declares at the caret goes, or the file itself | edit the files yourself |
| `editor.show-intentions` | opens a list where a person chooses | edit the file yourself; diagnostics.list says what is wrong |
| `editor.complete` | opens a list where a person chooses | edit the file yourself |
| `editor.show-usages` | opens a list where a person chooses | read the files of the project yourself |
| `git.branches` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.branch-actions` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.new-branch` | opens a field where a person types | run `git` in the directory of the repository |
| `git.checkout-revision` | opens a field where a person types | run `git` in the directory of the repository |
| `git.force-checkout` | asks the person to confirm that the changes of files are thrown away | run `git` in the directory of the repository |
| `git.show-files-in-the-way` | opens a list where a person chooses | `git status` in the directory of the repository names the files |
| `git.compare-with-revision` | opens a list where a person chooses | git.compare-file-against with `path` and `revision`, any name git knows |
| `git.compare-with-branch` | opens a list where a person chooses | git.compare-file-against with `path` and `revision`, any name git knows |
| `git.get-from-branch` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.branch-files-diff` | opens a list where a person chooses | git.versions-diff with `old`, `new` and `path` |
| `git.merge-with-options` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.rebase-with-options` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.pull-with-options` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.reset-to-remote-branch` | asks the person to confirm that local commits are dropped | ask the person to do it in WebCyclone |
| `git.branch-reset-to-tracked` | asks the person to confirm that local commits are dropped | ask the person to do it in WebCyclone |
| `git.new-branch-only` | opens a field where a person types | run `git` in the directory of the repository |
| `git.clean-up-branches` | opens a list where a person chooses | tell the person which branches `git branch --merged` names |
| `git.delete-merged-branches` | asks the person to confirm that the merged branches are deleted | tell the person which branches `git branch --merged` names |
| `git.branch-tracked` | opens a list where a person chooses | git.set-tracked-branch with `branch` and `upstream`, such as origin/main, or without it to track none |
| `git.delete-tracked-branch` | asks the person to confirm that a branch goes on the server | ask the person to do it in WebCyclone |
| `git.restore-branch-on-server` | sends commits to the server, where other people see them | git.push, which shows the window where the person sends the commits |
| `app.open-directory` | opens a window with another project in front of the person | ask the person to do it in WebCyclone |
| `git.open-worktree` | opens a window with another project in front of the person | ask the person to do it in WebCyclone |
| `git.open-worktree-of-branch` | opens a window with another project in front of the person | ask the person to do it in WebCyclone |
| `git.make-worktree` | opens a window with another project in front of the person | run `git worktree list` or `git worktree add` in the directory of the project |
| `git.worktrees` | opens a list where a person chooses | run `git worktree list` or `git worktree add` in the directory of the project |
| `git.worktree-actions` | opens a list where a person chooses | run `git worktree list` or `git worktree add` in the directory of the project |
| `git.new-worktree` | opens a field where a person types | run `git worktree list` or `git worktree add` in the directory of the project |
| `git.new-worktree-named` | opens a field where a person types | run `git worktree list` or `git worktree add` in the directory of the project |
| `git.branch-new-worktree` | opens a field where a person types | run `git worktree list` or `git worktree add` in the directory of the project |
| `git.delete-worktree` | asks the person to confirm that a directory goes with its files | ask the person to do it in WebCyclone |
| `git.new-tag` | opens a field where a person types | git.make-tag with `tag`, `commit` and `text`, the message or nothing |
| `git.new-tag-named` | opens a field where a person types | git.make-tag with `tag`, `commit` and `text`, the message or nothing |
| `git.new-tag-at` | opens a field where a person types | git.make-tag with `tag`, `commit` and `text`, the message or nothing |
| `git.push-tag` | sends a tag to the server, where other people see it | tell the person that the tag is ready to be pushed |
| `git.branch-push-tag` | sends a tag to the server, where other people see it | tell the person that the tag is ready to be pushed |
| `git.delete-tag-on-server` | asks the person to confirm that a tag goes on the server | ask the person to do it in WebCyclone |
| `git.delete-last-tag-on-server` | asks the person to confirm that a tag goes on the server | ask the person to do it in WebCyclone |
| `git.branch-delete-tag-on-server` | asks the person to confirm that a tag goes on the server | ask the person to do it in WebCyclone |
| `git.restore-tag-on-server` | sends a tag to the server, where other people see it | tell the person that the tag is ready to be pushed |
| `git.branch-new` | opens a field where a person types | run `git` in the directory of the repository |
| `git.branch-rename` | opens a field where a person types | git.rename-branch with `branch`, the branch, and `text`, the new name |
| `git.branch-diff` | opens a list where a person chooses | git.branch-file-diff with `branch` and `path` |
| `git.log-new-branch` | opens a field where a person types | run `git` in the directory of the repository |
| `git.log-new-tag` | opens a field where a person types | git.create-tag with `text`, the name, and `commit` |
| `git.log-push-up-to-here` | shows the person the window where a part of the branch is pushed | ask the person to do it in WebCyclone |
| `git.log-rebase-onto` | asks the person to confirm that the commits of the branch are made anew | ask the person to do it in WebCyclone |
| `git.log-reset-to-here` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.reset-head` | opens a field where a person types | run `git` in the directory of the repository |
| `git.choose-reset` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.reset-hard` | asks the person to confirm that the changes of files are thrown away | ask the person to do it in WebCyclone |
| `git.log-compare-versions` | opens a list where a person chooses | git.versions-diff with `old`, `new` and `path` |
| `git.log-compare-local` | opens a list where a person chooses | git.branch-file-diff with `branch`, the commit, and `path` |
| `git.log-file-get` | asks the person to confirm that the changes of the file are thrown away | git restore --source=<commit> --worktree -- <path> in your own terminal |
| `git.log-edit-message` | opens a field where a person types | git commit --amend or git rebase --interactive in your own terminal |
| `git.log-squash` | opens a field where a person types | git rebase --interactive in your own terminal |
| `git.log-drop` | asks the person to confirm that commits leave the branch | ask the person to do it in WebCyclone |
| `git.log-rebase-interactively` | opens a list where a person chooses | git rebase --interactive in your own terminal |
| `git.log-view-options` | opens a list where a person chooses | git log in your own terminal: the look of the window is the person's |
| `git.log-select-branches` | opens a field where a person types | git.log-branches-typed with `text`, such as main, -topic, a..b |
| `git.log-select-users` | opens a field where a person types | git.log-authors-typed with `text`, the names with commas between them |
| `git.log-select-paths` | opens a field where a person types | git.log-paths-typed with `text`, the paths with commas between them |
| `git.log-go-to` | opens a field where a person types | git.log-go-to-revision with `text`: a hash, a branch, a tag |
| `git.compare-selected` | opens a list where a person chooses | git.compare-files with `old` and `new` |
| `git.compare-with` | opens a field where a person types | git.compare-files with `old` and `new` |
| `git.log-choose-branch` | opens a list where a person chooses | git.log-branch with `branch`, a full name such as refs/heads/main, or empty for all |
| `git.log-choose-root` | opens a list where a person chooses | git.log-root with `root`: / and the directory of the repository in the project, or empty for all |
| `git.log-choose-user` | opens a list where a person chooses | git.log-author with `author`, the name the log shows, or empty for all |
| `git.log-choose-date` | opens a list where a person chooses | git.log-date with `date`: 24h, 7d, 30d or empty; git.log-date-range with `text`, such as 2026-12-01..2026-12-15 |
| `git.log-choose-paths` | opens a list where a person chooses | git.log-path with `path`, from the root of the repository, or empty for all |
| `git.stash` | opens a field where a person types | run `git` in the directory of the repository |
| `git.unstash` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.stash-actions` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.stash-drop` | asks the person to confirm that a stash is dropped | ask the person to do it in WebCyclone |
| `git.rollback` | asks the person to confirm that the changes of files go back to the last commit | ask the person to do it in WebCyclone |
| `git.rollback-file` | asks the person to confirm that the changes of files go back to the last commit | ask the person to do it in WebCyclone |
| `git.rollback-chosen` | rolls back the files a person checked in the window Commit | ask the person to do it in WebCyclone |
| `git.delete-selected` | asks the person to confirm that files go to the Trash | ask the person to do it in WebCyclone |
| `git.add-file` | adds new files to git, and asks the person about the ones the repository ignores | run git add in a terminal |
| `git.add-selected` | adds the files a person selected in the window Commit, and asks about the ones the repository ignores | run git add in a terminal |
| `git.message-history` | opens a list where a person chooses | git.use-message with `text`, the message |
| `git.amend-earlier` | opens a list where a person chooses | git.amend-this with `commit`, its id |
| `git.toggle-hooks` | turns off the hooks that check the commits of a person | ask the person to do it in WebCyclone |
| `git.check-imports` | changes what is looked at before the commits of a person | ask the person to do it in WebCyclone |
| `git.check-format` | changes what is looked at before the commits of a person | ask the person to do it in WebCyclone |
| `git.check-errors` | changes what is looked at before the commits of a person | ask the person to do it in WebCyclone |
| `git.check-notes` | changes what is looked at before the commits of a person | ask the person to do it in WebCyclone |
| `git.check-tests` | changes what is looked at before the commits of a person | ask the person to do it in WebCyclone |
| `git.commit-anyway` | commits what the checks of a person held back | put right what the window Commit says, and tell the person that the commit is ready |
| `git.commit-prepared` | is the answer of WebCyclone to its own question about the files of a commit | ask the person to do it in WebCyclone |
| `git.drop-shelved` | asks the person to confirm that shelved changes are dropped | ask the person to do it in WebCyclone |
| `git.shelve` | shelves the files a person checked in the window Commit, or opens a field where a person types the message | run `git` in the directory of the repository |
| `git.save-to-shelf` | copies the files a person checked in the window Commit, or opens a field where a person types the name | git.save-to-shelf-as with `text`, the name, and `tracked` and `untracked`, the paths of the repository one a line |
| `git.rename-shelved` | opens a field where a person types | git.rename-shelved-to with `text`, the name, and `stash`, its id |
| `git.branch-from-shelved` | opens a field where a person types | run `git` in the directory of the repository |
| `git.drop-unshelved` | asks the person to confirm that stashes are dropped | ask the person to do it in WebCyclone |
| `git.clear-stashes` | asks the person to confirm that stashes are dropped | ask the person to do it in WebCyclone |
| `git.stash-with-untracked` | opens a field where a person types | run `git` in the directory of the repository |
| `git.stash-keep-index` | opens a field where a person types | run `git` in the directory of the repository |
| `git.new-changelist` | opens a field where a person types | git.create-changelist with `text`, the name, and `paths`, one a line |
| `git.edit-changelist` | opens a field where a person types | git.rename-changelist with `text`, the name, and `list`, its number |
| `git.move-to-changelist` | opens a list where a person chooses | git.move-files-to-changelist with `list`, its number, and `paths`, one a line |
| `git.create-patch` | opens a field where a person types | run git diff in a terminal |
| `git.create-patch-of-file` | opens a field where a person types | run git diff in a terminal |
| `git.create-patch-of-commit` | opens a field where a person types | run git format-patch in a terminal |
| `git.create-patch-as` | writes a file where a person said | run git diff in a terminal |
| `git.apply-patch` | opens a field where a person types | run git apply in a terminal |
| `git.apply-patch-from` | opens a list where a person chooses | run git apply in a terminal |
| `git.apply-chosen-patch` | applies the files of a patch that a person checked | run git apply in a terminal |
| `git.cancel` | asks the person to confirm that an operation of git is stopped | ask the person to do it in WebCyclone |
| `git.abort` | asks the person to confirm that a merge or a rebase is aborted | ask the person to do it in WebCyclone |
| `git.skip-commit` | asks the person to confirm that a commit is left out of a rebase | ask the person to do it in WebCyclone |
| `git.resolve-conflicts` | opens a tab where a person resolves the conflicts | resolve the conflicts in the files yourself |
| `git.conflicts-merge` | opens a tab where a person merges a file | resolve the conflicts in the file yourself |
| `git.merge-of-path` | opens a tab where a person merges a file | resolve the conflicts in the file yourself |
| `git.merge-compare` | opens a list where a person chooses | compare the files yourself |
| `git.merge-edit` | opens a field where a person types | resolve the conflicts in the file yourself |
| `git.diff-ignore-differences` | opens a list where a person chooses | set the setting git.diff-ignore |
| `git.diff-options` | opens a list where a person chooses | set the settings git.diff-highlighting, git.diff-context-lines and the others of git.diff-* |
| `git.push-now` | sends commits to the server, where other people see them | git.push, which shows the window where the person sends the commits |
| `git.push-commits` | sends commits to the server, where other people see them | git.push, which shows the window where the person sends the commits |
| `git.commit-and-push` | sends commits to the server, where other people see them | git.push, which shows the window where the person sends the commits |
| `git.push-force` | sends commits to the server, where other people see them | git.push, which shows the window where the person sends the commits |
| `git.push-rejected-rebase` | sends commits to the server, where other people see them | git.push, which shows the window where the person sends the commits |
| `git.push-rejected-merge` | sends commits to the server, where other people see them | git.push, which shows the window where the person sends the commits |
| `git.push-rejected-force` | sends commits to the server, where other people see them | git.push, which shows the window where the person sends the commits |
| `git.push-choose-target` | opens a list where a person chooses | git.push, which shows the window where the person sends the commits |
| `git.manage-remotes` | opens a list where a person chooses | run `git remote -v` in the directory of the project |
| `git.remote-actions` | opens a list where a person chooses | run `git remote -v` in the directory of the project |
| `git.remote-add` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.remote-add-name` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.remote-add-address` | changes where the commits of the person go | ask the person to do it in WebCyclone |
| `git.remote-edit` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.remote-set-address` | changes where the commits of the person go | ask the person to do it in WebCyclone |
| `git.remote-rename` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.remote-remove` | asks the person to confirm that a remote is removed | ask the person to do it in WebCyclone |
| `git.configure-gpg-key` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `git.gpg-key-chosen` | changes who the commits of the person are signed by | ask the person to do it in WebCyclone |
| `git.files-made` | says what the person did in the window | run `git add` or `git rm --cached` in the directory of the project |
| `git.files-deleted` | says what the person did in the window | run `git add` or `git rm --cached` in the directory of the project |
| `git.add-new-files` | answers a question that WebCyclone asked the person | run `git add` or `git rm --cached` in the directory of the project |
| `git.remove-deleted-files` | answers a question that WebCyclone asked the person | run `git add` or `git rm --cached` in the directory of the project |
| `git.update-by` | answers a question that WebCyclone asked the person | run `git` in the directory of the repository |
| `git.choose-repository` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `git.work-with-repository` | changes which repository the person works with | run `git` in the directory of the repository |
| `git.reviews-choose-state` | opens a list where a person chooses | git.reviews-filter with `by`, which is state, author, assignee, reviewer or label, and `value` |
| `git.reviews-choose-author` | opens a list where a person chooses | git.reviews-filter with `by`, which is state, author, assignee, reviewer or label, and `value` |
| `git.reviews-choose-assignee` | opens a list where a person chooses | git.reviews-filter with `by`, which is state, author, assignee, reviewer or label, and `value` |
| `git.reviews-choose-reviewer` | opens a list where a person chooses | git.reviews-filter with `by`, which is state, author, assignee, reviewer or label, and `value` |
| `git.reviews-choose-label` | opens a list where a person chooses | git.reviews-filter with `by`, which is state, author, assignee, reviewer or label, and `value` |
| `git.review-browse` | opens a page in the browser of the person | tell the person the address of the page |
| `git.review-approve` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-take-approval-back` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-merge` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-rebase` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-close` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-reopen` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-post` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-toggle-reviewer` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-myself` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-ask-again` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-request` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `git.review-choose-commit` | opens a list where a person chooses | git.review-show-commit with `commit`, the id of the commit |
| `git.review-open-pipeline` | opens a page in the browser of the person | ask the person to do it in WebCyclone |
| `git.review-open-issue` | opens a page in the browser of the person | ask the person to do it in WebCyclone |
| `git.jira-log-in` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.jira-log-out` | changes the accounts of the person on the servers with merge requests | ask the person to do it in WebCyclone |
| `git.sonar-log-in` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.sonar-log-out` | changes the accounts of the person on the servers with merge requests | ask the person to do it in WebCyclone |
| `git.sonar-choose-project` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `git.sonar-search-projects` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.sonar-search-projects-by` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `git.sonar-take-project` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `git.sonar-browse` | opens a page in the browser of the person | tell the person the address of the page |
| `git.sonar-rule` | opens a page in the browser of the person | tell the person the address of the page |
| `git.open-task` | opens a list where a person chooses | git.task-prepare with `issue`, the number of the issue |
| `git.search-tasks` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.search-tasks-by` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `git.open-task-now` | may change the state of an issue on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.task-choose-from` | opens a list where a person chooses | git.task-set with `what`, which is from or step, and `value` |
| `git.task-choose-step` | opens a list where a person chooses | git.task-set with `what`, which is from or step, and `value` |
| `git.switch-task` | opens a list where a person chooses | run `git` in the directory of the repository |
| `git.change-task-state` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `git.task-take-step` | may change the state of an issue on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.browse-task` | opens a page in the browser of the person | ask the person to do it in WebCyclone |
| `git.review-toggle-viewed` | says what the person has read | ask the person to do it in WebCyclone |
| `git.review-create-now` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-new-source` | opens a list where a person chooses | git.review-new-set with `what`, which is source, target, assignees, reviewers, labels or template, and `value` |
| `git.review-new-target` | opens a list where a person chooses | git.review-new-set with `what`, which is source, target, assignees, reviewers, labels or template, and `value` |
| `git.review-new-assignees` | opens a list where a person chooses | git.review-new-set with `what`, which is source, target, assignees, reviewers, labels or template, and `value` |
| `git.review-new-reviewers` | opens a list where a person chooses | git.review-new-set with `what`, which is source, target, assignees, reviewers, labels or template, and `value` |
| `git.review-new-labels` | opens a list where a person chooses | git.review-new-set with `what`, which is source, target, assignees, reviewers, labels or template, and `value` |
| `git.review-new-template` | opens a list where a person chooses | git.review-new-set with `what`, which is source, target, assignees, reviewers, labels or template, and `value` |
| `git.review-comment` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.review-comment-line` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.review-comment-here` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.review-send-drafts` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-ask-for-changes` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.review-attach` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.review-attach-file` | changes a merge request on the server, where other people see it | ask the person to do it in WebCyclone |
| `git.review-accounts` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `git.review-use-account` | changes the accounts of the person on the servers with merge requests | ask the person to do it in WebCyclone |
| `git.review-log-in` | opens a field where a person types | ask the person to do it in WebCyclone |
| `git.review-log-out` | changes the accounts of the person on the servers with merge requests | ask the person to do it in WebCyclone |
| `git.review-make-token` | opens a page in the browser of the person | ask the person to do it in WebCyclone |
| `editor.type-matching-completion` | opens a list where a person chooses | edit the file yourself |
| `editor.insert-live-template` | opens a list where a person chooses | edit the file yourself |
| `editor.surround-with-live-template` | opens a list where a person chooses | edit the file yourself |
| `editor.save-as-live-template` | opens a field where a person types the abbreviation, and writes into the templates of the user | ask the person to do it in WebCyclone |
| `editor.edit-live-templates` | opens the file of the templates of the user in the editor for a person, making it if there is none | ask the person to do it in WebCyclone |
| `editor.edit-external-tools` | opens the file of the external tools of the user in the editor for a person, making it if there is none | ask the person to do it in WebCyclone |
| `editor.edit-file-types` | opens the file of the types of files of the user in the editor for a person, making it if there is none | ask the person to do it in WebCyclone |
| `editor.edit-scopes` | opens the file of the scopes of the user in the editor for a person, making it if there is none | ask the person to do it in WebCyclone |
| `editor.edit-scopes-of-the-project` | opens the file of the scopes of the project in the editor for a person, making it if there is none | write the file `.webcyclone/scopes.toml` of the project yourself |
| `editor.find-history` | opens a list where a person chooses | read the file yourself |
| `editor.replace-match` | replaces what a person typed in the panel of the search | edit the file yourself |
| `editor.replace-all` | replaces what a person typed in the panel of the search | edit the file yourself |
| `editor.replace-in-files` | opens a field where a person types | edit the files yourself |
| `editor.find-replace-all` | replaces what a person typed in the panel of the search | edit the files yourself |
| `editor.find-replace-selected` | replaces what a person typed in the panel of the search | edit the files yourself |
| `editor.find-show-tabs` | opens a list where a person chooses | search yourself |
| `editor.recent-find-usages` | opens a list where a person chooses | search yourself |
| `editor.find-usages-settings` | opens a list where a person chooses | search yourself |
| `editor.surround-with` | opens a list where a person chooses | write the code around it into the file |
| `editor.unwrap` | opens a list where a person chooses | take the code around it away in the file |
| `editor.configure-gutter-icons` | opens the window Settings for a person | settings.list and settings.set |
| `editor.configure-sticky-lines` | opens the window Settings for a person | settings.list and settings.set |
| `editor.configure-breadcrumbs` | opens the window Settings for a person | settings.list and settings.set |
| `editor.configure-soft-wrap` | opens the window Settings for a person | settings.list and settings.set |
| `editor.hierarchy-view-options` | opens a list where a person chooses | settings.set for the order and the scope of the window Hierarchy |
| `editor.configure-inlay-hints` | opens the window Settings for a person | settings.list and settings.set |
| `editor.choose-encoding` | opens a list where a person chooses | edit the file yourself |
| `editor.check-regexp` | opens a field where a person types | try the regular expression yourself |
| `editor.explain-regexp` | opens a field where a person types | try the regular expression yourself |
| `editor.inject-language` | opens a list where a person chooses | write the comment `/* language=SQL */` before the string yourself |
| `editor.edit-fragment` | opens a field where a person types | edit the file yourself |
| `editor.choose-indentation` | opens a list where a person chooses | edit the file yourself |
| `editor.override-file-type` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `editor.choose-json-schema` | opens a list where a person chooses | settings.set with `data-files.schemas` |
| `editor.highlighting-level` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `editor.choose-typescript-server` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `editor.associate-with-file-type` | opens a list where a person chooses | settings.set with `editor.file-types` |
| `editor.http-cancel` | ends the requests of the person | ask the person to do it in WebCyclone |
| `editor.http-environment` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `editor.http-open-body` | opens what a server answered the person | ask the person to do it in WebCyclone |
| `editor.http-import-postman` | makes files for the person out of the ones of Postman | ask the person to do it in WebCyclone |
| `editor.http-new-file` | makes a file for the person to write requests in | write a file `.http` in the project and open it with editor.open-file |
| `editor.show-hidden-tabs` | opens a list where a person chooses a tab | editor.open-file with the `path` of the file |
| `editor.show-problem-fixes` | opens a list where a person chooses a fix | edit the file yourself |
| `editor.inspect-code` | opens a menu where a person chooses what is inspected | call code.check with the files: the person is asked first |
| `editor.inspect-project` | runs the linters of the project in the window of the person | call code.check with the files: the person is asked first |
| `editor.inspect-uncommitted` | runs the linters of the project in the window of the person | call code.check with the files: the person is asked first |
| `editor.inspect-directory` | runs the linters of the project in the window of the person | call code.check with the files: the person is asked first |
| `editor.inspect-file` | runs the linters of the project in the window of the person | call code.check with the files: the person is asked first |
| `editor.inspect-scope` | runs the linters of the project in the window of the person | call code.check with the files: the person is asked first |
| `editor.inspect-again` | runs the linters of the project in the window of the person | call code.check with the files: the person is asked first |
| `lsp.inspect-code` | runs the linters of the project in the window of the person | call code.check with the files: the person is asked first |
| `editor.problems-view-options` | opens a menu where a person chooses what the window Problems shows | settings.set changes the settings editor.problems-errors, editor.problems-warnings, editor.problems-notes, editor.problems-by-severity, editor.problems-order and editor.problems-autoscroll |
| `lsp.services` | opens a list where a person chooses what to do with the language services | lsp.restart and lsp.restart-checks; code.check looks at the files after the person agrees |
| `lsp.answering` | says who answers about TypeScript, which a person chooses | ask the person to do it in WebCyclone |
| `editor.generate` | opens a list where a person chooses | edit the file yourself |
| `project-tree.reformat-code` | opens a list where a person chooses | call code.format with the files: the person is asked first |
| `project-tree.optimize-imports` | opens a list where a person chooses | edit the files yourself |
| `project-tree.reformat-with-prettier` | opens a list where a person chooses | call code.format with the files: the person is asked first |
| `editor.reformat-files-with-prettier` | opens a list where a person chooses | call code.format with the files: the person is asked first |
| `editor.reformat-files` | opens a list where a person chooses | call code.format with the files: the person is asked first |
| `editor.code-cleanup` | opens a window where a person chooses which files are cleaned up | call code.format with the files: the person is asked first |
| `editor.silent-code-cleanup` | changes many files as the person chose the last time | call code.format with the files: the person is asked first |
| `editor.prepare-files` | puts the files of a commit in order when the window Commit asks for it | call code.format with the files: the person is asked first |
| `editor.optimize-imports-in-files` | opens a list where a person chooses | edit the files yourself |
| `editor.implement-members` | opens a list where a person chooses | edit the file yourself |
| `editor.override-methods` | opens a list where a person chooses | edit the file yourself |
| `editor.reformat-file` | opens a window where a person chooses what is formatted | call code.format with the files: the person is asked first |
| `ui.go-to-agent-question` | takes the keyboard from what the person types | ask the person to do it in WebCyclone |
| `ui.close-first-notification` | closes a card a person may not have read | ask the person to do it in WebCyclone |
| `ui.close-all-notifications` | closes the cards a person may not have read | ask the person to do it in WebCyclone |
| `ui.layouts` | opens a list where a person chooses | ask the person to do it in WebCyclone |
| `ui.save-layout` | changes the layouts of the tool windows the person made | ask the person to do it in WebCyclone |
| `ui.save-layout-as` | changes the layouts of the tool windows the person made | ask the person to do it in WebCyclone |
| `ui.rename-layout` | changes the layouts of the tool windows the person made | ask the person to do it in WebCyclone |
| `ui.delete-layout` | changes the layouts of the tool windows the person made | ask the person to do it in WebCyclone |
| `editor.undo` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.redo` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.revert-change` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.undo-replace-in-files` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.convert-export` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.convert-import` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.introduce-destructuring` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.convert-parameters` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.expand-word` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.expand-word-back` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.comment-line` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.comment-block` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.duplicate-line` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.delete-line` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.move-line-up` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.move-line-down` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.join-lines` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.start-new-line` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.start-new-line-before` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.split-line` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.toggle-case` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.sort-lines` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.reverse-lines` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.fix-doc-comment` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.complete-statement` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.move-statement-up` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.move-statement-down` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.move-element-left` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.move-element-right` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.add-byte-order-mark` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.remove-byte-order-mark` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.convert-indents-to-spaces` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.convert-indents-to-tabs` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.auto-indent-lines` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.apply-first-fix` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.remove-unused-imports` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.sort-imports` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.undo-code-cleanup` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.line-separator-crlf` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.line-separator-lf` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.line-separator-cr` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.uninject-language` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-bold` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-italic` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-strikethrough` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-code` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-link` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-image` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-bullets` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-numbers` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-tasks` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-table` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-contents` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-paragraph` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-heading-1` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-heading-2` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-heading-3` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-heading-4` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-heading-5` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-heading-6` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-row-above` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-row-below` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-row-up` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-row-down` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-row-delete` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-column-before` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-column-after` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-column-left` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-column-right` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-column-delete` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-align-none` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-align-left` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-align-center` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.markdown-align-right` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.reformat` | changes the text in front of the person without asking them | call code.format with the files: the person is asked first |
| `editor.optimize-imports` | changes the text in front of the person without asking them | edit the file yourself |
| `editor.reformat-with-prettier` | changes the text in front of the person without asking them | call code.format with the files: the person is asked first |
| `editor.keep-changes` | answers a question that WebCyclone asked the person | ask the person to do it in WebCyclone |
| `editor.reload-from-disk` | answers a question that WebCyclone asked the person | ask the person to do it in WebCyclone |
| `editor.create-file` | makes files in the project without asking the person | make the file or the directory yourself |
| `editor.create-directory` | makes files in the project without asking the person | make the file or the directory yourself |
| `editor.copy-file` | makes files in the project without asking the person | make the file or the directory yourself |
| `project-tree.create` | makes files in the project without asking the person | make the file or the directory yourself |
| `project-tree.new-package-json` | makes files in the project without asking the person | make the file or the directory yourself |
| `project-tree.new-editorconfig` | makes files in the project without asking the person | make the file or the directory yourself |
| `editor.take-code-style` | writes the settings of the project, which everybody who works on it has | ask the person to do it in WebCyclone |
| `editor.mark-directory-as-excluded` | writes the settings of the project, which everybody who works on it has | ask the person to do it in WebCyclone |
| `editor.mark-directory-as-tests` | writes the settings of the project, which everybody who works on it has | ask the person to do it in WebCyclone |
| `editor.mark-directory-as-resources` | writes the settings of the project, which everybody who works on it has | ask the person to do it in WebCyclone |
| `editor.spelling-save-to-project` | writes the settings of the project, which everybody who works on it has | ask the person to do it in WebCyclone |
| `lsp.eslint-code-style` | writes the settings of the project, which everybody who works on it has | ask the person to do it in WebCyclone |
| `terminal.rerun` | runs a program of the project in the window of the person | call the method runs.start with the `name` of a configuration: the person is asked first |
| `terminal.stop-program` | ends a program that the person runs | ask the person to do it in WebCyclone |
| `lsp.check-project` | runs the compiler over the whole project | call code.check with the files: the person is asked first |
| `lsp.download` | downloads a program from the network | ask the person to do it in WebCyclone |
| `git.pull` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.create-branch` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.checkout` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.merge` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.rebase` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.checkout-revision-named` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.smart-checkout` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.join-branch` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.checkout-rebased` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.take-file-from` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.checkout-anyway` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.revert-difference` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.unshelve` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.unshelve-and-drop` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.unshelve-with-index` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.shelve-with-message` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.stash-create` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.stash-apply` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.stash-pop` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.stash-silently` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.branch-from-stash` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.continue` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.conflicts-accept-yours` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.conflicts-accept-theirs` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.branch-checkout` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.branch-checkout-rebase` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.branch-checkout-update` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.branch-rebase` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.branch-merge` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.branch-update` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.branch-pull-rebase` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.branch-pull-merge` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.log-checkout-revision` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.log-files-cherry-pick` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.log-files-revert` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.log-cherry-pick` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.log-revert` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.history-undo` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.reset-to` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.rewrite-start` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.review-checkout` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.review-resolve-conflicts` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.create-repository` | changes the files or the branch of the person without asking them | run `git` in the directory of the repository |
| `git.ignore-file` | changes the files or the branch of the person without asking them | edit the file yourself |
| `git.ignore-selected` | changes the files or the branch of the person without asking them | edit the file yourself |
| `git.exclude-file` | changes the files or the branch of the person without asking them | edit the file yourself |
| `git.exclude-selected` | changes the files or the branch of the person without asking them | edit the file yourself |
| `git.merge-take-changes` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-take-changes-of-yours` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-take-changes-of-theirs` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-resolve-simple` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-use-yours` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-use-theirs` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-undo` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-redo` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-apply` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-cancel` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-accept-yours` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.merge-accept-theirs` | changes the merge of a file that the person works on | resolve the conflict in the file yourself |
| `git.commit` | commits what the person prepared and runs the hooks of the repository | run `git` in the directory of the repository |
| `git.log-undo-commit` | takes back the last commit of the person | ask the person to do it in WebCyclone |
| `git.delete-branch` | deletes a branch without asking the person | ask the person to do it in WebCyclone |
| `git.delete-branch-of-worktree` | deletes a branch without asking the person | ask the person to do it in WebCyclone |
| `git.delete-following-branches` | deletes a branch without asking the person | ask the person to do it in WebCyclone |
| `git.branch-delete` | deletes a branch without asking the person | ask the person to do it in WebCyclone |

And every command `quick-lists.open-…`, which opens a quick list of the person: run the command itself: the setting `ui.quick-lists` has the lists.

### While a document is not saved: `dialogs.not-asked`

`editor.close-tab`, `editor.close-other-tabs`, `editor.close-all-tabs`, `editor.close-all-but-pinned-tabs`, `editor.close-tabs-to-the-left`, `editor.close-tabs-to-the-right`, `editor.close-read-only-tabs` and `editor.close-unmodified-tabs` ask the person what to do with a document that is not saved: refused while a document of the project has changes that are not on the disk, run without a window otherwise. Save first with `editor.save-all`.

### The answers of questions: `commands.confirmation-only`

A command that answers a question of a plugin (its confirmation) runs only from the button the person presses. The command that asks the question does not ask it when an agent runs it (`dialogs.not-asked`): ask the person to run it and to answer.

## Settings only a person changes

`settings.set` and `settings.reset` refuse them with `control.person-only`. Every other setting of `settings.list` an agent changes, and each change rolls back.

| Setting | What it does |
| --- | --- |
| `app.control-api` | turns the control API on and off: what agents may do at all is the person's to say |
| `data-files.schemas-from-the-network` | lets the schemas that a file names come from the network |
| `editor.files-of-plugins` | gives a plugin the files that the program has a language for |
| `editor.typescript-answers` | says whose language server answers for TypeScript: the one of the project or the one of a plugin |
| `terminal.programs-write-the-clipboard` | lets the programs in the terminal write the clipboard of the system |
| `ui.quiet-notifications` | says which notifications are not shown: an agent must not silence what a person is told |

And every setting whose description says it names a program that WebCyclone or a plugin starts — its path, its arguments or its environment —, such as `git.path`, `terminal.shell-path`, `terminal.shell-arguments` and `lsp.node`: WebCyclone would start what an agent named, and the Undo of the person would run it. `settings.list` says `closed` of each. A `changes.commit` of `settings.toml` that changes one of them, and a `changes.rollback` that would, are refused the same way; edit the file back.

## Keys for a closed command

`keymap.bind` gives keys to a command closed to an agent only when the person could not press them meaning something else: Cmd or Ctrl in every keystroke, keys no other binding and no shortcut of the system uses — also keys of the default keymap or of a plugin that `keymap.unbind` or the person took away: the person knows them for that. Other keys are `keymap.invalid-keys`: the person would run the closed command without wanting to. A command only a person runs never takes keys a binding of the default keymap or of a plugin has: a plugin that binds the keys later keeps them, and `commands.list` gives the command none.

## A plugin in a call an agent started

A call of an agent is every call of a plugin that a method of the control API makes run: the command `commands.execute` runs — and what that command runs in turn —, the events of the documents a command of the editor changes, the top level of its code when `plugins.reload`, `plugins.freeze`, `plugins.unfreeze`, `recording.start`, `plugins.test`, `changes.commit`, `changes.rollback` or `plugins.port-activate` loads it again — its version in Rust too —, its handler of settings after `settings.set` and `settings.reset`, the handlers of its windows and of its search source that `tool-windows.content`, `tool-windows.event` and `search.results` ask. Whatever the person allowed the plugin, in that call:

| The plugin calls | It gets |
| --- | --- |
| `clipboard.readText`, `clipboard.writeText` | `control.clipboard` |
| `secrets.get`, `secrets.set`, `secrets.delete` | `control.person-only` |
| `dialogs.askText`, `dialogs.confirm`, `pickLists.show` | `dialogs.not-asked`: no window opens |
| `system.openUrl`, `commands.execute("editor.open-file", …)` | `dialogs.not-asked`: the focus and the editor stay where they are |
| `commands.execute` of a command closed to an agent | the code of the command in the tables above |
| `toolWindows.show` or `toolWindows.toggle` with the focus | the window shows, the focus stays where it was |

The message of such a refusal says that an agent of the control API started the call. What a plugin with the permission `secrets` or `clipboard = ["read"]` drew for the person is not read from the screen either: `window.elements` and `window.picture` say it is `withheld`, and `tool-windows.content` asks the plugin as your call. Everything else — documents, files and programs by the plugin's permissions, the status bar, notifications, its storage — works as when the person runs the command. To test the part of a plugin that asks the person, ask the person to run its command.
