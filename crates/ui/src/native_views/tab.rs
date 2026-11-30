//! A tab of the editor area with a native view (`editor-view`).

use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::dock::{BasePanel, Panel, PanelEvent},
    div,
};
use webcyclone_view_api::NativeView;

use crate::key_contexts;

/// The tab of a view for a key. While the focus is in it, the key context `view == <id>` holds, and not
/// `editor`: it is not an editor. Its title is the one the view says.
pub struct NativeTab {
    /// The contribution.
    view_id: SharedString,
    key: SharedString,
    /// What the editor area calls it: the close button runs the command of closing with it.
    name: SharedString,
    view: NativeView,
}

impl NativeTab {
    pub(super) fn new(view_id: &str, key: &str, view: NativeView) -> Self {
        Self {
            view_id: SharedString::new(view_id),
            key: SharedString::new(key),
            name: format!("{view_id}:{key}").into(),
            view,
        }
    }

    /// The id of the `editor-view`.
    pub fn view_id(&self) -> &str {
        &self.view_id
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn view(&self) -> &NativeView {
        &self.view
    }

    pub(super) fn is(&self, view: &str, key: &str) -> bool {
        self.view_id == view && self.key == key
    }
}

/// Element id of the content of the tab of a native view.
pub fn native_tab_id(name: &str) -> SharedString {
    format!("native-view:{name}").into()
}

impl EventEmitter<PanelEvent> for NativeTab {}

impl Focusable for NativeTab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.view.focus_handle().clone()
    }
}

impl BasePanel for NativeTab {
    fn panel_name(&self) -> &'static str {
        "NativeView"
    }
}

impl Panel for NativeTab {
    fn tab_name(&self, _: &App) -> Option<SharedString> {
        Some(self.name.clone())
    }

    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.view.title_text(cx)
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for NativeTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(native_tab_id(&self.name))
            .test_support()
            .role(Role::Region)
            .aria_label(self.view.title_text(cx))
            .key_context(key_contexts::view(&self.view_id))
            .size_full()
            .child(self.view.view().clone())
    }
}
