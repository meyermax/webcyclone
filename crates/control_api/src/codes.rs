//! Every error code an agent may meet, with what happened and what to do: the data of the page `docs/agent/errors.md`
//! (AG-6, AG-7; docs/decisions/0100). Three tables, no code in two of them:
//!
//! - [`crate::errors::ABOUT`]: the codes of the control API, with where they come from;
//! - [`CORE`]: every other code of `ErrorCode` of the core — a test fails while one is not here, naming it;
//! - [`OTHER`]: the codes the core does not list — the converter of TypeScript, the engine and the host of plugins,
//!   the application, the built-in plugins, the editor. A test of the application compares this table with the codes
//!   of the converter and with the codes written in the sources of those crates (`crates/app/tests/policy`).
//!
//! The texts are for an agent that has never seen the sources: what it sees and does — keys of `plugin.toml`, the
//! services as the plugin calls them, the methods of the control API, the person —, never a type, a file of the
//! repository or a decision. A plugin may throw codes of its own; they are not here.

use webcyclone_core::ErrorCode;

use crate::errors::ABOUT;

/// A code of the core with what it means for an agent.
#[derive(Clone, Copy, Debug)]
pub struct CoreCode {
    pub code: ErrorCode,
    /// What happened.
    pub meaning: &'static str,
    /// What to do.
    pub fix: &'static str,
}

/// A code the core does not list.
#[derive(Clone, Copy, Debug)]
pub struct OtherCode {
    pub code: &'static str,
    /// Who gives it.
    pub from: From,
    pub meaning: &'static str,
    pub fix: &'static str,
}

/// Who gives a code of [`OTHER`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// The converter of TypeScript, when a draft is loaded.
    Converter,
    /// The engine that runs the code of a plugin, and the host of plugins around it.
    Engine,
    /// The modules of grammars of languages.
    Grammar,
    /// The application: projects, the session of the last run.
    Application,
    /// A built-in plugin or the editor, when a command of theirs fails.
    BuiltIn,
}

/// A code with its texts, whatever table it comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Explained {
    pub code: &'static str,
    /// Where it comes from, when the data says.
    pub place: Option<&'static str>,
    pub meaning: &'static str,
    pub fix: &'static str,
}

const REPORT: &str = "report it: it is a mistake of WebCyclone";

