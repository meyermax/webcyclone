//! What a built-in plugin sees of the native views: in the product this is a small crate of its own,
//! `webcyclone-view-api`, next to `webcyclone-plugin-api`. The plugin depends on it and on gpui-kit, never
//! on `webcyclone-ui` (AR-3): the core hosts the views and the plugin only gives them.
//!
//! The contract has the data half (WIT): the contribution that names the view, its title, its place, its
//! commands with their conditions and keys. This half is the code: one factory per contribution, which the
//! core calls in the main thread when the view has to be shown (AR-4: it must not wait for anything).

use std::{collections::HashMap, rc::Rc};

use gpui_kit::{AnyView, App, FocusHandle, SharedString, Window};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError};

/// A command of a view: done in the main thread, here and now, with the view at hand.
pub type ViewCommand = Rc<dyn Fn(Vec<Argument>, &mut Window, &mut App) -> Result<(), ApiError>>;

/// What a factory gives: the view, where its focus is, and what its commands do.
pub struct NativeView {
    pub view: AnyView,
    pub focus: FocusHandle,
    /// The title of an editor tab: a tab of a diff says which file. A tool window has its title in the
    /// contribution.
    pub title: SharedString,
    /// The commands of the view by id. The contribution of each one is in the manifest of the plugin, with
    /// a condition such as `tool-window == git.commit`; here is only what it does.
    pub commands: Vec<(SharedString, ViewCommand)>,
}

/// What the view asks of the core in the main thread. The data of its plugin it has itself: the factory
/// captured it.
pub trait ViewHost {
    /// Opens an editor tab with the native view `view` for `key`, or brings the one there is to the
    /// front (the service `native-views.open` of the proposal, which a plugin calls from any thread).
    fn open_tab(&self, view: &str, key: &str, window: &mut Window, cx: &mut App);
}

/// Creates a view: `key` is empty for a tool window and says what an editor tab shows.
pub type Factory = Rc<dyn Fn(&str, &Rc<dyn ViewHost>, &mut Window, &mut App) -> NativeView>;

/// The factories of one plugin, by contribution id. The plugin makes them together with its record
/// (`fn native(host: Host) -> (Plugin, NativeViews)`), so they share its state; the core keeps them for
/// the window of the project and drops them with it.
#[derive(Default, Clone)]
pub struct NativeViews {
    factories: HashMap<SharedString, Factory>,
}

impl NativeViews {
    pub fn add(
        &mut self,
        id: impl Into<SharedString>,
        factory: impl Fn(&str, &Rc<dyn ViewHost>, &mut Window, &mut App) -> NativeView + 'static,
    ) {
        self.factories.insert(id.into(), Rc::new(factory));
    }

    pub fn factory(&self, id: &str) -> Option<&Factory> {
        self.factories.get(id)
    }

    pub fn ids(&self) -> impl Iterator<Item = &SharedString> {
        self.factories.keys()
    }
}

/// A command of a view that comes from another thread, such as one another plugin runs, goes to the window
/// of the view this way. The product moves these from `webcyclone-ui` (0022) into the view API.
pub use webcyclone_ui::commands::{MainThreadCommands, MainThreadRequests, main_thread_commands};
