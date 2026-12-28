//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/sdk.rs`. Do not edit:
//! change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! The handlers of a plugin, each optional, and the exports of the world that call them.

use std::{future::Future, rc::Rc};

use crate::{Answer, Exports, Plugin, api, call};

/// The version of the contract the SDK is made for. The host loads a module of this version only: one of another
/// version is refused with `port.other-contract`, and the plugin is ported again.
pub const API_VERSION: &str = "0.4.2";

/// The handlers of a plugin, each optional: the Rust form of the methods of `export default { … }` of TypeScript.
/// [`Plugin::activate`] gives them: `Handlers::new().command_run(run).tool_window_list_items(items)`.
///
/// A handler is a function of the arguments of the contract that returns a future of `Result<T, ApiError>`, such as
/// an `async fn`. The host calls only the handlers the contributions of `plugin.toml` need; one they need and the
/// plugin does not give ends with `plugin.missing-handler`, and an event the plugin does not listen to is nothing.
#[derive(Default)]
pub struct Handlers {
    command_run: Option<Rc<dyn Fn(String, Vec<api::commands::Argument>) -> Answer<()>>>,
    settings_changed: Option<Rc<dyn Fn(String, api::values::Value) -> Answer<()>>>,
    tool_window_tree_children:
        Option<Rc<dyn Fn(String, Option<String>) -> Answer<Vec<api::tool_windows::TreeNode>>>>,
    tool_window_list_items: Option<Rc<dyn Fn(String) -> Answer<Vec<api::tool_windows::ListItem>>>>,
    tool_window_text: Option<Rc<dyn Fn(String) -> Answer<String>>>,
    tool_window_table_rows: Option<
        Rc<
            dyn Fn(
                String,
                Option<api::tool_windows::TableSort>,
                u32,
                u32,
            ) -> Answer<api::tool_windows::TablePage>,
        >,
    >,
    tool_window_form: Option<Rc<dyn Fn(String) -> Answer<api::tool_windows::FormContent>>>,
    tool_window_event: Option<Rc<dyn Fn(String, api::tool_windows::ToolWindowEvent) -> Answer<()>>>,
    document_event: Option<Rc<dyn Fn(api::documents::DocumentEvent) -> Answer<()>>>,
    project_event: Option<Rc<dyn Fn(api::project::ProjectEvent) -> Answer<()>>>,
    language_complete: Option<
        Rc<
            dyn Fn(
                String,
                api::languages::Place,
                Option<String>,
            ) -> Answer<api::languages::CompletionList>,
        >,
    >,
    language_resolve_completion: Option<
        Rc<
            dyn Fn(
                String,
                api::documents::Document,
                String,
            ) -> Answer<api::languages::CompletionDetails>,
        >,
    >,
    language_hover: Option<
        Rc<dyn Fn(String, api::languages::Place) -> Answer<Option<api::languages::HoverText>>>,
    >,
    language_signatures: Option<
        Rc<
            dyn Fn(
                String,
                api::languages::Place,
                api::languages::SignatureReason,
            ) -> Answer<Option<api::languages::SignatureHelp>>,
        >,
    >,
    language_locate: Option<
        Rc<
            dyn Fn(
                String,
                api::languages::Place,
                api::languages::Target,
            ) -> Answer<Vec<api::languages::Location>>,
        >,
    >,
    language_prepare_rename: Option<
        Rc<dyn Fn(String, api::languages::Place) -> Answer<Option<api::languages::RenameCheck>>>,
    >,
    language_rename: Option<
        Rc<dyn Fn(String, api::languages::Place, String) -> Answer<api::languages::RenameAnswer>>,
    >,
    language_code_actions: Option<
        Rc<
            dyn Fn(
                String,
                api::documents::Document,
                api::text::Range,
                Option<api::languages::CodeActionKind>,
            ) -> Answer<Vec<api::languages::CodeAction>>,
        >,
    >,
    language_resolve_code_action: Option<
        Rc<
            dyn Fn(
                String,
                api::documents::Document,
                String,
            ) -> Answer<Vec<api::documents::DocumentEdits>>,
        >,
    >,
    language_format: Option<
        Rc<
            dyn Fn(
                String,
                api::documents::Document,
                Option<api::text::Range>,
            ) -> Answer<Option<Vec<api::text::TextEdit>>>,
        >,
    >,
    language_document_symbols: Option<
        Rc<dyn Fn(String, api::documents::Document) -> Answer<Vec<api::languages::DocumentSymbol>>>,
    >,
    language_line_marks: Option<
        Rc<
            dyn Fn(
                String,
                api::documents::Document,
                api::text::Range,
            ) -> Answer<Vec<api::languages::LineMark>>,
        >,
    >,
    search: Option<Rc<dyn Fn(String, api::search::SearchQuery) -> Answer<()>>>,
    background_run: Option<Rc<dyn Fn(String) -> Answer<()>>>,
    vcs_base: Option<Rc<dyn Fn(String, String) -> Answer<Option<api::vcs::FileBase>>>>,
    vcs_annotations: Option<Rc<dyn Fn(String, String) -> Answer<Vec<api::vcs::Annotation>>>>,
    vcs_event: Option<Rc<dyn Fn(String, api::vcs::VcsEvent) -> Answer<()>>>,
    pick_list_items:
        Option<Rc<dyn Fn(String, Option<String>) -> Answer<Vec<api::pick_lists::PickItem>>>>,
    terminal_run:
        Option<Rc<dyn Fn(String, u32, String, api::processes::ProcessCommand) -> Answer<()>>>,
    terminal_stop: Option<Rc<dyn Fn(String, u32) -> Answer<()>>>,
}

