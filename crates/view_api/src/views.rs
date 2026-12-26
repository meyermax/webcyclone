//! The factories of a plugin and what they make, on Rune (docs/decisions/0052, 0155).
//!
//! This is the seam the station R0 left for R2 (the host of native views in the window) and R5 (the terminal, the
//! first view of a plugin): the shape is the one of `main`, the GPUI types are gone. A view does not know the state
//! of the window it is in: its element tree uses the erased handlers of Rune (`TxHandler`, the `*_any` and
//! `*_handler` forms) and keeps its own state, and the window asks it every frame whether it has to be built again
//! ([`NativeView::poll`]).

use std::{collections::BTreeMap, path::PathBuf, rc::Rc};

use rune::{El, TextEdit, Tx};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError};

use crate::{
    buttons::{ButtonChanges, WindowButtons, window_buttons},
    host::ViewHost,
    main_thread::{MainThreadCommands, MainThreadRequests, main_thread_commands},
    theme::Look,
};

/// The code of the error of a command whose view is not open (`ErrorCode::NativeViewsNotOpen` of the core).
pub const NOT_OPEN: &str = "native-views.not-open";

/// The code of the error of a command whose view panicked: the panic stops in the view (REL-1,
/// docs/decisions/0063).
pub const FAILED: &str = "native-views.failed";

/// A file or a directory that was dropped on a view: a plugin does not look at the disk itself (AR-3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    /// On the disk.
    pub path: PathBuf,
    pub is_directory: bool,
}

/// A view a plugin draws itself: the content of a tool window whose content is `native`, or an editor tab of an
/// `editor-view`. Everything is called on the main thread while the person waits for the frame (AR-4): what takes
/// time runs in the background and the view shows it when it is there.
pub trait NativeView {
    /// The title of the tab or of the window.
    fn title(&self) -> String;

    /// The element tree of the view in the place the window gives it, with the colors of the theme.
    fn view(&self, look: &Look) -> El;

    /// Whether the view has changed since the last frame and has to be built again: the window asks every time it
    /// polls (Rune's `poll`). `now` is the time of the frame in seconds.
    fn poll(&self, _now: f64) -> bool {
        false
    }

    /// Does a command of the view (one of the contributions of its plugin) in the main thread.
    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        Err(not_open(command))
    }

    /// The window that hosts the view gives it the waker of the window once the view is made (station R2,
    /// docs/decisions/0157): what the view learns on its own threads — a log that came, the output of a program — rings
    /// it, and the window asks [`NativeView::poll`] in the frame that follows. A view that changes only by the person's
    /// input needs none: a press or a key builds the window again.
    fn connect(&self, _wake: rune::Waker) {}

    /// The window that hosts the view gives it the texts of the resources of its plugin in the language of the
    /// interface (QA-4) once the view is made, before it is drawn: `texts("console.tab-log")` (station R2,
    /// docs/decisions/0157).
    fn texts(&self, _texts: Texts) {}

    /// The window that hosts the view gives it what the window does for views — pictures, the colors of the code, commands —
    /// once the view is made, before it is drawn (station S2, docs/decisions/0163).
    fn host(&self, _host: Rc<dyn ViewHost>) {}

    /// The tab of the view came to the front of the editors: what the view scrolled is at its start again, since the
    /// window keeps the elements in sight only. Called before [`NativeView::settle`] of the same frame (station S2,
    /// docs/decisions/0163).
    fn shown(&self) {}

    /// Called in every frame the view is shown, after [`NativeView::poll`], with the transaction of the window: where the
    /// view scrolls or moves the focus for something that did not come from its own handlers, such as a command that
    /// another thread runs or a text that was read (station S2, docs/decisions/0163).
    fn settle(&self, _tx: &mut Tx) {}

    /// The project closes or the application quits: what the view keeps for the next run (`storage`) it gives now, right
    /// before the stores of the plugins are written. Its programs still run. Nothing waits for it: only what is at hand
    /// (U27, docs/decisions/0190).
    fn closes(&self) {}

    /// The person closes the tab of the view in the editors. `false`: the tab stays and the view says why, such as a
    /// program that runs in it; it answers `true` when it is asked again (U28, docs/decisions/0190).
    fn may_close(&self) -> bool {
        true
    }

    /// The tabs of the content the view has in the title of its tool window, and the one it shows (UI-25,
    /// docs/decisions/0150); `None` for a view without them.
    fn content_tabs(&self) -> Option<ContentTabs> {
        None
    }

    /// Shows the tab `id` of the content: a click on it in the title, a command, the tab kept from the last run.
    fn select_tab(&self, id: &str) -> Result<(), ApiError> {
        Err(not_open(&format!("tab {id}")))
    }

    /// The id of what is selected in the view, if anything: a command with the parameter `element` gets it, run by its
    /// keys, a button of the title of the window or Find Action (`menus.wit`), as for a tree of the core.
    fn element(&self) -> Option<String> {
        None
    }

    /// The ids of everything that is selected in the view, from the top down, when it is several; else nothing. A command
    /// with the parameter `elements` gets them, and the conditions of commands see `several-elements`, as in a tree of the
    /// core (U10, G10).
    fn elements(&self) -> Vec<String> {
        Vec::new()
    }

    /// The key of the element in the view that takes the focus when the window gets it; `None`: the view itself.
    fn focus_key(&self) -> Option<String> {
        None
    }

    /// The text of a field the view draws (`ViewHost::field`), by the key the view gave it: Rune types into it. `None`: the
    /// field is gone (station S2, docs/decisions/0163).
    fn field(&mut self, _key: &str) -> Option<&mut TextEdit> {
        None
    }

    /// The person changed the text of a field of the view, which [`NativeView::field`] has now.
    fn typed(&self, _key: &str) {}

    /// Files and directories were dropped on a place of the view (`ViewHost::takes_files`), by the key the view gave it, in
    /// their order.
    fn take_files(&self, _key: &str, _files: &[Dropped]) {}

    /// What the input method composes for a caret the view draws itself (`El::ime_cursor`): Rune gives it to the app
    /// (`App::on_ime`), the window to the native view that has the focus. Returns whether the view took it: the
    /// terminal composes dead keys and CJK at its cursor so (station R5, docs/decisions/0160).
    fn ime(&self, _ime: &rune::Ime) -> bool {
        false
    }
}

