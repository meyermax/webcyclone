//! One editor tab: a gpui-component code editor showing one file.

use std::path::PathBuf;

use gpui_kit::component::{
    dock::{BasePanel, Panel, PanelEvent},
    input::{Editor, EditorState},
};
use gpui_kit::*;

use crate::language::language_for_path;

pub struct EditorPanel {
    focus: FocusHandle,
    editor: Entity<EditorState>,
    title: SharedString,
}

impl EditorPanel {
    /// Builds the editor for `path` with `text` already read from disk.
    pub fn new(path: PathBuf, text: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = language_for_path(&path);
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language)
                .line_number(true)
                .folding(true)
                .default_value(text)
        });
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());

        Self {
            focus: cx.focus_handle(),
            editor,
            title: title.into(),
        }
    }

    /// The state of the code editor inside this tab (bench mode, language server).
    pub fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    #[cfg(test)]
    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text().to_string()
    }

    #[cfg(test)]
    pub fn language_name(&self, cx: &App) -> SharedString {
        self.editor.read(cx).language_name()
    }
}

impl EventEmitter<PanelEvent> for EditorPanel {}

impl Focusable for EditorPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        // Focusing the tab focuses the text, so typing works right after opening.
        self.editor.read(cx).focus_handle(cx)
    }
}

impl BasePanel for EditorPanel {
    fn panel_name(&self) -> &'static str {
        "EditorPanel"
    }
}

impl Panel for EditorPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.title.clone()
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for EditorPanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("editor-panel")
            .test_support()
            .size_full()
            .track_focus(&self.focus)
            .child(Editor::new(&self.editor).appearance(false).size_full())
    }
}