impl Handlers {
    /// No handler: a plugin that only does something at its top level.
    pub fn new() -> Self {
        Self::default()
    }

    /// The methods it has, as the engine of JavaScript names them: `commandHandler.run`. The host compares them with
    /// what the contributions of `plugin.toml` need.
    pub fn methods(&self) -> Vec<String> {
        let mut methods = Vec::new();
        if self.command_run.is_some() {
            methods.push("commandHandler.run".to_owned());
        }
        if self.settings_changed.is_some() {
            methods.push("settingsHandler.changed".to_owned());
        }
        if self.tool_window_tree_children.is_some() {
            methods.push("toolWindowHandler.treeChildren".to_owned());
        }
        if self.tool_window_list_items.is_some() {
            methods.push("toolWindowHandler.listItems".to_owned());
        }
        if self.tool_window_text.is_some() {
            methods.push("toolWindowHandler.text".to_owned());
        }
        if self.tool_window_table_rows.is_some() {
            methods.push("toolWindowHandler.tableRows".to_owned());
        }
        if self.tool_window_form.is_some() {
            methods.push("toolWindowHandler.form".to_owned());
        }
        if self.tool_window_event.is_some() {
            methods.push("toolWindowHandler.event".to_owned());
        }
        if self.document_event.is_some() {
            methods.push("documentHandler.event".to_owned());
        }
        if self.project_event.is_some() {
            methods.push("projectHandler.event".to_owned());
        }
        if self.language_complete.is_some() {
            methods.push("languageHandler.complete".to_owned());
        }
        if self.language_resolve_completion.is_some() {
            methods.push("languageHandler.resolveCompletion".to_owned());
        }
        if self.language_hover.is_some() {
            methods.push("languageHandler.hover".to_owned());
        }
        if self.language_signatures.is_some() {
            methods.push("languageHandler.signatures".to_owned());
        }
        if self.language_locate.is_some() {
            methods.push("languageHandler.locate".to_owned());
        }
        if self.language_prepare_rename.is_some() {
            methods.push("languageHandler.prepareRename".to_owned());
        }
        if self.language_rename.is_some() {
            methods.push("languageHandler.rename".to_owned());
        }
        if self.language_code_actions.is_some() {
            methods.push("languageHandler.codeActions".to_owned());
        }
        if self.language_resolve_code_action.is_some() {
            methods.push("languageHandler.resolveCodeAction".to_owned());
        }
        if self.language_format.is_some() {
            methods.push("languageHandler.format".to_owned());
        }
        if self.language_document_symbols.is_some() {
            methods.push("languageHandler.documentSymbols".to_owned());
        }
        if self.language_line_marks.is_some() {
            methods.push("languageHandler.lineMarks".to_owned());
        }
        if self.search.is_some() {
            methods.push("searchHandler.search".to_owned());
        }
        if self.background_run.is_some() {
            methods.push("backgroundHandler.run".to_owned());
        }
        if self.vcs_base.is_some() {
            methods.push("vcsHandler.base".to_owned());
        }
        if self.vcs_annotations.is_some() {
            methods.push("vcsHandler.annotations".to_owned());
        }
        if self.vcs_event.is_some() {
            methods.push("vcsHandler.event".to_owned());
        }
        if self.pick_list_items.is_some() {
            methods.push("pickListHandler.items".to_owned());
        }
        if self.terminal_run.is_some() {
            methods.push("terminalHandler.run".to_owned());
        }
        if self.terminal_stop.is_some() {
            methods.push("terminalHandler.stop".to_owned());
        }
        methods
    }

