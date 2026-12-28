//! Generated from `crates/plugin_api/wit` (AR-2). Do not edit: change the WIT files and run
//! `sh scripts/update-plugin-api.sh`.
//!
//! The plugin API of WebCyclone: the only description of the contract between the core and a
//! plugin (AR-2). Rust types and traits are generated from these files
//! (`docs/decisions/0007`); so are the bindings of the WASM host and the TypeScript types of the SDK.
//!
//! One API, two trust levels: built-in plugins call it inside the process, third-party plugins run in
//! WASM, each in an instance of the engine module of the core. What a plugin adds is described with data
//! in its manifest (`manifest.contribution`); the core calls the handlers below and draws everything itself
//! (AR-5).
//!
//! Rules that hold for the whole API:
//!
//! - Ids. A plugin id is one or more segments joined with dots; a segment is lowercase letters,
//!   digits and single dashes and starts with a letter: `themes`, `acme.hello`. The id of a
//!   contribution is the plugin id, a dot and one or more segments: `acme.hello.greet`. So the id of
//!   a plugin does not continue the id of another registered plugin, nor the other way round:
//!   `acme` and `acme.hello` cannot be registered together, `acme.hello` and `acme.bye` can. The id of a
//!   third-party plugin has two segments at least, the author and the name (`plugin.short-id`), and its
//!   first one is not a name of the core or of a built-in plugin of the product (`plugin.reserved-id`):
//!   `acme.git` is a third-party plugin, `git.extra` is not one.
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
//!   (`document-event.lost`, `project-event.rescan`) and takes what it needs from the services. So does a
//!   third-party plugin that did not get events while it was being loaded: an event that wakes it waits for it no
//!   longer than 40 ms, and the plugin hears that it is lost once it is loaded; a change of its setting meanwhile
//!   comes again with the last value. What changed while a plugin slept it is never told: it reads the state at
//!   its top level.
//! - Requests to a language provider, and commands of a plugin that listens to documents, keep their place
//!   among the events: they start when the events before them are handled, and the next event waits until
//!   the handler has reached its first `await`.
//! - A request to a language provider or a search source that is not needed any more is cancelled: its
//!   future is dropped at its next `await`, and it is not started if it has not begun. That is not an
//!   error of the plugin.
//! - Handlers do not block their threads. The ones of a plugin may take two threads at the same time,
//!   or one on a machine with one or two processors; a handler that waits at an `await` takes none.
//!   A call whose handler cannot be started within 5 s ends with an error without being started, and
//!   while the handler of an event does not return, so do the events after it. A built-in plugin does
//!   work that blocks, such as a library that reads a repository, on threads of its own and waits for it at
//!   an `await`; the conditions are in the guide, `crates/plugin_api/GUIDE.md`.
//! - After a plugin is removed none of its handlers is started: calls that have not begun end with an
//!   error.
//! - One API, two trust levels. What is open to third-party plugins, the core says
//!   (`ExtensionPoint::required_trust`, `contribution_trust`); the interfaces and contributions below say
//!   "built-in plugins only" where they are not. A third-party plugin runs in WASM with limits of time, memory
//!   and stack, and its answer is at most 16 MiB (`call.too-big`). Its code, its grammars and its servers
//!   are described in its manifest, which the host reads from `plugin.toml` (see `manifest`).
//! - Permissions (PL-14). A third-party plugin calls a function only with the permission that the rule of the
//!   function names: to read files, to change them, the network, programs, the clipboard, its secrets,
//!   commands of other plugins; or none. The rules are data of the core (`core::PERMISSION_RULES`, the
//!   table is in the guide); a person confirms what the manifest asks for (PL-15). A contribution or a
//!   number that a call names is the plugin's own. The check is where the call enters the host, before the
//!   service; a call without the permission ends with `permissions.not-granted`, one that names what is not
//!   its own with `permissions.foreign-contribution`. A built-in plugin is not checked.
//! - Handlers. The world exports every handler. A built-in plugin gives the ones its contributions need
//!   (`Handlers`); the registry refuses a contribution without its handler. A third-party plugin is an
//!   instance of the engine module of the core, which exports them all, and its code has the methods it
//!   needs: a call of one it does not have ends with `plugin.missing-handler`. So a new handler of a later
//!   version does not break a plugin that does not use it.
//!
//! Versions follow semver (PL-4). Before 1.0 a minor version may break the contract; what changed and
//! how to migrate is in `crates/plugin_api/CHANGELOG.md`.

/// Version of the API (PL-4).
pub const VERSION: &str = "0.4.3";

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
        /// The running task `task` of the plugin changes the files of the user now, as `doing` says (`some`), or no
        /// longer (`none`): a work of several processes and the reads between them, such as a commit that sets the
        /// index after `git commit`, which must not be cut between two of them. Before its project closes and before
        /// the application quits by its command, the core waits until the task takes it back or ends, 30 s at most,
        /// in the same dialog as for `processes.finish-before-leaving`, which waits for one process; the user may
        /// stop waiting. A task that does not run: nothing; an unknown task: `background.unknown`.
        fn finish_before_leaving(
            &self,
            task: String,
            doing: Option<super::texts::Message>,
        ) -> Result<(), super::errors::ApiError>;
        /// The turn to start a program that does much work at its start: a language server reads the files of its project
        /// and the types of its packages before it answers, and two of them at once slow the machine and each other. One
        /// running task of the whole application holds the turn at a time, of whichever project; the others wait for it.
        /// A task gets it while its project is on the screen — its window, or its tab of a window, is shown — or once
        /// `want-turn` marked it: the task of the active window first, then the others in the order they came to wait.
        /// A task whose project is not on the screen keeps no place in the queue until it is shown.
        ///
        /// Waits for the turn of the running task `task` and takes it; returns at once when the task holds it. The task
        /// holds it until `end-turn`, until it ends or is removed with its plugin or its project, or for 30 s at most: then
        /// the core takes it back, whatever the task does. A future dropped before the turn came leaves the queue. A task
        /// that does not run: `background.unknown`.
        fn take_turn(
            &self,
            task: String,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
        /// The start of what `task` started is over: the next task may take the turn. Nothing when it does not hold it.
        fn end_turn(&self, task: String) -> Result<(), super::errors::ApiError>;
        /// A person or an agent waits for what `task` starts, such as an answer of its language server: its turn — the one
        /// it waits for, or the next one it takes — comes as if its project were on the screen. The mark goes when the task
        /// takes the turn or ends. A task that does not run: nothing.
        fn want_turn(&self, task: String) -> Result<(), super::errors::ApiError>;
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

/// Text on the clipboard of the system. A third-party plugin needs the permission `clipboard` with `read` or
/// `write`.
pub mod clipboard {
    pub trait Clipboard: Send + Sync + 'static {
        /// The text on the clipboard; absent when there is none, such as when it holds a picture.
        fn read_text(
            &self,
        ) -> crate::BoxFuture<'_, Result<Option<String>, super::errors::ApiError>>;
        /// Puts a text on the clipboard in place of what is there; at most 4 MiB (`clipboard.too-big`).
        fn write_text(
            &self,
            text: String,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// What a language provider knows about the code besides `languages`: the uses of a name as its server reads them, the
/// places a completion leaves to fill in, the hints between the words, who calls what and what inherits from what, the
/// members of a type, the code a package was built from.
///
/// Built-in plugins only, as the other features of `languages.language-provider`. So the interface is in the world
/// `built-in` and not in `plugin`: a module of a third-party plugin has neither these types nor the handler, and one that
/// was built before them is linked as it was.
///
/// The rules of `languages` hold: the core asks the providers of the language that have the feature, in their order, until
/// one has something to say; the positions of an answer belong to the version of the document in the request.
pub mod code_insight {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum HighlightKind {
        /// The name is read, or the server does not say what is done with it.
        Read,
        /// It is declared there or gets a value.
        Write,
    }

    /// A use of the name at a place, in the same document.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Highlight {
        pub range: super::text::Range,
        pub kind: HighlightKind,
    }

    /// A place in the text of a completion that a person fills in: Tab goes through them in the order of the numbers.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct TabStop {
        /// The same number at several places: they have the same text and are typed at once. 0 is where the caret ends.
        pub number: u32,
        /// In the text that the item inserts (`languages.completion-edit.new-text`). What is there already is selected. The
        /// places do not overlap.
        pub place: super::text::Span,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum InlayHintKind {
        /// The name of the parameter that an argument is for, where the argument says nothing itself: a number, a string,
        /// `true`, `null`.
        Parameter,
        /// The same before any other argument: a name, a call, a function.
        ParameterOfExpression,
        /// The type of a variable, a property, a parameter or of what a function returns.
        Type,
        /// The value of a member of an enumeration that has none in the text.
        EnumValue,
        /// The provider does not say.
        Other,
    }

    /// What the editor may show between the words though it is not in the text: `name:` before an argument, `: string` after
    /// a variable.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct InlayHint {
        /// The hint is before the character there.
        pub position: super::text::Position,
        pub label: String,
        pub kind: InlayHintKind,
        /// Whether there is a blank between the hint and what is before it, and after it.
        pub padding_left: bool,
        pub padding_right: bool,
    }

    /// What a tree is of: who calls what, or what inherits from what.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Hierarchy {
        Calls,
        Types,
    }

    /// A function or a type in a tree.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct HierarchyItem {
        pub name: String,
        pub kind: super::languages::SymbolKind,
        /// What the provider says beside the name, such as the class of a method.
        pub detail: Option<String>,
        /// Its name where it is declared.
        pub location: super::languages::Location,
        /// Of the provider, for the next question about it.
        pub data: String,
    }

    /// Who calls a function, or whom it calls.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct HierarchyCall {
        pub item: HierarchyItem,
        /// Where the calls are: of `incoming` in the file of `item`, of `outgoing` in the file that was asked about.
        pub places: Vec<super::text::Range>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum CallDirection {
        /// Who calls it.
        Incoming,
        /// Whom it calls.
        Outgoing,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum TypeDirection {
        /// What it extends and implements.
        Supertypes,
        /// What extends and implements it.
        Subtypes,
    }

    /// What a type of a tree does with a method. Whether it inherits a body the tree says: a type above it has one.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TypeMethod {
        /// The name of the method where the type itself declares it; absent if it does not.
        pub location: Option<super::languages::Location>,
        /// The declaration there has a body, or a value.
        pub has_body: bool,
        /// The type is a class that is not abstract: it needs a body of the method, its own or one from above.
        pub is_concrete: bool,
    }

    /// Who may use a member.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Visibility {
        Public,
        Protected,
        Private,
    }

    /// A member of a class or an interface: what `languages.document-symbol` does not say of it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Member {
        pub name: String,
        pub kind: super::languages::SymbolKind,
        /// Its name where it is declared; in the document of the question the same as `document-symbol.selection`.
        pub location: super::languages::Location,
        /// The name of the type that declares it.
        pub of_type: String,
        pub visibility: Visibility,
        pub is_static: bool,
        pub is_abstract: bool,
        /// The declaration in one line, without its decorators, its body and its value.
        pub signature: String,
    }
}