/// The codes the core does not list (see the module).
pub const OTHER: &[OtherCode] = &[
    // The converter of TypeScript (the ones the core lists too are in CORE).
    OtherCode {
        code: "plugin.not-text",
        from: From::Converter,
        meaning: "a file of the plugin is not UTF-8 text, or it holds the character NUL",
        fix: "save the file as UTF-8 text without NUL at the place the error names",
    },
    OtherCode {
        code: "plugin.too-big",
        from: From::Converter,
        meaning: "a file of the plugin, the plugin or the number of its files is past a limit, or converting a file needs more memory than the plugin has",
        fix: "make the file or the plugin smaller: split a large file into modules, remove generated or bundled code",
    },
    OtherCode {
        code: "plugin.too-deep",
        from: From::Converter,
        meaning: "the source is nested deeper than the converter of TypeScript can follow",
        fix: "flatten the expression or the code at the place: fewer nested calls, brackets or literals",
    },
    OtherCode {
        code: "plugin.too-slow",
        from: From::Converter,
        meaning: "converting the plugin took longer than its limit; or the events of a running plugin ended at their time limit five times in a row, so it lags behind the edits",
        fix: "make the code smaller, or make the event handlers do less: collect the work of events and do it in one command of the plugin",
    },
    OtherCode {
        code: "plugin.unreadable-file",
        from: From::Converter,
        meaning: "a file or a folder of the plugin could not be read",
        fix: "check that the file at the place exists and is readable by the user, then call plugins.reload",
    },
    OtherCode {
        code: "plugin.converter-failed",
        from: From::Converter,
        meaning: "the converter of TypeScript itself failed or did not start: a defect of WebCyclone, not of the plugin",
        fix: "call plugins.reload once; if it fails again, report it: it is a mistake of WebCyclone",
    },
    // The engine and the host.
    OtherCode {
        code: "plugin.engine",
        from: From::Engine,
        meaning: "the engine that runs plugins failed to start or to make a value: a defect of WebCyclone or of its installation",
        fix: "call plugins.reload once; if it fails again, ask the person to reinstall WebCyclone and report it",
    },
    OtherCode {
        code: "plugin.unhandled-rejection",
        from: From::Engine,
        meaning: "a promise of the plugin was rejected and nothing awaited or caught it; the log of the plugin has `Uncaught (in promise)` with the stack",
        fix: "`await` the promise or add `.catch(…)` at the place; read the stack with plugins.log",
    },
    OtherCode {
        code: "plugin.out-of-memory",
        from: From::Engine,
        meaning: "the plugin used all of its memory; its instance is gone and the next call starts a new one",
        fix: "keep less in memory at the place the error names: smaller lists, no growing caches, read files in parts",
    },
    OtherCode {
        code: "plugin.wrong-value",
        from: From::Engine,
        meaning: "a handler of the plugin returned a value that is not of the type its declaration says",
        fix: "return what `webcyclone.d.ts` declares for the handler at the place; check the field names and types",
    },
    OtherCode {
        code: "plugin.no-default-export",
        from: From::Engine,
        meaning: "the entry file of the plugin exports no object by default, so it has no handlers",
        fix: "end `src/main.ts` with `export default { … } satisfies Plugin;` holding the handlers its contributions need",
    },
    OtherCode {
        code: "plugin.broken-bytecode",
        from: From::Engine,
        meaning: "the compiled code of a frozen plugin kept by WebCyclone could not be read; it is made again from the snapshot",
        fix: "call the plugin again; if it keeps failing, unfreeze it with plugins.unfreeze and freeze it again with plugins.freeze",
    },
    OtherCode {
        code: "plugin.trap",
        from: From::Engine,
        meaning: "the instance of the plugin stopped in the middle of a call; the next call starts a new instance",
        fix: "in a version in Rust it is usually a panic of its own code — an `unwrap`, an `expect`, an index or a slice out of bounds, a `RefCell` borrowed twice —: `source` is the place in `rust/src/`; return an `Err` there, as the TypeScript threw. Otherwise read plugins.log for the last lines before it; if the plugin did nothing unusual, report it: it is a mistake of WebCyclone",
    },
    OtherCode {
        code: "plugin.stack-overflow",
        from: From::Engine,
        meaning: "the code of the plugin called itself too deeply: its stack ran out and its instance is gone",
        fix: "find the recursion at the place the error names and make it a loop or give it an end",
    },
    OtherCode {
        code: "plugin.reads-no-files",
        from: From::Engine,
        meaning: "a document listener, a listener of file changes or a language provider belongs to a plugin that asks to read no files, so it hears of none",
        fix: "add `files = { read = [\"project\"] }` under `[permissions]` in plugin.toml; the person must then allow it",
    },
    // Grammars of languages.
    OtherCode {
        code: "grammar.unreadable",
        from: From::Grammar,
        meaning: "the module of a grammar or a file of its queries could not be read",
        fix: "check that the files the `grammar` of the language names exist in the folder of the plugin",
    },
    OtherCode {
        code: "grammar.too-big",
        from: From::Grammar,
        meaning: "the files of a grammar, its memory or the text it was given are past a limit",
        fix: "use a smaller module of the grammar or smaller queries",
    },
    OtherCode {
        code: "grammar.invalid-module",
        from: From::Grammar,
        meaning: "the module of a grammar is not a valid module of WebAssembly with a grammar",
        fix: "build the module of the grammar again with the tool of the SDK for grammars",
    },
    OtherCode {
        code: "grammar.imports",
        from: From::Grammar,
        meaning: "the module of a grammar imports more than the system interface it may use",
        fix: "build the module of the grammar again with the tool of the SDK for grammars, without other imports",
    },
    OtherCode {
        code: "grammar.invalid-query",
        from: From::Grammar,
        meaning: "a query file of a grammar is not UTF-8 or does not parse",
        fix: "correct the query at the place the error names",
    },
    OtherCode {
        code: "grammar.too-slow",
        from: From::Grammar,
        meaning: "the grammar did not answer within its time limit",
        fix: "simplify the grammar or its queries",
    },
    OtherCode {
        code: "grammar.too-deep",
        from: From::Grammar,
        meaning: "the grammar ran out of stack on the text",
        fix: "simplify the grammar: fewer nested rules",
    },
    OtherCode {
        code: "grammar.failed",
        from: From::Grammar,
        meaning: "the grammar stopped or refused before it answered",
        fix: "build the module of the grammar again; if it keeps failing, report it",
    },
    // The application.
    OtherCode {
        code: "app.recent-unwritable",
        from: From::Application,
        meaning: "the list of recent projects could not be written",
        fix: "ask the person to check the free space and the permissions of the data directory of WebCyclone",
    },
    OtherCode {
        code: "app.project-renamed",
        from: From::Application,
        meaning: "the directory being opened is an open project that was renamed or moved while it was open",
        fix: "use the root app.info lists now",
    },
    OtherCode {
        code: "app.project-gone",
        from: From::Application,
        meaning: "a project that was open at the last quit is no longer on the disk, so it was not opened again",
        fix: "nothing to do; ask the person to open the project from its new place",
    },
    OtherCode {
        code: "app.session-unreadable",
        from: From::Application,
        meaning: "the list of the projects open at the last quit could not be read, so they were not opened again",
        fix: "ask the person to open the projects again",
    },
    OtherCode {
        code: "app.session-newer",
        from: From::Application,
        meaning: "a newer WebCyclone wrote the list of the projects open at the last quit, so this one did not read it",
        fix: "ask the person to open the projects again or to use the newer WebCyclone",
    },
    OtherCode {
        code: "app.session-unwritable",
        from: From::Application,
        meaning: "the projects that are open could not be remembered for the next start",
        fix: "ask the person to check the free space and the permissions of the data directory of WebCyclone",
    },
    OtherCode {
        code: "app.session-kept",
        from: From::Application,
        meaning: "another running WebCyclone keeps the list of open projects, so this one does not",
        fix: "nothing to do; app.info of each process lists its projects",
    },
    OtherCode {
        code: "app.session-late",
        from: From::Application,
        meaning: "the list of the projects open at the last quit was not read in time at the start",
        fix: "nothing to do; ask the person to open the projects again if they are missing",
    },
    OtherCode {
        code: "app.settings-late",
        from: From::Application,
        meaning: "the settings were not read in time at the start, so WebCyclone started with the defaults",
        fix: "read the values with settings.list; ask the person to start WebCyclone again if they are wrong",
    },
    OtherCode {
        code: "app.directory-late",
        from: From::Application,
        meaning: "a directory WebCyclone was asked to open was not looked at in time",
        fix: "ask the person to open it again",
    },
    OtherCode {
        code: "app.project-late",
        from: From::Application,
        meaning: "the directory of a project was not looked at in time, so the project waits in its window",
        fix: "call the method again in a moment",
    },
    // The built-in plugins and the editor: a command of theirs run with commands.execute fails with these.
    OtherCode {
        code: "plugins.unexpected-call",
        from: From::BuiltIn,
        meaning: "the built-in plugin Plugins was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "runs.newer",
        from: From::BuiltIn,
        meaning: "a newer version of the program wrote the runs of the project: this one neither shows nor changes them",
        fix: "open the project with the newer version",
    },
    OtherCode {
        code: "service-tree.unexpected-call",
        from: From::BuiltIn,
        meaning: "the built-in window Services was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "terminal.not-one-line",
        from: From::BuiltIn,
        meaning: "the text for the program of a tab has a line break or another control character, which would do more than write",
        fix: "take the control characters out of the text",
    },
    OtherCode {
        code: "terminal.unexpected-call",
        from: From::BuiltIn,
        meaning: "the built-in plugin Terminal was called for a command it does not have",
        fix: REPORT,
    },
    OtherCode {
        code: "themes.unexpected-call",
        from: From::BuiltIn,
        meaning: "the built-in plugin of themes was called for a command it does not have",
        fix: REPORT,
    },
    OtherCode {
        code: "project-tree.unexpected-call",
        from: From::BuiltIn,
        meaning: "the built-in project tree was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "search.unexpected-call",
        from: From::BuiltIn,
        meaning: "the built-in search was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "search.invalid-expression",
        from: From::BuiltIn,
        meaning: "the text of a search is not a valid regular expression",
        fix: "correct the regular expression, or search for the text as it is",
    },
    OtherCode {
        code: "agent.unexpected-call",
        from: From::BuiltIn,
        meaning: "the built-in plugin Agent was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "lsp.prettier-failed",
        from: From::BuiltIn,
        meaning: "Prettier did not format the file: it ended with an error or was stopped",
        fix: "read the message for the line Prettier stopped at; correct the syntax of the file and format again",
    },
    OtherCode {
        code: "lsp.not-running",
        from: From::BuiltIn,
        meaning: "the language server needed for the command is not running",
        fix: "open a file of its language and call again in a moment; diagnostics.list shows when it works",
    },
    OtherCode {
        code: "lsp.unexpected-call",
        from: From::BuiltIn,
        meaning: "the built-in plugin of language servers was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "lsp.server-error",
        from: From::BuiltIn,
        meaning: "the language server answered the request with an error",
        fix: "read the message of the server; correct the file it is about or call again",
    },
    OtherCode {
        code: "lsp.project-not-checked",
        from: From::BuiltIn,
        meaning: "TypeScript did not check the whole project for errors: it is turned off, absent, has no configuration, or its check failed",
        fix: "do what the message names, then run lsp.check-project",
    },
    OtherCode {
        code: "lsp.not-inspected",
        from: From::BuiltIn,
        meaning: "ESLint of the project did not look at the files: the project has none or is not trusted, or ESLint failed",
        fix: "do what the message names, then run lsp.inspect-code with an empty `paths` for the whole project and `again` = true",
    },
    OtherCode {
        code: "lsp.unknown-folder",
        from: From::BuiltIn,
        meaning: "the plugin that describes a language server has no folder WebCyclone knows, or it is frozen, so its program does not start",
        fix: "unfreeze the plugin or reload it with plugins.reload",
    },
    OtherCode {
        code: "lsp.unusable-answer",
        from: From::BuiltIn,
        meaning: "the language server answered a rename with edits WebCyclone cannot apply to the files of the project",
        fix: "rename by editing the files yourself",
    },
    OtherCode {
        code: "git.search-failed",
        from: From::BuiltIn,
        meaning: "the branches, the tags or the commits could not be read for the search",
        fix: "check the repository of the project with git yourself, then search again",
    },
    OtherCode {
        code: "git.unexpected-call",
        from: From::BuiltIn,
        meaning: "the built-in plugin git was called for a command it does not have",
        fix: REPORT,
    },
    OtherCode {
        code: "git.unreadable",
        from: From::BuiltIn,
        meaning: "git could not read what the command needs: the branches, the stashes, a file of the last commit or its history",
        fix: "check the repository of the project with git yourself, then run the command again",
    },
    OtherCode {
        code: "git.changed-meanwhile",
        from: From::BuiltIn,
        meaning: "the file changed after the view of changes read it, so nothing was reverted",
        fix: "look at the file again and run the command again",
    },
    OtherCode {
        code: "git.no-working-file",
        from: From::BuiltIn,
        meaning: "Jump to Source of a difference found no file of the project in the working tree for its side",
        fix: "the file was deleted or is outside of the project: open the revision with git yourself",
    },
    OtherCode {
        code: "git.no-views",
        from: From::BuiltIn,
        meaning: "this build of WebCyclone has no views of the built-in plugin git",
        fix: REPORT,
    },
    OtherCode {
        code: "git.no-repository",
        from: From::BuiltIn,
        meaning: "the project is not in a repository of git, or the repository is gone",
        fix: "run the command in a project with a repository of git",
    },
    OtherCode {
        code: "git.outside",
        from: From::BuiltIn,
        meaning: "the file is not in the working tree of the repository",
        fix: "name a file of the repository of the project",
    },
    OtherCode {
        code: "git.binary",
        from: From::BuiltIn,
        meaning: "the file is binary, so git has no lines of history for it",
        fix: "name a text file",
    },
    OtherCode {
        code: "git.not-committed",
        from: From::BuiltIn,
        meaning: "the file is not in the last commit, so it has no history yet",
        fix: "commit the file first",
    },
    OtherCode {
        code: "git.blame-failed",
        from: From::BuiltIn,
        meaning: "git could not give the history of the lines of the file",
        fix: "read the message of git; check the repository with git yourself",
    },
    OtherCode {
        code: "git.timeout",
        from: From::BuiltIn,
        meaning: "git took longer than its time limit",
        fix: "call again; a large repository may need the command run by git itself",
    },
    OtherCode {
        code: "editor.not-renamed",
        from: From::BuiltIn,
        meaning: "Rename did nothing: the place says no name that the project declares, or the language server refused the new one",
        fix: "put the caret on the name of something the project declares, or give another new name",
    },
    OtherCode {
        code: "editor.usages-not-known",
        from: From::BuiltIn,
        meaning: "a refactoring needs everybody who uses the name, and no language server says it: nothing was changed",
        fix: "wait until the language server is ready, then run the refactoring again; without a server edit the files yourself",
    },
    OtherCode {
        code: "editor.undo-incomplete",
        from: From::BuiltIn,
        meaning: "an undo could not take back every edit of the step",
        fix: "read the document with documents.text and correct what is left",
    },
    OtherCode {
        code: "editor.nothing-to-undo",
        from: From::BuiltIn,
        meaning: "no Replace in Files of this window is left to take back",
        fix: "replace something first; an edit of an agent goes back with edits of its own",
    },
    OtherCode {
        code: "editor.preview-not-written",
        from: From::BuiltIn,
        meaning: "a file that a person edits beside a list was changed by something else meanwhile, so what was typed is not in it",
        fix: "nothing to do for an agent: the person sees the file as it is now and types again",
    },
    OtherCode {
        code: "editor.no-window",
        from: From::BuiltIn,
        meaning: "the editor command needs a window of the project, and there is none",
        fix: "call again when the project is open in a window; app.info lists the open projects",
    },
    OtherCode {
        code: "editor.unexpected-call",
        from: From::BuiltIn,
        meaning: "the editor was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "bookmarks.unexpected-call",
        from: From::BuiltIn,
        meaning: "the bookmarks were called for something they do not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "endpoints.unexpected-call",
        from: From::BuiltIn,
        meaning: "the window Endpoints was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "docker.unexpected-call",
        from: From::BuiltIn,
        meaning: "the plugin Docker was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "docker.refused",
        from: From::BuiltIn,
        meaning: "docker did not do what it was asked, or is not running; the message is its own",
        fix: "start Docker, or read what it says",
    },
    OtherCode {
        code: "bookmarks.newer",
        from: From::BuiltIn,
        meaning: "a newer WebCyclone wrote the bookmarks of the project, so this one neither shows nor changes them",
        fix: "ask the person to open the project with the newer WebCyclone",
    },
    OtherCode {
        code: "debugger.cannot-start",
        from: From::BuiltIn,
        meaning: "the debugger has no folder for its session, so the program was not started",
        fix: "free some room on the disk, then ask the person to debug again",
    },
    OtherCode {
        code: "debugger.newer",
        from: From::BuiltIn,
        meaning: "a newer WebCyclone wrote the breakpoints of the project, so this one neither shows nor changes them",
        fix: "ask the person to open the project with the newer WebCyclone",
    },
    OtherCode {
        code: "debugger.no-value",
        from: From::BuiltIn,
        meaning: "the program that stood under the debugger has gone on, so the value cannot be read",
        fix: "ask the person to stop the program again",
    },
    OtherCode {
        code: "debugger.unexpected-call",
        from: From::BuiltIn,
        meaning: "the debugger was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "git.no-conflict",
        from: From::BuiltIn,
        meaning: "git keeps no conflict of the file, so there is nothing to merge in the window of a merge",
        fix: "look for marks of a conflict in the file itself",
    },
    OtherCode {
        code: "lsp.checks-failed",
        from: From::BuiltIn,
        meaning: "ESLint or Prettier of the project did not answer: the process of Node.js ended, was too slow, or the project is not trusted",
        fix: "do what the message names; `lsp.node` names the program node",
    },
    OtherCode {
        code: "lsp.too-old",
        from: From::BuiltIn,
        meaning: "the package of a linter of the project is of a version that is not a language server yet",
        fix: "update the package that the message names",
    },
    OtherCode {
        code: "debugger.not-trusted",
        from: From::BuiltIn,
        meaning: "the debugger was asked to attach to a program in a project that the person does not trust",
        fix: "ask the person to trust the project",
    },
    OtherCode {
        code: "lsp.prettier-skipped",
        from: From::BuiltIn,
        meaning: "Prettier was asked for by its name about a file that it does not know, or that .prettierignore or .gitignore leaves out",
        fix: "leave the file as it is, or take it out of the file that leaves it out",
    },
    OtherCode {
        code: "file-templates.unexpected-call",
        from: From::BuiltIn,
        meaning: "the templates of files were called for something they do not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "scratches.unexpected-call",
        from: From::BuiltIn,
        meaning: "the scratch files were called for something they do not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "markdown.unexpected-call",
        from: From::BuiltIn,
        meaning: "the help in Markdown was asked for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "packages.unexpected-call",
        from: From::BuiltIn,
        meaning: "the packages of `package.json` were asked for something they do not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "shell.unexpected-call",
        from: From::BuiltIn,
        meaning: "the help in scripts of the shell was asked for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "shell.not-formatted",
        from: From::BuiltIn,
        meaning: "shfmt did not format a script of the shell, or is not installed; the message is its own",
        fix: "mend what the message says, or ask the person to install shfmt",
    },
    OtherCode {
        code: "styles.unexpected-call",
        from: From::BuiltIn,
        meaning: "the help in style sheets was asked for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "todo.unexpected-call",
        from: From::BuiltIn,
        meaning: "the list of the TODO items was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "navigation.unexpected-call",
        from: From::BuiltIn,
        meaning: "navigation was called for something it does not contribute",
        fix: REPORT,
    },
    OtherCode {
        code: "ui.unknown-command",
        from: From::BuiltIn,
        meaning: "the window was asked to run a command it does not know",
        fix: "take the id of the command from commands.list",
    },
    OtherCode {
        code: "ui.window-not-opened",
        from: From::BuiltIn,
        meaning: "the system opened no window for a tool window that is shown in one of its own, so it is in its place again",
        fix: "leave the tool window in its place, or ask the person to choose View Mode again",
    },
    OtherCode {
        code: "ui.invalid-arguments",
        from: From::BuiltIn,
        meaning: "`ui.select-theme` was run without the argument `theme`",
        fix: "pass `theme` with the id of a registered theme in `arguments` of commands.execute",
    },
    OtherCode {
        code: "ui.unknown-theme",
        from: From::BuiltIn,
        meaning: "no registered theme has the id given to `ui.select-theme`",
        fix: "pass the id of a theme a plugin contributes; an empty id selects the default theme",
    },
    OtherCode {
        code: "ui.no-window",
        from: From::BuiltIn,
        meaning: "the command needs a window of the project, and there is none",
        fix: "call again when the project is open in a window",
    },
];