    /// Runs a command of this plugin. The core has checked the arguments against the parameters.
    /// The limit is 5 s.
    ///
    /// The method `commandHandler.run` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn command_run<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, Vec<api::commands::Argument>) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.command_run = Some(Rc::new(move |command, args| {
            Box::pin(handler(command, args)) as Answer<()>
        }));
        self
    }

    /// Event: the value of a setting of this plugin changed. The limit is 50 ms. A third-party plugin that is woken and
    /// not loaded yet gets the last value of each setting that changed meanwhile once it is loaded; one that sleeps is
    /// not told and reads its settings when it wakes.
    ///
    /// The method `settingsHandler.changed` of `export default` in TypeScript; without it the plugin does not listen.
    pub fn settings_changed<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::values::Value) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.settings_changed = Some(Rc::new(move |key, value| {
            Box::pin(handler(key, value)) as Answer<()>
        }));
        self
    }

    /// The children of a tree node in the order they are shown; without `parent` the top level.
    /// The limit is 5 s.
    ///
    /// The method `toolWindowHandler.treeChildren` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn tool_window_tree_children<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, Option<String>) -> R + 'static,
        R: Future<Output = Result<Vec<api::tool_windows::TreeNode>, api::errors::ApiError>>
            + 'static,
    {
        self.tool_window_tree_children = Some(Rc::new(move |window, parent| {
            Box::pin(handler(window, parent)) as Answer<Vec<api::tool_windows::TreeNode>>
        }));
        self
    }

    /// The items of a list in the order they are shown. The limit is 5 s.
    ///
    /// The method `toolWindowHandler.listItems` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn tool_window_list_items<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String) -> R + 'static,
        R: Future<Output = Result<Vec<api::tool_windows::ListItem>, api::errors::ApiError>>
            + 'static,
    {
        self.tool_window_list_items = Some(Rc::new(move |window| {
            Box::pin(handler(window)) as Answer<Vec<api::tool_windows::ListItem>>
        }));
        self
    }

    /// The text of the window; 100 000 lines are shown, and 5000 characters of a line. The limit is 5 s.
    ///
    /// The method `toolWindowHandler.text` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn tool_window_text<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String) -> R + 'static,
        R: Future<Output = Result<String, api::errors::ApiError>> + 'static,
    {
        self.tool_window_text = Some(Rc::new(move |window| {
            Box::pin(handler(window)) as Answer<String>
        }));
        self
    }

    /// At most `count` rows of a table from the row `first` on, counted from zero, in the order of `sort`, absent: the plugin's own. The
    /// core asks for the pages around the rows in sight, again after `refresh` and when the user sorts, and
    /// drops answers for an order that is not the current one. The limit is 5 s. Added in 0.4.
    ///
    /// The method `toolWindowHandler.tableRows` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn tool_window_table_rows<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, Option<api::tool_windows::TableSort>, u32, u32) -> R + 'static,
        R: Future<Output = Result<api::tool_windows::TablePage, api::errors::ApiError>> + 'static,
    {
        self.tool_window_table_rows = Some(Rc::new(move |window, sort, first, count| {
            Box::pin(handler(window, sort, first, count)) as Answer<api::tool_windows::TablePage>
        }));
        self
    }

    /// The fields of a form, with their values. The core asks when the window is shown and after `refresh`;
    /// what the user typed meanwhile stays where the field is the same. The limit is 5 s. Added in 0.4.
    ///
    /// The method `toolWindowHandler.form` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn tool_window_form<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String) -> R + 'static,
        R: Future<Output = Result<api::tool_windows::FormContent, api::errors::ApiError>> + 'static,
    {
        self.tool_window_form = Some(Rc::new(move |window| {
            Box::pin(handler(window)) as Answer<api::tool_windows::FormContent>
        }));
        self
    }

    /// Event: the user did something in the window. The limit is 50 ms: start a command for anything
    /// longer.
    ///
    /// The method `toolWindowHandler.event` of `export default` in TypeScript; without it the plugin does not listen.
    pub fn tool_window_event<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::tool_windows::ToolWindowEvent) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.tool_window_event = Some(Rc::new(move |window, event| {
            Box::pin(handler(window, event)) as Answer<()>
        }));
        self
    }

    /// Event: something happened to a document in one of the languages of the listener. The limit is
    /// 50 ms. The documents that are open when the plugin is registered are in
    /// `documents.open-documents`.
    ///
    /// The method `documentHandler.event` of `export default` in TypeScript; without it the plugin does not listen.
    pub fn document_event<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(api::documents::DocumentEvent) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.document_event = Some(Rc::new(move |event| Box::pin(handler(event)) as Answer<()>));
        self
    }

    /// Event: something happened to the project. The limit is 50 ms.
    ///
    /// The method `projectHandler.event` of `export default` in TypeScript; without it the plugin does not listen.
    pub fn project_event<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(api::project::ProjectEvent) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.project_event = Some(Rc::new(move |event| Box::pin(handler(event)) as Answer<()>));
        self
    }

    /// `trigger` is the character that the user typed; absent when the user asked or goes on typing a
    /// word.
    ///
    /// The method `languageHandler.complete` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_complete<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::languages::Place, Option<String>) -> R + 'static,
        R: Future<Output = Result<api::languages::CompletionList, api::errors::ApiError>> + 'static,
    {
        self.language_complete = Some(Rc::new(move |provider, place, trigger| {
            Box::pin(handler(provider, place, trigger)) as Answer<api::languages::CompletionList>
        }));
        self
    }

    /// `data` is the one of an item of the last answer to `complete`.
    ///
    /// The method `languageHandler.resolveCompletion` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_resolve_completion<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::documents::Document, String) -> R + 'static,
        R: Future<Output = Result<api::languages::CompletionDetails, api::errors::ApiError>>
            + 'static,
    {
        self.language_resolve_completion = Some(Rc::new(move |provider, document, data| {
            Box::pin(handler(provider, document, data)) as Answer<api::languages::CompletionDetails>
        }));
        self
    }

    ///
    /// The method `languageHandler.hover` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_hover<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::languages::Place) -> R + 'static,
        R: Future<Output = Result<Option<api::languages::HoverText>, api::errors::ApiError>>
            + 'static,
    {
        self.language_hover = Some(Rc::new(move |provider, place| {
            Box::pin(handler(provider, place)) as Answer<Option<api::languages::HoverText>>
        }));
        self
    }

    ///
    /// The method `languageHandler.signatures` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_signatures<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::languages::Place, api::languages::SignatureReason) -> R + 'static,
        R: Future<Output = Result<Option<api::languages::SignatureHelp>, api::errors::ApiError>>
            + 'static,
    {
        self.language_signatures = Some(Rc::new(move |provider, place, reason| {
            Box::pin(handler(provider, place, reason))
                as Answer<Option<api::languages::SignatureHelp>>
        }));
        self
    }

    /// The usages include the declaration.
    ///
    /// The method `languageHandler.locate` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_locate<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::languages::Place, api::languages::Target) -> R + 'static,
        R: Future<Output = Result<Vec<api::languages::Location>, api::errors::ApiError>> + 'static,
    {
        self.language_locate = Some(Rc::new(move |provider, place, target| {
            Box::pin(handler(provider, place, target)) as Answer<Vec<api::languages::Location>>
        }));
        self
    }

    /// Absent if there is nothing with a name.
    ///
    /// The method `languageHandler.prepareRename` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_prepare_rename<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::languages::Place) -> R + 'static,
        R: Future<Output = Result<Option<api::languages::RenameCheck>, api::errors::ApiError>>
            + 'static,
    {
        self.language_prepare_rename = Some(Rc::new(move |provider, place| {
            Box::pin(handler(provider, place)) as Answer<Option<api::languages::RenameCheck>>
        }));
        self
    }

    ///
    /// The method `languageHandler.rename` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_rename<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::languages::Place, String) -> R + 'static,
        R: Future<Output = Result<api::languages::RenameAnswer, api::errors::ApiError>> + 'static,
    {
        self.language_rename = Some(Rc::new(move |provider, place, new_name| {
            Box::pin(handler(provider, place, new_name)) as Answer<api::languages::RenameAnswer>
        }));
        self
    }

    /// What can be done about the range; `kind` limits it to one kind.
    ///
    /// The method `languageHandler.codeActions` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_code_actions<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(
                String,
                api::documents::Document,
                api::text::Range,
                Option<api::languages::CodeActionKind>,
            ) -> R
            + 'static,
        R: Future<Output = Result<Vec<api::languages::CodeAction>, api::errors::ApiError>>
            + 'static,
    {
        self.language_code_actions = Some(Rc::new(move |provider, document, range, kind| {
            Box::pin(handler(provider, document, range, kind))
                as Answer<Vec<api::languages::CodeAction>>
        }));
        self
    }

    /// The edits of an action of the last answer to `code-actions`. The core applies them. Empty if the
    /// provider did it all with `documents.apply`.
    ///
    /// The method `languageHandler.resolveCodeAction` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_resolve_code_action<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::documents::Document, String) -> R + 'static,
        R: Future<Output = Result<Vec<api::documents::DocumentEdits>, api::errors::ApiError>>
            + 'static,
    {
        self.language_resolve_code_action = Some(Rc::new(move |provider, document, data| {
            Box::pin(handler(provider, document, data))
                as Answer<Vec<api::documents::DocumentEdits>>
        }));
        self
    }

    /// The edits that format the document or a range of it, possibly none. Absent if the provider does not
    /// format it, or no range: the next one is asked. An error is the answer, unlike with the other
    /// functions: the document is not formatted in another style because of it, and the user is told.
    ///
    /// The method `languageHandler.format` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_format<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::documents::Document, Option<api::text::Range>) -> R + 'static,
        R: Future<Output = Result<Option<Vec<api::text::TextEdit>>, api::errors::ApiError>>
            + 'static,
    {
        self.language_format = Some(Rc::new(move |provider, document, range| {
            Box::pin(handler(provider, document, range)) as Answer<Option<Vec<api::text::TextEdit>>>
        }));
        self
    }

    ///
    /// The method `languageHandler.documentSymbols` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_document_symbols<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::documents::Document) -> R + 'static,
        R: Future<Output = Result<Vec<api::languages::DocumentSymbol>, api::errors::ApiError>>
            + 'static,
    {
        self.language_document_symbols = Some(Rc::new(move |provider, document| {
            Box::pin(handler(provider, document)) as Answer<Vec<api::languages::DocumentSymbol>>
        }));
        self
    }

    /// The marks of the declarations whose names start in `lines`, in the order of the lines; several on a
    /// line are possible, one of a kind. The core asks for the lines it shows and a few around them, after
    /// the text has not changed for a while, and again when the document or another file has changed.
    ///
    /// The method `languageHandler.lineMarks` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn language_line_marks<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::documents::Document, api::text::Range) -> R + 'static,
        R: Future<Output = Result<Vec<api::languages::LineMark>, api::errors::ApiError>> + 'static,
    {
        self.language_line_marks = Some(Rc::new(move |provider, document, lines| {
            Box::pin(handler(provider, document, lines)) as Answer<Vec<api::languages::LineMark>>
        }));
        self
    }

    /// Looks for the query and adds the results with `search.add` as it finds them. Ends when there are no
    /// more. A search that is not needed any more is cancelled: the future is dropped at its next `await`
    /// and `search.add` answers no. The limit is 60 s.
    ///
    /// The method `searchHandler.search` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn search<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::search::SearchQuery) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.search = Some(Rc::new(move |source, query| {
            Box::pin(handler(source, query)) as Answer<()>
        }));
        self
    }

    /// Runs a task. There is no limit of time, but the rules for threads hold: work that takes long gives
    /// its thread back at an `await` now and then. When the contribution is removed, the future is dropped
    /// at its next `await`.
    ///
    /// The method `backgroundHandler.run` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn background_run<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.background_run = Some(Rc::new(move |task| Box::pin(handler(task)) as Answer<()>));
        self
    }

    /// The base of a file of the project; absent when there are no marks for it: not in the repository,
    /// ignored, binary. The limit is 5 s.
    ///
    /// The method `vcsHandler.base` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn vcs_base<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, String) -> R + 'static,
        R: Future<Output = Result<Option<api::vcs::FileBase>, api::errors::ApiError>> + 'static,
    {
        self.vcs_base = Some(Rc::new(move |provider, path| {
            Box::pin(handler(provider, path)) as Answer<Option<api::vcs::FileBase>>
        }));
        self
    }

    /// Who last changed each line of the base of a file, for the column of annotations. The core asks when
    /// the user wants the column. The limit is 30 s.
    ///
    /// The method `vcsHandler.annotations` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn vcs_annotations<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, String) -> R + 'static,
        R: Future<Output = Result<Vec<api::vcs::Annotation>, api::errors::ApiError>> + 'static,
    {
        self.vcs_annotations = Some(Rc::new(move |provider, path| {
            Box::pin(handler(provider, path)) as Answer<Vec<api::vcs::Annotation>>
        }));
        self
    }

    /// Event: something changed in the watched directories. The limit is 50 ms.
    ///
    /// The method `vcsHandler.event` of `export default` in TypeScript; without it the plugin does not listen.
    pub fn vcs_event<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, api::vcs::VcsEvent) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.vcs_event = Some(Rc::new(move |provider, event| {
            Box::pin(handler(provider, event)) as Answer<()>
        }));
        self
    }

    /// The items of a list in the order they are shown; of more than 10 000 the first ones are kept. The limit is 5 s.
    ///
    /// The method `pickListHandler.items` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn pick_list_items<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, Option<String>) -> R + 'static,
        R: Future<Output = Result<Vec<api::pick_lists::PickItem>, api::errors::ApiError>> + 'static,
    {
        self.pick_list_items = Some(Rc::new(move |list, context| {
            Box::pin(handler(list, context)) as Answer<Vec<api::pick_lists::PickItem>>
        }));
        self
    }

    /// Opens a tab and starts the program of `terminals.run` in it, with the number of the run; the core has
    /// checked the trust. A program by its absolute path — every program of a third-party plugin — is started as it
    /// is, with the environment of the command, without the shell of the user. Says `terminals.ended` when the
    /// program ends. The limit is 5 s.
    ///
    /// The method `terminalHandler.run` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn terminal_run<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, u32, String, api::processes::ProcessCommand) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.terminal_run = Some(Rc::new(move |provider, run, title, command| {
            Box::pin(handler(provider, run, title, command)) as Answer<()>
        }));
        self
    }

    /// Ends the program of a run. The limit is 5 s.
    ///
    /// The method `terminalHandler.stop` of `export default` in TypeScript; without it a call ends with `plugin.missing-handler`.
    pub fn terminal_stop<F, R>(mut self, handler: F) -> Self
    where
        F: Fn(String, u32) -> R + 'static,
        R: Future<Output = Result<(), api::errors::ApiError>> + 'static,
    {
        self.terminal_stop = Some(Rc::new(move |provider, run| {
            Box::pin(handler(provider, run)) as Answer<()>
        }));
        self
    }
}