/// What a built-in plugin with a `languages.language-provider` implements for the features `document-highlights`,
/// `completion-stops`, `inlay-hints`, `call-hierarchy`, `type-hierarchy`, `code-action-previews`, `members` and
/// `source-definitions`. `provider` is the id of the contribution.
///
/// The limit is 5 s for what is asked while the person types and moves the caret (`highlights`, `tab-stops`) and 30 s for
/// the rest.
pub mod code_insight_handler {
    pub trait CodeInsightHandler: Send + Sync + 'static {
        /// The uses of the name at the place in its document, with the declaration. Empty if there is no name.
        fn highlights(
            &self,
            provider: String,
            place: super::languages::Place,
        ) -> crate::BoxFuture<
            '_,
            Result<Vec<super::code_insight::Highlight>, super::errors::ApiError>,
        >;
        /// The places to fill in of an item of the last answer to `language-handler.complete`, in the order of its text; `data`
        /// is the one of the item. Empty if there are none. An item that is chosen before the answer goes in without them.
        fn tab_stops(
            &self,
            provider: String,
            document: super::documents::Document,
            data: String,
        ) -> crate::BoxFuture<'_, Result<Vec<super::code_insight::TabStop>, super::errors::ApiError>>;
        /// The hints whose places are in `lines`, in the order of the text. The core asks for the lines it shows and a few around
        /// them, after the text has not changed for a while.
        fn inlay_hints(
            &self,
            provider: String,
            document: super::documents::Document,
            lines: super::text::Range,
        ) -> crate::BoxFuture<
            '_,
            Result<Vec<super::code_insight::InlayHint>, super::errors::ApiError>,
        >;
        /// What a tree starts with: the function or the type whose name is at the place. Empty if there is none. The core asks
        /// for `calls` a provider with the feature `call-hierarchy`, for `types` one with `type-hierarchy`.
        fn prepare_hierarchy(
            &self,
            provider: String,
            place: super::languages::Place,
            hierarchy: super::code_insight::Hierarchy,
        ) -> crate::BoxFuture<
            '_,
            Result<Vec<super::code_insight::HierarchyItem>, super::errors::ApiError>,
        >;
        /// The next level of a tree of calls; `data` is the one of an item that `prepare-hierarchy` or `calls` gave.
        fn calls(
            &self,
            provider: String,
            data: String,
            direction: super::code_insight::CallDirection,
        ) -> crate::BoxFuture<
            '_,
            Result<Vec<super::code_insight::HierarchyCall>, super::errors::ApiError>,
        >;
        /// The next level of a tree of types, only what is directly above or below; `data` is the one of an item that
        /// `prepare-hierarchy` or `types` gave.
        fn types(
            &self,
            provider: String,
            data: String,
            direction: super::code_insight::TypeDirection,
        ) -> crate::BoxFuture<
            '_,
            Result<Vec<super::code_insight::HierarchyItem>, super::errors::ApiError>,
        >;
        /// What a type of a tree does with the method `name`, for a tree of the method; `data` is the one of an item that
        /// `prepare-hierarchy` or `types` gave. Of the feature `type-hierarchy`.
        fn method(
            &self,
            provider: String,
            data: String,
            name: String,
        ) -> crate::BoxFuture<'_, Result<super::code_insight::TypeMethod, super::errors::ApiError>>;
        /// What an action of the last answer to `language-handler.code-actions` would change; `data` is the one of the action.
        /// Nothing is changed and no command runs, so the core may ask for an action that nobody chose. Absent if the edits are
        /// not known before the action is done.
        fn preview_code_action(
            &self,
            provider: String,
            document: super::documents::Document,
            data: String,
        ) -> crate::BoxFuture<
            '_,
            Result<Option<Vec<super::documents::DocumentEdits>>, super::errors::ApiError>,
        >;
        /// The members of every class and interface of the document, in the order of the text. Of the feature `members`.
        fn members(
            &self,
            provider: String,
            document: super::documents::Document,
        ) -> crate::BoxFuture<'_, Result<Vec<super::code_insight::Member>, super::errors::ApiError>>;
        /// The members that the type whose name is at the place has from the types above it: the nearest ones first, without the
        /// ones it declares itself, the private ones and the constructors. Of the feature `members`.
        fn inherited_members(
            &self,
            provider: String,
            place: super::languages::Place,
        ) -> crate::BoxFuture<'_, Result<Vec<super::code_insight::Member>, super::errors::ApiError>>;
        /// Where the code of the name at the place is: of a name from a package the JavaScript or the TypeScript it was built
        /// from, where `languages.locate` leads to its `.d.ts`. Empty if the provider finds none. Of the feature
        /// `source-definitions`.
        fn sources(
            &self,
            provider: String,
            place: super::languages::Place,
        ) -> crate::BoxFuture<'_, Result<Vec<super::languages::Location>, super::errors::ApiError>>;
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
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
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
        /// The core registers its own commands the same way. The one a plugin may rely on in 0.4:
        ///
        /// - `editor.open-file`, parameter `path: text` (see `documents`): opens a file in an editor tab, and the
        ///   focus with it. The optional parameters `line`, `character`, `end-line` and `end-character`, all
        ///   `integer`, are a range (see `text`): it is selected, with the caret at its start. `line` is required
        ///   for the other ones, `end-line` for `end-character`; `character` and `end-character` are 0 when
        ///   absent; without `end-line` nothing is selected.
        ///
        /// A third-party plugin runs its own commands and `editor.open-file` without a permission; a command
        /// of another plugin or another one of the core needs the permission `commands` with its id
        /// (`permissions.not-granted`): a plugin does not do with the hands of another one what it may not do
        /// itself, such as `git.push`. What only a person does — the questions of the trust and of the
        /// permissions, the actions of the window Plugins — no permission allows (`permissions.not-granted`); the
        /// answer of a confirmation runs only from its question (`commands.confirmation-only`). `editor.open-file`
        /// moves what the person types into the file: a third-party plugin runs it only while a person waits for it,
        /// 5 s after they started a command of the plugin or did something in its window (`dialogs.not-asked`).
        /// Of a third-party plugin at most 1000 commands are started and have not ended, at most 64 of them in
        /// flight — their code has begun and waits at an `await` —, and a chain of commands that start each other is
        /// at most 8 deep (`call.too-many`): work for many events is collected and done by one command.
        fn execute(
            &self,
            command: String,
            args: Vec<Argument>,
        ) -> Result<(), super::errors::ApiError>;
    }
}

/// Extension point "decoration sources": how a plugin marks the text in the editor beyond diagnostics,
/// such as the lines a test covers or a value next to its name. The plugin gives the decorations of a
/// file as data; the core draws them, in the colors of the roles of the current theme, so both themes keep
/// their contrast. Open to third-party plugins.
pub mod decorations {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DecorationSource {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Underline {
        /// Wavy, as under a diagnostic; otherwise straight.
        pub wavy: bool,
        pub color: super::themes::ColorRole,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct GutterIcon {
        pub icon: super::icons::Icon,
        /// Shown when the pointer is over the icon.
        pub tooltip: Option<super::texts::Message>,
        /// Run when the user clicks the icon.
        pub command: Option<super::search::CommandTarget>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub enum DecorationKind {
        Underline(Underline),
        /// A line through the text.
        Strikethrough,
        /// The text stands back, as code that is not used.
        Faded,
        TextColor(super::themes::ColorRole),
        /// Behind the text of the range, up to the end of the text of each line.
        Background(super::themes::ColorRole),
        /// An icon on the margin of the first line of the range.
        GutterIcon(GutterIcon),
        /// A mark on the scroll bar at the lines of the range.
        Ruler(super::themes::ColorRole),
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Decoration {
        pub range: super::text::Range,
        pub kind: DecorationKind,
    }

    pub trait Decorations: Send + Sync + 'static {
        /// Replaces everything that the source set for the file; an empty list takes it back. `source` is the id of
        /// a decoration source of the plugin; when it is removed, so is what it set. `version` is the one of the
        /// open document the ranges belong to; an older one than set before is ignored, and ranges move with the
        /// edits made after it. Of more than 10 000 decorations of a file the first ones are kept. Returns at once.
        fn set(
            &self,
            source: String,
            path: String,
            version: Option<u32>,
            decorations: Vec<Decoration>,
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

/// Extension points "text prompts" and "confirmations": a field where the user types one line, such as the
/// name of a new branch, and a question whether to do something that cannot be undone, such as deleting a
/// stash. The answer goes to a command: the user takes longer than any call may wait.
///
/// Open to third-party plugins since 0.4: the core writes the name of the plugin that asks in the dialog, so
/// that a plugin does not pass for the application.
pub mod dialogs {
    /// A field where the user types one line, such as the name of a new branch: `ask-text` shows it, and Enter
    /// runs a command of the plugin with what the user typed. The core writes the name of the plugin in the
    /// dialog.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TextPrompt {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
        /// Key of the title in the string resources.
        pub title_key: String,
        /// Key of the text in the empty field.
        pub placeholder_key: Option<String>,
        /// A command of the plugin with the parameter `text` of the kind `text` (`dialogs.invalid-prompt`): it
        /// gets what the user typed, also nothing, when the user presses Enter. Escape runs nothing.
        pub command: String,
    }

    /// A question whether to do something that cannot be undone, such as deleting a stash: `confirm` shows it,
    /// and its button runs a command of the plugin. The core writes the name of the plugin in the dialog. Added
    /// in 0.4.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Confirmation {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
        /// Key of the title in the string resources.
        pub title_key: String,
        /// Key of the question; `%{name}` in it is replaced with the `texts` of `confirm`, such as the name of
        /// the stash.
        pub text_key: String,
        /// Key of the title of the button that does it, such as "Delete". The button is drawn as dangerous;
        /// Return and Escape press Cancel.
        pub confirm_key: String,
        /// A command of the plugin (`dialogs.invalid-confirmation`): run with the `arguments` of `confirm` when
        /// the user presses the button. Cancel runs nothing.
        pub command: String,
    }

    pub trait Dialogs: Send + Sync + 'static {
        /// Shows the field with `initial` in it, selected, and returns at once. `error` is shown under it: why the
        /// answer before was not taken, such as a name of a branch that is taken. The command of the prompt gets
        /// `arguments` together with `text`, such as the branch the new one starts from. Whatever was shown before
        /// closes. A third-party plugin asks only while a person waits for it: 5 s after they started a command of
        /// the plugin — its keys, a menu, Find Action, a button, the button of its notification, its search result —
        /// or did something in its window (`dialogs.not-asked`). What the core asks the plugin for a person, such as
        /// quick fixes, is not such a command. Otherwise it shows a notification with a button. `initial` is a line of at most
        /// 10 000 bytes (`call.too-big`).
        fn ask_text(
            &self,
            prompt: String,
            initial: String,
            error: Option<super::texts::Message>,
            arguments: Vec<super::commands::Argument>,
        ) -> Result<(), super::errors::ApiError>;
        /// Shows the question and returns at once. Whatever was shown before closes. Added in 0.4. A third-party
        /// plugin asks only while a person waits for it, as `ask-text` (`dialogs.not-asked`).
        fn confirm(
            &self,
            confirmation: String,
            texts: Vec<super::texts::MessageArgument>,
            arguments: Vec<super::commands::Argument>,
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
/// everything else, or the id of a language that a plugin contributes (`languages.language`).
///
/// A third-party plugin reads the documents and the texts of the files it may read, and changes the
/// ones it may change (`permissions.files`), by their real paths. The list of open documents and the events
/// of a listener are only about the files it may read.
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
        /// Some events did not reach the plugin: too many were waiting, a handler did not end in time, or the plugin
        /// was being loaded — an event waits for a third-party plugin that it wakes no longer than 40 ms. What is open
        /// is in `open-documents`, the texts are in `text`.
        Lost,
        /// The caret or the selection of the editor that has the focus moved, or another editor got the focus:
        /// for a listener with `selections`. While the plugin handles an earlier event, these are joined: the last
        /// one stays. Added in 0.4.
        SelectionChanged(ActiveEditor),
    }

    pub trait Documents: Send + Sync + 'static {
        /// The documents that are open in the editor, each once whatever the number of its tabs. From memory.
        fn open_documents(&self) -> Vec<Document>;
        /// The editor that has the focus, or had it last.
        fn active(&self) -> Option<ActiveEditor>;
        /// The language of a file by its name, open or not: the built-in languages first, then the ones of the
        /// plugins (`languages.language`); `plaintext` for anything else. From memory. Added in 0.4: a plugin does
        /// not keep a copy of the table.
        fn language_of(&self, path: String) -> String;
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
        /// Saves the open documents of these files that have changes that are not saved, as Save does: formatted
        /// first when the user wants it. Returns when they are written, so that a program that reads the files
        /// next, such as git for a commit, reads what the user sees. A file that is not open or has nothing to save
        /// is nothing to do. A document that is not written — the file changed on the disk meanwhile, the system
        /// refused the write — is `documents.not-saved` with its path; the others are written anyway. It goes on
        /// when the call is dropped. Added in 0.3.0.
        fn save(
            &self,
            paths: Vec<String>,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "downloads": files that the application gets from a pinned place. Built-in
/// plugins only; the server of a third-party plugin is downloaded as its `language-server` says.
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
    /// A place in a file of a plugin.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SourcePlace {
        /// Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`.
        pub path: String,
        /// See `text`: from zero, the column in UTF-16 code units. A person reads one more of each.
        pub position: super::text::Position,
    }

    /// An error that a person or an agent can act on. The texts are English diagnostics, not
    /// texts of the interface.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ApiError {
        /// Stable identifier of the kind of error, `<area>.<reason>`: `commands.unknown`. Every code of WebCyclone,
        /// with what to do about it, is on the page `errors.md` of the documentation for agents (`docs.get`).
        pub code: String,
        /// Where it happened: `plugin themes, command themes.toggle`.
        pub place: String,
        /// What happened.
        pub message: String,
        /// What was expected instead.
        pub expected: String,
        /// How to fix it.
        pub fix: String,
        /// Where in the files of a third-party plugin, so that the IDE opens it and lists it among the problems:
        /// the line of `plugin.toml` with the mistake, the place in TypeScript that does not parse, the frame of
        /// the plugin's code that threw. Absent for anything else, such as every error of a built-in plugin.
        pub source: Option<SourcePlace>,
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
        /// Starts something, such as a script.
        Run,
        /// Ends what runs.
        Stop,
        /// A branch of a version control system.
        Branch,
        Tag,
        /// Changes put aside.
        Stash,
        /// A package, such as one with a `package.json`.
        Package,
        /// A script, such as one of `package.json`.
        Script,
        /// A terminal, where the user types commands and programs run.
        Terminal,
        /// A commit of a version control system, and the window where one is made.
        Commit,
        /// The history of a version control system: its commits, as a log shows them.
        History,
        /// A plugin, and the window of the plugins. Added in 0.4, as the ones below.
        Plugin,
        /// Waits for the first thing that needs it, such as a plugin whose code has not run.
        Sleeping,
        /// Turned off by a person.
        Disabled,
        /// Kept closed until a person trusts it, such as a plugin of a project that is not trusted.
        Locked,
        /// Changes as its sources do, such as a plugin that runs from its sources.
        Draft,
        /// Does not change as its sources do, such as a plugin that runs from its snapshot.
        Frozen,
        /// Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.
        Add,
        /// Shows where something is, such as the file of the editor in a tree.
        Locate,
    }

    /// What an icon stands for. Which picture it is, the core decides.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Icon {
        /// The type of a file. The payload is its name or its path.
        File(String),
        Directory,
        Symbol(super::languages::SymbolKind),
        Severity(super::diagnostics::Severity),
        Action(ActionIcon),
        /// A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host
        /// reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of
        /// shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no
        /// second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.
        /// Added in 0.4.3.
        Picture(String),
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
        /// Id of the command. A third-party plugin names its own commands or `editor.open-file`
        /// (`contribution.foreign-command`); a built-in plugin any. A command that does not exist is not an
        /// error: the plugin that owns it may be absent.
        ///
        /// The keys of a third-party plugin are checked on the platform the application runs on: keys of the core
        /// or of a built-in plugin where both may work, their start, keys that type or edit text (a character,
        /// `space`, `enter`, `tab`, `backspace`, `delete`, Option with a character on macOS) unless the context is a
        /// window of the plugin (`tool-window == <its id>`), and the bindings past 200 are not registered
        /// (`keymap.taken`, `keymap.too-many`): the plugin is, with the problem at the line of the binding.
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
        /// - `tool-window-content`: what is in the tool window: `tree`, `list`, `text`, `native`, `table` or `form`;
        /// - `view`: a tab of a native view, the value is the id of the `editor-view`: `view == git.diff`.
        ///
        /// A tool window that a built-in plugin draws may name one more, which holds while it has the focus
        /// (`tool-windows.native-content.key-context`): the terminal names `terminal`.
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

/// Extension point "language servers": a server of the Language Server Protocol for some languages, which
/// the built-in client of the core starts, talks to and stops. The plugin describes it with data; no
/// code of the plugin takes part, and the core asks it as a language provider of the same plugin. Open to
/// third-party plugins: the server is a program of the system with the rights of the user, so it needs the
/// permission `processes` with its program, and one with a download needs `network` with the host of its
/// address; a server of the project starts only while the project is trusted.
pub mod language_servers {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ProgramPlace {
        System,
        Plugin,
        /// Only while the project is trusted.
        Project,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ServerCommand {
        /// A name looked for in `PATH` or an absolute path (`system`), a path relative to the folder of the
        /// plugin (`plugin`) or to the root of the project (`project`), `/` between the names, without `..`
        /// (`language-servers.invalid-program`).
        pub program: String,
        pub place: ProgramPlace,
        /// Such as `--stdio`.
        pub arguments: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ServerDownload {
        /// Starts with `https://`.
        pub url: String,
        /// Of the file, in base64, as npm writes it: 88 characters.
        pub sha512: String,
        pub content: super::downloads::DownloadContent,
        /// The file in what was downloaded, relative to it, `/` between the names, without `..`
        /// (`language-servers.invalid-program`): the program, or what `runner` runs.
        pub file: String,
        /// The program that runs `file`, as `server-command.program` with the place `system`, such as `node` for
        /// a server in JavaScript; it needs the permission `processes` too. Absent: `file` is the program.
        pub runner: Option<String>,
        /// After `file`.
        pub arguments: Vec<String>,
    }

    /// Where the program of a server comes from.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ServerProgram {
        Command(ServerCommand),
        /// Pinned: the address and the checksum are in the manifest.
        Download(ServerDownload),
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct LanguageServer {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
        /// Key of its name in the string resources: the status bar and the errors say it.
        pub title_key: String,
        /// At least one, see `documents`: a built-in language or one of a `language` contribution.
        pub languages: Vec<String>,
        pub program: ServerProgram,
        /// `initializationOptions` of the request `initialize`: JSON, the text of an object. In the contract
        /// JSON is text.
        pub initialization: Option<String>,
        /// What the server gets for `workspace/configuration` and `workspace/didChangeConfiguration`: JSON, the
        /// text of an object whose keys are the sections, such as `{"json": {"schemas": []}}`.
        pub settings: Option<String>,
        /// What the core may ask it, see `language-provider.features`: the client asks only what the server
        /// says it can.
        pub features: Vec<super::languages::Feature>,
        /// See `language-provider.completion-triggers`.
        pub completion_triggers: Vec<String>,
        /// See `language-provider.signature-triggers`.
        pub signature_triggers: Vec<String>,
    }
}

/// Extension point "language providers": what a plugin knows about the code in some languages. The core
/// asks, draws the answers and applies the edits. Built-in plugins only, but for a provider whose features
/// are `code-actions` or none: such a provider is open to third-party plugins, for the diagnostics it
/// publishes and the quick fixes of them. Extension point "languages": a language of documents that
/// the core does not have, open to third-party plugins.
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
    /// An opening and a closing part, each not empty.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Delimiters {
        pub open: String,
        pub close: String,
    }

    /// A grammar of tree-sitter and its queries in the folder of the plugin; paths relative to the folder, `/`
    /// between the names, without `.` and `..` (`languages.invalid-grammar`). The host runs it in WASM with the
    /// limits of a plugin: no code of a plugin runs natively.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Grammar {
        /// The module: the runtime of tree-sitter with the grammar, built to WASM (`wasm32-wasip1`). Neither
        /// WebCyclone nor its control API builds one: it is made from the grammar outside of WebCyclone, with the
        /// tools of tree-sitter and a compiler for WASI. Without a grammar the language works, without colors.
        pub module: String,
        /// The query of the highlights, `.scm`, with the captures of tree-sitter such as `@keyword`, `@string`.
        pub highlights: String,
        /// The query of what folds, `.scm`; absent: nothing folds.
        pub folds: Option<String>,
        /// The query of what the window Structure shows, `.scm`, as the file `tags.scm` of a published grammar:
        /// `@definition.function` over a declaration and `@name` over its name; absent: nothing is shown. Added in 0.4.3.
        pub structure: Option<String>,
        /// The query of the pieces that are written in another language, `.scm`, as the file `injections.scm` of a published
        /// grammar: `@injection.content`, with `@injection.language` or `#set! injection.language`; absent: there are none.
        /// Added in 0.4.3.
        pub injections: Option<String>,
    }

    /// A language of documents that the core does not have, such as TOML. A file gets it by its name,
    /// see `documents.language-of`; the editor colors it with the grammar, the language servers of it and the
    /// listeners to it are told about it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Language {
        /// How documents, listeners and conditions call it: one segment, lowercase letters, digits and single
        /// dashes, not a built-in language nor one of another plugin (`languages.taken`): `toml`. It does not
        /// start with the id of the plugin.
        pub id: String,
        /// Key of its name in the string resources.
        pub name_key: String,
        /// Without the dot, lowercase: `toml`. Not one of a built-in language nor of another plugin
        /// (`languages.taken`).
        pub extensions: Vec<String>,
        /// Whole names of files that are in the language whatever their extension: `Cargo.lock`. The same rule.
        pub file_names: Vec<String>,
        /// What starts a comment that goes to the end of its line, for Comment Line: `#`.
        pub comment: Option<String>,
        /// What starts and ends a comment, for Comment Block: `/*` and `*/`.
        pub block_comment: Option<Delimiters>,
        /// What the editor matches and highlights as brackets: `[` and `]`.
        pub brackets: Vec<Delimiters>,
        /// What the editor closes when the user types the opening part: `"` and `"`.
        pub auto_closing: Vec<Delimiters>,
        /// The colors and the folds of the text. Absent: the text has none, the rest works.
        pub grammar: Option<Grammar>,
    }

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
        /// The uses of a name in its document. Built-in plugins only, in a `language-server` too: the client of the servers
        /// asks every server that knows them.
        DocumentHighlights,
        /// The places that a completion leaves to fill in. Built-in plugins only, as `document-highlights`.
        CompletionStops,
        /// The names of parameters and the types that the editor may show between the words. Built-in plugins only, as
        /// `document-highlights`.
        InlayHints,
        /// Who calls a function and whom it calls. Built-in plugins only, as `document-highlights`.
        CallHierarchy,
        /// What a type inherits from and what inherits from it. Built-in plugins only, as `document-highlights`.
        TypeHierarchy,
        /// What an action of `code-actions` would change, before it is chosen. Built-in plugins only, as
        /// `document-highlights`.
        CodeActionPreviews,
        /// The members of the types of a document, also the inherited ones. Built-in plugins only, as `document-highlights`.
        Members,
        /// The code behind a name whose declaration has none. Built-in plugins only, as `document-highlights`.
        SourceDefinitions,
    }