/// The texts of the resources of a plugin by their keys, in the language of the interface (QA-4).
pub type Texts = std::sync::Arc<dyn Fn(&str) -> String + Send + Sync>;

/// One tab of the content of a tool window (UI-25, docs/decisions/0150): the core draws it in the title of the window,
/// after the name of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentTab {
    /// The same in every run: the core keeps the selected tab of the window by it, and the conditions of commands see
    /// it as `tool-window-tab`.
    pub id: String,
    /// In the language of the interface.
    pub label: String,
}

/// The tabs of the content of a tool window, in their order, and the one the view shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentTabs {
    pub tabs: Vec<ContentTab>,
    pub selected: String,
}

impl ContentTabs {
    /// Where the selected tab is in the order.
    pub fn selected_index(&self) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == self.selected)
    }
}

/// Makes the view of one contribution. `key` is empty for a tool window; for an editor tab it is what the plugin
/// gave `native-views.open`. Called on the main thread when the window or the tab is shown for the first time.
pub type Factory = Rc<dyn Fn(&str) -> Box<dyn NativeView>>;

/// The factories of one plugin by the ids of its contributions. The plugin makes them together with its record, so
/// that they share its state:
///
/// `pub fn plugin(host: Host) -> (Plugin, NativeViews)`
///
/// The window of the project keeps them and drops them with it. They also carry the commands of the views that
/// another thread runs: the handler of the plugin passes such a command to the window ([`NativeViews::main_thread`]).
pub struct NativeViews {
    factories: BTreeMap<String, Factory>,
    main_thread: MainThreadCommands,
    requests: Option<MainThreadRequests>,
    buttons: WindowButtons,
    button_changes: Option<ButtonChanges>,
}

impl Default for NativeViews {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeViews {
    pub fn new() -> Self {
        let (main_thread, requests) = main_thread_commands();
        let (buttons, button_changes) = window_buttons();
        Self {
            factories: BTreeMap::new(),
            main_thread,
            requests: Some(requests),
            buttons,
            button_changes: Some(button_changes),
        }
    }

    /// The factory of the contribution `id`; another one for the same id replaces it.
    pub fn add(
        &mut self,
        id: impl Into<String>,
        factory: impl Fn(&str) -> Box<dyn NativeView> + 'static,
    ) {
        self.factories.insert(id.into(), Rc::new(factory));
    }

    /// For the handler of the plugin: a command of a view that comes from another thread is done by the window of
    /// the view this way.
    pub fn main_thread(&self) -> MainThreadCommands {
        self.main_thread.clone()
    }

    /// For the plugin: which of its tool windows have a button at the edge of the window now.
    pub fn buttons(&self) -> WindowButtons {
        self.buttons.clone()
    }

    /// For the window: the news of [`Self::buttons`], once.
    pub fn take_button_changes(&mut self) -> Option<ButtonChanges> {
        self.button_changes.take()
    }

    /// For the window: the factory of a contribution.
    pub fn factory(&self, id: &str) -> Option<&Factory> {
        self.factories.get(id)
    }

    /// For the window: the contributions that have a factory.
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        self.factories.keys()
    }

    /// For the window: the commands that the handler of the plugin asks the window to do, once; the factories stay
    /// (station R2, docs/decisions/0157).
    pub fn take_requests(&mut self) -> Option<MainThreadRequests> {
        self.requests.take()
    }

    /// For the window: the factories, and the commands that the handler of the plugin asks the window to do. The
    /// requests are there once.
    pub fn into_parts(self) -> (BTreeMap<String, Factory>, Option<MainThreadRequests>) {
        (self.factories, self.requests)
    }
}

/// The error of a command of a view that is not open.
pub fn not_open(command: &str) -> ApiError {
    ApiError {
        code: NOT_OPEN.into(),
        place: format!("command {command}"),
        message: "the view of the command is not open".into(),
        expected: "an open view of the plugin".into(),
        fix: "show the view first".into(),
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sample;

    impl NativeView for Sample {
        fn title(&self) -> String {
            "Sample".into()
        }

        fn view(&self, _look: &Look) -> El {
            rune::text("sample")
        }
    }

    /// RU-4, RU-7: the window finds the factory of a contribution and the view it makes; a command the view does not
    /// do is refused with the code of a view that is not open.
    #[test]
    fn ru4_ru7_a_factory_makes_the_view_of_its_contribution() {
        let mut views = NativeViews::new();
        views.add("sample.window", |_key: &str| {
            Box::new(Sample) as Box<dyn NativeView>
        });
        assert_eq!(views.ids().collect::<Vec<_>>(), ["sample.window"]);
        assert!(views.factory("sample.other").is_none());
        let view = views.factory("sample.window").expect("the factory")("");
        assert_eq!(view.title(), "Sample");
        let error = view.run("sample.do", Vec::new()).unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.place.as_str()),
            (NOT_OPEN, "command sample.do")
        );
        let (factories, requests) = views.into_parts();
        assert_eq!(factories.len(), 1);
        assert!(requests.is_some());
    }
}
