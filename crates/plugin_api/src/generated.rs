//! Generated from `crates/plugin_api/wit` (AR-2). Do not edit: change the WIT files and run
//! `sh scripts/update-plugin-api.sh`.
//!
//! The plugin API of WebCyclone: the only description of the contract between the core and a
//! plugin (AR-2). Rust types and traits are generated from these files
//! (`docs/decisions/0007`); since stage 4 the bindings of the WASM host and the TypeScript types of
//! the SDK come from the same files.
//!
//! One API, two trust levels: built-in plugins call it inside the process, third-party plugins are
//! WASM components (stage 4). What a plugin adds is described with data in its manifest
//! (`manifest.contribution`); the core calls the handlers below and draws everything itself (AR-5).
//!
//! Rules that hold for the whole API:
//!
//! - Ids. A plugin id is one or more segments joined with dots; a segment is lowercase letters,
//!   digits and single dashes and starts with a letter: `themes`, `acme.hello`. The id of a
//!   contribution is the plugin id, a dot and one or more segments: `acme.hello.greet`. So the id of
//!   a plugin does not continue the id of another registered plugin, nor the other way round:
//!   `acme` and `acme.hello` cannot be registered together, `acme.hello` and `acme.bye` can.
//! - Texts. What a user reads is a key of the plugin's string resources (`manifest.strings`), never
//!   a literal. Names that come from data, such as file names in a tree, are passed as they are.
//! - Positions have one unit: a line and UTF-16 code units, see `text`. Paths: see `documents`.
//! - What a plugin does with a service belongs to a contribution, which is named in the call: the status
//!   of a status item, the diagnostics of a language provider, a process. It ends with the contribution.
//! - Functions marked `async` may take time. The core never waits for them while it handles input
//!   or draws a frame (AR-4). The other functions answer at once from memory.
//! - Handlers have limits: 50 ms for an event, 5 s for a command or a content request, more for a
//!   request where it says so. A call that takes longer is cancelled and ends with an error. Events
//!   reach a plugin one at a time in the order they happened: the next one comes when nothing is left of
//!   the handler of the last one, after a timeout too. Commands and requests may run at the same time.
//! - Events do not pile up. While one is handled, changes of the same document are joined, and so are
//!   changes of files. When more than 1000 events wait, when a handler does not return, and when it
//!   does not end within its limit or panics, the plugin gets one event that says that some are lost
//!   (`document-event.lost`, `project-event.rescan`) and takes what it needs from the services.
//! - Requests to a language provider, and commands of a plugin that listens to documents, keep their place
//!   among the events: they start when the events before them are handled, and the next event waits until
//!   the handler has reached its first `await`.
//! - A request to a language provider or a search source that is not needed any more is cancelled: its
//!   future is dropped at its next `await`, and it is not started if it has not begun. That is not an
//!   error of the plugin.
//! - Handlers do not block their threads. The ones of a plugin may take two threads at the same time,
//!   or one on a machine with one or two processors; a handler that waits at an `await` takes none.
//!   A call whose handler cannot be started within 5 s ends with an error without being started, and
//!   while the handler of an event does not return, so do the events after it.
//! - After a plugin is removed none of its handlers is started: calls that have not begun end with an
//!   error.
//! - Permissions (PL-14) are checked where a call of a third-party plugin enters the host, before
//!   it reaches a service. Stage 4 adds the check; the functions that need it are marked below.
//!
//! Versions follow semver (PL-4). Before 1.0 a minor version may break the contract; what changed and
//! how to migrate is in `crates/plugin_api/CHANGELOG.md`.

/// Version of the API (PL-4).
pub const VERSION: &str = "0.2.0";

/// Extension point "background tasks": work that takes longer than a command may and that nobody waits
/// for, such as the conversation with a process. Built-in plugins only.
pub mod background {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct BackgroundTask {
        pub id: String,
        /// The core starts the task when the plugin is registered.
        pub at_start: bool,
    }

    pub trait Background: Send + Sync + 'static {
        /// Starts a task of the plugin and returns at once. If it runs already, it is run once more after it
        /// ends, however many times it was started meanwhile.
        fn start(&self, task: String) -> Result<(), super::errors::ApiError>;
        fn sleep(&self, milliseconds: u32) -> crate::BoxFuture<'_, ()>;
    }
}

