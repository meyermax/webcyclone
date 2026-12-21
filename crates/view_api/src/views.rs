//! The factories of a plugin and what they make, on Rune (docs/decisions/0052, 0155).
//!
//! This is the seam the station R0 left for R2 (the host of native views in the window) and R5 (the terminal, the
//! first view of a plugin): the shape is the one of `main`, the GPUI types are gone. A view does not know the state
//! of the window it is in: its element tree uses the erased handlers of Rune (`TxHandler`, the `*_any` and
//! `*_handler` forms) and keeps its own state, and the window asks it every frame whether it has to be built again
//! ([`NativeView::poll`]).

use std::{collections::BTreeMap, rc::Rc};

use rune::{El, Ime};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError};

use crate::{
    main_thread::{MainThreadCommands, MainThreadRequests, main_thread_commands},
    theme::Look,
    wake::Wake,
};

/// The code of the error of a command whose view is not open (`ErrorCode::NativeViewsNotOpen` of the core).
pub const NOT_OPEN: &str = "native-views.not-open";

/// The code of the error of a command whose view panicked: the panic stops in the view (REL-1,
/// docs/decisions/0063).
pub const FAILED: &str = "native-views.failed";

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

    /// What the input method of the system composes for a caret the view draws itself (`El::ime_cursor`): Rune gives
    /// it to the app (`App::on_ime`), and the window gives it to the view whose caret has the input method. Returns
    /// whether the view took it. The terminal composes dead keys and CJK at its cursor this way (docs/decisions/0160).
    fn ime(&self, _ime: &Ime) -> bool {
        false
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
    wake: Wake,
}

impl Default for NativeViews {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeViews {
    pub fn new() -> Self {
        let (main_thread, requests) = main_thread_commands();
        Self {
            factories: BTreeMap::new(),
            main_thread,
            requests: Some(requests),
            wake: Wake::default(),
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

    /// What wakes the window of the views from another thread: the plugin takes it for its views, the window connects
    /// it to its waker when it takes the views ([`Wake::connect`]). A clone of the same.
    pub fn wake(&self) -> Wake {
        self.wake.clone()
    }

    /// For the window: the factory of a contribution.
    pub fn factory(&self, id: &str) -> Option<&Factory> {
        self.factories.get(id)
    }

    /// For the window: the contributions that have a factory.
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        self.factories.keys()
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