    /// What a plugin knows about the code in some languages; the core asks it with the functions of
    /// `language-handler` that its features name. A provider of a third-party plugin has no feature or only
    /// `code-actions`: it publishes diagnostics (`diagnostics.publish`) as the id of the provider and gives the quick
    /// fixes of them; completions, navigation and the rest come from language servers (`language-server`).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct LanguageProvider {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
        /// See `documents`; empty means all of them.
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

    /// What a mark before the number of a line says about the declaration whose name is on the line.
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

/// Something of the plugin would be lost if its project closed or the application quit now, such as a
/// program that runs in the foreground of a terminal. The core asks the user before it closes the project or
/// quits by its command, with every mark in one question, and calls no plugin then. A process that
/// changes files and must not be cut waits instead: `processes.finish-before-leaving`.
pub mod leaving {
    pub trait Leaving: Send + Sync + 'static {
        /// A message while there is something to lose: what the question says of the plugin, such as "npm run
        /// dev runs in the terminal"; absent when it is over. A plugin has one mark: a call replaces the one before.
        /// The mark ends with the plugin. Returns at once.
        fn mark(&self, doing: Option<super::texts::Message>)
        -> Result<(), super::errors::ApiError>;
    }
}

/// Extension points "document listeners" and "project listeners": which events a plugin is told about.
pub mod listeners {
    /// The plugin is told about the documents of some languages: opened, changed, saved, closed
    /// (`document-handler.event`). Without one a plugin hears nothing of documents. A document of its languages that
    /// opens wakes a plugin that sleeps.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DocumentListener {
        /// The languages of the documents, see `documents`; empty means all of them.
        pub languages: Vec<String>,
        /// Whether the plugin is told that the caret or the selection of the active editor moved
        /// (`document-event.selection-changed`). Added in 0.4.
        pub selections: bool,
    }

    /// The plugin is told about the project: that it is trusted or not any more, which files changed on the disk
    /// (with `file-changes`), what to look at again (`project-handler.event`). These events do not wake a plugin that
    /// sleeps: it hears them from the time something else wakes it — its command, its window, a file of the project
    /// that `activation` names — and reads the state then.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct ProjectListener {
        /// Whether the plugin is told about changes of files. It is told about the rest anyway, the end of its programs too.
        pub file_changes: bool,
    }
}

/// What the core knows about a plugin before it runs any of its code. A built-in plugin
/// fills the record in; for a third-party plugin the host reads it from `plugin.toml` in the folder of the
/// plugin (the rule of the mapping is in the guide), so this interface is not a part of the world.
pub mod manifest {
    /// What a plugin adds, one case per extension point. Which trust level a point needs is decided
    /// by the core (`ExtensionPoint::required_trust`, `contribution_trust`). For built-in plugins only are, in
    /// 0.4: background tasks, downloads, editor views, tool windows with `native` content, version control,
    /// terminal providers, and language providers with a feature other than `code-actions`.
    ///
    /// A third-party plugin has at most 5 status items, 10 tool windows and search sources, 30 menu items in one menu, 200
    /// notifications with 4 buttons each, 500 settings and 1000 commands (`contribution.too-many`). Its titles are one line
    /// of at most 200 characters (`strings.invalid-title`).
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
        EditorView(super::native_views::EditorView),
        VcsProvider(super::vcs::VcsProvider),
        PickList(super::pick_lists::PickList),
        TextPrompt(super::dialogs::TextPrompt),
        TerminalProvider(super::terminals::TerminalProvider),
        /// Added in 0.4.
        Confirmation(super::dialogs::Confirmation),
        Language(super::languages::Language),
        LanguageServer(super::language_servers::LanguageServer),
        DecorationSource(super::decorations::DecorationSource),
    }

    /// The texts of the plugin in one language.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct StringResource {
        /// `en`, `pt-BR`.
        pub locale: String,
        /// TOML: tables and strings. The key of a text is its path: `commands.greet`. A key is given once.
        pub toml: String,
    }

    /// What the code of a plugin is written in.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Implementation {
        /// TypeScript, run by the engine of the core in WASM. Only the syntax that a type checker can erase,
        /// such as `erasableSyntaxOnly` of TypeScript allows, without decorators and `accessor`
        /// (`plugin.unsupported-syntax`).
        Ts,
        /// Rust built to a WASM component: stage 6. Until then it is refused
        /// (`manifest.unsupported-implementation`).
        Rust,
    }

    /// What wakes a plugin that its contributions do not say.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ActivationEvent {
        /// A document of this language opens, see `documents`; one that is open when the plugin is found wakes
        /// it after the first frame of the window. Unlike a `document-listener`, the plugin is not told about
        /// documents.
        Language(String),
        /// The project has a file or a directory at this path, relative to its root, `/` between the names,
        /// without `.`, `..` and patterns: `package.json`, `.eslintrc.json`. Looked at after the first frame of
        /// the window and when files change.
        ProjectFile(String),
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum FileScope {
        /// The open project: its root and everything under it.
        Project,
        /// A directory or a file outside of the project and everything under it: an absolute path or one that
        /// starts with `~/`, without `.` and `..` (`permissions.invalid-path`).
        Path(String),
    }

    /// Which files a plugin reads and changes, by their real paths: a symbolic link does not lead out of what
    /// is allowed.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FilePermissions {
        /// To change a file a plugin needs to write it; it may read what it may write.
        pub read: Vec<FileScope>,
        pub write: Vec<FileScope>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ClipboardAccess {
        Read,
        Write,
    }

    /// What a plugin asks to be allowed. Each kind is listed once; what is not listed is not allowed.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Permissions {
        pub files: FilePermissions,
        /// Hosts that the plugin reaches: a host name, or `*.` and a domain for its subdomains, without a scheme,
        /// a port and a path (`permissions.invalid-host`): `registry.npmjs.org`, `*.example.com`. Links that
        /// `system.open-url` opens and downloads of a language server.
        pub network: Vec<String>,
        /// Programs that the plugin runs with `processes.start` and `terminals.run`, and its language servers,
        /// as `process-command.program` names them, compared as written: a name looked for in `PATH` (`eslint`),
        /// a path relative to the root of the project (`node_modules/.bin/eslint`) or an absolute path, without
        /// `.` and `..` (`permissions.invalid-program`). A program of the project runs only while the project is
        /// trusted.
        pub processes: Vec<String>,
        pub clipboard: Vec<ClipboardAccess>,
        /// The plugin's own secrets in the keychain of the system (`secrets`).
        pub secrets: bool,
        /// Commands of other plugins and of the core that the plugin runs with `commands.execute`
        /// (`permissions.invalid-command`). Its own commands, and the commands of the core that only show
        /// something or ask the user (`editor.open-file`, `ui.select-theme`, `app.trust-project`), need none.
        pub commands: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Manifest {
        pub id: String,
        /// Key of the name of the plugin in the string resources: the settings and the list of plugins show it.
        pub name_key: String,
        /// Who made a third-party plugin, as the window Plugins says it: one line of at most 64 printable characters that does
        /// not say the name of the product (`plugin.invalid-name`). The plugin says it itself: nobody checks who it is. A
        /// built-in plugin has none. Added in 0.4.3.
        pub author: Option<String>,
        /// Version of the plugin, semver.
        pub version: String,
        /// Version of this API the plugin is written for, semver. The core accepts the plugin when its
        /// own version is compatible, the rule of Cargo's `^`: `0.4.0` works with 0.4.0 and later 0.4.x,
        /// `1.2.0` with 1.2.0 and later 1.x. Before 1.0 a minor version breaks: a plugin for 0.3 is refused by
        /// 0.4 (`plugin.incompatible-api`).
        pub api_version: String,
        pub contributions: Vec<Contribution>,
        /// English is required. What the plugin shows is not blank in any language.
        pub strings: Vec<StringResource>,
        /// What the code of a third-party plugin is written in. Absent: a plugin without code, such as one with
        /// themes or a language and its server; it is never woken. A built-in plugin leaves it and the next three
        /// fields empty (`manifest.built-in-fields`): its code is linked into the application.
        pub implementation: Option<Implementation>,
        /// The file the code starts from, relative to the folder of the plugin, `/` between the names, without
        /// `.` and `..` (`manifest.invalid-path`): `src/main.ts`. Present exactly when `implementation` is
        /// (`manifest.main-without-implementation`, `manifest.missing-main`); `plugin.toml` without it says
        /// `src/main.ts`.
        pub main: Option<String>,
        /// What wakes the plugin besides its contributions, which say most of it: a command is run, a
        /// window is shown, a document of a language of a listener opens, a search of a source begins. Nothing of
        /// a third-party plugin runs at the start of the application. Only with `implementation`
        /// (`manifest.activation-without-implementation`).
        pub activation: Vec<ActivationEvent>,
        /// What the plugin may do beyond its contributions; a person confirms it before the plugin is
        /// loaded, and again when it asks for more. Absent: nothing. A plugin without code asks for what
        /// its contributions need, such as the program of its language server. What a person allowed is kept by
        /// the core outside of the folder of the plugin: a change of the manifest allows nothing by itself.
        pub permissions: Option<Permissions>,
    }
}

