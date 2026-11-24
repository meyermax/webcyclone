//! One editor tab.

use std::path::Path;

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        dock::{BasePanel, Panel, PanelEvent},
        input::{Editor, EditorState},
    },
    div,
};
use webcyclone_ui::key_contexts;

use crate::language::language_of;

/// Element id of the editor in front.
pub const EDITOR_TAB_ID: &str = "editor-tab";

pub struct EditorTab {
    path: String,
    title: SharedString,
    editor: Entity<EditorState>,
}

impl EditorTab {
    pub(crate) fn new(
        path: String,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let language = language_of(Path::new(&path));
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language)
                .line_number(true)
                .folding(true)
                // Wrapping lays out every line of the file before the first frame
                // (docs/plans/stage-0/report-bench.md).
                .soft_wrap(false)
                .default_value(text)
        });
        let name = path.rsplit('/').next().unwrap_or(&path);
        let title = SharedString::new(name);
        Self {
            path,
            title,
            editor,
        }
    }

    /// The path of the file, relative to the root of the project.
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }
}

impl EventEmitter<PanelEvent> for EditorTab {}

impl Focusable for EditorTab {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.read(cx).focus_handle(cx)
    }
}

impl BasePanel for EditorTab {
    fn panel_name(&self) -> &'static str {
        "Editor"
    }
}

impl Panel for EditorTab {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.title.clone()
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for EditorTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(EDITOR_TAB_ID)
            .test_support()
            .aria_label(self.title.clone())
            .key_context(key_contexts::EDITOR)
            .size_full()
            .child(
                Editor::new(&self.editor)
                    .appearance(false)
                    .aria_label(self.title.clone())
                    .size_full(),
            )
    }
}