impl std::fmt::Debug for Handlers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handlers")
            .field("methods", &self.methods())
            .finish()
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::command_handler::Guest
    for Exports<P>
{
    async fn run(
        command: String,
        args: Vec<api::commands::Argument>,
    ) -> Result<(), api::errors::ApiError> {
        call("commandHandler.run", None, move |handlers| {
            handlers
                .command_run
                .as_ref()
                .map(|handler| handler(command, args))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::settings_handler::Guest
    for Exports<P>
{
    async fn changed(key: String, value: api::values::Value) -> Result<(), api::errors::ApiError> {
        call("settingsHandler.changed", Some(()), move |handlers| {
            handlers
                .settings_changed
                .as_ref()
                .map(|handler| handler(key, value))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::tool_window_handler::Guest
    for Exports<P>
{
    async fn tree_children(
        window: String,
        parent: Option<String>,
    ) -> Result<Vec<api::tool_windows::TreeNode>, api::errors::ApiError> {
        call("toolWindowHandler.treeChildren", None, move |handlers| {
            handlers
                .tool_window_tree_children
                .as_ref()
                .map(|handler| handler(window, parent))
        })
        .await
    }
    async fn list_items(
        window: String,
    ) -> Result<Vec<api::tool_windows::ListItem>, api::errors::ApiError> {
        call("toolWindowHandler.listItems", None, move |handlers| {
            handlers
                .tool_window_list_items
                .as_ref()
                .map(|handler| handler(window))
        })
        .await
    }
    async fn text(window: String) -> Result<String, api::errors::ApiError> {
        call("toolWindowHandler.text", None, move |handlers| {
            handlers
                .tool_window_text
                .as_ref()
                .map(|handler| handler(window))
        })
        .await
    }
    async fn table_rows(
        window: String,
        sort: Option<api::tool_windows::TableSort>,
        first: u32,
        count: u32,
    ) -> Result<api::tool_windows::TablePage, api::errors::ApiError> {
        call("toolWindowHandler.tableRows", None, move |handlers| {
            handlers
                .tool_window_table_rows
                .as_ref()
                .map(|handler| handler(window, sort, first, count))
        })
        .await
    }
    async fn form(window: String) -> Result<api::tool_windows::FormContent, api::errors::ApiError> {
        call("toolWindowHandler.form", None, move |handlers| {
            handlers
                .tool_window_form
                .as_ref()
                .map(|handler| handler(window))
        })
        .await
    }
    async fn event(
        window: String,
        event: api::tool_windows::ToolWindowEvent,
    ) -> Result<(), api::errors::ApiError> {
        call("toolWindowHandler.event", Some(()), move |handlers| {
            handlers
                .tool_window_event
                .as_ref()
                .map(|handler| handler(window, event))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::document_handler::Guest
    for Exports<P>
{
    async fn event(event: api::documents::DocumentEvent) -> Result<(), api::errors::ApiError> {
        call("documentHandler.event", Some(()), move |handlers| {
            handlers
                .document_event
                .as_ref()
                .map(|handler| handler(event))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::project_handler::Guest
    for Exports<P>
{
    async fn event(event: api::project::ProjectEvent) -> Result<(), api::errors::ApiError> {
        call("projectHandler.event", Some(()), move |handlers| {
            handlers
                .project_event
                .as_ref()
                .map(|handler| handler(event))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::language_handler::Guest
    for Exports<P>
{
    async fn complete(
        provider: String,
        place: api::languages::Place,
        trigger: Option<String>,
    ) -> Result<api::languages::CompletionList, api::errors::ApiError> {
        call("languageHandler.complete", None, move |handlers| {
            handlers
                .language_complete
                .as_ref()
                .map(|handler| handler(provider, place, trigger))
        })
        .await
    }
    async fn resolve_completion(
        provider: String,
        document: api::documents::Document,
        data: String,
    ) -> Result<api::languages::CompletionDetails, api::errors::ApiError> {
        call("languageHandler.resolveCompletion", None, move |handlers| {
            handlers
                .language_resolve_completion
                .as_ref()
                .map(|handler| handler(provider, document, data))
        })
        .await
    }
    async fn hover(
        provider: String,
        place: api::languages::Place,
    ) -> Result<Option<api::languages::HoverText>, api::errors::ApiError> {
        call("languageHandler.hover", None, move |handlers| {
            handlers
                .language_hover
                .as_ref()
                .map(|handler| handler(provider, place))
        })
        .await
    }
    async fn signatures(
        provider: String,
        place: api::languages::Place,
        reason: api::languages::SignatureReason,
    ) -> Result<Option<api::languages::SignatureHelp>, api::errors::ApiError> {
        call("languageHandler.signatures", None, move |handlers| {
            handlers
                .language_signatures
                .as_ref()
                .map(|handler| handler(provider, place, reason))
        })
        .await
    }
    async fn locate(
        provider: String,
        place: api::languages::Place,
        target: api::languages::Target,
    ) -> Result<Vec<api::languages::Location>, api::errors::ApiError> {
        call("languageHandler.locate", None, move |handlers| {
            handlers
                .language_locate
                .as_ref()
                .map(|handler| handler(provider, place, target))
        })
        .await
    }
    async fn prepare_rename(
        provider: String,
        place: api::languages::Place,
    ) -> Result<Option<api::languages::RenameCheck>, api::errors::ApiError> {
        call("languageHandler.prepareRename", None, move |handlers| {
            handlers
                .language_prepare_rename
                .as_ref()
                .map(|handler| handler(provider, place))
        })
        .await
    }
    async fn rename(
        provider: String,
        place: api::languages::Place,
        new_name: String,
    ) -> Result<api::languages::RenameAnswer, api::errors::ApiError> {
        call("languageHandler.rename", None, move |handlers| {
            handlers
                .language_rename
                .as_ref()
                .map(|handler| handler(provider, place, new_name))
        })
        .await
    }
    async fn code_actions(
        provider: String,
        document: api::documents::Document,
        range: api::text::Range,
        kind: Option<api::languages::CodeActionKind>,
    ) -> Result<Vec<api::languages::CodeAction>, api::errors::ApiError> {
        call("languageHandler.codeActions", None, move |handlers| {
            handlers
                .language_code_actions
                .as_ref()
                .map(|handler| handler(provider, document, range, kind))
        })
        .await
    }
    async fn resolve_code_action(
        provider: String,
        document: api::documents::Document,
        data: String,
    ) -> Result<Vec<api::documents::DocumentEdits>, api::errors::ApiError> {
        call("languageHandler.resolveCodeAction", None, move |handlers| {
            handlers
                .language_resolve_code_action
                .as_ref()
                .map(|handler| handler(provider, document, data))
        })
        .await
    }
    async fn format(
        provider: String,
        document: api::documents::Document,
        range: Option<api::text::Range>,
    ) -> Result<Option<Vec<api::text::TextEdit>>, api::errors::ApiError> {
        call("languageHandler.format", None, move |handlers| {
            handlers
                .language_format
                .as_ref()
                .map(|handler| handler(provider, document, range))
        })
        .await
    }
    async fn document_symbols(
        provider: String,
        document: api::documents::Document,
    ) -> Result<Vec<api::languages::DocumentSymbol>, api::errors::ApiError> {
        call("languageHandler.documentSymbols", None, move |handlers| {
            handlers
                .language_document_symbols
                .as_ref()
                .map(|handler| handler(provider, document))
        })
        .await
    }
    async fn line_marks(
        provider: String,
        document: api::documents::Document,
        lines: api::text::Range,
    ) -> Result<Vec<api::languages::LineMark>, api::errors::ApiError> {
        call("languageHandler.lineMarks", None, move |handlers| {
            handlers
                .language_line_marks
                .as_ref()
                .map(|handler| handler(provider, document, lines))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::search_handler::Guest
    for Exports<P>
{
    async fn search(
        source: String,
        query: api::search::SearchQuery,
    ) -> Result<(), api::errors::ApiError> {
        call("searchHandler.search", None, move |handlers| {
            handlers
                .search
                .as_ref()
                .map(|handler| handler(source, query))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::background_handler::Guest
    for Exports<P>
{
    async fn run(task: String) -> Result<(), api::errors::ApiError> {
        call("backgroundHandler.run", None, move |handlers| {
            handlers
                .background_run
                .as_ref()
                .map(|handler| handler(task))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::vcs_handler::Guest
    for Exports<P>
{
    async fn base(
        provider: String,
        path: String,
    ) -> Result<Option<api::vcs::FileBase>, api::errors::ApiError> {
        call("vcsHandler.base", None, move |handlers| {
            handlers
                .vcs_base
                .as_ref()
                .map(|handler| handler(provider, path))
        })
        .await
    }
    async fn annotations(
        provider: String,
        path: String,
    ) -> Result<Vec<api::vcs::Annotation>, api::errors::ApiError> {
        call("vcsHandler.annotations", None, move |handlers| {
            handlers
                .vcs_annotations
                .as_ref()
                .map(|handler| handler(provider, path))
        })
        .await
    }
    async fn event(
        provider: String,
        event: api::vcs::VcsEvent,
    ) -> Result<(), api::errors::ApiError> {
        call("vcsHandler.event", Some(()), move |handlers| {
            handlers
                .vcs_event
                .as_ref()
                .map(|handler| handler(provider, event))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::pick_list_handler::Guest
    for Exports<P>
{
    async fn items(
        list: String,
        context: Option<String>,
    ) -> Result<Vec<api::pick_lists::PickItem>, api::errors::ApiError> {
        call("pickListHandler.items", None, move |handlers| {
            handlers
                .pick_list_items
                .as_ref()
                .map(|handler| handler(list, context))
        })
        .await
    }
}

impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::terminal_handler::Guest
    for Exports<P>
{
    async fn run(
        provider: String,
        run: u32,
        title: String,
        command: api::processes::ProcessCommand,
    ) -> Result<(), api::errors::ApiError> {
        call("terminalHandler.run", None, move |handlers| {
            handlers
                .terminal_run
                .as_ref()
                .map(|handler| handler(provider, run, title, command))
        })
        .await
    }
    async fn stop(provider: String, run: u32) -> Result<(), api::errors::ApiError> {
        call("terminalHandler.stop", None, move |handlers| {
            handlers
                .terminal_stop
                .as_ref()
                .map(|handler| handler(provider, run))
        })
        .await
    }
}