/// Extension point "menu items": commands in the menus that the right button opens, and in the one of the button "⋮" in the
/// title of a tool window.
pub mod menus {
    /// An item of the menu in the title of a tool window.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TitleItem {
        /// The id of the window.
        pub window: String,
        /// The key of a setting that is yes or no: the item has a check mark while it is yes. The command turns it. A setting
        /// that does not exist gives no mark.
        pub setting: Option<String>,
        /// The item is one of several to choose from: it has the mark while the setting, which is a text, is this value, and
        /// the command sets it.
        pub value: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Menu {
        Editor,
        /// The payload is the id of the window.
        ToolWindow(String),
        /// The menu of the button "⋮" in the title of a tool window: what is about the window and not about a row of it. The
        /// core draws the button when the menu has an item. Added in 0.4.2.
        ToolWindowTitle(TitleItem),
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct MenuItem {
        /// A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`),
        /// of any plugin or of the core for a built-in one. A command that does not exist is not an error: the
        /// plugin that owns it may be absent, and the item is not shown. Where the command is not available, the
        /// item is inactive.
        ///
        /// In the menu of a tool window a command that has the parameter `element` of the kind `text` gets the
        /// id of the node or the list item that the menu was opened for. No other parameter may be required.
        ///
        /// The same command run otherwise while the focus is in the tool window, by its keys, by a button of
        /// the window (`tool-window.actions`) or from Find Action, gets the selected node or list item; without
        /// one it gets no `element`. So the parameter is not required.
        pub command: String,
        pub menu: Menu,
        /// Items of one group are together; the groups with smaller numbers come first. The ones of the core
        /// are tens: 10, 20 and so on.
        pub group: i32,
        /// The items of a group with smaller numbers come first, then the ones that were added earlier.
        pub order: i32,
    }
}

/// Extension point "editor views": tabs of the editor area that a built-in plugin draws itself, such as
/// the difference of a file. The plugin gives the core the view for the id of the contribution, in Rust,
/// not in this contract (`webcyclone-view-api`); the core keeps the tab, its place and its focus.
/// Built-in plugins only (`contribution.trust`). A tool window that a plugin draws is
/// `tool-windows.content-kind.native`.
///
/// While the focus is in such a tab, the core sets the context key `view` to the id of the contribution
/// (`keymap.key-binding.context`): `view == git.diff`. It is not an editor: `editor` does not hold.
///
/// The tabs are not restored when the application starts again.
pub mod native_views {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct EditorView {
        pub id: String,
    }

    pub trait NativeViews: Send + Sync + 'static {
        /// Opens a tab of the view for `key`, or brings the one there is to the front: one tab for a view and a
        /// key. The key is the plugin's own, such as the path of the file and the revision a difference is
        /// against; the view gets it and says the title of the tab. With `focus` the tab gets the focus. Returns
        /// at once; may be called from any thread.
        fn open(
            &self,
            view: String,
            key: String,
            focus: bool,
        ) -> Result<(), super::errors::ApiError>;
        /// Closes the tab of the view for `key`, if there is one. Returns at once.
        fn close(&self, view: String, key: String) -> Result<(), super::errors::ApiError>;
    }
}

/// Extension point "notifications": messages that the user can act on.
pub mod notifications {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct NotificationAction {
        /// Key of the title in the string resources.
        pub title_key: String,
        /// Run without arguments when the user presses the button, which also hides the notification. A
        /// command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`),
        /// of any plugin or of the core for a built-in one. The person who presses it waits for the plugin: its
        /// command may ask them something (`dialogs`).
        pub command: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Notification {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
        pub severity: super::diagnostics::Severity,
        /// Key of the text in the string resources.
        pub text_key: String,
        /// The buttons, the main one first.
        pub actions: Vec<NotificationAction>,
    }

    pub trait Notifications: Send + Sync + 'static {
        /// Shows the notification until the user closes it or `hide` is called. One that only informs — the
        /// severity `information` and no buttons — hides by itself 10 s after it was shown, counted while the
        /// pointer is not over it; every notification stays in the history of the window. If it is shown already,
        /// with these arguments from now on. The arguments replace `%{name}` in the text. Returns at once.
        ///
        /// Of a third-party plugin the last 3 are on the screen, the last 20 in the history, and of a text of more than 2000
        /// characters a part is shown.
        fn show(
            &self,
            notification: String,
            arguments: Vec<super::texts::MessageArgument>,
        ) -> Result<(), super::errors::ApiError>;
        /// Hides the notification if it is shown. Returns at once.
        fn hide(&self, notification: String) -> Result<(), super::errors::ApiError>;
    }
}

/// What a plugin with a `pick-list` implements.
pub mod pick_list_handler {
    pub trait PickListHandler: Send + Sync + 'static {
        /// The items of a list in the order they are shown; of more than 10 000 the first ones are kept. The limit is 5 s.
        fn items(
            &self,
            list: String,
            context: Option<String>,
        ) -> crate::BoxFuture<'_, Result<Vec<super::pick_lists::PickItem>, super::errors::ApiError>>;
    }
}

/// Extension point "pick lists": a short list of choices with a field to filter it, such as the branches
/// of the repository. The plugin gives the items when the list is shown; the core draws the list, filters
/// it by what the user types and runs the command of the chosen item.
///
/// Open to third-party plugins since 0.4: the core writes the name of the plugin that shows a list over it, so
/// that a plugin does not pass for the application.
pub mod pick_lists {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct PickList {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
        /// Key of the title in the string resources: a list in the middle of the window shows it, a screen
        /// reader says it.
        pub title_key: String,
        /// Key of the text in the empty field.
        pub placeholder_key: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct PickItem {
        /// What the item says: an action is a text of the string resources, a branch is data. Of more than 500
        /// UTF-16 code units of data a part is shown.
        pub label: super::texts::Label,
        /// Shown after the label, such as the upstream of a branch; data, shown as it is.
        pub detail: Option<String>,
        pub icon: Option<super::icons::Icon>,
        /// Key of the title of the group of the item in the string resources, such as "Local" and "Remote".
        /// The items of a group are together, the groups in the order of their first items.
        pub group_key: Option<String>,
        /// Shown above the others whatever the user types, such as "New Branch…".
        pub pinned: bool,
        /// Run when the user chooses the item; the list is closed then. The command may show another list,
        /// such as the actions of a branch.
        pub command: super::search::CommandTarget,
    }

    /// Where the list is shown.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum PickAnchor {
        /// In the middle of the window at the top, as Search Everywhere.
        Center,
        /// Above a status item of the plugin, the payload is its id; in the middle while it is not shown.
        StatusItem(String),
    }

    pub trait PickLists: Send + Sync + 'static {
        /// Shows the list and returns at once; the core asks `pick-list-handler.items` for its items with
        /// `context`, such as the branch whose actions the list offers. Whatever was shown before closes. When
        /// the user closes the list, nothing is run. A third-party plugin shows one only while a person waits for it,
        /// as `dialogs.ask-text` (`dialogs.not-asked`), and only over its own status item or in the middle.
        fn show(
            &self,
            list: String,
            context: Option<String>,
            anchor: PickAnchor,
        ) -> Result<(), super::errors::ApiError>;
    }
}