/// Every other code of the core with its texts (see the module). Filled from the places that make each code.
pub const CORE: &[CoreCode] = &[
    CoreCode {
        code: ErrorCode::PluginInvalidId,
        meaning: "the id of the plugin is not an id: segments of lowercase letters, digits and single dashes joined with dots",
        fix: "use an id such as `acme.hello` in `id` of plugin.toml and as the name of its folder, or in `id` of plugins.create",
    },
    CoreCode {
        code: ErrorCode::PluginInvalidVersion,
        meaning: "`version` or `api-version` in plugin.toml is not a semver version",
        fix: "write a version such as `0.1.0`; `api-version` is `contract_version` of app.info",
    },
    CoreCode {
        code: ErrorCode::PluginIncompatibleApi,
        meaning: "the plugin is written for an `api-version` this application cannot run: a newer one, or an older minor version, which breaks before 1.0",
        fix: "adapt the code to the API of the application, then set `api-version` in plugin.toml to `contract_version` of app.info",
    },
    CoreCode {
        code: ErrorCode::PluginDuplicate,
        meaning: "another plugin with the same id is registered, or a global plugin has the id of this plugin of the project and is used instead",
        fix: "remove one of them, or change `id` in plugin.toml together with the name of its folder",
    },
    CoreCode {
        code: ErrorCode::PluginNamespace,
        meaning: "the id of the plugin continues the id of another plugin or the other way round (`acme.hello` and `acme.hello.extra`), so the ids of their contributions could clash",
        fix: "change `id` in plugin.toml and the name of its folder so that neither id starts with the other, or remove the other plugin",
    },
    CoreCode {
        code: ErrorCode::PluginPanic,
        meaning: "a built-in plugin panicked while it was created",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::PluginUnknown,
        meaning: "no plugin with this id is registered in the project",
        fix: "take the id from plugins.list: it is the name of the folder of the plugin",
    },
    CoreCode {
        code: ErrorCode::PluginMissingHandler,
        meaning: "a contribution needs a handler that the default export of the entry module lacks, such as `commandHandler.run` for a `[[command]]`; the rest of the plugin works",
        fix: "add the method the message names to the object of `export default { … } satisfies Plugin`, or remove the contribution from plugin.toml",
    },
    CoreCode {
        code: ErrorCode::ContributionInvalidId,
        meaning: "the id of a contribution in plugin.toml is not an id: segments of lowercase letters, digits and single dashes joined with dots",
        fix: "correct the id; the id of a contribution starts with the id of the plugin, such as `acme.hello.greet`",
    },
    CoreCode {
        code: ErrorCode::ContributionForeignId,
        meaning: "the id of a contribution does not start with the id of its plugin, or a pick list is shown over a status item of another plugin",
        fix: "name every contribution `<plugin id>.<name>`, and show a pick list over a status item of the same plugin or in the middle",
    },
    CoreCode {
        code: ErrorCode::ContributionDuplicate,
        meaning: "another plugin already contributes this id to the same extension point",
        fix: "choose another id for the contribution in plugin.toml",
    },
    CoreCode {
        code: ErrorCode::ContributionTrust,
        meaning: "the plugin contributes to an extension point closed to its trust level, such as background tasks, downloads, editor views, native windows or version control for a third-party plugin",
        fix: "remove the contribution from plugin.toml: the point is not open to third-party plugins",
    },
    CoreCode {
        code: ErrorCode::ContributionUnknown,
        meaning: "the call names a pick list, text prompt, confirmation, decoration source or other contribution that is not registered",
        fix: "correct the id, or add the contribution (`[[pick-list]]`, `[[text-prompt]]`, `[[confirmation]]`, `[[decoration-source]]`) to plugin.toml",
    },
    CoreCode {
        code: ErrorCode::CommandsDuplicateParameter,
        meaning: "a `[[command]]` in plugin.toml lists two parameters with the same name",
        fix: "rename or remove one of them in `parameters` of the command",
    },
    CoreCode {
        code: ErrorCode::CommandsInvalidParameter,
        meaning: "a parameter of a `[[command]]` in plugin.toml has no name",
        fix: "give every entry of `parameters` of the command a `name`",
    },
    CoreCode {
        code: ErrorCode::CommandsUnknown,
        meaning: "no command with this id is registered in the project: a typo, or its plugin is off, not loaded or failed. The control API says `plugin.not-now` instead when the id is of a plugin that is not registered",
        fix: "take the id from commands.list — the `fix` of the error names the nearest ids",
    },
    CoreCode {
        code: ErrorCode::CommandsInvalidArguments,
        meaning: "the arguments do not fit the parameters of the command: one given twice, one the command has not, a value of another kind, or a required one missing",
        fix: "pass the arguments the message lists, by name and of their kind; commands.list gives the parameters of every command",
    },
    CoreCode {
        code: ErrorCode::SettingsDefaultKind,
        meaning: "the `default` of a `[[setting]]` in plugin.toml is not of its `kind`",
        fix: "make `kind` and `default` agree: `text` a string, `integer` an integer, `number` a number, `boolean` true or false, `texts` an array of strings",
    },
    CoreCode {
        code: ErrorCode::SettingsUnknown,
        meaning: "no setting with this key is registered: a typo, or the plugin that contributes it is off or not loaded. The control API says `plugin.not-now` instead when the key is of a plugin that is not registered",
        fix: "take the key from settings.list — the `fix` of the error names the nearest keys",
    },
    CoreCode {
        code: ErrorCode::ToolWindowsUnknown,
        meaning: "no tool window with this id is registered — for tool-windows.content, none of a third-party plugin of the project",
        fix: "correct the id in `toolWindows.show`, `toggle`, `refresh`, `select` or tool-windows.content — its `fix` names the nearest —, or add the `[[tool-window]]` to plugin.toml",
    },
    CoreCode {
        code: ErrorCode::ToolWindowsWrongContent,
        meaning: "the call does not fit the `content` of the tool window: a `parent` for a window that is not a tree, or content asked of a window drawn natively",
        fix: "refresh a list, text, table or form window without `parent`, and implement the method of `toolWindowHandler` that its `content` needs",
    },
    CoreCode {
        code: ErrorCode::ProjectInvalidRoot,
        meaning: "the path of the project has no absolute form",
        fix: "give the absolute path of the directory of the project",
    },
    CoreCode {
        code: ErrorCode::ProjectInvalidPath,
        meaning: "the path is not names joined with `/`: it has `..`, `.`, a zero byte or an empty name",
        fix: "name a file relative to the root of the project with `/` (the root is the empty string), or by its absolute path inside the project",
    },
    CoreCode {
        code: ErrorCode::ProjectOutsideRoot,
        meaning: "the path, or the real path of the document, leads out of the root of the project",
        fix: "name a file inside the project; documents.list and diagnostics.list name the ones there are",
    },
    CoreCode {
        code: ErrorCode::ProjectNotFound,
        meaning: "the directory does not exist: it was removed or renamed, or the project was opened with a path that is not there",
        fix: "read the parent directory again with `project.readDirectory` and pass an entry it gives, or open a directory that exists",
    },
    CoreCode {
        code: ErrorCode::ProjectNotADirectory,
        meaning: "the path is a file, not a directory: a project and `project.readDirectory` need a directory",
        fix: "pass an entry of the kind `directory`, or open the directory of the project rather than a file in it",
    },
    CoreCode {
        code: ErrorCode::ProjectAccessDenied,
        meaning: "the system does not let WebCyclone read the directory",
        fix: "ask the person to give the user or WebCyclone the permission to read the directory",
    },
    CoreCode {
        code: ErrorCode::ProjectUnreadable,
        meaning: "the system cannot read the directory, or cannot show the dialog that asks for a project",
        fix: "check the disk the directory is on; ask the person to open the project by its path",
    },
    CoreCode {
        code: ErrorCode::StringsInvalidResource,
        meaning: "a file `strings/<language>.toml` of the plugin is not valid: not TOML, a value that is not a string, a text given twice, or a language given twice",
        fix: "keep only tables and strings in the file, one text per key; a quoted key with dots is the same as a table",
    },
    CoreCode {
        code: ErrorCode::StringsMissingText,
        meaning: "a `*-key` in plugin.toml names a text that `strings/en.toml` lacks, or one that is empty in a language",
        fix: "add the text under that key to `strings/en.toml` and the other languages, or correct the key in plugin.toml",
    },
    CoreCode {
        code: ErrorCode::CallTimeout,
        meaning: "a handler of a plugin or a method did not answer within its limit and was stopped: 50 ms for an event, 5 s for a command or the content of a window",
        fix: "do less in the handler and move longer work into a command started with `commands.execute`; after a method, check what was done before repeating it",
    },
    CoreCode {
        code: ErrorCode::CallBusy,
        meaning: "the handler was not started: earlier events of the plugin are not handled yet, too many wait, or its handlers do not give their threads back",
        fix: "return from event handlers quickly and do the long work in one command; until the stuck handlers return, only a restart of WebCyclone helps",
    },
    CoreCode {
        code: ErrorCode::CallPanic,
        meaning: "a built-in command or handler panicked",
        fix: "report it: it is a mistake of WebCyclone; call again",
    },
    CoreCode {
        code: ErrorCode::CallCancelled,
        meaning: "the call ended without an answer: nobody waits for it any more, its plugin was removed before it started, or the window of the project closed",
        fix: "repeat the call if it is still needed; nothing to do when WebCyclone quits or the project is closed",
    },
    CoreCode {
        code: ErrorCode::PathsNoConfigDirectory,
        meaning: "there is no directory of the settings: the home directory is not known and WEBCYCLONE_CONFIG_DIR is not set",
        fix: "ask the person to start WebCyclone with a home directory, or with WEBCYCLONE_CONFIG_DIR set to a directory",
    },
    CoreCode {
        code: ErrorCode::SettingsWrongKind,
        meaning: "the value is not of the kind of the setting; in a settings file the value of the next layer is used instead",
        fix: "pass or write a value of the kind settings.list gives for the key; an integer is taken where a number is expected",
    },
    CoreCode {
        code: ErrorCode::SettingsInvalidFile,
        meaning: "a settings file, `settings.toml` of the user or of the project, is not valid TOML; the values from before the error are used",
        fix: "correct the syntax at the line the error names, then repeat the change",
    },
    CoreCode {
        code: ErrorCode::SettingsUnreadableFile,
        meaning: "a settings file cannot be read: it is not a file, is bigger than 1 MiB, is not UTF-8, or the system refuses; the values from before are used",
        fix: "make it a readable UTF-8 file of at most 1 MiB, then repeat the change",
    },
    CoreCode {
        code: ErrorCode::SettingsUnwritableFile,
        meaning: "the settings file could not be written: the disk is full or read-only, the file or its directory may not be written, or the system refused",
        fix: "do what `fix` of the error says (room on the disk, the rights of the file), then repeat; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error: repeat in a minute, and ask the person only if it is refused again and again",
    },
    CoreCode {
        code: ErrorCode::SettingsConflict,
        meaning: "something in the settings file is in the way of the key: a value where a table must be, or a table where the value must be",
        fix: "remove or rename what is in the way at the line the error names in `settings.toml`, then call settings.set again",
    },
    CoreCode {
        code: ErrorCode::SettingsNoFile,
        meaning: "the layer has no settings file to write into: there is no place for the files of the user",
        fix: "set the value in another layer, or ask the person to start WebCyclone with WEBCYCLONE_CONFIG_DIR set to a directory",
    },
    CoreCode {
        code: ErrorCode::ConditionsSyntax,
        meaning: "a condition does not parse: `context` of keymap.bind or of a `[[key-binding]]`, `condition` of a `[[command]]`, or one in `keymap.toml`",
        fix: "correct it at the place named: context keys with `==` or `!=`, joined with `&&`, `||`, `!` and parentheses, such as `editor && !read-only`",
    },
    CoreCode {
        code: ErrorCode::CommandsUnavailable,
        meaning: "the `condition` of the command does not hold where the focus is now, so the command is not available here",
        fix: "a command of the editor needs an editor with the focus: open a file with the command `editor.open-file` and run it again; for another condition run it where the condition holds, or ask the person to move the focus there",
    },
    CoreCode {
        code: ErrorCode::KeymapInvalidKeys,
        meaning: "the keys are not written as keys, do not run the command (keymap.unbind), or are keys a person would press for something else on a command closed to agents",
        fix: "write lowercase modifiers and a key joined with dashes, sequences separated by spaces (`cmd-k cmd-s`); for keymap.unbind take `keys` from commands.list",
    },
    CoreCode {
        code: ErrorCode::KeymapInvalidFile,
        meaning: "the keymap file of the user, `keymap.toml`, has errors, or is laid out so that the change would touch more than one entry",
        fix: "correct the file at the place named, with each `[[bindings]]` and `[[unbind]]` entry a table of its own, then repeat",
    },
    CoreCode {
        code: ErrorCode::KeymapUnreadableFile,
        meaning: "the keymap file of the user cannot be read",
        fix: "ask the person to fix the file or its permissions: it must be text in UTF-8, or absent",
    },
    CoreCode {
        code: ErrorCode::KeymapNotAnAction,
        meaning: "the command has required parameters, so keys have nothing to pass to it",
        fix: "bind a command that commands.list marks as `action`: one without required parameters",
    },
    CoreCode {
        code: ErrorCode::LanguagesUnknown,
        meaning: "plugin.toml names a language that is neither built in nor contributed by a plugin",
        fix: "correct the name of the language, or contribute it with a `[[language]]`",
    },
    CoreCode {
        code: ErrorCode::LanguagesInvalidProvider,
        meaning: "a `[[language-provider]]` is inconsistent: the feature `line-marks` without `implementation`, or a trigger that is not one character",
        fix: "correct the features or the triggers of the provider as the message says",
    },
    CoreCode {
        code: ErrorCode::LanguagesNoProvider,
        meaning: "no plugin gives this feature, such as symbols or completion, for the language of the document",
        fix: "turn on or add a plugin or a language server with the feature for the language; nothing to do if none is needed",
    },
    CoreCode {
        code: ErrorCode::LanguagesUnknownProvider,
        meaning: "no language provider with this id is registered",
        fix: "correct the provider in `diagnostics.publish`, or add the `[[language-provider]]` to plugin.toml",
    },
    CoreCode {
        code: ErrorCode::DocumentsNotFound,
        meaning: "there is no file at this path: it was removed or renamed",
        fix: "read the directory again with `project.readDirectory` and pass a path it gives",
    },
    CoreCode {
        code: ErrorCode::DocumentsNotText,
        meaning: "the file is not text the editor reads: a directory, not a regular file, neither UTF-8 nor UTF-16 with a byte order mark nor in the encoding the settings name, or a link out of the project",
        fix: "pass the path of a text file of the project; name its encoding in the setting `editor.file-encodings`, or convert the file to UTF-8",
    },
    CoreCode {
        code: ErrorCode::DocumentsNoLetter,
        meaning: "the text has a letter that the encoding of the file, such as windows-1251, has no byte for; the file was not written",
        fix: "leave the letter out, or ask the person to convert the file to UTF-8 by its encoding in the status bar",
    },
    CoreCode {
        code: ErrorCode::DocumentsTooBig,
        meaning: "the file is bigger than 32 MiB, the most a document may have",
        fix: "leave the file to another program, or split it",
    },
    CoreCode {
        code: ErrorCode::DocumentsUnreadable,
        meaning: "the system cannot read the file",
        fix: "check the permissions of the file and the disk it is on",
    },
    CoreCode {
        code: ErrorCode::DocumentsUnwritable,
        meaning: "the file cannot be written: the disk is full or read-only, or the directory may not be written; `documents.apply` changed none of the files",
        fix: "do what `fix` of the error says (room on the disk, the rights of the directory), then apply the edits again; when a program that protects the computer did not answer in time or refused, apply them again in a minute",
    },
    CoreCode {
        code: ErrorCode::DocumentsStale,
        meaning: "the edits were made for another text: the document has a new version, was closed, has unsaved changes, or the file changed on the disk; nothing was changed",
        fix: "read the text again with `documents.text` or `documents.read` and make the edits for it, with its `version`",
    },
    CoreCode {
        code: ErrorCode::DocumentsOverlappingEdits,
        meaning: "edits of one `documents.apply` overlap each other, or a file is listed twice; nothing was changed",
        fix: "join the overlapping edits into one and list each file once",
    },
    CoreCode {
        code: ErrorCode::SearchUnknown,
        meaning: "search.results names a search source no third-party plugin of the project has",
        fix: "take the id from `[[search-source]]` of plugin.toml — the `fix` of the error names the nearest —, or add the `[[search-source]]`",
    },
    CoreCode {
        code: ErrorCode::SearchTooManyResults,
        meaning: "`search.add` got more than 1000 results at once",
        fix: "add the results in parts of at most 1000",
    },
    CoreCode {
        code: ErrorCode::StatusBarUnknown,
        meaning: "no status item with this id is registered",
        fix: "correct the id in `statusBar.update` or in the anchor of `pickLists.show`, or add the `[[status-item]]` to plugin.toml",
    },
    CoreCode {
        code: ErrorCode::NotificationsUnknown,
        meaning: "no notification with this id is registered",
        fix: "correct the id in `notifications.show` or `notifications.hide`, or add the `[[notification]]` to plugin.toml",
    },
    CoreCode {
        code: ErrorCode::BackgroundUnknown,
        meaning: "no background task with this id is registered; background tasks are for built-in plugins only",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::ProcessesUnknown,
        meaning: "`processes.start` names a process that is not a registered `[[process]]`",
        fix: "add the `[[process]]` with this id to plugin.toml, or correct the id",
    },
    CoreCode {
        code: ErrorCode::ProcessesCannotStart,
        meaning: "the program could not be started: it is not in the PATH of the shell of the person, its name is empty, or the system refused",
        fix: "install the program or name it by its path; a directory the files of the shell add to PATH counts after WebCyclone starts again",
    },
    CoreCode {
        code: ErrorCode::ProcessesUntrusted,
        meaning: "the project is not trusted, so a third-party plugin runs no program in it, nor a program inside the project",
        fix: "ask the person to trust the project if they trust its code: only a person can, with the command Trust Project (`app.trust-project`); `trusted` of app.info says which open projects are trusted",
    },
    CoreCode {
        code: ErrorCode::ProcessesNotRunning,
        meaning: "the process has ended, or the number is not one `processes.start` gave",
        fix: "pass the number `processes.start` returned; start the process again when it has ended",
    },
    CoreCode {
        code: ErrorCode::ProcessesEnded,
        meaning: "`processes.read` was called after it gave `exited`: everything the process wrote was read",
        fix: "stop reading when `processes.read` gives `exited`",
    },
    CoreCode {
        code: ErrorCode::ProcessesQueueFull,
        meaning: "more than 16 MiB wait to be written to the process: it does not read its input",
        fix: "kill the process with `processes.kill` and start it again, or write less",
    },
    CoreCode {
        code: ErrorCode::DownloadsInvalid,
        meaning: "a download in a manifest is not pinned: its address is not https, or its sha512 is not one; downloads are for built-in plugins only",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::DownloadsUnknown,
        meaning: "no download with this id is registered",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::DownloadsFailed,
        meaning: "a file, such as a language server, could not be downloaded or unpacked: no network, a refused address, a full disk",
        fix: "check the network and the disk, then repeat; for a `[[language-server]]` of your plugin, check the address of its download",
    },
    CoreCode {
        code: ErrorCode::DownloadsChecksum,
        meaning: "the downloaded file does not have the sha512 the manifest pins, so it is not used",
        fix: "check that the address and `sha512` of the download name the same file: `sha512` is `dist.integrity` of the npm package without `sha512-`",
    },
    CoreCode {
        code: ErrorCode::HostNotConnected,
        meaning: "the service is not in this build of WebCyclone, or it was called through a host that belongs to no plugin",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::SettingsInvalidChoices,
        meaning: "the `choices` of a `[[setting]]` in plugin.toml are wrong: of another kind than the setting, listed twice, or without the `default`",
        fix: "make the choices of the kind of the setting, each once, with the default among them",
    },
    CoreCode {
        code: ErrorCode::SettingsNotAChoice,
        meaning: "the value is not one of the choices of the setting; in a settings file the value of the next layer is used instead",
        fix: "pass one of the choices settings.list gives for the key",
    },
    CoreCode {
        code: ErrorCode::EditorExists,
        meaning: "`editor.create-file`, `editor.create-directory` or `editor.copy-file` was given the path of a file or a directory the project has: nothing is written over",
        fix: "choose another path; project.readDirectory lists what a directory has",
    },
    CoreCode {
        code: ErrorCode::EditorProjectRoot,
        meaning: "the root of the project is not moved, renamed, deleted or copied: the command was given the empty path",
        fix: "pass the path of a file or a directory inside the project",
    },
    CoreCode {
        code: ErrorCode::EditorIntoItself,
        meaning: "a directory is not copied or moved into itself or into a directory it has",
        fix: "choose a place outside of the directory",
    },
    CoreCode {
        code: ErrorCode::EditorPartlyDone,
        meaning: "a directory was copied in part: the message says how much is there and why the rest is not; what is there stays",
        fix: "look at the copy, delete what is not needed and copy again when the reason is gone",
    },
    CoreCode {
        code: ErrorCode::EditorNotTrashed,
        meaning: "the file or the directory did not go to the Trash of the system, so it is where it was: the system has no Trash there or refused",
        fix: "delete it in the Finder, or with the shell when the disk has no Trash",
    },
    CoreCode {
        code: ErrorCode::SettingsValueRefused,
        meaning: "the value is of the right kind but out of what the setting takes, such as a size out of its range or a font family the computer does not have; in a settings file the value of the next layer is used instead",
        fix: "pass a value of what the error names as expected",
    },
    CoreCode {
        code: ErrorCode::ToolWindowsToggleCommand,
        meaning: "`toggle-command` of a `[[tool-window]]` names no command of the plugin, or one with required parameters",
        fix: "add a `[[command]]` without required parameters that shows and hides the window, and name it in `toggle-command`",
    },
    CoreCode {
        code: ErrorCode::DocumentsBusy,
        meaning: "the person is composing a character with an input method, and the editor cannot be changed meanwhile",
        fix: "repeat the call in a moment",
    },
    CoreCode {
        code: ErrorCode::TrustUnreadableFile,
        meaning: "the list of trusted projects cannot be read",
        fix: "ask the person to correct or delete the file the error names, then trust the project again",
    },
    CoreCode {
        code: ErrorCode::TrustUnwritableFile,
        meaning: "the project cannot be remembered as trusted: the list of trusted projects cannot be written, so the trust lasts until WebCyclone quits",
        fix: "ask the person to do what `fix` of the error says (room on the disk, the rights of the directory), then trust the project again; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error, and the person trusts the project again in a minute",
    },
    CoreCode {
        code: ErrorCode::ContributionOnlyOne,
        meaning: "the extension point takes one contribution in the whole application, such as the terminal or version control, and another plugin has it",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::ToolWindowsInvalidKeyContext,
        meaning: "the context key of a natively drawn tool window is not a valid name, or is a key of the core such as `editor`",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::VcsInvalidProvider,
        meaning: "a provider of version control has an invalid pattern of a path or names a command without the parameters it needs; it is for built-in plugins only",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::DialogsInvalidPrompt,
        meaning: "the `command` of a `[[text-prompt]]` is not a command of the plugin with the parameter `text` of the kind text",
        fix: "add the command with a parameter `text` of the kind `text` to plugin.toml, or correct its id in the prompt",
    },
    CoreCode {
        code: ErrorCode::TerminalsNoProvider,
        meaning: "this build of WebCyclone has no terminal to run the program in",
        fix: "use a build that has the terminal, or run the program with `processes.start`",
    },
    CoreCode {
        code: ErrorCode::TerminalsUntrusted,
        meaning: "`terminals.run` was called in a project that is not trusted: a plugin runs nothing in it",
        fix: "ask the person to trust the project if they trust its code: only a person can, with the command Trust Project (`app.trust-project`); `trusted` of app.info says which open projects are trusted",
    },
    CoreCode {
        code: ErrorCode::ProcessesNotATerminal,
        meaning: "`processes.resize` or `processes.foreground` was called for a process started without a pseudoterminal",
        fix: "start the program with a `terminal` in its command to resize it or to ask what runs in it",
    },
    CoreCode {
        code: ErrorCode::SystemUnsupportedUrl,
        meaning: "`system.openUrl` got a link that is not http, https or mailto, or that has spaces",
        fix: "encode spaces as %20; open a file with the command `editor.open-file` instead",
    },
    CoreCode {
        code: ErrorCode::SystemCannotOpen,
        meaning: "the system has no application to open the link, or it refused",
        fix: "ask the person to install or choose an application for links of this kind, then repeat",
    },
    CoreCode {
        code: ErrorCode::NativeViewsUnknown,
        meaning: "the natively drawn views of a built-in plugin do not match its contributions, or no editor view has this id",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::NativeViewsNotOpen,
        meaning: "the command works on a natively drawn view, a tool window or a tab, that is not open in this window",
        fix: "open the tool window or the tab of the view first, then run the command",
    },
    CoreCode {
        code: ErrorCode::TerminalsUnknownRun,
        meaning: "`terminals.wait` or `terminals.stop` got a number that `terminals.run` did not give",
        fix: "pass the number `terminals.run` returned",
    },
    CoreCode {
        code: ErrorCode::DocumentsNotSaved,
        meaning: "`documents.save` could not write a document: the file changed on the disk meanwhile, or the system refused; the other documents were written",
        fix: "ask the person to save the document in the editor and see what it says",
    },
    CoreCode {
        code: ErrorCode::ManifestSyntax,
        meaning: "plugin.toml or a file `strings/<language>.toml` is not valid TOML; the error names the line and the column",
        fix: "correct the syntax at that place",
    },
    CoreCode {
        code: ErrorCode::ManifestUnknownKey,
        meaning: "plugin.toml has a key the manifest does not know, often a typo that would lose a permission or a contribution",
        fix: "correct the name of the key or remove it; the message lists the keys of that table",
    },
    CoreCode {
        code: ErrorCode::ManifestMissingKey,
        meaning: "a required key is missing in a table of plugin.toml, such as `id` of a `[[command]]`",
        fix: "add the key the message names to that table",
    },
    CoreCode {
        code: ErrorCode::ManifestWrongType,
        meaning: "a value in plugin.toml is of another type than its key takes, an integer is out of range, or a case lacks the value it needs",
        fix: "write the value the message expects, such as a string, an array or `{ case = … }`",
    },
    CoreCode {
        code: ErrorCode::ManifestUnknownValue,
        meaning: "a value in plugin.toml is not one of the cases its key takes",
        fix: "write one of the values the message lists, such as `location = \"bottom\"`",
    },
    CoreCode {
        code: ErrorCode::ManifestTooBig,
        meaning: "plugin.toml or a file of texts is bigger than 1 MiB, or the texts of all languages together are bigger than 2 MiB",
        fix: "keep only the manifest and the texts the plugin shows in these files",
    },
    CoreCode {
        code: ErrorCode::ManifestNotUtf8,
        meaning: "plugin.toml or a file of texts is not UTF-8; the place is the first wrong byte",
        fix: "save the file as UTF-8",
    },
    CoreCode {
        code: ErrorCode::ManifestInvalidLocale,
        meaning: "a file in `strings/` is not named after a language",
        fix: "name it after the language of its texts: `strings/en.toml`, `strings/ru.toml`, `strings/pt-BR.toml`",
    },
    CoreCode {
        code: ErrorCode::ManifestInvalidPath,
        meaning: "`main` in plugin.toml is not a path of a file in the folder of the plugin",
        fix: "write `main` relative to the folder of the plugin with `/` and without `.` and `..`, such as `src/main.ts`",
    },
    CoreCode {
        code: ErrorCode::ManifestInvalidActivation,
        meaning: "a `project-file` of `activation` in plugin.toml is not a path in the project",
        fix: "write a path relative to the root of the project without `.`, `..` and patterns, such as `{ project-file = \"package.json\" }`",
    },
    CoreCode {
        code: ErrorCode::ManifestUnsupportedImplementation,
        meaning: "`implementation` names a language WebCyclone does not run plugins in yet",
        fix: "write the plugin in TypeScript with `implementation = \"ts\"`",
    },
    CoreCode {
        code: ErrorCode::ManifestMainWithoutImplementation,
        meaning: "plugin.toml has `main` but no `implementation`, so the plugin has no code to start",
        fix: "add `implementation = \"ts\"`, or remove `main`",
    },
    CoreCode {
        code: ErrorCode::ManifestActivationWithoutImplementation,
        meaning: "plugin.toml has `activation` but no `implementation`: a plugin without code has nothing to wake",
        fix: "add `implementation = \"ts\"`, or remove `activation`",
    },
    CoreCode {
        code: ErrorCode::ManifestMissingMain,
        meaning: "the plugin has code but names no file it starts from",
        fix: "name the entry file in `main`, such as `main = \"src/main.ts\"`",
    },
    CoreCode {
        code: ErrorCode::ManifestBuiltInFields,
        meaning: "the manifest of a built-in plugin names `implementation`, `main`, `activation` or `permissions`, which only third-party plugins have",
        fix: "report it: it is a mistake of WebCyclone",
    },
    CoreCode {
        code: ErrorCode::PluginShortId,
        meaning: "the id of a third-party plugin has one segment",
        fix: "name it `<author>.<name>`, such as `acme.hello`, in `id` of plugin.toml and in the name of its folder",
    },
    CoreCode {
        code: ErrorCode::PluginReservedId,
        meaning: "the first segment of the id is a name of the core or of a built-in plugin, such as `git`, `editor` or `webcyclone`, or starts with `lsp-`",
        fix: "start the id with the name of the author, such as `acme.git-tools`",
    },
    CoreCode {
        code: ErrorCode::PluginFolderMismatch,
        meaning: "the name of the folder of the plugin is not the `id` in its plugin.toml",
        fix: "rename the folder after the id, or correct `id` in plugin.toml",
    },
    // No code of WebCyclone gives it now; it stays in the list of codes.
    CoreCode {
        code: ErrorCode::PluginUntrustedProject,
        meaning: "the plugin belongs to a project that is not trusted, and plugins of a project run only in a trusted one",
        fix: "ask the person to trust the project, or make the plugin global with plugins.create",
    },
    CoreCode {
        code: ErrorCode::PluginSafeMode,
        meaning: "the application runs with --safe-mode: third-party plugins are not looked for and do not run",
        fix: "ask the person to start WebCyclone without --safe-mode",
    },
    CoreCode {
        code: ErrorCode::PluginException,
        meaning: "the code of the plugin threw something that is not an `ApiError`, such as a TypeError; the place is the top frame of the stack",
        fix: "correct the code at the place, the stack is in plugins.log; throw `ApiError` for a failure the plugin expects",
    },
    CoreCode {
        code: ErrorCode::PluginUnsupportedSyntax,
        meaning: "the TypeScript has syntax that cannot just be erased: an `enum`, a namespace with values, parameter properties of a constructor, a decorator, `import x = require(…)`",
        fix: "rewrite it with plain types and values, such as a union of strings for an enum; `erasableSyntaxOnly` in tsconfig.json shows the places",
    },
    CoreCode {
        code: ErrorCode::PluginNpmImport,
        meaning: "the plugin imports a package of npm, a module of Node.js or a URL; a plugin has no npm packages",
        fix: "copy the code you need into the folder of the plugin and import it with a relative path, such as `./marks.ts`",
    },
    CoreCode {
        code: ErrorCode::PluginMissingFile,
        meaning: "a file the plugin needs is not there or cannot be read: plugin.toml, `strings/en.toml`, the file of `main`, a file an `import` names, or the target of a link",
        fix: "create the file, or correct the path in `main` or in the `import`",
    },
    CoreCode {
        code: ErrorCode::PluginOutside,
        meaning: "a path of the plugin leads outside of its folder: an absolute import, an import with too many `..`, or a symbolic link out",
        fix: "keep every file of the plugin inside its folder, import it with `./` or `../`, and copy linked files in instead of linking them",
    },
    CoreCode {
        code: ErrorCode::PluginFrozenMismatch,
        meaning: "the snapshot in `frozen/` does not match its fingerprint in `frozen.toml`, its files were edited, so it is not loaded",
        fix: "call plugins.unfreeze to run the sources, then plugins.freeze again; never edit the files of `frozen/`",
    },
    CoreCode {
        code: ErrorCode::PluginFrozenUnsupported,
        meaning: "`frozen/frozen.toml` is of a format or a version of the API this build of WebCyclone does not understand",
        fix: "call plugins.unfreeze to run the sources with this build, then plugins.freeze again",
    },
    CoreCode {
        code: ErrorCode::PluginAlreadyFrozen,
        meaning: "the plugin is frozen already: it runs from its snapshot",
        fix: "call plugins.unfreeze first to freeze its current sources",
    },
    CoreCode {
        code: ErrorCode::PluginNotFrozen,
        meaning: "the plugin is not frozen: it runs from its sources",
        fix: "nothing to unfreeze; freeze it with plugins.freeze first if that was meant",
    },
    CoreCode {
        code: ErrorCode::PluginNotFound,
        meaning: "no third-party plugin with this id is found in the project, or the folder of the settings has no global plugin with this id",
        fix: "take the id from plugins.list: it is the name of the folder of the plugin",
    },
    CoreCode {
        code: ErrorCode::PluginFreezeFailed,
        meaning: "the plugin could not be frozen: it is not registered (failed, off, waiting for permissions), plugin.toml changed meanwhile, or `frozen/` could not be written",
        fix: "fix what the message and the state in plugins.list say, then call plugins.freeze again",
    },
    CoreCode {
        code: ErrorCode::PluginNotInstalled,
        meaning: "a folder a person chose is not installed as a plugin: it has no plugin.toml, more than a plugin, a link out of it, or changed while it was copied",
        fix: "ask the person to choose the folder of the plugin alone; plugins.create makes a new plugin",
    },
    CoreCode {
        code: ErrorCode::PluginNotRemoved,
        meaning: "the folder of a plugin that a person removes did not go to the Trash: it is where it was",
        fix: "ask the person to turn the plugin off, or to delete its folder in the Finder",
    },
    CoreCode {
        code: ErrorCode::PluginNotNow,
        meaning: "the plugin cannot be reloaded, frozen, tested or recorded now, or its command run: safe mode, an untrusted project or it is off; to be frozen, tested, recorded or run, also when it waits for permissions, failed to load or has no code. `plugins.reload` of a plugin that waits for permissions or failed is not refused: it answers that state",
        fix: "do what the `fix` of the error says for the state it names: a person answers the question about the permissions, turns the plugin on, trusts the project or starts WebCyclone without --safe-mode — an agent asks them to; a failed plugin is fixed in its files",
    },
    CoreCode {
        code: ErrorCode::PluginBuiltIn,
        meaning: "the plugin named is built into WebCyclone: it is not reloaded, frozen, unfrozen or recorded, and what it shows — its tool windows, search sources, notifications, items of the status bar — is not read",
        fix: "name a third-party plugin: one whose `origin` in plugins.list is `global` or `project`",
    },
    CoreCode {
        code: ErrorCode::PluginLoading,
        meaning: "the code of the plugin is still being loaded — the engine of plugins compiled the first time, its TypeScript converted, the top level of its modules run — and the call did not wait longer: the loading goes on without it. Not an error of the plugin, and not in the limit of its handler",
        fix: "run the call again in a moment: a call after the loading finds the code loaded",
    },
    CoreCode {
        code: ErrorCode::TypescriptSyntax,
        meaning: "a TypeScript file of the plugin does not parse; the error names the file, the line and the column",
        fix: "correct the syntax at that place; `tsc -p .` in the folder of the plugin finds the same",
    },
    CoreCode {
        code: ErrorCode::PermissionsInvalidPath,
        meaning: "a place in `files` of `[permissions]` is not `project`, an absolute path or one that starts with `~/`, or it cannot be shown to a person",
        fix: "write `\"project\"` or `{ path = \"~/notes\" }`: a full path without `.` and `..`, of printable characters on one line",
    },
    CoreCode {
        code: ErrorCode::PermissionsInvalidHost,
        meaning: "an entry of `network` in `[permissions]` is not a host name",
        fix: "write the host alone, such as `registry.npmjs.org` or `*.example.com`, without a scheme, a port or a path",
    },
    CoreCode {
        code: ErrorCode::PermissionsInvalidProgram,
        meaning: "an entry of `processes` in `[permissions]` is not a program that can be shown to a person",
        fix: "name the program as the plugin starts it: `eslint` from PATH, `node_modules/.bin/eslint` in the project, or an absolute path, on one line",
    },
    CoreCode {
        code: ErrorCode::PermissionsInvalidCommand,
        meaning: "an entry of `commands` in `[permissions]` is not the id of a command, or names a command only a person runs, which no plugin is allowed",
        fix: "remove it, or write the id of a command of another plugin or of the core, such as `git.fetch`",
    },
    CoreCode {
        code: ErrorCode::PermissionsNotGranted,
        meaning: "the plugin may not do this: plugin.toml does not ask for the permission, a person has not allowed it yet, or no permission allows it to a third-party plugin",
        fix: "add the line `fix` names under `[permissions]` in plugin.toml, then ask the person to allow it; when the line is there already, ask the person to answer",
    },
    CoreCode {
        code: ErrorCode::PermissionsForeignContribution,
        meaning: "the call names a contribution of another plugin (a window, status item, notification, provider…) or a number of a process, run or search the plugin did not get",
        fix: "name only the plugin's own contributions and the numbers its own calls returned",
    },
    CoreCode {
        code: ErrorCode::PermissionsForeignSetting,
        meaning: "`settings.get` asked for a setting of another plugin",
        fix: "read only the plugin's own settings and the ones of the core",
    },
    CoreCode {
        code: ErrorCode::PermissionsUnknownFile,
        meaning: "the real path of the file cannot be found: its directory does not exist, or the path has `..`",
        fix: "name a file, or a new file in a directory that exists, without `..`",
    },
    CoreCode {
        code: ErrorCode::PermissionsUnreadable,
        meaning: "the file of the answers about the permissions of plugins cannot be read, so nothing is allowed, or cannot be written, so an answer lasts until WebCyclone quits",
        fix: "ask the person to remove the file and answer the questions again, or to check the rights of the data directory; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself, and the person answers again in a minute",
    },
    CoreCode {
        code: ErrorCode::CallTooBig,
        meaning: "a value the plugin returned to WebCyclone is bigger than 16 MiB",
        fix: "give less at once: fewer items, shorter texts, smaller pages of a table",
    },
    CoreCode {
        code: ErrorCode::StorageInvalidKey,
        meaning: "the key of `storage.set` is empty, longer than 256 bytes or has a control character",
        fix: "use a key of 1 to 256 bytes without control characters",
    },
    CoreCode {
        code: ErrorCode::StorageTooBig,
        meaning: "the value is bigger than 1 MiB, or the store would be bigger than 8 MiB",
        fix: "keep less: remove the keys that are not needed with `storage.set(store, key, undefined)`",
    },
    CoreCode {
        code: ErrorCode::ClipboardTooBig,
        meaning: "`clipboard.writeText` got a text bigger than 4 MiB",
        fix: "copy less text",
    },
    CoreCode {
        code: ErrorCode::SecretsInvalidName,
        meaning: "the name of a secret is empty, longer than 128 bytes or has a control character",
        fix: "use a name of 1 to 128 bytes without control characters",
    },
    CoreCode {
        code: ErrorCode::SecretsTooBig,
        meaning: "the secret is bigger than 16 KiB",
        fix: "keep big data elsewhere, such as in `storage`, and only its key in `secrets`",
    },
    CoreCode {
        code: ErrorCode::DialogsInvalidConfirmation,
        meaning: "the `command` of a `[[confirmation]]` is not a command of the plugin",
        fix: "add the command that does what the person confirms to plugin.toml, or correct its id",
    },
    CoreCode {
        code: ErrorCode::PathsDataNotMoved,
        meaning: "a file an older WebCyclone kept could not move to the current data directory, so it is not used",
        fix: "ask the person to do what `fix` of the error says and start WebCyclone again, or to move the file while WebCyclone is not running; when a program that protects the computer did not answer in time or refused, the next start moves it by itself",
    },
    CoreCode {
        code: ErrorCode::StorageNotRead,
        meaning: "the store of the plugin is still being read from the disk, at the start of the plugin",
        fix: "await `storage.flush(store)` before the first read of the store at the start of the plugin",
    },
    CoreCode {
        code: ErrorCode::StorageUnreadable,
        meaning: "the file of the data of the plugin cannot be read or is not the one WebCyclone writes; it is not written over",
        fix: "ask the person to correct or delete the file the error names, then open the project again",
    },
    CoreCode {
        code: ErrorCode::StorageUnwritable,
        meaning: "the data of the plugin could not be written to the disk, or WebCyclone stopped writing it; the changes stay in memory",
        fix: "do what `fix` of the error says (room on the disk, the rights of the directory); the changes are written with the next one; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error",
    },
    CoreCode {
        code: ErrorCode::ClipboardUnavailable,
        meaning: "the window that reaches the clipboard is closed",
        fix: "try again in an open project",
    },
    CoreCode {
        code: ErrorCode::SecretsUnsupported,
        meaning: "this build of WebCyclone keeps no secrets: there is no keychain it can use",
        fix: "ask the person for the secret each time it is needed, for example with `dialogs.askText`",
    },
    CoreCode {
        code: ErrorCode::SecretsNoAccess,
        meaning: "the keychain refused: it is locked, or does not let WebCyclone in",
        fix: "ask the person to unlock the keychain and allow WebCyclone when the system asks",
    },
    CoreCode {
        code: ErrorCode::SecretsFailed,
        meaning: "the keychain failed, or the thread for its calls has ended",
        fix: "ask the person to check the keychain in Keychain Access, or to start WebCyclone again",
    },
    CoreCode {
        code: ErrorCode::SecretsTimeout,
        meaning: "the keychain did not answer within 120 s, often because the system waits for the person in its own window",
        fix: "ask the person to answer the window of the system or unlock the keychain, then try again",
    },
    CoreCode {
        code: ErrorCode::ToolWindowsInvalidTable,
        meaning: "a table window has no columns or columns without ids of their own in plugin.toml, or `tableRows` answered another page than was asked",
        fix: "give the `[[tool-window]]` columns with ids of their own; answer `tableRows` from `first`, at most `count` rows, a cell per column, an id per row",
    },
    CoreCode {
        code: ErrorCode::ToolWindowsInvalidForm,
        meaning: "the answer of `form` does not fit the command of its button: fields without ids of their own or not its parameters, a required one missing, a wrong choice or number",
        fix: "correct `form` of `toolWindowHandler` or the parameters of the command, as the message says",
    },
    CoreCode {
        code: ErrorCode::LanguagesTaken,
        meaning: "the name, an extension or a file name of a `[[language]]` belongs to a built-in language or to another plugin",
        fix: "take another name, or leave the extension to the language that has it",
    },
    CoreCode {
        code: ErrorCode::LanguagesInvalidLanguage,
        meaning: "a `[[language]]` in plugin.toml is not valid: its id is not one segment, an extension or a file name is wrong, or a comment or pair of delimiters is empty",
        fix: "correct the language as the message says, such as `id = \"toml\"` and `extensions = [\"toml\"]` without the dot",
    },
    CoreCode {
        code: ErrorCode::LanguagesInvalidGrammar,
        meaning: "a file of the `grammar` of a `[[language]]` is not a `.wasm` module or `.scm` query in the folder of the plugin",
        fix: "build the grammar with the SDK into the folder of the plugin, or correct `module`, `highlights` or `folds`",
    },
    CoreCode {
        code: ErrorCode::LanguageServersInvalidServer,
        meaning: "a `[[language-server]]` is not valid: it has no languages, a trigger is not one character, or its download is not pinned by https and sha512",
        fix: "correct the server as the message says; a download needs an `https://` address and a sha512 of 88 characters of base64",
    },
    CoreCode {
        code: ErrorCode::LanguageServersInvalidProgram,
        meaning: "the program, runner or arguments of a `[[language-server]]` are not a program of their place, or cannot be shown to a person",
        fix: "name a program of the system (a name in PATH or an absolute path) or a path in the folder of the plugin, of printable characters on one line",
    },
    CoreCode {
        code: ErrorCode::ContributionForeignCommand,
        meaning: "a key binding, menu item, button or `initial` of a status item in plugin.toml names a command of another plugin, which no permission allows",
        fix: "contribute a command of the plugin that runs the other one with `commands.execute`, and ask for it in `commands` of `[permissions]`",
    },
    CoreCode {
        code: ErrorCode::CommandsConfirmationOnly,
        meaning: "the command is the answer of a confirmation: it runs only when a person presses the button of the question",
        fix: "a plugin asks with `dialogs.confirm` in a command the person runs, and the person answers; an agent asks the person to run that command and to answer it",
    },
    CoreCode {
        code: ErrorCode::CallTooMany,
        meaning: "the plugin started too many commands: more than 1000 not ended, more than 64 in flight, or chains deeper than 8, such as a window that refreshes itself",
        fix: "collect the work of events and do it in one command; refresh a window from a command or an event, not from its content",
    },
    CoreCode {
        code: ErrorCode::DialogsNotAsked,
        meaning: "a dialog, a pick list or a move of the focus was asked while no person waits: not within 5 s of their command or action, or in a command an agent started",
        fix: "show a notification with a button that runs a command of the plugin, and ask in that command; an agent asks the person to do it in WebCyclone",
    },
    CoreCode {
        code: ErrorCode::DiagnosticsTooMany,
        meaning: "the provider would keep diagnostics of more than 5000 files or 32 MiB of text",
        fix: "publish only about the files a person works with, and take the rest back with `diagnostics.publish` of an empty list",
    },
    CoreCode {
        code: ErrorCode::DecorationsTooMany,
        meaning: "the decoration source would keep decorations of more than 2000 files or more than 200000 in all",
        fix: "decorate only the files a person works with, and take the rest back with `decorations.set` of an empty list",
    },
    CoreCode {
        code: ErrorCode::ProcessesForbiddenEnvironment,
        meaning: "the command sets a variable the core gives the program itself (`HOME`, `PATH`, `LC_*`…) or one that changes what it runs or loads (`NODE_OPTIONS`, `DYLD_*`, `GIT_*`…)",
        fix: "leave those variables out of `environment`; the ones the core gives may only be removed",
    },
    CoreCode {
        code: ErrorCode::ProcessesOutsideProject,
        meaning: "the directory of `processes.start` or `terminals.run` is not in the project by its real path, or has `..`",
        fix: "run the program in the root of the project or a directory in it, without `..` and links that lead out",
    },
    CoreCode {
        code: ErrorCode::PluginInvalidName,
        meaning: "the name of the plugin cannot be shown in the questions of WebCyclone: not one line of printable characters, longer than 64, or it says WebCyclone",
        fix: "write the name as people should see it, in `name` of plugins.create or in the text `name-key` names in `strings/en.toml`",
    },
    CoreCode {
        code: ErrorCode::KeymapTaken,
        meaning: "a `[[key-binding]]` takes keys of the core or of a built-in plugin, or keys that type text outside a window of the plugin; it is not used, the rest of the plugin is",
        fix: "choose other keys with Cmd or Ctrl, or limit the binding with `context = \"tool-window == <its id>\"`; a person may bind the keys in their keymap",
    },
    CoreCode {
        code: ErrorCode::ManifestNotAFile,
        meaning: "plugin.toml or a file of texts is a symbolic link, a directory, a device or a pipe",
        fix: "put the file itself into the folder of the plugin",
    },
    CoreCode {
        code: ErrorCode::KeymapTooMany,
        meaning: "the plugin has more than 200 key bindings; the ones past the limit are not used",
        fix: "keep the bindings of the commands people use most; a person binds the others in their keymap",
    },
    CoreCode {
        code: ErrorCode::ContributionTooMany,
        meaning: "plugin.toml contributes more of a kind than a person can use, or a contribution has a longer list than that: 5 status items, 10 windows, 30 items in one menu, 200 notifications, 1000 commands, 4 buttons of a notification; the plugin is not registered",
        fix: "keep the ones people use; what depends on data is an item of a list or a row of a window, not a contribution",
    },
    CoreCode {
        code: ErrorCode::StringsInvalidTitle,
        meaning: "the text of a `title-key`, a `name-key` or another title of plugin.toml has a line break, a control character or a mark of direction, or is longer than 200 characters",
        fix: "write a short title of one line in every language; what needs more words is a description or the text of a notification",
    },
    CoreCode {
        code: ErrorCode::IconsInvalidPicture,
        meaning: "a `picture` of plugin.toml is not a file `.svg` in the folder `icons` of the plugin, or a file there is not a picture of shapes: it has a script, a link, a style or a text, or is larger than 16 KiB; or, while the plugin works, the window cannot draw it: it has no `viewBox`, is too large or has too many shapes",
        fix: "put the file into `icons/` and name it `icons/<name>.svg`; keep only `svg`, `g`, `path`, `rect`, `circle`, `ellipse`, `line`, `polyline` and `polygon` in it, and a `viewBox` of 1 to 4096 a side",
    },
    CoreCode {
        code: ErrorCode::ProcessesTooMany,
        meaning: "the plugin runs 16 programs with `processes.start` already, or 8 in the terminal, or started 20 in the terminal within a minute",
        fix: "wait for the end of one — read it to `exited` or end it with `processes.kill` — before the next is started",
    },
    CoreCode {
        code: ErrorCode::KeymapUnwritableFile,
        meaning: "the keymap file of the user could not be written",
        fix: "ask the person to correct the permissions of `keymap.toml` and of its directory, then repeat; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error: repeat in a minute",
    },
    CoreCode {
        code: ErrorCode::ReplayNotRecorded,
        meaning: "in a replay the plugin called a service that the recording has no call of at this point; a replay runs nothing real",
        fix: "add the call with its answer to the recording, or record the scenario again with recording.start and recording.stop",
    },
    CoreCode {
        code: ErrorCode::AgentControlApiOff,
        meaning: "the person asked WebCyclone to start an agent in its terminal, and its control API does not run: the setting `app.control-api` is false, or the API could not start, so the agent could not reach WebCyclone",
        fix: "the person turns `app.control-api` on in the settings of WebCyclone, or acts on the message about the API, then starts the agent again",
    },
    CoreCode {
        code: ErrorCode::AgentSessionNotWritten,
        meaning: "the folder WebCyclone writes for the session of an agent it starts — the skill, the pages, the server of MCP — could not be written in its data directory",
        fix: "the person acts on what the message says about the disk, then starts the agent again; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error, and the person starts the agent again in a minute",
    },
    // The port of a plugin to Rust (stage 6). The texts name no method that does not answer yet: the steps that make
    // the handlers name them.
    CoreCode {
        code: ErrorCode::PortNoProject,
        meaning: "the plugin has no `rust/` in its folder: it was never ported, so there are no sources in Rust to check or to turn on",
        fix: "port the plugin first with plugins.port: it writes the start of its version in Rust into `rust/src/` and gives the task of the port",
    },
    CoreCode {
        code: ErrorCode::PortNotPorted,
        meaning: "a handler of the version in Rust of the plugin is still the start WebCyclone wrote into `rust/src/lib.rs` when the port began: it answers this instead of doing what the handler of the TypeScript does, so a replay that reaches it differs",
        fix: "port the handler the message names from the snapshot of the TypeScript in `frozen/` — the comment above it says where it is —, or remove it and its line in `activate` when the default export of the TypeScript has no such method",
    },
    CoreCode {
        code: ErrorCode::PortUnwritable,
        meaning: "the project of the port could not be written into `rust/` of the folder of the plugin: the disk refused, or `rust` or `rust/src` there is a file or a link and not a folder of the plugin's own; nothing of the sources that were there was changed",
        fix: "make `rust/` and `rust/src/` folders of the plugin — remove a link or a file of that name — and ask the person to check that the folder can be written, then port the plugin again; when a program that protects the computer did not answer in time or refused, WebCyclone tried again by itself before this error: port it again in a minute",
    },
    CoreCode {
        code: ErrorCode::PortUncoveredHandlers,
        meaning: "no recording of the plugin calls a handler of its code, so no replay shows that its version in Rust does there what its TypeScript does; the version in Rust is not turned on, the TypeScript runs",
        fix: "record a scenario that reaches every handler the message names, with recording.start and recording.stop — a command with commands.execute, what a person does in a tool window with tool-windows.event, an event of the project by changing its files with your own tools; code actions only a person makes —, then turn the version in Rust on again. A recording covers a handler, not its branches: record every branch the work of the plugin depends on",
    },
    CoreCode {
        code: ErrorCode::PortToolchainMissing,
        meaning: "the compiler of Rust that WebCyclone builds ports with is not installed: it is downloaded once, only when a person allows it in WebCyclone, and the control API cannot allow it",
        fix: "ask the person to allow the download in WebCyclone and call again when it has ended; the plugin runs its TypeScript meanwhile",
    },
    CoreCode {
        code: ErrorCode::PortNoSandbox,
        meaning: "the sandbox of the system that every build of a port runs in is missing or refused its rules, so nothing was compiled: without it the sources of a port could read the files of the person while they compile",
        fix: "nothing to correct in the plugin: it runs its TypeScript, and no plugin is ported on this computer until the sandbox works; tell the person, who may report it",
    },
    CoreCode {
        code: ErrorCode::PortBuildFailed,
        meaning: "the sources in Rust of the plugin do not compile — the messages of the compiler are in the answer, with their places in `rust/src/` —, or, as an error of the call, the build could not run: the disk or the data directory of WebCyclone",
        fix: "correct the sources at the places the messages of the compiler name, then check them again with plugins.port-check; as an error of the call, check the disk and repeat",
    },
    CoreCode {
        code: ErrorCode::PortBuildStopped,
        meaning: "the build of the sources in Rust used more than 60 seconds of the processor or 1 GiB of memory, or ran 10 minutes on the clock, and was stopped; the message says which: past the processor or the memory it is usually a macro that expands without end or a loop in a constant",
        fix: "past the processor or the memory: find the recursion of macros or the loop in a constant in `rust/src/` and remove it, then check the sources again with plugins.port-check; past the clock: the computer is busy, repeat later",
    },
    CoreCode {
        code: ErrorCode::PortReplayDiffers,
        meaning: "the version in Rust was built, and its replay of the recordings of the plugin differs from them: it is not turned on, the TypeScript runs",
        fix: "read each difference — `place` names the file of the recording, the call into the plugin and the call of a service — and make the sources in Rust do what the TypeScript did there; repeat the texts of the plugin's own errors word for word; then turn the version in Rust on again",
    },
    CoreCode {
        code: ErrorCode::PortRecordingOfOtherCode,
        meaning: "the frozen TypeScript of the plugin, the specification of its version in Rust, does not replay a recording as it was recorded: the recording was made on other code than this snapshot — a draft changed for it, a file written by hand —, and nothing is checked against it: the version in Rust is not replayed nor turned on, the TypeScript runs",
        fix: "`plugins.test` shows where the frozen TypeScript differs from each recording `refused` names; if the recording is of behaviour the plugin no longer has, delete its file `recordings/<name>.json` from the folder of the plugin and commit it (`changes.commit` with `plugin`), then record the scenario again on this snapshot; then turn the version in Rust on again",
    },
    CoreCode {
        code: ErrorCode::PortStale,
        meaning: "the version in Rust was checked against another snapshot of the TypeScript, or its sources were edited since: it does not run, the TypeScript does",
        fix: "call plugins.port — it freezes a draft and writes the task anew; the sources in `rust/src/` stay —, correct the sources where the task, plugins.port-check and the replay say, then turn the version in Rust on with plugins.port-activate; this works whatever changed: the sources, the snapshot, the plugin unfrozen, the version of the contract",
    },
    CoreCode {
        code: ErrorCode::PortOtherContract,
        meaning: "the version in Rust was built for another version of the contract of plugins than this WebCyclone takes: it does not run, the TypeScript does",
        fix: "call plugins.port — it freezes a draft and writes the task anew; the sources in `rust/src/` stay —, correct the sources where the task, plugins.port-check and the replay say, then turn the version in Rust on with plugins.port-activate; this works whatever changed: the sources, the snapshot, the plugin unfrozen, the version of the contract",
    },
    CoreCode {
        code: ErrorCode::PortFellBack,
        meaning: "the version in Rust of the plugin failed in its work — a panic, the limit of the time or of the memory of a call — and WebCyclone went back to its TypeScript by itself, without a restart; what the plugin kept in memory is lost, and the version in Rust is not turned on again by itself",
        fix: "read the reason in `port.reason` of plugins.list or plugins.port-info, with its place in `rust/src/`. The call that failed was in no recording, or the gate would have refused it: record it first — recording.start, the same call, which the TypeScript answers now, recording.stop. Then by the code of the reason: `plugin.trap` — return an `Err` where the panic was; `call.timeout` — do the work in parts between calls of services; `plugin.out-of-memory` — keep less. Check with plugins.port-check and turn it on with plugins.port-activate; until then the port is `fell-back`, and `stale` once `rust/src/` changed",
    },
    CoreCode {
        code: ErrorCode::PluginModuleRefused,
        meaning: "the compiled module of the version in Rust of the plugin does not fit this WebCyclone: it is damaged, was changed after the build, or is not a module of a plugin; the plugin runs its TypeScript",
        fix: "turn the version in Rust on again with plugins.port-activate: it builds the module anew from the sources in `rust/src/` and replays the recordings against it",
    },
];