/// What a plugin with background tasks implements.
pub mod background_handler {
    pub trait BackgroundHandler: Send + Sync + 'static {
        /// Runs a task. There is no limit of time, but the rules for threads hold: work that takes long gives
        /// its thread back at an `await` now and then. When the contribution is removed, the future is dropped
        /// at its next `await`.
        fn run(&self, task: String) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// What a plugin with commands implements.
pub mod command_handler {
    pub trait CommandHandler: Send + Sync + 'static {
        /// Runs a command of this plugin. The core has checked the arguments against the parameters.
        /// The limit is 5 s.
        fn run(
            &self,
            command: String,
            args: Vec<super::commands::Argument>,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "commands": actions with a stable id that Find Action, shortcuts and other
/// plugins run.
pub mod commands {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Parameter {
        /// Not blank, unique in the command.
        pub name: String,
        pub kind: super::values::ValueKind,
        pub required: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Command {
        pub id: String,
        /// Key of the title in the string resources.
        pub title_key: String,
        /// When the command is available; absent means always. See `keymap.key-binding.context` for
        /// the syntax. Where it is not, Find Action shows it as inactive and its keys are free for the
        /// next binding.
        pub condition: Option<String>,
        /// A command with required parameters is run by other code only: Find Action and shortcuts
        /// have nothing to pass.
        pub parameters: Vec<Parameter>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Argument {
        pub name: String,
        pub value: super::values::Value,
    }

    pub trait Commands: Send + Sync + 'static {
        /// Starts a command of any plugin or of the core and returns without waiting for it to end. A command of
        /// a plugin with a `document-listener` is run when the plugin has handled the events that came before
        /// it, and the next event comes after the handler has reached its first `await`. The
        /// error says why the command was not started: it is unknown or the arguments do not fit. What
        /// the handler returns goes to the accounting of the plugin that owns the command; an error is
        /// shown to the user too.
        ///
        /// The core registers its own commands the same way. The ones a plugin may rely on in 0.2:
        ///
        /// - `editor.open-file`, parameter `path: text` (see `documents`): opens a file in an editor tab. The
        ///   optional parameters `line`, `character`, `end-line` and `end-character`, all `integer`, are a
        ///   range (see `text`): it is selected, with the caret at its start. `line` is required for the other
        ///   ones, `end-line` for `end-character`; `character` and `end-character` are 0 when absent; without
        ///   `end-line` nothing is selected;
        /// - `ui.select-theme`, parameter `theme: text`: switches to the theme with this id;
        /// - `app.trust-project`: asks the user whether the project is trusted (SEC-2).
        ///
        /// PL-14: a permission check for commands that act on files or processes goes here (stage 4).
        fn execute(
            &self,
            command: String,
            args: Vec<Argument>,
        ) -> Result<(), super::errors::ApiError>;
    }
}

/// What is wrong with the code. The editor and the window Problems show it.
pub mod diagnostics {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct RelatedPlace {
        pub location: super::languages::Location,
        /// In the language of the provider.
        pub message: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Severity {
        Error,
        Warning,
        Information,
        /// Not shown among the problems, only in the editor.
        Hint,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum DiagnosticTag {
        /// The code is not used: the editor fades it.
        Unnecessary,
        /// The editor strikes it out.
        Deprecated,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Diagnostic {
        pub range: super::text::Range,
        pub severity: Severity,
        /// In the language of the provider.
        pub message: String,
        /// `2304`
        pub code: Option<String>,
        /// Who found it, for showing: `ts`.
        pub source: Option<String>,
        pub tags: Vec<DiagnosticTag>,
        /// Other places that explain it.
        pub related: Vec<RelatedPlace>,
    }

    pub trait Diagnostics: Send + Sync + 'static {
        /// Replaces everything that the provider published about the file; an empty list takes it back.
        /// `provider` is the id of a language provider; when it is removed, so is what it published. `version`
        /// is the one of the open document the ranges belong to; an older one than published before is
        /// ignored. Of more than 10 000 diagnostics of a file the first ones are kept.
        fn publish(
            &self,
            provider: String,
            path: String,
            version: Option<u32>,
            diagnostics: Vec<Diagnostic>,
        ) -> Result<(), super::errors::ApiError>;
    }
}

/// What a plugin with a `document-listener` implements.
pub mod document_handler {
    pub trait DocumentHandler: Send + Sync + 'static {
        /// Event: something happened to a document in one of the languages of the listener. The limit is
        /// 50 ms. The documents that are open when the plugin is registered are in
        /// `documents.open-documents`.
        fn event(
            &self,
            event: super::documents::DocumentEvent,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// The files that are open in the editor and the texts of files.
///
/// A path here and everywhere else in the API names a file: relative to the root of the project, with
/// `/` between the names and without `.` and `..`, or, for a file outside of the project, absolute, as
/// the system writes it. A plugin may pass the absolute path of a file of the project too, also through
/// a symbolic link to the root; the core always gives the relative one.
///
/// The language of a document is one of `typescript`, `typescriptreact`, `javascript`,
/// `javascriptreact`, `json`, `jsonc`, `css`, `scss`, `html`, `markdown` and `plaintext`, which is
/// everything else.
///
/// PL-14: the permission to read and to change files is checked here (stage 4).
pub mod documents {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Indentation {
        /// Columns.
        pub size: u32,
        pub tabs: bool,
    }

    /// An open file.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Document {
        pub path: String,
        pub language: String,
        /// Grows with every change of the text. A path never gets the same version twice while the
        /// application runs, also when the file is closed and opened again.
        pub version: u32,
        /// How the file is indented: what `.editorconfig` and the settings say.
        pub indentation: Indentation,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DocumentText {
        pub version: u32,
        pub text: String,
    }

    /// The change of a text from one version to another. Changes are joined while the plugin handles an
    /// earlier event, so the versions may be more than one apart.
    ///
    /// A plugin with a copy of the text compares the versions. `version` not newer than its copy: it has
    /// the change already, because `text` gave it. `previous-version` other than the one of its copy: it
    /// missed something and takes the text anew.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DocumentChange {
        pub path: String,
        pub previous_version: u32,
        pub version: u32,
        /// One after another: each range is in the text that the edits before it left. Absent when there
        /// are too many of them: take the text with `text`.
        pub edits: Option<Vec<super::text::TextEdit>>,
    }

    /// Something that happened to an open document, see `document-handler.event`.
    ///
    /// When its file gets another name on the disk, the document is closed and opened with that name; when
    /// the file is deleted, the document stays open, with changes that are not saved.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum DocumentEvent {
        /// It is open now. `text` gives its text.
        Opened(Document),
        Changed(DocumentChange),
        /// It is indented in another way now. The text is the same.
        IndentationChanged(Document),
        /// Its text is on the disk now.
        Saved(Document),
        /// The payload is the path.
        Closed(String),
        /// Some events did not reach the plugin: too many were waiting or a handler did not end in time.
        /// What is open is in `open-documents`, the texts are in `text`.
        Lost,
    }

    /// The edits of one file. All ranges are in the same text, the one before the edits; the edits do not
    /// overlap. Insertions at the same position are made in the order of the list, and before a replacement
    /// that starts there.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DocumentEdits {
        pub path: String,
        /// The version of the open document the ranges belong to: if it is another one by now or the file is
        /// not open any more, the edits are refused (`documents.stale`). Absent when they belong to the text
        /// on the disk: if the file is open and has changes that are not saved, the edits are refused too.
        pub version: Option<u32>,
        pub edits: Vec<super::text::TextEdit>,
    }

    /// Where the user is.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ActiveEditor {
        pub path: String,
        pub version: u32,
        /// Empty when nothing is selected.
        pub selection: super::text::Range,
        /// The end of the selection that moves.
        pub caret: super::text::Position,
    }

    pub trait Documents: Send + Sync + 'static {
        fn open_documents(&self) -> Vec<Document>;
        /// The editor that has the focus, or had it last.
        fn active(&self) -> Option<ActiveEditor>;
        /// The current text of an open document, with changes that are not saved; absent if it is not open.
        /// It is never older than the last event that the plugin got about the document. Its line breaks may
        /// be other ones than the file has; positions are the same. A byte order mark is not a part of a text.
        fn text(&self, path: String) -> Option<DocumentText>;
        /// The text of any file: the current one of an open document, otherwise the one on the disk. Files
        /// that are not text (`documents.not-text`) or too big (`documents.too-big`) are refused. Edits of an
        /// open document are made for what `text` gives: it has the version too.
        fn read(
            &self,
            path: String,
        ) -> crate::BoxFuture<'_, Result<String, super::errors::ApiError>>;
        /// Changes several files at once, each of them listed once: all of them or, after an error, none. An
        /// open document is changed like by typing and stays unsaved; a file that is not open is changed on the
        /// disk. Returns when it is done: `text` and `read` give the new texts. It goes on when the call is
        /// dropped.
        ///
        /// The change is one step of undo. Taking it back in one file takes it back in the other ones whose text
        /// is still the one that the change left; the rest stays as it is, and the user is told.
        ///
        /// While the user composes a character with an input method, the editor cannot be changed
        /// (`documents.busy`).
        fn apply(
            &self,
            edits: Vec<DocumentEdits>,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "downloads": files that the application gets from a pinned place (SEC-3). Built-in
/// plugins only.
///
/// PL-14: the hosts a plugin may reach are in its manifest (stage 4).
pub mod downloads {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum DownloadContent {
        /// Stays as it is.
        File,
        /// Is unpacked.
        TarGz,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Download {
        pub id: String,
        /// Starts with `https://`.
        pub url: String,
        /// Of the file, in base64, as npm writes it: 88 characters.
        pub sha512: String,
        pub content: DownloadContent,
    }

    pub trait Downloads: Send + Sync + 'static {
        /// The absolute path of the directory with what was downloaded: the file or what was in the archive.
        /// Downloads it if it is not there. Nothing is unpacked or kept before the checksum is compared
        /// (`downloads.checksum`). It may take minutes: call it from a background task. A call that is dropped
        /// stops the download.
        fn fetch(
            &self,
            download: String,
        ) -> crate::BoxFuture<'_, Result<String, super::errors::ApiError>>;
        /// The same directory if it is downloaded already. Does not use the network.
        fn find(
            &self,
            download: String,
        ) -> crate::BoxFuture<'_, Result<Option<String>, super::errors::ApiError>>;
    }
}

pub mod errors {
    /// An error that a person or an agent can act on (AG-6). The texts are English diagnostics, not
    /// texts of the interface.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ApiError {
        /// Stable identifier of the kind of error, `<area>.<reason>`: `commands.unknown`.
        pub code: String,
        /// Where it happened: `plugin themes, command themes.toggle`.
        pub place: String,
        /// What happened.
        pub message: String,
        /// What was expected instead.
        pub expected: String,
        /// How to fix it.
        pub fix: String,
    }
}

pub mod icons {
    /// What a tool window or a button is for.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ActionIcon {
        Project,
        Structure,
        Problems,
        /// What was found, such as the usages of a name.
        Find,
        Search,
        Settings,
        Refresh,
        ExpandAll,
        CollapseAll,
        Previous,
        Next,
        Close,
    }

    /// What an icon stands for. Which picture it is, the core decides (UI-5).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Icon {
        /// The type of a file. The payload is its name or its path.
        File(String),
        Directory,
        Symbol(super::languages::SymbolKind),
        Severity(super::diagnostics::Severity),
        Action(ActionIcon),
    }
}

/// Extension point "key bindings": shortcuts of commands.
pub mod keymap {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Platform {
        Macos,
        Windows,
        Linux,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct KeyBinding {
        /// Id of the command, of this or any other plugin. A command that does not exist is not an
        /// error: the plugin that owns it may be absent.
        pub command: String,
        /// One or more keystrokes separated with spaces. A keystroke is modifiers and a key joined with
        /// dashes, all lowercase: `cmd-shift-a`, `ctrl-k ctrl-s`, `f5`. Modifiers: `ctrl`, `alt`,
        /// `shift`, `fn` and `cmd` (Command on macOS, Win on Windows, Super on Linux). A key is a single
        /// character, `f1` to `f35` or one of `backspace`, `back`, `delete`, `down`, `end`, `enter`,
        /// `escape`, `forward`, `home`, `insert`, `left`, `menu`, `pagedown`, `pageup`, `right`, `space`,
        /// `tab`, `up`.
        ///
        /// A modifier pressed and released twice in a row is written twice: `shift shift`. It is not a part of
        /// a chord.
        pub keys: String,
        /// Where the binding works; empty means everywhere.
        pub platforms: Vec<Platform>,
        /// When the binding works; absent means always. An expression over context keys the core sets:
        /// a key, `key == value`, `key != value`, `!`, `&&`, `||` and parentheses. Keys and values are
        /// ASCII letters, digits, `-`, `_` and `.`. `key != value` holds without the key too.
        ///
        /// The keys say what is focused. These are the ones a plugin may rely on:
        ///
        /// - `main-window`: the main window, whatever is focused in it, but not a palette over it;
        /// - `editor`: an editor tab;
        /// - `editor-language`: the language of the document in the editor tab, see `documents`:
        ///   `editor-language == typescript`;
        /// - `tool-window`: a tool window, the value is its id: `tool-window == project-tree.project`;
        /// - `tool-window-content`: what is in the tool window: `tree`, `list` or `text`.
        ///
        /// A binding without a condition, or with one that holds in a palette too, such as `!editor`,
        /// takes its keys from the palette: Enter, Escape, the arrows, letters. Add `main-window` to
        /// leave them to it: `main-window && !editor`.
        pub context: Option<String>,
    }
}

/// What a plugin with a `language-provider` implements: the functions of the features of its providers;
/// it answers the other ones with an error. `provider` is the id of the contribution.
///
/// The limit is 5 s for what is asked while the user types (`complete`, `resolve-completion`, `hover`,
/// `signatures`, `document-symbols`) and 30 s for the rest: where the user asked and waits, and the marks
/// of the lines, which are asked after a pause.
pub mod language_handler {
    pub trait LanguageHandler: Send + Sync + 'static {
        /// `trigger` is the character that the user typed; absent when the user asked or goes on typing a
        /// word.
        fn complete(
            &self,
            provider: String,
            place: super::languages::Place,
            trigger: Option<String>,
        ) -> crate::BoxFuture<'_, Result<super::languages::CompletionList, super::errors::ApiError>>;
        /// `data` is the one of an item of the last answer to `complete`.
        fn resolve_completion(
            &self,
            provider: String,
            document: super::documents::Document,
            data: String,
        ) -> crate::BoxFuture<
            '_,
            Result<super::languages::CompletionDetails, super::errors::ApiError>,
        >;
        fn hover(
            &self,
            provider: String,
            place: super::languages::Place,
        ) -> crate::BoxFuture<
            '_,
            Result<Option<super::languages::HoverText>, super::errors::ApiError>,
        >;
        fn signatures(
            &self,
            provider: String,
            place: super::languages::Place,
            reason: super::languages::SignatureReason,
        ) -> crate::BoxFuture<
            '_,
            Result<Option<super::languages::SignatureHelp>, super::errors::ApiError>,
        >;
        /// The usages include the declaration.
        fn locate(
            &self,
            provider: String,
            place: super::languages::Place,
            target: super::languages::Target,
        ) -> crate::BoxFuture<'_, Result<Vec<super::languages::Location>, super::errors::ApiError>>;
        /// Absent if there is nothing with a name.
        fn prepare_rename(
            &self,
            provider: String,
            place: super::languages::Place,
        ) -> crate::BoxFuture<
            '_,
            Result<Option<super::languages::RenameCheck>, super::errors::ApiError>,
        >;
        fn rename(
            &self,
            provider: String,
            place: super::languages::Place,
            new_name: String,
        ) -> crate::BoxFuture<'_, Result<super::languages::RenameAnswer, super::errors::ApiError>>;
        /// What can be done about the range; `kind` limits it to one kind.
        fn code_actions(
            &self,
            provider: String,
            document: super::documents::Document,
            range: super::text::Range,
            kind: Option<super::languages::CodeActionKind>,
        ) -> crate::BoxFuture<'_, Result<Vec<super::languages::CodeAction>, super::errors::ApiError>>;
        /// The edits of an action of the last answer to `code-actions`. The core applies them. Empty if the
        /// provider did it all with `documents.apply`.
        fn resolve_code_action(
            &self,
            provider: String,
            document: super::documents::Document,
            data: String,
        ) -> crate::BoxFuture<
            '_,
            Result<Vec<super::documents::DocumentEdits>, super::errors::ApiError>,
        >;
        /// The edits that format the document or a range of it, possibly none. Absent if the provider does not
        /// format it, or no range: the next one is asked. An error is the answer, unlike with the other
        /// functions: the document is not formatted in another style because of it, and the user is told.
        fn format(
            &self,
            provider: String,
            document: super::documents::Document,
            range: Option<super::text::Range>,
        ) -> crate::BoxFuture<'_, Result<Option<Vec<super::text::TextEdit>>, super::errors::ApiError>>;
        fn document_symbols(
            &self,
            provider: String,
            document: super::documents::Document,
        ) -> crate::BoxFuture<
            '_,
            Result<Vec<super::languages::DocumentSymbol>, super::errors::ApiError>,
        >;
        /// The marks of the declarations whose names start in `lines`, in the order of the lines; several on a
        /// line are possible, one of a kind. The core asks for the lines it shows and a few around them, after
        /// the text has not changed for a while, and again when the document or another file has changed.
        fn line_marks(
            &self,
            provider: String,
            document: super::documents::Document,
            lines: super::text::Range,
        ) -> crate::BoxFuture<'_, Result<Vec<super::languages::LineMark>, super::errors::ApiError>>;
    }
}

/// Extension point "language providers": what a plugin knows about the code in some languages. The core
/// asks, draws the answers and applies the edits. Built-in plugins only.
///
/// For a document the core asks the providers of its language that have the feature, in the order they
/// were registered, until one has something to say: an empty list or an absent value means that it has
/// not.
///
/// A request about a document reaches the plugin when the plugin has handled the events that came before
/// it, and the next event comes after the handler has reached its first `await`. So a plugin whose copy
/// of the document has another version than the request, or whose copies change while it waits, says so
/// with an error (`documents.stale`): the positions of an answer belong to the version in the request,
/// and edits are made for the versions the plugin had when it asked its server. When the answer is not
/// needed any more, the request is cancelled: the future of the handler is dropped at its next `await`,
/// and the answer goes nowhere.
pub mod languages {
    /// What a provider can be asked, a function of `language-handler` each.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Feature {
        /// `complete` and `resolve-completion`
        Completion,
        Hover,
        /// `signatures`
        Signatures,
        /// `locate` with `declaration`
        Declaration,
        /// `locate` with `implementation`
        Implementation,
        /// `locate` with `type-definition`
        TypeDefinition,
        /// `locate` with `usages`
        Usages,
        /// `prepare-rename` and `rename`
        Rename,
        /// `code-actions` and `resolve-code-action`
        CodeActions,
        /// `format`
        Formatting,
        /// `document-symbols`
        DocumentSymbols,
        /// `line-marks`. A provider with it has `implementation` too: a click on a mark of what is below asks
        /// `locate` with `implementation`.
        LineMarks,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct LanguageProvider {
        pub id: String,
        /// See `documents`. At least one.
        pub languages: Vec<String>,
        pub features: Vec<Feature>,
        /// Typing one of these characters asks for completions, as typing a name does; one character each.
        pub completion_triggers: Vec<String>,
        /// Typing one of these characters asks for the signature; one character each.
        pub signature_triggers: Vec<String>,
    }

    /// What the user asks about.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Place {
        pub document: super::documents::Document,
        pub position: super::text::Position,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Location {
        pub path: String,
        pub range: super::text::Range,
    }

    /// The user decides with the key how much of what is there already is replaced. Both ranges start at
    /// the same position and contain the caret.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CompletionEdit {
        pub new_text: String,
        /// What is replaced when the item is inserted: usually up to the caret.
        pub insert: super::text::Range,
        /// What is replaced when the item takes the place of what is there: usually up to the end of the word.
        pub replace: super::text::Range,
    }

    /// What is needed only for one item of the list.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CompletionDetails {
        /// Absent means the one of the item.
        pub detail: Option<String>,
        /// Markdown.
        pub documentation: Option<String>,
        /// Made together with the one of the item, such as an import. They do not overlap it.
        pub additional_edits: Vec<super::text::TextEdit>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct HoverText {
        /// Markdown.
        pub contents: String,
        /// What it is about; absent means the word at the position.
        pub range: Option<super::text::Range>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SignatureParameter {
        /// In the label of the signature.
        pub label: super::text::Span,
        /// Markdown.
        pub documentation: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Signature {
        pub label: String,
        /// Markdown.
        pub documentation: Option<String>,
        pub parameters: Vec<SignatureParameter>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SignatureHelp {
        /// Not empty.
        pub signatures: Vec<Signature>,
        /// The index of the one that is called.
        pub active_signature: u32,
        /// The index of the parameter at the caret, if there is one.
        pub active_parameter: Option<u32>,
    }

    /// Why the signature is asked for.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum SignatureReason {
        /// The user asked.
        Asked,
        /// The user typed this character, one of `signature-triggers`.
        Typed(String),
        /// The caret moved or the text changed while a signature is shown.
        Moved,
    }

    /// What `locate` looks for.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Target {
        Declaration,
        Implementation,
        TypeDefinition,
        Usages,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct RenameTarget {
        /// The name to change.
        pub range: super::text::Range,
        /// What the field for the new name shows first.
        pub placeholder: String,
    }

    /// What `prepare-rename` says. What the user reads is a text of the plugin's string resources.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum RenameCheck {
        Possible(RenameTarget),
        Refused(super::texts::Message),
    }

    /// What `rename` says.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum RenameAnswer {
        /// The edits that give it the new name. The core applies them.
        Edits(Vec<super::documents::DocumentEdits>),
        /// The name is not possible, and why.
        Refused(super::texts::Message),
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum CodeActionKind {
        QuickFix,
        Refactoring,
        OrganizeImports,
        /// Anything else about the whole file, such as "fix all".
        Source,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CodeAction {
        /// In the language of the provider.
        pub title: String,
        pub kind: CodeActionKind,
        /// The one that is suggested for the problem.
        pub preferred: bool,
        /// Of the provider, for `resolve-code-action`.
        pub data: String,
    }

    /// What a mark before the number of a line says about the declaration whose name is on the line (NAV-8).
    /// The ones below lead to `locate` with `implementation` at the name, the ones above to their targets.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum LineMarkKind {
        /// An interface, an abstract class or a member of them that is implemented below.
        Implemented,
        /// A class with classes below it, or a member of it that they override.
        Overridden,
        /// A member that implements a member of an interface or an abstract member above.
        Implements,
        /// A member that overrides a member of a class above.
        Overrides,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct LineMark {
        /// The name of the declaration: the mark is on its line, and a click puts the caret at its start.
        pub name: super::text::Range,
        pub kind: LineMarkKind,
        /// What the pointer over the mark shows.
        pub tooltip: super::texts::Message,
        /// For `implements` and `overrides`: the declarations above, the nearest ones, at least one. Empty for
        /// the others.
        pub targets: Vec<Location>,
    }

    /// What a name stands for. It decides the icon.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum SymbolKind {
        File,
        Directory,
        Module,
        Class,
        Interface,
        TypeAlias,
        Enum,
        EnumMember,
        Function,
        Method,
        Constructor,
        Property,
        Variable,
        Constant,
        TypeParameter,
        Keyword,
        /// Everything else.
        Text,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CompletionItem {
        pub label: String,
        pub kind: SymbolKind,
        /// Shown after the label: a signature, a type.
        pub detail: Option<String>,
        /// Shown at the end of the row: the module it comes from.
        pub origin: Option<String>,
        /// What is compared with the word before the caret; absent means the label.
        pub filter_text: Option<String>,
        /// The items are ordered by it; absent means the label.
        pub sort_text: Option<String>,
        /// What is inserted; absent means the label in the place of the word at the caret.
        pub edit: Option<CompletionEdit>,
        /// The one the provider recommends.
        pub preselected: bool,
        pub deprecated: bool,
        /// Of the provider, for `resolve-completion`.
        pub data: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CompletionList {
        pub items: Vec<CompletionItem>,
        /// There are more: ask again when the user types on. Otherwise the core filters this list.
        pub incomplete: bool,
    }

    /// The symbols are listed before the ones inside them.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DocumentSymbol {
        pub name: String,
        /// Shown after the name: a signature.
        pub detail: Option<String>,
        pub kind: SymbolKind,
        /// How many symbols it is inside of.
        pub depth: u32,
        /// The whole symbol.
        pub range: super::text::Range,
        /// Its name: where the caret goes.
        pub selection: super::text::Range,
    }
}

/// Extension points "document listeners" and "project listeners": which events a plugin is told about.
pub mod listeners {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DocumentListener {
        /// The languages of the documents, see `documents`; empty means all of them.
        pub languages: Vec<String>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct ProjectListener {
        /// Whether the plugin is told about changes of files. It is told about the rest anyway.
        pub file_changes: bool,
    }
}

/// What the core knows about a plugin before it runs any of its code (PL-2, PL-3). A built-in plugin
/// fills the record in; for a third-party plugin the host reads it from `plugin.toml` (stage 4), so
/// this interface is not a part of the world.
pub mod manifest {
    /// What a plugin adds, one case per extension point. Which trust level a point needs is decided
    /// by the core; in 0.2 language providers, background tasks, processes and downloads are for built-in
    /// plugins only.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Contribution {
        Command(super::commands::Command),
        KeyBinding(super::keymap::KeyBinding),
        Setting(super::settings::Setting),
        ToolWindow(super::tool_windows::ToolWindow),
        Theme(super::themes::Theme),
        MenuItem(super::menus::MenuItem),
        DocumentListener(super::listeners::DocumentListener),
        ProjectListener(super::listeners::ProjectListener),
        LanguageProvider(super::languages::LanguageProvider),
        SearchSource(super::search::SearchSource),
        StatusItem(super::status_bar::StatusItem),
        Notification(super::notifications::Notification),
        BackgroundTask(super::background::BackgroundTask),
        Process(super::processes::Process),
        Download(super::downloads::Download),
    }

    /// The texts of the plugin in one language.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct StringResource {
        /// `en`, `pt-BR`.
        pub locale: String,
        /// TOML: tables and strings. The key of a text is its path: `commands.greet`. A key is given once.
        pub toml: String,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Manifest {
        pub id: String,
        /// Key of the name of the plugin in the string resources: the settings and the list of plugins show it.
        pub name_key: String,
        /// Version of the plugin, semver.
        pub version: String,
        /// Version of this API the plugin is written for, semver. The core accepts the plugin when its
        /// own version is compatible: `0.1.2` works with 0.1.2 and later 0.1.x, `1.2.0` with 1.2.0 and
        /// later 1.x.
        pub api_version: String,
        pub contributions: Vec<Contribution>,
        /// English is required. What the plugin shows is not blank in any language.
        pub strings: Vec<StringResource>,
    }
}

/// Extension point "menu items": commands in the menus that the right button opens (PL-5).
pub mod menus {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Menu {
        Editor,
        /// The payload is the id of the window.
        ToolWindow(String),
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct MenuItem {
        /// Of any plugin or of the core. A command that does not exist is not an error: the plugin that owns it
        /// may be absent, and the item is not shown. Where the command is not available, the item is inactive.
        ///
        /// In the menu of a tool window a command that has the parameter `element` of the kind `text` gets the
        /// id of the node or the list item that the menu was opened for. No other parameter may be required.
        pub command: String,
        pub menu: Menu,
        /// Items of one group are together; the groups with smaller numbers come first. The ones of the core
        /// are tens: 10, 20 and so on.
        pub group: i32,
        /// The items of a group with smaller numbers come first, then the ones that were added earlier.
        pub order: i32,
    }
}

/// Extension point "notifications": messages that the user can act on (PL-9).
pub mod notifications {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct NotificationAction {
        /// Key of the title in the string resources.
        pub title_key: String,
        /// Run without arguments when the user presses the button, which also hides the notification. A
        /// command of any plugin or of the core.
        pub command: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Notification {
        pub id: String,
        pub severity: super::diagnostics::Severity,
        /// Key of the text in the string resources.
        pub text_key: String,
        /// The buttons, the main one first.
        pub actions: Vec<NotificationAction>,
    }

    pub trait Notifications: Send + Sync + 'static {
        /// Shows the notification until the user closes it or `hide` is called; if it is shown already, with
        /// these arguments from now on. The arguments replace `%{name}` in the text. Returns at once.
        fn show(
            &self,
            notification: String,
            arguments: Vec<super::texts::MessageArgument>,
        ) -> Result<(), super::errors::ApiError>;
        fn hide(&self, notification: String) -> Result<(), super::errors::ApiError>;
    }
}

/// Extension point "processes": other programs. Built-in plugins only.
///
/// A process belongs to a contribution. When that is removed and when the application quits, the core
/// closes the input of the process and 50 ms later kills it.
///
/// PL-14: the list of commands the plugin may run goes to the contribution (stage 4).
pub mod processes {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Process {
        pub id: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct EnvironmentVariable {
        pub name: String,
        pub value: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ProcessCommand {
        /// The path of the program, see `documents`, or a name without separators, which is looked for in
        /// the directories of `PATH`.
        pub program: String,
        pub arguments: Vec<String>,
        /// Absent means `project.root`.
        pub directory: Option<String>,
        /// Added to the environment of the application.
        pub environment: Vec<EnvironmentVariable>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ProcessOutput {
        /// Bytes of the standard output, at most 64 KiB.
        Standard(Vec<u8>),
        /// Bytes of the error output, at most 64 KiB.
        Error(Vec<u8>),
        /// The last one: everything the process wrote was read. The payload is the exit code; there is none
        /// when the process was killed.
        Exited(Option<i32>),
    }

    pub trait Processes: Send + Sync + 'static {
        /// Starts a program and returns the number of the process. `process` is the id of the contribution.
        ///
        /// While the project is not trusted, a program inside of it is not started (`processes.untrusted`).
        /// That another program does not run the code of the project is up to the plugin. A call that is
        /// dropped leaves no process behind.
        fn start(
            &self,
            process: String,
            command: ProcessCommand,
        ) -> crate::BoxFuture<'_, Result<u32, super::errors::ApiError>>;
        /// Puts bytes into the queue of the input of the process and returns at once. When more than 16 MiB
        /// are waiting there, nothing is added (`processes.queue-full`): the process does not read.
        fn write(&self, process: u32, data: Vec<u8>) -> Result<(), super::errors::ApiError>;
        /// Closes the input of the process when what is in the queue is written.
        fn close_input(&self, process: u32) -> Result<(), super::errors::ApiError>;
        /// The next part of what the process writes, in order for each of the two outputs. Waits until there
        /// is one. While the plugin does not read, the core keeps a little of it and the process waits; a call
        /// that is dropped loses nothing. After `exited` there is nothing to read (`processes.ended`).
        fn read(
            &self,
            process: u32,
        ) -> crate::BoxFuture<'_, Result<ProcessOutput, super::errors::ApiError>>;
        /// Ends the process by force. Returns at once; `read` gives `exited` when it is gone. The rest of the
        /// output need not be read: the core forgets the process when it is gone. Does nothing to a process
        /// that has ended.
        fn kill(&self, process: u32) -> Result<(), super::errors::ApiError>;
    }
}

/// The open project.
pub mod project {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum EntryKind {
        File,
        Directory,
        /// A socket, a device, a broken symbolic link.
        Other,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DirectoryEntry {
        pub name: String,
        /// For a symbolic link it is the kind of what the link points to.
        pub kind: EntryKind,
        pub symbolic_link: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ChangeKind {
        /// For a directory its contents are new too.
        Created,
        Changed,
        /// For a directory its contents are gone too.
        Deleted,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FileChange {
        pub path: String,
        pub kind: ChangeKind,
    }

    /// Something that happened to the project, see `project-handler.event`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ProjectEvent {
        /// Whether the project is trusted now.
        TrustChanged(bool),
        /// Files and directories changed on the disk, whoever changed them. What is inside `.git` is left
        /// out. The plugin may have seen some of it already.
        FilesChanged(Vec<FileChange>),
        /// Too much changed to list it, or some events did not reach the plugin: look again at these files
        /// and directories, at the directories with everything in them. Empty means the whole project, and
        /// `is-trusted` too.
        Rescan(Vec<String>),
    }

    pub trait Project: Send + Sync + 'static {
        /// The absolute path of the root without symbolic links, as the system writes it: the one to tell other
        /// programs. The core recognizes a file of the project by this path and by the one that the project
        /// was opened with.
        fn root(&self) -> crate::BoxFuture<'_, String>;
        /// The entries of a directory of the project, without its subdirectories' content, in no particular
        /// order. The root is the empty path. Entries whose names are not Unicode are left out.
        ///
        /// PL-14: the permission to read files is checked here (stage 4).
        fn read_directory(
            &self,
            path: String,
        ) -> crate::BoxFuture<'_, Result<Vec<DirectoryEntry>, super::errors::ApiError>>;
        /// Whether the user said that the project is trusted (SEC-2). A plugin runs nothing that the project
        /// brings, such as its programs and its scripts, while it is not. The command `app.trust-project`
        /// asks the user.
        fn is_trusted(&self) -> bool;
    }
}

/// What a plugin with a `project-listener` implements.
pub mod project_handler {
    pub trait ProjectHandler: Send + Sync + 'static {
        /// Event: something happened to the project. The limit is 50 ms.
        fn event(
            &self,
            event: super::project::ProjectEvent,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "search sources": where the results of Search Everywhere and of Find in Files come
/// from.
pub mod search {
    /// The tabs of Search Everywhere. Find in Files asks the sources of the kind `text`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum SearchKind {
        Files,
        Symbols,
        Actions,
        Text,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SearchSource {
        pub id: String,
        pub kind: SearchKind,
    }

    /// For the kind `text`; the other ones match the way they think best.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SearchOptions {
        /// Only inside of this directory, see `documents`. Absent means the whole project.
        pub directory: Option<String>,
        pub match_case: bool,
        pub whole_word: bool,
        pub regular_expression: bool,
        /// Masks of file names, such as `*.ts`; one that starts with `!` leaves files out. Empty means
        /// every file.
        pub files: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SearchQuery {
        /// For `search.add`.
        pub run: u32,
        /// What the user typed. Not empty; only for the kind `text` it may be nothing but spaces.
        pub text: String,
        /// How many results are needed. Of more than that the ones that were added first are kept: a source
        /// whose results differ in rank adds the best ones first.
        pub limit: u32,
        pub options: SearchOptions,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct CommandTarget {
        /// The id of the command.
        pub command: String,
        pub arguments: Vec<super::commands::Argument>,
    }

    /// What choosing a result does.
    #[derive(Clone, Debug, PartialEq)]
    pub enum SearchTarget {
        /// Opens the file. The payload is the path.
        File(String),
        /// Opens the file at a place. The preview shows it too.
        Location(super::languages::Location),
        /// Runs the command.
        Command(CommandTarget),
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct SearchResult {
        /// The name of the file or of the symbol, the title of the action, the line of the text. Of more than
        /// 500 UTF-16 code units a part is shown, with the first match in it.
        pub label: String,
        /// The parts of the label that match, in order.
        pub matches: Vec<super::text::Span>,
        /// Shown after the label: the directory, the symbol it is in.
        pub detail: Option<String>,
        pub icon: Option<super::icons::Icon>,
        /// Of the results of a source the ones with a bigger rank come first, whenever they were added;
        /// then the ones that were added earlier.
        pub rank: i32,
        pub target: SearchTarget,
    }

    pub trait Search: Send + Sync + 'static {
        /// Adds results to a search that runs, at most 1000 at once. The answer says whether more are needed:
        /// not when there are enough of them and not when the search is cancelled. Results that are not needed
        /// are dropped. Returns at once.
        fn add(
            &self,
            run: u32,
            results: Vec<SearchResult>,
        ) -> Result<bool, super::errors::ApiError>;
    }
}

/// What a plugin with search sources implements.
pub mod search_handler {
    pub trait SearchHandler: Send + Sync + 'static {
        /// Looks for the query and adds the results with `search.add` as it finds them. Ends when there are no
        /// more. A search that is not needed any more is cancelled: the future is dropped at its next `await`
        /// and `search.add` answers no. The limit is 60 s.
        fn search(
            &self,
            source: String,
            query: super::search::SearchQuery,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "settings": the schema of what a plugin lets its user configure.
pub mod settings {
    #[derive(Clone, Debug, PartialEq)]
    pub struct SettingChoice {
        /// Has the kind of the setting.
        pub value: super::values::Value,
        /// Key of its name in the string resources.
        pub title_key: String,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Setting {
        /// Also the place in the settings file: `themes.current` is `current` in the table `[themes]`.
        pub key: String,
        pub kind: super::values::ValueKind,
        /// Has the kind `kind`.
        pub default: super::values::Value,
        /// Key of the description in the string resources.
        pub description_key: String,
        /// The values it may have, `default` among them; empty means any. A value in a settings file that is
        /// not one of them is not used.
        pub choices: Vec<SettingChoice>,
    }

    pub trait Settings: Send + Sync + 'static {
        /// The current value of a setting of any plugin or of the core.
        ///
        /// PL-14: what a third-party plugin may read is checked here (stage 4).
        fn get(&self, key: String) -> Result<super::values::Value, super::errors::ApiError>;
    }
}

/// What a plugin that reacts to changes of its settings implements.
pub mod settings_handler {
    pub trait SettingsHandler: Send + Sync + 'static {
        /// Event: the value of a setting of this plugin changed. The limit is 50 ms.
        fn changed(
            &self,
            key: String,
            value: super::values::Value,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "status items": texts in the status bar (PL-9, UI-7).
pub mod status_bar {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Side {
        Left,
        Right,
    }

    /// Nothing is shown until the plugin calls `update`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct StatusItem {
        pub id: String,
        pub side: Side,
        /// Of the items of one side the ones with a smaller number are closer to the edge of the window; the
        /// ones of the core are tens: 10, 20 and so on.
        pub order: i32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum StatusLevel {
        Normal,
        /// Something is going on: the core shows that it is.
        Busy,
        Warning,
        Error,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Status {
        pub text: super::texts::Message,
        /// Shown when the pointer is over the item.
        pub tooltip: Option<super::texts::Message>,
        pub level: StatusLevel,
        /// Run when the user presses the item.
        pub command: Option<String>,
    }

    pub trait StatusBar: Send + Sync + 'static {
        /// Changes what the item shows; absent hides it. Returns at once.
        fn update(
            &self,
            item: String,
            status: Option<Status>,
        ) -> Result<(), super::errors::ApiError>;
    }
}

/// Places in a text.
///
/// There is one unit of positions in the whole API: a line and a column counted in UTF-16 code units,
/// both from zero. A line ends with `\n`, `\r\n` or a `\r` without a `\n` after it. It is the unit of
/// the Language Server Protocol and of the strings of JavaScript, and it stays the same when the
/// line breaks of a file are converted.
///
/// - A character outside the basic plane, such as most of the emoji, takes two units. A position
///   between the two is the position before the character.
/// - A column past the end of the line is the end of the line, before its line break. A line past the
///   end of the text is the end of the text.
pub mod text {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Position {
        pub line: u32,
        /// UTF-16 code units from the start of the line.
        pub character: u32,
    }

    /// From `start` up to and not including `end`, which is not before `start`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Range {
        pub start: Position,
        pub end: Position,
    }

    /// A replacement of a range; an empty range is an insertion, an empty text a deletion. Where the core
    /// makes an edit, the line breaks of the new text, whatever they are, become the ones of the file.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TextEdit {
        pub range: Range,
        pub new_text: String,
    }

    /// A part of a text of one line, such as a label: UTF-16 code units from the start of it, up to and
    /// not including `end`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Span {
        pub start: u32,
        pub end: u32,
    }
}

/// What a user reads.
pub mod texts {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct MessageArgument {
        pub name: String,
        pub value: String,
    }

    /// A text of the plugin's string resources. `%{name}` in it is replaced with the value of the
    /// argument `name`. The values are data, such as the name of a file or a version: they are shown as
    /// they are.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Message {
        pub key: String,
        pub arguments: Vec<MessageArgument>,
    }
}

/// Extension point "themes": a color theme is data.
pub mod themes {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Appearance {
        Light,
        Dark,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Color {
        pub red: u8,
        pub green: u8,
        pub blue: u8,
        pub alpha: u8,
    }

    /// What a color is used for.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ColorRole {
        /// The window behind everything else.
        Background,
        Foreground,
        /// Text of secondary importance, such as a description.
        MutedForeground,
        Border,
        /// The color that marks what is active: a default button, the focused tab.
        Accent,
        AccentForeground,
        /// The ring around the focused element.
        FocusBorder,
        /// Selected text.
        Selection,
        Caret,
        Link,
        /// Tool windows.
        PanelBackground,
        PanelForeground,
        TitleBarBackground,
        StatusBarBackground,
        TabBarBackground,
        TabActiveBackground,
        TabActiveForeground,
        /// A row of a tree or a list.
        RowHoverBackground,
        RowSelectedBackground,
        /// Menus, palettes and hints.
        PopupBackground,
        PopupForeground,
        InputBorder,
        Scrollbar,
        Error,
        Warning,
        Success,
        Info,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct ThemeColor {
        pub role: ColorRole,
        pub color: Color,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Theme {
        pub id: String,
        /// Key of the name in the string resources.
        pub name_key: String,
        pub appearance: Appearance,
        /// A role that is not listed keeps the color the core has for this appearance.
        pub colors: Vec<ThemeColor>,
    }
}

/// What a plugin with tool windows implements. The core calls the function of the content kind of
/// the window; a plugin answers the other ones with an error.
pub mod tool_window_handler {
    pub trait ToolWindowHandler: Send + Sync + 'static {
        /// The children of a tree node in the order they are shown; without `parent` the top level.
        /// The limit is 5 s.
        fn tree_children(
            &self,
            window: String,
            parent: Option<String>,
        ) -> crate::BoxFuture<'_, Result<Vec<super::tool_windows::TreeNode>, super::errors::ApiError>>;
        /// The items of a list in the order they are shown. The limit is 5 s.
        fn list_items(
            &self,
            window: String,
        ) -> crate::BoxFuture<'_, Result<Vec<super::tool_windows::ListItem>, super::errors::ApiError>>;
        /// The text of the window. The limit is 5 s.
        fn text(
            &self,
            window: String,
        ) -> crate::BoxFuture<'_, Result<String, super::errors::ApiError>>;
        /// Event: the user did something in the window. The limit is 50 ms: start a command for anything
        /// longer.
        fn event(
            &self,
            window: String,
            event: super::tool_windows::ToolWindowEvent,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "tool windows": panels around the editor. The plugin describes the content with
/// data, the core draws it (AR-5).
///
/// The core asks for the content when it has to show it, and for a tree one level at a time, so a
/// project with 100 thousand files costs as much as the part of it that is expanded. When the
/// content changes, the plugin calls `refresh` and the core asks again.
pub mod tool_windows {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Location {
        Left,
        Right,
        Bottom,
    }

    /// What the window shows and which function of `tool-window-handler` the core calls for it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ContentKind {
        /// `tree-children`
        Tree,
        /// `list-items`
        List,
        /// `text`
        Text,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ToolWindow {
        pub id: String,
        /// Key of the title in the string resources.
        pub title_key: String,
        /// Where the window is placed until the user moves it.
        pub location: Location,
        /// For the button of the window; absent means the title.
        pub icon: Option<super::icons::Icon>,
        /// The command that shows and hides the window: the plugin contributes it too, without required
        /// parameters. The button of the window runs it, so the button, a shortcut and Find Action are the
        /// same; usually it calls `toggle`.
        pub toggle_command: String,
        pub content: ContentKind,
        /// Whether it is shown before the user or the plugin shows it for the first time.
        pub open_at_start: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TreeNode {
        /// Unique in the window and stable: after `refresh` the core finds the expanded and the
        /// selected nodes by their ids.
        pub id: String,
        /// Of more than 500 UTF-16 code units a part is shown, with the first match in it.
        pub label: String,
        /// The parts of the label that stand out, in order.
        pub matches: Vec<super::text::Span>,
        /// Shown after the label: a path, a count, a signature.
        pub detail: Option<String>,
        pub icon: Option<super::icons::Icon>,
        /// The node may have children. The core asks for them when the user expands the node.
        pub expandable: bool,
        /// The node is shown expanded until the user collapses it.
        pub expanded: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ListItem {
        /// Unique in the window and stable, see `tree-node.id`.
        pub id: String,
        pub label: String,
    }

    /// What the user did in the window. The payload is the id of a tree node or a list item.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ToolWindowEvent {
        /// Expanded a tree node. A notification only: the core asks for the children itself.
        Expanded(String),
        /// Moved the selection to an element.
        Selected(String),
        /// Pressed Enter on an element or double-clicked it.
        Activated(String),
    }

    pub trait ToolWindows: Send + Sync + 'static {
        /// Says that the content changed, so the core has to ask for it again. `parent` limits the change
        /// to the children of one tree node; absent means the whole window. Returns without waiting. The
        /// core joins repeated calls and asks for nothing while the window is hidden.
        fn refresh(
            &self,
            window: String,
            parent: Option<String>,
        ) -> Result<(), super::errors::ApiError>;
        /// Shows the window and, with `focus`, moves the focus to it. Returns without waiting.
        fn show(&self, window: String, focus: bool) -> Result<(), super::errors::ApiError>;
        /// Shows the window and moves the focus to it; hides it if it already has the focus. Returns without
        /// waiting.
        fn toggle(&self, window: String) -> Result<(), super::errors::ApiError>;
        /// Selects a tree node or a list item by its id and scrolls it into sight, the nodes above it
        /// expanded, as when the user moves the selection there; the focus stays where it is and the plugin
        /// is not told `selected`: it chose the node itself. A node that the core has not got yet, such as a
        /// child it is still asking for, is selected when it comes, unless the user selects another one
        /// first. The last call wins. Returns without waiting.
        fn select(&self, window: String, node: String) -> Result<(), super::errors::ApiError>;
    }
}

pub mod values {
    /// The type of a setting or of a command argument.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ValueKind {
        Boolean,
        Integer,
        Number,
        Text,
        Texts,
    }

    /// The value of a setting or of a command argument.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        Boolean(bool),
        Integer(i64),
        Number(f64),
        Text(String),
        Texts(Vec<String>),
    }
}

/// What a plugin calls (imports) and what it implements (exports).
pub mod plugin {
    use std::sync::Arc;

    /// The services of the host that a plugin calls.
    #[derive(Clone)]
    pub struct Imports {
        pub documents: Arc<dyn super::documents::Documents>,
        pub diagnostics: Arc<dyn super::diagnostics::Diagnostics>,
        pub commands: Arc<dyn super::commands::Commands>,
        pub settings: Arc<dyn super::settings::Settings>,
        pub tool_windows: Arc<dyn super::tool_windows::ToolWindows>,
        pub project: Arc<dyn super::project::Project>,
        pub search: Arc<dyn super::search::Search>,
        pub status_bar: Arc<dyn super::status_bar::StatusBar>,
        pub notifications: Arc<dyn super::notifications::Notifications>,
        pub background: Arc<dyn super::background::Background>,
        pub processes: Arc<dyn super::processes::Processes>,
        pub downloads: Arc<dyn super::downloads::Downloads>,
    }

    /// The handlers a plugin implements: only the ones its contributions need.
    #[derive(Clone, Default)]
    pub struct Exports {
        pub command_handler: Option<Arc<dyn super::command_handler::CommandHandler>>,
        pub settings_handler: Option<Arc<dyn super::settings_handler::SettingsHandler>>,
        pub tool_window_handler: Option<Arc<dyn super::tool_window_handler::ToolWindowHandler>>,
        pub document_handler: Option<Arc<dyn super::document_handler::DocumentHandler>>,
        pub project_handler: Option<Arc<dyn super::project_handler::ProjectHandler>>,
        pub language_handler: Option<Arc<dyn super::language_handler::LanguageHandler>>,
        pub search_handler: Option<Arc<dyn super::search_handler::SearchHandler>>,
        pub background_handler: Option<Arc<dyn super::background_handler::BackgroundHandler>>,
    }
}