/// The plugins of the open project as the application sees them: what each one is, where it
/// is in its life, what it may do and what its calls cost, and what a person does to it from the window Plugins.
/// The data is the one the control API gives.
///
/// Built-in plugins only: a third-party plugin gets `permissions.not-granted` for every function, and the SDK does
/// not declare the interface. Added in 0.4 with step 11 of stage 4.
pub mod plugins {
    /// Where a plugin comes from.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum PluginOrigin {
        /// A part of the application.
        BuiltIn,
        /// `<configuration directory>/plugins/<id>/`: in every project of the user.
        Global,
        /// `<project>/.webcyclone/plugins/<id>/`: in this project, while it is trusted.
        Project,
    }

    /// Where a plugin is in its life.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum PluginState {
        /// Its folder is found; its manifest is being read.
        Found,
        /// Registered: its contributions are there, none of its code has run; the first event that needs it wakes it.
        Sleeping,
        /// Registered, and the window of its project has not drawn its first frame: no code of a third-party plugin
        /// runs before it. Added in 0.4 with the fixes of review B of stage 5.
        WaitsForWindow,
        /// Its code is loaded and answers. A built-in plugin is always running.
        Running,
        /// It asks for permissions and a person has not answered: nothing of it is registered or run.
        WaitsForPermissions,
        /// It cannot be registered, or its code cannot be loaded: the error says why and where. A plugin that was
        /// registered stays so, and its calls end with the error until its files change.
        Failed(super::errors::ApiError),
        /// A person turned it off: nothing of it is registered or run, also after a restart, until they turn it on.
        Disabled,
        /// The application runs with `--safe-mode`: no third-party plugin is read or run.
        SafeMode,
        /// A plugin of the project, which is not trusted: nothing of it is read or run until it is.
        UntrustedProject,
    }

    /// What the calls of the handlers of a plugin cost, since it was registered in the project.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct PluginAccount {
        /// The calls that ended.
        pub calls: u64,
        /// Of them, the ones that ended with an error, a panic or a timeout.
        pub errors: u64,
        /// Of all of them together, from the start of each to its end.
        pub total_microseconds: u64,
        /// Of the longest one.
        pub worst_microseconds: u64,
        /// Of the instance of a third-party plugin; absent while its code is not loaded and for a built-in plugin,
        /// whose memory is the one of the application.
        pub memory_bytes: Option<u64>,
        /// How many times a new version of its code replaced the one that answered.
        pub reloads: u64,
        pub last_error: Option<super::errors::ApiError>,
        /// The time the instances of a third-party plugin ran, every version of its code together: its code — the top
        /// level of its modules too —, the values it gives and gets converted, the services that answer at once. The
        /// time a call waits for a service that answers later is not in it, nor the time it waits for the instance:
        /// what a faster version of the same code could win. Absent for a built-in plugin, whose code runs in the
        /// application. Added in 0.4 with step 2 of stage 6.
        pub code_microseconds: Option<u64>,
        /// Of that time, the most within ten seconds since it was registered in the project: the measure the threshold of
        /// a suggested port compares (`suggested` of its port). Absent for a built-in plugin. Added in 0.4 with step 4 of
        /// stage 6.
        pub busiest_code_microseconds: Option<u64>,
    }

    /// What became of the version in Rust of a third-party plugin (its port): a faster form of the same plugin,
    /// built from the sources in `rust/` of its folder and turned on only when it replays every recording of the
    /// plugin the way its frozen TypeScript did. The TypeScript stays the specification and the version to go back to.
    /// Added in 0.4 with step 2 of stage 6.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum PortState {
        /// No port: its folder has no `rust/`, or its folder is not read (`safe-mode`, `untrusted-project`), or it is a
        /// built-in plugin.
        None,
        /// No port yet, and the time of its code is past the threshold the person set: the application suggests
        /// porting it. The port is offered to any frozen plugin; this only marks the ones it would help.
        Suggested,
        /// Its folder has `rust/`, and no version in Rust of it runs: it was never turned on, or what was checked is
        /// gone. Its TypeScript runs.
        Project,
        /// Its version in Rust runs in place of its TypeScript, which waits as the version to go back to.
        Active,
        /// It ran, and what it was checked against is not what the plugin is now: the snapshot of its TypeScript
        /// changed, its sources in Rust were edited, or the application takes another version of the contract. Its
        /// TypeScript runs; the error says what changed and what to do — usually to port it again.
        Stale(super::errors::ApiError),
        /// It ran and failed in its work — a panic, the limit of the time or of the memory of a call — and the
        /// application went back to its TypeScript by itself, without a restart. The error is the one its call
        /// ended with, with the place in its sources when there is one. It is not turned on again by itself, also
        /// after a restart, until it is ported and turned on again.
        FellBack(super::errors::ApiError),
    }

    /// One thing a third-party plugin asks to be allowed, as the question of the application says it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct PermissionLine {
        /// In the language of the interface: "Read the files of the project".
        pub text: String,
        /// A person allowed it.
        pub granted: bool,
        /// A person has not answered for it yet.
        pub new: bool,
        /// It reaches beyond the project or runs any code: the question marks it.
        pub dangerous: bool,
    }

    /// A plugin of the project.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct PluginSummary {
        pub id: String,
        /// Its name in the language of the interface; its id while its manifest is not read.
        pub name: String,
        /// Who made it, as its manifest says; absent when it does not say or is not read. Added in 0.4.3.
        pub author: Option<String>,
        /// Absent while its manifest is not read.
        pub version: Option<String>,
        pub origin: PluginOrigin,
        pub state: PluginState,
        /// It runs from the snapshot in `frozen/` of its folder.
        pub frozen: bool,
        /// Frozen, and its sources were edited since: they are not the snapshot.
        pub draft_differs: bool,
        /// The folder of a third-party plugin, absolute.
        pub folder: Option<String>,
        /// A plugin that the application made for another one, such as the client of a language server that a plugin
        /// describes: the id of that one.
        pub owner: Option<String>,
        /// What is wrong while it works on: a new version that does not load while the one before answers, handlers
        /// its contributions need that its code does not have.
        pub problems: Vec<super::errors::ApiError>,
        /// What a third-party plugin asks for, in the order of the question.
        pub permissions: Vec<PermissionLine>,
        /// A person is asked about its permissions now.
        pub asking: bool,
        pub account: PluginAccount,
        /// The name of the recording of its calls being made in this project: when it ends it is kept in
        /// `recordings/<name>.json` of the folder of the plugin. Added in 0.4 with step 7 of stage 5.
        pub recording: Option<String>,
        /// What became of its version in Rust. Added in 0.4 with step 2 of stage 6.
        pub port: PortState,
    }

    /// How much a line of `console` says.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ConsoleLevel {
        Debug,
        Info,
        Warn,
        Error,
    }

    /// A line that a third-party plugin wrote with `console`, or an exception it did not catch.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ConsoleEntry {
        pub level: ConsoleLevel,
        pub text: String,
    }

    pub trait Plugins: Send + Sync + 'static {
        /// Every plugin of the project, the built-in ones first, then by id. The parts of the core are not plugins
        /// and are not here. From memory.
        fn all(&self) -> Result<Vec<PluginSummary>, super::errors::ApiError>;
        /// The last lines that the instance of a third-party plugin wrote with `console`, the oldest first, at most
        /// `count`; none while its code is not loaded. From memory. An unknown plugin: `plugin.not-found`.
        fn console(
            &self,
            plugin: String,
            count: u32,
        ) -> Result<Vec<ConsoleEntry>, super::errors::ApiError>;
        /// A mark that grows when something of `list` changes: a plugin comes or goes, its state, version,
        /// permissions or problems change, a call of a plugin ends. Returns the mark at once when it is past `after`,
        /// else when it is. The account changes with every call: whoever shows it waits a little between two looks.
        fn changed(&self, after: u64)
        -> crate::BoxFuture<'_, Result<u64, super::errors::ApiError>>;
        /// Loads a third-party plugin again: its `plugin.toml` is read, and its code, when it was loaded, is loaded
        /// anew from its files or its snapshot in a new instance, also when they did not change and when it failed;
        /// the next call waits for it. A plugin that is not loaded gets its folder read again. Built-in plugins,
        /// disabled ones, `--safe-mode` and a project that is not trusted: an error that says so.
        fn reload(
            &self,
            plugin: String,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
        /// Turns a third-party plugin off (`false`) or on (`true`) in every project of the user where it is, until a
        /// person turns it back; the application remembers it in its data, not in the folder of the plugin. A plugin
        /// that is turned off is removed from the registry and none of its code runs.
        fn set_enabled(
            &self,
            plugin: String,
            enabled: bool,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
        /// Freezes a third-party plugin: its draft as its folder has it now, loaded without an error, becomes
        /// the snapshot it runs from. A draft with an error is not frozen: the answer is its error with its place.
        fn freeze(
            &self,
            plugin: String,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
        /// Unfreezes a third-party plugin: it runs from its sources again; the snapshot is removed.
        fn unfreeze(
            &self,
            plugin: String,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
        /// Shows the folder of a third-party plugin in the file manager of the system; nothing is run.
        fn show_folder(
            &self,
            plugin: String,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
        /// Starts recording the calls of a third-party plugin in this project, to replay them as its test: what it
        /// gets, what it answers, and what it asks the services with their answers. Its secrets, the clipboard, what a
        /// person types into its windows and the content of files outside of the project are kept out. The
        /// plugin is loaded again, so that the recording starts with a new instance. The answer is the name of the
        /// recording, made of the time. A plugin that is recorded already: `recording.already-on`. Added in 0.4 with
        /// step 7 of stage 5.
        fn start_recording(
            &self,
            plugin: String,
        ) -> crate::BoxFuture<'_, Result<String, super::errors::ApiError>>;
        /// Stops recording a third-party plugin in this project and keeps the recording in `recordings/` of its folder;
        /// the answer is the file, absolute. A plugin that is not recorded: `recording.not-on`. Added in 0.4 with step 7
        /// of stage 5.
        fn stop_recording(
            &self,
            plugin: String,
        ) -> crate::BoxFuture<'_, Result<String, super::errors::ApiError>>;
        /// The command that starts Claude Code for the project with what it needs to make plugins of WebCyclone; the built-in
        /// plugin `agent` runs it in a tab of the terminal. `program` and `arguments` are the program of Claude Code and the
        /// arguments a person gave it: the answer has them, after `--allowedTools` with the rules that allow the session
        /// only the tools of WebCyclone without a question — its server of MCP, `webcyclone ctl`, reading its pages — and
        /// `--plugin-dir` with the folder of a plugin of Claude Code for this session; its directory is the root of the
        /// project; its environment puts `bin/` of the folder first in `PATH` and names the agent in `WEBCYCLONE_AGENT`.
        /// Nothing in it changes how Claude Code logs in, and `--dangerously-skip-permissions` is never in it.
        ///
        /// The folder is written anew at each call in the data directory of the application, never in the project nor
        /// in the settings of the agent of the person, and a session started earlier never sees it half written. It is a
        /// plugin of Claude Code named `webcyclone`: the skill `webcyclone:plugins` about the plugins of WebCyclone;
        /// `docs/`, the pages for agents of this build, the files `docs.get` of the control API gives; the server of MCP
        /// `webcyclone`, the bridge of this process for this project and `agent`; `bin/webcyclone`, the command of this
        /// process. While an agent could not act nothing is written: the control API does not run
        /// (`agent.control-api-off`), `--safe-mode` (`control.safe-mode`); `agent` is one printable line of at most 64
        /// characters (`control.invalid-agent`); a folder the disk refuses: `agent.session-not-written`. Added in 0.4 with
        /// step 5a of stage 5.
        fn agent_session(
            &self,
            agent: String,
            program: String,
            arguments: Vec<String>,
        ) -> crate::BoxFuture<'_, Result<super::processes::ProcessCommand, super::errors::ApiError>>;
    }
}

/// Extension point "processes": other programs, such as a linter or a script that a task runs. Open to
/// third-party plugins since 0.4, with two rules: the program of `start` is one that the permission
/// `processes` names, compared as `process-command.program` writes it (`permissions.not-granted`), and the
/// process gets a clean environment: of the application's variables only `PATH`, `HOME`, `USER`, `LOGNAME`,
/// `SHELL`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE` and `TERM`, with `PATH` the one of the shell of the user (see
/// `start`), then the changes of the command. The contribution owns the process, the call names the program.
///
/// What a process reads and writes is bytes, `Uint8Array` in TypeScript: `new TextEncoder().encode(text)` gives the bytes
/// of a text in UTF-8, and one `TextDecoder` for an output gives the text of its parts, `decode(part, { stream: true })`
/// — a letter may be cut between two of them.
///
/// A process belongs to a contribution. When that is removed and when the application quits, the core
/// closes the input of the process and 50 ms later ends it; a process with a pseudoterminal is ended without the
/// end of its input, which would end a shell that does not pass its hang-up on to its jobs.
///
/// A process leads a process group of its own, and the core ends the whole group: what the program started
/// does not outlive it, such as the `ssh` of a `git` that is killed. A program that leaves its group on
/// purpose, such as a daemon, does. The end of a process without a pseudoterminal is `SIGTERM` to its group,
/// so that the program cleans up after itself (`git` removes its `index.lock`), and `SIGKILL` 300 ms later
/// (30 ms when the application quits; 5 s for a process to finish before leaving, also when the application
/// quits, so that it cleans up on a busy machine) or when it has ended. Nobody waits for that time. The end of
/// a process with a pseudoterminal is `SIGHUP` to its program and to the group in the foreground, and 2 s later
/// (30 ms when the application quits), if the program has not left, `SIGKILL` to them and `SIGHUP` to the other
/// groups of its session, whose jobs the program could not end.
pub mod processes {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Process {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct EnvironmentVariable {
        pub name: String,
        /// Absent removes the variable, such as a `GIT_DIR` that the application was started with.
        pub value: Option<String>,
    }

    /// The size of a pseudoterminal in cells.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct TerminalSize {
        pub columns: u16,
        pub rows: u16,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ProcessCommand {
        /// The path of the program, see `documents`, or a name without separators, which is looked for in
        /// the directories of `PATH`.
        pub program: String,
        pub arguments: Vec<String>,
        /// Absent means `project.root`.
        pub directory: Option<String>,
        /// Changes of the environment of the application, in this order.
        pub environment: Vec<EnvironmentVariable>,
        /// What the program gets as the first word of its command line instead of its path, such as `-zsh` for
        /// a login shell.
        pub argv0: Option<String>,
        /// Present: the process gets a pseudoterminal of this size for its input and both of its outputs, and
        /// is the leader of a session of its own with the pseudoterminal as the controlling terminal: a shell,
        /// a program that draws on the screen. `read` gives `standard` only, the outputs mixed as on a screen;
        /// `write` is typing. `kill` and the end of the contribution send the group of the session `SIGHUP`,
        /// and 500 ms later `SIGKILL`.
        pub terminal: Option<TerminalSize>,
    }

    /// Who has the pseudoterminal of a process now.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ForegroundGroup {
        /// The name of the program that leads the process group in the foreground: `zsh`, `npm`, `vim`.
        pub program: String,
        /// Its current directory, absolute, as the system writes it; absent when the system does not say.
        pub directory: Option<String>,
        /// The group is the one of the process itself: a shell waits for a command.
        pub leader: bool,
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
        ///
        /// A third-party plugin runs no program at all in a project that is not trusted (`processes.untrusted`);
        /// gives no value to a variable that the core gives the program itself — `HOME`, `PATH`, `SHELL`, `USER`,
        /// `LOGNAME`, `TMPDIR`, `LANG`, `LC_*`, `TERM`, `XDG_*` and the like — and sets or removes none of the ones
        /// that change what a program runs, such as `NODE_OPTIONS`, `DYLD_*`, `GIT_*`
        /// (`processes.forbidden-environment`); its other names are its own. Its directory is in the project by its
        /// real path (`processes.outside-project`). Its program by its name is looked for in the directories of the
        /// `PATH` of the shell of the user, which the program gets: the login shell of the user, interactive, with the
        /// environment of the application, prints it once a process, when a program of a third-party plugin starts for the
        /// first time. It runs at most 16 programs at once (`processes.too-many`). A shell that does not answer within 5 s, or answers with something that is not a `PATH`, leaves the
        /// `PATH` of the application, and `processes.cannot-start` of a program that is not there says why.
        fn start(
            &self,
            process: String,
            command: ProcessCommand,
        ) -> crate::BoxFuture<'_, Result<u32, super::errors::ApiError>>;
        /// Puts bytes into the queue of the input of the process and returns at once. When more than 16 MiB
        /// are waiting there, nothing is added (`processes.queue-full`): the process does not read.
        fn write(&self, process: u32, data: Vec<u8>) -> Result<(), super::errors::ApiError>;
        /// Closes the input of the process when what is in the queue is written. For a pseudoterminal: when
        /// the program reads, it gets the end of its input.
        fn close_input(&self, process: u32) -> Result<(), super::errors::ApiError>;
        /// The next part of what the process writes, in order for each of the two outputs. Waits until there
        /// is one. While the plugin does not read, the core keeps a little of it and the process waits; a call
        /// that is dropped loses nothing. After `exited` there is nothing to read (`processes.ended`).
        fn read(
            &self,
            process: u32,
        ) -> crate::BoxFuture<'_, Result<ProcessOutput, super::errors::ApiError>>;
        /// Ends the process and its group: `SIGTERM`, then `SIGKILL` (see above). Returns at once; `read` gives
        /// `exited` when it is gone.
        /// The rest of the output need not be read: the core forgets the process when it is gone. Does nothing
        /// to a process that has ended.
        fn kill(&self, process: u32) -> Result<(), super::errors::ApiError>;
        /// The process changes the files of the user and is not to be cut in the middle, such as a `git checkout`:
        /// before its project closes and before the application quits by its command, the core waits for its end,
        /// 30 s at most, and says `doing` meanwhile; the user may stop waiting. Then it is ended as any other. A
        /// process with a pseudoterminal, and one that has ended, is not waited for; the call does nothing to it.
        fn finish_before_leaving(
            &self,
            process: u32,
            doing: super::texts::Message,
        ) -> Result<(), super::errors::ApiError>;
        /// Changes the size of the pseudoterminal of the process; the program is told (`SIGWINCH`). Only a
        /// process with a `terminal` has one (`processes.not-a-terminal`). Returns at once.
        fn resize(&self, process: u32, size: TerminalSize) -> Result<(), super::errors::ApiError>;
        /// What runs in the foreground of the pseudoterminal of the process; absent when nothing does, such as
        /// after its end. Answers at once from the system. Only a process with a `terminal` has one
        /// (`processes.not-a-terminal`).
        fn foreground(
            &self,
            process: u32,
        ) -> Result<Option<ForegroundGroup>, super::errors::ApiError>;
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

    /// When an entry of a directory was changed.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct EntryTime {
        pub name: String,
        /// Milliseconds since the beginning of 1970, UTC. For a symbolic link it is the time of what the link points to.
        pub modified: u64,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum EndedProgram {
        /// The number that `processes.start` gave.
        Process(u32),
        /// The number that `terminals.run` gave.
        Run(u32),
    }

    /// A program that is gone.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ProgramEnd {
        pub program: EndedProgram,
        /// The exit code; absent when it was killed.
        pub code: Option<i32>,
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
        /// Too much changed to list it, or some events did not reach the plugin, also while a third-party plugin
        /// that is woken was being loaded: look again at these files and directories, at the directories with
        /// everything in them. Empty means the whole project, and `is-trusted` too.
        Rescan(Vec<String>),
        /// A program that this third-party plugin started is gone, for whatever reason: it ended, it was killed, a person took
        /// back its permission or the trust of the project. Only the plugin that started it hears it, whatever
        /// `project-listener.file-changes` says, so nobody has to wait in `processes.read` or `terminals.wait` for longer than
        /// a command may. What a process wrote last may still be there to read. Of a program that ends at once it may come
        /// before the call that started it has given the number. Added in 0.4.3.
        ProgramEnded(ProgramEnd),
    }

    pub trait Project: Send + Sync + 'static {
        /// The absolute path of the root without symbolic links, as the system writes it: the one to tell other
        /// programs. The core recognizes a file of the project by this path and by the one that the project
        /// was opened with.
        fn root(&self) -> crate::BoxFuture<'_, String>;
        /// The entries of a directory of the project, without its subdirectories' content, in no particular
        /// order. The root is the empty path. Entries whose names are not Unicode are left out.
        ///
        /// A third-party plugin needs the permission to read the directory (`permissions.files`), by its
        /// real path. Since 0.4.3 it reads a directory outside of the project too, by its absolute path (`absolute-path`), when
        /// a person allowed it that place; built-in plugins read the project only.
        fn read_directory(
            &self,
            path: String,
        ) -> crate::BoxFuture<'_, Result<Vec<DirectoryEntry>, super::errors::ApiError>>;
        /// When the entries of a directory were changed, in no particular order: a question of its own, since the disk is asked
        /// about each entry. An entry whose time the disk does not tell is left out. The path and the permission are the ones of
        /// `read-directory`. Added in 0.4.2.
        fn read_times(
            &self,
            path: String,
        ) -> crate::BoxFuture<'_, Result<Vec<EntryTime>, super::errors::ApiError>>;
        /// The absolute path of a file or a directory, as the system writes it: for `documents.read`, `read-directory` and the
        /// command `editor.open-file`, and for a program, whose arguments nobody expands. `~/` at the beginning is the home
        /// directory of the person, as in `permissions.files` of `plugin.toml`, and here only: every other function takes `~`
        /// for a name in the project. The other paths are the ones of `documents`. The disk is not looked at: the file may not
        /// be there, and symbolic links stay as they are.
        ///
        /// A third-party plugin needs the permission to read or to write the file (`permissions.files`), by the path as it is
        /// written: a path in the home directory has the name of the person. Added in 0.4.3.
        fn absolute_path(&self, path: String) -> Result<String, super::errors::ApiError>;
        /// Whether the user said that the project is trusted. A plugin runs nothing that the project
        /// brings, such as its programs and its scripts, while it is not; a third-party plugin runs no program at
        /// all then. A person trusts the project with the command `app.trust-project`, which no plugin runs.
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
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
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

/// The plugin's own secrets, such as a token of a service, in the keychain of the system: never in a file of
/// the plugin, of the settings or of the project, never in a recording of calls. A plugin reaches only
/// its own; a third-party plugin needs the permission `secrets`. The system may ask the user, so the
/// calls may take seconds.
pub mod secrets {
    pub trait Secrets: Send + Sync + 'static {
        /// The value of a secret; absent when there is none. A name is 1 to 128 bytes without control characters
        /// (`secrets.invalid-name`).
        fn get(
            &self,
            name: String,
        ) -> crate::BoxFuture<'_, Result<Option<String>, super::errors::ApiError>>;
        /// Keeps a secret in place of the one with the same name; a value is at most 16 KiB (`secrets.too-big`).
        fn set(
            &self,
            name: String,
            value: String,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
        /// Removes a secret; one that is not there is nothing to do.
        fn delete(&self, name: String)
        -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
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
        /// The value names a program that WebCyclone or the plugin starts, its arguments or its environment
        /// (`git.path`, `terminal.shell-path`): only a person changes it, and an agent of the control API is refused
        /// (`control.person-only`). In `plugin.toml`: `program = true`; absent, false.
        pub program: bool,
    }

    pub trait Settings: Send + Sync + 'static {
        /// The current value of a setting of any plugin or of the core.
        ///
        /// A third-party plugin reads its own settings and the ones of the core that say how the program looks and works; a
        /// setting of another plugin is refused, and so is one of the core that says something of the person: their
        /// directories, the words they taught the spelling (`permissions.foreign-setting`).
        fn get(&self, key: String) -> Result<super::values::Value, super::errors::ApiError>;
    }
}

/// What a plugin that reacts to changes of its settings implements.
pub mod settings_handler {
    pub trait SettingsHandler: Send + Sync + 'static {
        /// Event: the value of a setting of this plugin changed. The limit is 50 ms. A third-party plugin that is woken and
        /// not loaded yet gets the last value of each setting that changed meanwhile once it is loaded; one that sleeps is
        /// not told and reads its settings when it wakes.
        fn changed(
            &self,
            key: String,
            value: super::values::Value,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "status items": texts in the status bar.
pub mod status_bar {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Side {
        Left,
        Right,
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
        /// A word or two: of more than 60 characters of a third-party plugin a part is shown. The tooltip says the rest.
        pub text: super::texts::Message,
        /// Shown when the pointer is over the item.
        pub tooltip: Option<super::texts::Message>,
        pub level: StatusLevel,
        /// Run when the user presses the item. A command that shows a list of choices above the item calls
        /// `pick-lists.show` with the anchor `status-item`.
        pub command: Option<String>,
        /// Shown before the text.
        pub icon: Option<super::icons::Icon>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct StatusItem {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
        pub side: Side,
        /// Of the items of one side the ones with a smaller number are closer to the edge of the window; the
        /// ones of the core are tens: 10, 20 and so on.
        pub order: i32,
        /// What the item shows until the plugin calls `update`, such as before a third-party plugin is woken:
        /// data of the manifest, no code runs for it. Its command wakes the plugin. Absent: nothing is shown
        /// until then. Added in 0.4.
        pub initial: Option<Status>,
    }

    /// How far the call of the plugin whose code runs has come (added in 0.4.1): the indicator of operations at the
    /// right of the status bar and its list show it. The plugin gives data, the core draws.
    #[derive(Clone, Debug, PartialEq)]
    pub struct ProgressReport {
        /// What the call does, one line: "Fetching origin", "Indexing". Absent: what the core calls the call — the title
        /// of a command, the words of a search, else the name of the plugin.
        pub title: Option<super::texts::Label>,
        /// What exactly now: a file, a phase, "120 of 300 files". Data of more than 500 UTF-16 code units is cut.
        pub detail: Option<super::texts::Label>,
        /// How much is done, from 0 to 1: a value below or above is the nearest end, not a number is absent. Absent:
        /// unknown — the bar only shows that the work goes on.
        pub fraction: Option<f64>,
        /// A person may stop the work with the button of the list of operations: the core drops the future of the
        /// background task at its next `await`, as when its contribution is removed. Only a background task, and not while
        /// it is marked with `background.finish-before-leaving`: the core never cuts what changes the files. A command
        /// has no button; a search has one whatever this says.
        pub stoppable: bool,
    }

    pub trait StatusBar: Send + Sync + 'static {
        /// Changes what the item shows; absent hides it. Returns at once.
        fn update(
            &self,
            item: String,
            status: Option<Status>,
        ) -> Result<(), super::errors::ApiError>;
        /// Says how far the call whose code runs now has come — a command, a search of a source, a background task —, or,
        /// with `none`, that what it said is over. The core shows it in the status bar once the call has gone on for 500 ms,
        /// and takes it away when the call ends: a command and a search are shown for as long as they run, a background
        /// task while it reports, until `none`. A report replaces the one before it; at most ten changes a second reach the
        /// screen. Outside such a call — in an event, at the top level of the module, after the call has ended — it does
        /// nothing: a plugin cannot keep the indicator while its call is over. No permission is needed: a plugin speaks of
        /// its own call only. A message of the report must be in the strings of the plugin (`strings.missing-text`).
        fn progress(&self, report: Option<ProgressReport>) -> Result<(), super::errors::ApiError>;
    }
}

/// The data of a plugin: values by keys that the plugin keeps between the runs of the application,
/// such as the mode of a view or the last query. The core keeps them outside of the folder of the plugin and
/// of the project: one store of a plugin everywhere and one in each project. A plugin reaches only its own
/// stores, built-in plugins too; no permission is needed.
pub mod storage {
    /// Which store of the plugin.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Store {
        /// The same in every project.
        Global,
        /// The one of the open project.
        Project,
    }

    pub trait Storage: Send + Sync + 'static {
        /// The value of a key; absent when there is none. From memory.
        fn get(&self, store: Store, key: String)
        -> Result<Option<String>, super::errors::ApiError>;
        /// The keys that start with `prefix`, in the order of their bytes; an empty prefix gives all. From memory.
        fn keys(
            &self,
            store: Store,
            prefix: String,
        ) -> Result<Vec<String>, super::errors::ApiError>;
        /// Changes the value of a key in memory at once; absent removes the key. The core writes the store to the
        /// disk later, whole, together with other changes, and when the plugin is removed or the application quits.
        /// A key is 1 to 256 bytes without control characters (`storage.invalid-key`); a value is at most 1 MiB, a
        /// store at most 8 MiB (`storage.too-big`). A value is text: what is not, such as JSON, the plugin writes
        /// as text.
        fn set(
            &self,
            store: Store,
            key: String,
            value: Option<String>,
        ) -> Result<(), super::errors::ApiError>;
        /// Ends when what was set before the call is on the disk.
        fn flush(&self, store: Store) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// The operating system, and what the sandbox of a third-party plugin has of it.
///
/// The code of a third-party plugin runs in a sandbox of JavaScript without a browser and without Node: no
/// `fetch`, no `Intl`, no `require` or `process`; bytes are `Uint8Array`, and `TextEncoder` and `TextDecoder` are for UTF-8
/// only.
/// `Date` gives the real time in UTC whatever zone the person is in: `getTimezoneOffset()` is `0` and
/// `getHours()` is the hour in UTC. The offset of the person is not given: ask for it in a setting of the
/// plugin, or show UTC and say so.
pub mod system {
    pub trait System: Send + Sync + 'static {
        /// Opens a link with the application the system has for it: the browser, the mail program. Only the
        /// schemes `http`, `https` and `mailto`, without spaces and control characters (`system.unsupported-url`);
        /// a file is opened by the editor (`editor.open-file`). Ends when the system has taken the link
        /// (`system.cannot-open`).
        ///
        /// A third-party plugin needs the permission `network` with the host of the link, since what is in
        /// the link goes out with it; `mailto` is not for third-party plugins. The browser comes over what the person does, so
        /// a third-party plugin opens a link only while a person waits for it, as `dialogs.ask-text` (`dialogs.not-asked`).
        fn open_url(
            &self,
            url: String,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// What a plugin with a `terminal-provider` implements.
pub mod terminal_handler {
    pub trait TerminalHandler: Send + Sync + 'static {
        /// Opens a tab and starts the program of `terminals.run` in it, with the number of the run; the core has
        /// checked the trust. A program by its absolute path — every program of a third-party plugin — is started as it
        /// is, with the environment of the command, without the shell of the user. Says `terminals.ended` when the
        /// program ends. The limit is 5 s.
        fn run(
            &self,
            provider: String,
            run: u32,
            title: String,
            command: super::processes::ProcessCommand,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
        /// Ends the program of a run. The limit is 5 s.
        fn stop(
            &self,
            provider: String,
            run: u32,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "terminal providers": a program in a tab of the terminal, such as a script of
/// `package.json` that the user watches and answers. One plugin gives the terminal, others run programs in
/// it through the core: a plugin never calls another one, and a build without the terminal works,
/// with an error for the ones that ask (`terminals.no-provider`).
///
/// The provider is a built-in plugin, one in a registry (`contribution.only-one`). `run`, `wait` and `stop` are
/// open to third-party plugins since 0.4: the program is one that the permission `processes` names, and its
/// environment is clean, as in `processes`.
pub mod terminals {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TerminalProvider {
        pub id: String,
    }

    pub trait Terminals: Send + Sync + 'static {
        /// Runs a program in a new tab of the terminal and returns the number of the run, when the provider has
        /// taken it. `title` is the title of the tab, data shown as it is, such as the name of a script. The
        /// program runs in the pseudoterminal of the tab, not typed into a shell; a program by its name the provider
        /// may start through the shell of the user, so that it finds what the files of the shell put into `PATH`. Its
        /// `terminal` is the size of the tab, whatever `command` says. The tab stays after the end, with the code.
        ///
        /// While the project is not trusted, nothing is run (`terminals.untrusted`): a plugin runs nothing
        /// the project brings. What the user types into a shell is not a call. Without a provider:
        /// `terminals.no-provider`. The environment and the directory of a run of a third-party plugin follow the
        /// rules of `processes.start`, and so does its program: the core finds a name in the `PATH` of the shell of the
        /// user (`processes.cannot-start` when it is not there) and gives the provider the program by its absolute path
        /// with that `PATH`; the provider starts it as it is, never through the shell, whose files would run with the
        /// variables of the plugin. A third-party plugin runs at most 8 programs at once in the terminal and starts at most 20
        /// within a minute (`processes.too-many`): each has a tab that stays.
        fn run(
            &self,
            title: String,
            command: super::processes::ProcessCommand,
        ) -> crate::BoxFuture<'_, Result<u32, super::errors::ApiError>>;
        /// Completes when the program of the run has ended: its exit code, none when it was killed. Answers at
        /// once for a run that has ended. A call that is dropped changes nothing.
        fn wait(
            &self,
            run: u32,
        ) -> crate::BoxFuture<'_, Result<Option<i32>, super::errors::ApiError>>;
        /// Ends the program of the run, as `processes.kill` does; the tab stays. Returns at once.
        fn stop(&self, run: u32) -> Result<(), super::errors::ApiError>;
        /// For the provider: the program of the run has ended. `provider` is the id of the contribution.
        fn ended(
            &self,
            provider: String,
            run: u32,
            code: Option<i32>,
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

    /// What a node of a tree, an item of a list, a cell of a table or a choice says.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Label {
        /// A text of the string resources of the plugin, such as an action or a note: "No package.json in the
        /// project", "Checkout".
        Message(Message),
        /// Data shown as it is, such as the name of a file or of a branch. Of more than 500 UTF-16 code units a
        /// part is shown.
        Data(String),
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
        /// Behind what stands back, such as the folded lines of a difference.
        MutedBackground,
        /// The name of a file in a tree or on a tab by its state in the version control system (`vcs`).
        /// Without them: `success`, `info`, `muted-foreground`, `info`, `error`, `warning`, `error`.
        VcsAdded,
        VcsModified,
        VcsDeleted,
        VcsRenamed,
        VcsUntracked,
        VcsIgnored,
        VcsConflicted,
        /// The lines of the graph of the log, one for each branch, round, on `panel-background`.
        Graph1,
        Graph2,
        Graph3,
        Graph4,
        Graph5,
        Graph6,
        Graph7,
        Graph8,
        /// The terminal. Its text and what is behind it; without them `foreground` and `background`.
        TerminalForeground,
        TerminalBackground,
        /// Without it `caret`.
        TerminalCursor,
        /// Without it `selection`.
        TerminalSelection,
        /// The 16 colors that programs name by number, 0 to 15.
        AnsiBlack,
        AnsiRed,
        AnsiGreen,
        AnsiYellow,
        AnsiBlue,
        AnsiMagenta,
        AnsiCyan,
        AnsiWhite,
        AnsiBrightBlack,
        AnsiBrightRed,
        AnsiBrightGreen,
        AnsiBrightYellow,
        AnsiBrightBlue,
        AnsiBrightMagenta,
        AnsiBrightCyan,
        AnsiBrightWhite,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct ThemeColor {
        pub role: ColorRole,
        pub color: Color,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Theme {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
        /// Key of the name in the string resources.
        pub name_key: String,
        pub appearance: Appearance,
        /// A role that is not listed keeps the color the core has for this appearance. For some roles it is
        /// the color of another role of the same theme: the role says which.
        pub colors: Vec<ThemeColor>,
    }
}

/// What a plugin with tool windows implements. The core calls the function of the content kind of
/// the window, the key `content` of its `[[tool-window]]` in `plugin.toml`; a plugin answers the other ones with
/// an error. A plugin whose windows are all `native` needs none.
///
/// - `content = "tree"`: `tree-children`, a level at a time.
/// - `content = "list"`: `list-items`.
/// - `content = "text"`: `text`.
/// - `content = { table = { columns = [{ id = "name", title-key = "columns.name", kind = "text" }, { id = "size",
///   title-key = "columns.size", kind = "number", sortable = true }] } }`: `table-rows`, whose rows have a cell
///   for each column in the order of `columns`, of the kind of the column: `{ tag: "label", val: … }` for
///   `text`, `{ tag: "number", val: … }`, `{ tag: "check", val: … }`, `{ tag: "icon", val: … }`.
/// - `content = "form"`: `form`.
///
/// Each kind may get `event`: what the person did in the window.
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
        /// The text of the window; 100 000 lines are shown, and 5000 characters of a line. The limit is 5 s.
        fn text(
            &self,
            window: String,
        ) -> crate::BoxFuture<'_, Result<String, super::errors::ApiError>>;
        /// At most `count` rows of a table from the row `first` on, counted from zero, in the order of `sort`, absent: the plugin's own. The
        /// core asks for the pages around the rows in sight, again after `refresh` and when the user sorts, and
        /// drops answers for an order that is not the current one. The limit is 5 s. Added in 0.4.
        fn table_rows(
            &self,
            window: String,
            sort: Option<super::tool_windows::TableSort>,
            first: u32,
            count: u32,
        ) -> crate::BoxFuture<'_, Result<super::tool_windows::TablePage, super::errors::ApiError>>;
        /// The fields of a form, with their values. The core asks when the window is shown and after `refresh`;
        /// what the user typed meanwhile stays where the field is the same. The limit is 5 s. Added in 0.4.
        fn form(
            &self,
            window: String,
        ) -> crate::BoxFuture<'_, Result<super::tool_windows::FormContent, super::errors::ApiError>>;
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
/// data, the core draws it: a tree, a list, a text, a table or a form. A built-in plugin may draw a
/// window itself (`native`).
///
/// The core asks for the content when it has to show it, and for a tree one level at a time, so a
/// project with 100 thousand files costs as much as the part of it that is expanded. When the
/// content changes, the plugin calls `refresh` and the core asks again.
pub mod tool_windows {
    /// A button in the title of a tool window.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct WindowAction {
        /// A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`),
        /// of any plugin or of the core for a built-in one. Its title is the tooltip of the button.
        pub command: String,
        pub icon: super::icons::Icon,
    }

    /// A side of the main window. Called `location` until 0.4.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Dock {
        Left,
        Right,
        Bottom,
    }

    /// A window that a built-in plugin draws.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct NativeContent {
        /// A view with a key context takes the keystrokes before the key bindings while it has the focus:
        /// all of them but the ones with `cmd` and the ones of the bindings whose condition has this key,
        /// which the core sets while the focus is in the view. So the terminal names `terminal`, and a
        /// shell gets Escape, Ctrl+M and the arrows that a global binding would take. The key is not one of
        /// the core (`keymap.key-binding.context`, `tool-windows.invalid-key-context`). Absent: the bindings
        /// come first, as everywhere.
        pub key_context: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TreeNode {
        /// Unique in the window and stable: after `refresh` the core finds the expanded and the
        /// selected nodes by their ids.
        pub id: String,
        /// Of more than 500 UTF-16 code units a part is shown, with the first match in it.
        pub label: super::texts::Label,
        /// The parts of the label that stand out, in order: in the text that is shown.
        pub matches: Vec<super::text::Span>,
        /// Shown after the label: a path, a count, a signature.
        pub detail: Option<String>,
        pub icon: Option<super::icons::Icon>,
        /// The node may have children. The core asks for them when the user expands the node.
        pub expandable: bool,
        /// The node is shown expanded until the user collapses it. In a window of a third-party plugin some 500 nodes open
        /// by themselves; the others the user expands.
        pub expanded: bool,
        /// Something is going on, such as a script that runs: the core shows that it is.
        pub busy: bool,
        /// The file or the directory the node stands for, see `documents`: the core shows its status
        /// (`vcs`). A directory that it does not name, such as a group of results, has none.
        pub path: Option<String>,
        /// A check box before the label, checked or not; absent: none. The user checks it at once, and the plugin
        /// is told (`tool-window-event.checked`). Added in 0.4.
        pub check: Option<bool>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ListItem {
        /// Unique in the window and stable, see `tree-node.id`.
        pub id: String,
        /// See `tree-node.label`.
        pub label: super::texts::Label,
        pub matches: Vec<super::text::Span>,
        pub detail: Option<String>,
        pub icon: Option<super::icons::Icon>,
        /// See `tree-node.check`.
        pub check: Option<bool>,
    }

    /// What the cells of a column are. A cell of another kind is shown empty.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum CellKind {
        Text,
        /// Aligned to the right.
        Number,
        /// A check box: the user checks it at once, and the plugin is told (`tool-window-event.checked`).
        Check,
        /// An icon, such as the state of something. Added in 0.4.
        Icon,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TableColumn {
        /// Unique in the table, such as `file`; `table-sort.by` and `check-change.cell` name it.
        pub id: String,
        /// Key of the title in the string resources.
        pub title_key: String,
        pub kind: CellKind,
        /// In logical pixels; absent: the core decides. The user changes it.
        pub width: Option<u32>,
        /// A click on the title sorts the rows by the column: the core asks the plugin for the rows in that order.
        pub sortable: bool,
    }

    /// The columns of a table. The rows come from `tool-window-handler.table-rows` in pages, so a table of
    /// many thousands of rows costs a frame the rows in sight.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TableContent {
        /// At least one, the ids unique in the table (`tool-windows.invalid-table`).
        pub columns: Vec<TableColumn>,
    }

    /// What the window shows and which function of `tool-window-handler` the core calls for it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ContentKind {
        /// `tree-children`
        Tree,
        /// `list-items`
        List,
        /// `text`
        Text,
        /// `table-rows`. Added in 0.4.
        Table(TableContent),
        /// `form`. Added in 0.4.
        Form,
        /// None: a built-in plugin draws the window itself. It gives the core the view of the window with
        /// the id of the contribution outside of this contract; the core shows it where the window is. `refresh` and `select` do not apply to it (`tool-windows.wrong-content`);
        /// `show`, `toggle`, the button and the place are the same as for any window. Built-in plugins only
        /// (`contribution.trust`).
        Native(NativeContent),
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ToolWindow {
        /// The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and
        /// single dashes, such as `acme.hello.greet`; unique in the plugin.
        pub id: String,
        /// Key of the title in the string resources.
        pub title_key: String,
        /// Where the window is placed until the user moves it.
        pub location: Dock,
        /// For the button of the window; absent means the title.
        pub icon: Option<super::icons::Icon>,
        /// The command that shows and hides the window: the plugin contributes it too, without required
        /// parameters. The button of the window runs it, so the button, a shortcut and Find Action are the
        /// same; usually it calls `toggle`.
        pub toggle_command: String,
        pub content: ContentKind,
        /// Whether it is shown at its first appearance in the project, before the user or the plugin shows it. A
        /// window the project had before — its plugin registered again, turned off and on, installed again, the
        /// application started again — is shown or hidden as the person left it, hidden when nothing says that.
        pub open_at_start: bool,
        /// Buttons in the title of the window, in this order. A command that does not exist is not an error:
        /// the plugin that owns it may be absent, and the button is not shown. Where the command is not
        /// available, the button is inactive. A command with the parameter `element` gets the selected node,
        /// see `menus.menu-item.command`.
        pub actions: Vec<WindowAction>,
    }

    /// An icon in a cell and what it means: the tooltip of the icon and what a screen reader says.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CellIcon {
        pub icon: super::icons::Icon,
        pub label: super::texts::Label,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub enum TableCell {
        Label(super::texts::Label),
        /// Written by the core in the language of the interface.
        Number(f64),
        Check(bool),
        /// See `cell-kind.icon`.
        Icon(CellIcon),
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct TableRow {
        /// Unique in the table and stable, see `tree-node.id`: the selection and the events name it.
        pub id: String,
        /// One for each column, in the order of the columns.
        pub cells: Vec<TableCell>,
    }

    /// The order the user chose.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TableSort {
        /// The id of a sortable column.
        pub by: String,
        pub descending: bool,
    }

    /// Some rows of a table: the ones from `first` on, at most the number that was asked for.
    #[derive(Clone, Debug, PartialEq)]
    pub struct TablePage {
        /// How many rows the table has, in all.
        pub total: u32,
        /// The index of the first of `rows`, from zero.
        pub first: u32,
        pub rows: Vec<TableRow>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TextField {
        pub value: String,
        /// Key of the text in the empty field.
        pub placeholder_key: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct NumberField {
        pub value: Option<f64>,
        pub min: Option<f64>,
        pub max: Option<f64>,
        /// Only whole numbers.
        pub integer: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FieldChoice {
        pub value: String,
        pub label: super::texts::Label,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ChoiceField {
        /// The value of a choice; absent: none is chosen yet.
        pub value: Option<String>,
        pub choices: Vec<FieldChoice>,
    }

    /// A field and its value.
    #[derive(Clone, Debug, PartialEq)]
    pub enum FieldKind {
        Text(TextField),
        Number(NumberField),
        /// A check box, checked or not.
        Check(bool),
        Choice(ChoiceField),
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct FormField {
        /// Unique in the form: the name of the argument of the command.
        pub id: String,
        /// Key of the label in the string resources.
        pub label_key: String,
        /// Key of the text under the field.
        pub description_key: Option<String>,
        /// The button is inactive while the field is empty.
        pub required: bool,
        pub kind: FieldKind,
        /// Why the plugin did not take the value, shown under the field in the color of errors: it gives it with
        /// the answer to `form` after the command, which calls `refresh`.
        pub error: Option<super::texts::Label>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FormSubmit {
        /// Key of the title of the button.
        pub title_key: String,
        /// A command of the plugin with a parameter for each field, named by its id: `text` for a text and a
        /// choice, `number` or `integer` for a number, `boolean` for a check box. The button runs it with the
        /// values, an empty field without its argument. The core checks the arguments as for any command.
        pub command: String,
    }

    /// Fields that the user fills and a button that runs a command of the plugin with them. The core
    /// checks what is required, the numbers and their limits while the user types, and calls the plugin only
    /// for the button.
    #[derive(Clone, Debug, PartialEq)]
    pub struct FormContent {
        /// The ids unique in the form (`tool-windows.invalid-form`). At most 100 fields, with at most 1000 choices each.
        pub fields: Vec<FormField>,
        pub submit: FormSubmit,
    }

    /// A check box that the user checked or cleared.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CheckChange {
        /// The id of the tree node, the list item or the row.
        pub element: String,
        /// The id of the column of a table; absent for a tree or a list.
        pub cell: Option<String>,
        pub checked: bool,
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
        /// Checked or cleared a check box. Added in 0.4.
        Checked(CheckChange),
    }

    pub trait ToolWindows: Send + Sync + 'static {
        /// Says that the content changed, so the core has to ask for it again. `parent` limits the change
        /// to the children of one tree node; absent means the whole window: the rows of a table in sight, the
        /// fields of a form. Returns without waiting. The core joins repeated calls and asks for nothing while
        /// the window is hidden. Only a tree has parents, and a `native` window has no content to ask for
        /// (`tool-windows.wrong-content`).
        fn refresh(
            &self,
            window: String,
            parent: Option<String>,
        ) -> Result<(), super::errors::ApiError>;
        /// Shows the window and, with `focus`, moves the focus to it. Returns without waiting. A third-party plugin
        /// moves the focus only while a person waits for it, 5 s after they started a command of the plugin or did
        /// something in its window; otherwise the window is shown and the focus stays where it is.
        fn show(&self, window: String, focus: bool) -> Result<(), super::errors::ApiError>;
        /// Shows the window and moves the focus to it; hides it if it already has the focus. Returns without
        /// waiting. The focus of a window of a third-party plugin as with `show`.
        fn toggle(&self, window: String) -> Result<(), super::errors::ApiError>;
        /// Selects a tree node or a list item by its id and scrolls it into sight, the nodes above it
        /// expanded, as when the user moves the selection there; the focus stays where it is and the plugin
        /// is not told `selected`: it chose the node itself. A node that the core has not got yet, such as a
        /// child it is still asking for, is selected when it comes, unless the user selects another one
        /// first. The last call wins. Returns without waiting. Only a tree, a list or a table has nodes: a row of a
        /// table is selected by its id (`tool-windows.wrong-content`).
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

/// Extension point "version control": what the core shows of a version control system, such as git. The
/// colors of the files in the trees and on the tabs, the marks of the changes on the margin of the editor
/// with the panel of a change and its revert, the annotations of the lines: the core keeps the data, works
/// out the rest and draws it, so typing never waits for the provider. The provider gives the data
/// seldom: when a file is opened and when the state of the repository changes.
///
/// Built-in plugins only, and one provider in a registry (`contribution.only-one`): one repository for a
/// project.
pub mod vcs {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct VcsProvider {
        pub id: String,
        /// Run when the user clicks the annotation of a line: a command of the plugin with the parameters
        /// `path` and `revision`, both of the kind `text`, and no other required one (`vcs.invalid-provider`).
        /// It gets the file and the `annotation.revision` of the line. Absent: the click does nothing.
        pub annotation_command: Option<String>,
        /// "Show Diff" of the panel of a change on the margin: a command of the plugin with the parameters
        /// `path` of the kind `text` and `line` of the kind `integer`, the line of the document where the
        /// change is, and no other required one (`vcs.invalid-provider`). Absent: the panel has no such button.
        pub diff_command: Option<String>,
        /// What in the watched directories (`watch`) the core does not tell the provider about: the paths
        /// that change in bulk without changing the state, such as the objects and the journals of git, and
        /// the files that are there only while a program writes, such as `*.lock`. A pattern is a path
        /// relative to the directory, `/` between the names:
        ///
        /// - `name/`: the directory and everything in it, such as `objects/`;
        /// - `*.lock`: every file or directory whose name ends with `.lock`, in any directory;
        /// - `logs/refs/stash`: the file or the directory with this path, and everything in it;
        /// - `!` before a pattern takes back what an earlier one covers: `!objects/info/commit-graph`.
        ///
        /// The last pattern that covers a path decides. `*` is only at the start; no `.`, `..` or empty
        /// names (`vcs.invalid-provider`).
        pub ignored: Vec<String>,
    }

    /// What happened to a file, as one color: the one of the theme role `vcs-<state>`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum FileState {
        /// New in the repository.
        Added,
        Modified,
        /// Gone from the disk, still in the repository.
        Deleted,
        /// Moved here from another path, maybe changed too.
        Renamed,
        /// Not in the repository and not ignored.
        Untracked,
        /// The repository ignores it.
        Ignored,
        /// A merge left it with conflicts.
        Conflicted,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FileStatus {
        /// See `documents`. A directory has a status when the system has one for it as a whole, such as an
        /// ignored `node_modules`: what is in it has the same unless it is listed with a status of its own.
        pub path: String,
        pub state: FileState,
    }

    /// What a file was before its changes: what the marks on the margin are against.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FileBase {
        /// The bytes of the file as the repository has it, in the form of the working tree: with the line
        /// breaks and the filters of the repository, as `git cat-file --filters` gives them. The core reads
        /// them with the encoding of the document. Empty for a file that is new: every line is added.
        pub content: Vec<u8>,
        /// What the user reads about the base, such as a short commit id; data, shown as it is.
        pub revision: String,
    }

    /// Who last changed some lines of a file.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Annotation {
        /// Whole lines of the text of the `file-base`: from the start of the first one to the start of the
        /// line after the last one. The core moves them to the lines of the document by the changes it has;
        /// a line that was changed since has no annotation.
        pub lines: super::text::Range,
        /// The id of the revision, for `annotation-command`.
        pub revision: String,
        /// Data, shown as they are.
        pub author: String,
        /// When the revision was made: seconds since 1970-01-01 UTC. The core writes the date.
        pub time: i64,
        /// The first line of its message, for the tooltip.
        pub summary: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DirectoryChange {
        /// As `watch` named it.
        pub directory: String,
        /// Relative to the directory, `/` between the names: `HEAD`, `refs/heads/main`. Created, changed and
        /// deleted alike; the plugin looks at what is there now.
        pub paths: Vec<String>,
    }

    /// What changed in the watched directories, see `vcs-handler.event`. Changes are joined while the
    /// plugin handles an earlier event and for 50 ms after the first one, as `project-event` joins them.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum VcsEvent {
        /// One entry for each directory where something changed.
        Changed(Vec<DirectoryChange>),
        /// Too much changed to list it, or some events did not reach the plugin: look again at everything in
        /// these directories, as `watch` named them. Empty means all of them.
        Rescan(Vec<String>),
    }

    pub trait Vcs: Send + Sync + 'static {
        /// Replaces the statuses of all files: the ones not listed have none. `provider` is the id of the
        /// contribution. Usually tens of files, all of them in the worst case. Returns at once.
        fn set_statuses(
            &self,
            provider: String,
            statuses: Vec<FileStatus>,
        ) -> Result<(), super::errors::ApiError>;
        /// Says that the bases of these files changed, after a commit, a switch of the branch, a stash: the
        /// core asks `base` and `annotations` again for the ones it shows. Absent means every file. Returns at
        /// once.
        fn bases_changed(
            &self,
            provider: String,
            paths: Option<Vec<String>>,
        ) -> Result<(), super::errors::ApiError>;
        /// The directories the core watches for the provider, such as the directory of git and the common one
        /// of a `git worktree`; they may be outside of the project. Replaces the ones named before; empty means
        /// none. A path is absolute, as the system writes it, or one of the project, see `documents`; a
        /// directory that does not exist (yet) is watched when it is there. Returns at once.
        ///
        /// The core tells `vcs-handler.event` what changed in them, whoever changed it, the provider too. It
        /// is the only way to hear of the directory `.git` of the project: `project-handler` is never told.
        fn watch(
            &self,
            provider: String,
            directories: Vec<String>,
        ) -> Result<(), super::errors::ApiError>;
    }
}

/// What a plugin with a `vcs-provider` implements.
pub mod vcs_handler {
    pub trait VcsHandler: Send + Sync + 'static {
        /// The base of a file of the project; absent when there are no marks for it: not in the repository,
        /// ignored, binary. The limit is 5 s.
        fn base(
            &self,
            provider: String,
            path: String,
        ) -> crate::BoxFuture<'_, Result<Option<super::vcs::FileBase>, super::errors::ApiError>>;
        /// Who last changed each line of the base of a file, for the column of annotations. The core asks when
        /// the user wants the column. The limit is 30 s.
        fn annotations(
            &self,
            provider: String,
            path: String,
        ) -> crate::BoxFuture<'_, Result<Vec<super::vcs::Annotation>, super::errors::ApiError>>;
        /// Event: something changed in the watched directories. The limit is 50 ms.
        fn event(
            &self,
            provider: String,
            event: super::vcs::VcsEvent,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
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
        pub native_views: Arc<dyn super::native_views::NativeViews>,
        pub vcs: Arc<dyn super::vcs::Vcs>,
        pub pick_lists: Arc<dyn super::pick_lists::PickLists>,
        pub dialogs: Arc<dyn super::dialogs::Dialogs>,
        pub terminals: Arc<dyn super::terminals::Terminals>,
        pub system: Arc<dyn super::system::System>,
        pub storage: Arc<dyn super::storage::Storage>,
        pub clipboard: Arc<dyn super::clipboard::Clipboard>,
        pub secrets: Arc<dyn super::secrets::Secrets>,
        pub leaving: Arc<dyn super::leaving::Leaving>,
        pub decorations: Arc<dyn super::decorations::Decorations>,
        pub plugins: Arc<dyn super::plugins::Plugins>,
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
        pub vcs_handler: Option<Arc<dyn super::vcs_handler::VcsHandler>>,
        pub pick_list_handler: Option<Arc<dyn super::pick_list_handler::PickListHandler>>,
        pub terminal_handler: Option<Arc<dyn super::terminal_handler::TerminalHandler>>,
    }
}

/// What a built-in plugin calls and implements: the contract, and the handlers that only built-in plugins have. The engine
/// module and the SDK are made from `plugin`, so what is added here changes nothing for a third-party plugin.
pub mod built_in {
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
        pub native_views: Arc<dyn super::native_views::NativeViews>,
        pub vcs: Arc<dyn super::vcs::Vcs>,
        pub pick_lists: Arc<dyn super::pick_lists::PickLists>,
        pub dialogs: Arc<dyn super::dialogs::Dialogs>,
        pub terminals: Arc<dyn super::terminals::Terminals>,
        pub system: Arc<dyn super::system::System>,
        pub storage: Arc<dyn super::storage::Storage>,
        pub clipboard: Arc<dyn super::clipboard::Clipboard>,
        pub secrets: Arc<dyn super::secrets::Secrets>,
        pub leaving: Arc<dyn super::leaving::Leaving>,
        pub decorations: Arc<dyn super::decorations::Decorations>,
        pub plugins: Arc<dyn super::plugins::Plugins>,
    }

    /// The handlers a plugin implements: only the ones its contributions need.
    #[derive(Clone, Default)]
    pub struct Exports {
        pub code_insight_handler: Option<Arc<dyn super::code_insight_handler::CodeInsightHandler>>,
        pub command_handler: Option<Arc<dyn super::command_handler::CommandHandler>>,
        pub settings_handler: Option<Arc<dyn super::settings_handler::SettingsHandler>>,
        pub tool_window_handler: Option<Arc<dyn super::tool_window_handler::ToolWindowHandler>>,
        pub document_handler: Option<Arc<dyn super::document_handler::DocumentHandler>>,
        pub project_handler: Option<Arc<dyn super::project_handler::ProjectHandler>>,
        pub language_handler: Option<Arc<dyn super::language_handler::LanguageHandler>>,
        pub search_handler: Option<Arc<dyn super::search_handler::SearchHandler>>,
        pub background_handler: Option<Arc<dyn super::background_handler::BackgroundHandler>>,
        pub vcs_handler: Option<Arc<dyn super::vcs_handler::VcsHandler>>,
        pub pick_list_handler: Option<Arc<dyn super::pick_list_handler::PickListHandler>>,
        pub terminal_handler: Option<Arc<dyn super::terminal_handler::TerminalHandler>>,
    }
}