/// Every code with its texts, by code.
pub fn every() -> Vec<Explained> {
    let mut every: Vec<Explained> = ABOUT
        .iter()
        .map(|about| Explained {
            code: about.code.as_str(),
            place: Some(about.place),
            meaning: about.meaning,
            fix: about.fix,
        })
        .chain(CORE.iter().map(|core| Explained {
            code: core.code.as_str(),
            place: None,
            meaning: core.meaning,
            fix: core.fix,
        }))
        .chain(OTHER.iter().map(|other| Explained {
            code: other.code,
            place: None,
            meaning: other.meaning,
            fix: other.fix,
        }))
        .collect();
    every.sort_by(|a, b| a.code.cmp(b.code));
    every
}

/// What is wrong with the tables: a code of the core in none or in two, a code in two tables, a text an agent could
/// not use. One line each.
pub fn problems() -> Vec<String> {
    let mut problems = Vec::new();
    for code in ErrorCode::ALL {
        let about = ABOUT.iter().filter(|about| about.code == code).count();
        let core = CORE.iter().filter(|core| core.code == code).count();
        match about + core {
            0 => problems.push(format!(
                "{}: a code of the core without its explanation: add it to CORE in crates/control_api/src/codes.rs",
                code.as_str()
            )),
            1 => {}
            _ => problems.push(format!("{}: explained twice", code.as_str())),
        }
    }
    let every = every();
    for pair in every.windows(2) {
        if pair[0].code == pair[1].code {
            problems.push(format!("{}: in two tables", pair[0].code));
        }
    }
    for explained in &every {
        for (what, text) in [("meaning", explained.meaning), ("fix", explained.fix)] {
            if let Some(problem) = text_problem(text) {
                problems.push(format!("{}: its {what} {problem}", explained.code));
            }
        }
    }
    problems
}

/// Why a text of the list is not for an agent: empty, more than one line, or about the sources.
pub fn text_problem(text: &str) -> Option<&'static str> {
    if text.trim().is_empty() {
        return Some("is empty");
    }
    if text.contains('\n') {
        return Some("is more than one line");
    }
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let of_sources = ["docs/decisions", "crates/", ".wit"]
        .iter()
        .any(|part| lower.contains(part))
        // Not `rust`: an agent ports a plugin to Rust (stage 6, docs/decisions/0124).
        || [
            "wasmtime",
            "quickjs",
            "intellij",
            "webstorm",
            "jetbrains",
        ]
        .iter()
        .any(|word| words.contains(word));
    if of_sources {
        return Some("speaks of the sources or of other products");
    }
    let requirement = text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .any(|word| {
            word.split_once('-').is_some_and(|(area, number)| {
                area.len() == 2
                    && area.chars().all(|c| c.is_ascii_uppercase())
                    && !number.is_empty()
                    && number.chars().all(|c| c.is_ascii_digit())
            })
        });
    requirement.then_some("names a requirement of the specification")
}
