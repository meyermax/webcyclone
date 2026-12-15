//! The preview of Find in Files (NAV-7, UI-21): the name of the file of the chosen line and, muted, its directory;
//! under them the file in an editor that cannot be changed, with its syntax and the numbers of its lines, the line
//! of the match standing out (the caret is on it) and in the middle, the match marked. It is not a document: no
//! tab, no events for plugins. The text is the one the search saw, from `documents.read`, also what is not saved.

use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _,
    Window,
    component::{
        ActiveTheme as _, Sizable as _,
        input::{
            Editor, EditorState, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle,
        },
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{
    api::{documents::Documents, languages::Location, positions::Lines},
    language_of,
};

/// Element id of the preview.
pub const PREVIEW_ID: &str = "search-preview";
/// Element id of the title of the preview: the name of the file and its directory.
pub const PREVIEW_TITLE_ID: &str = "search-preview-title";

pub(crate) struct Preview {
    documents: Option<Arc<dyn Documents>>,
    state: Shown,
    /// The place that is to be shown.
    wanted: Option<Location>,
    /// The line to put in the middle, and how many frames more to look at it.
    to_center: Option<(usize, usize)>,
    _reading: Option<Task<()>>,
}

enum Shown {
    Nothing,
    Reading,
    Failed(SharedString),
    File {
        path: String,
        text: Arc<str>,
        editor: Entity<EditorState>,
        /// The match.
        marks: RangeDecorationCollection,
    },
}

/// Frames to wait for the editor to know the size of its lines.
const FRAMES_TO_CENTER: usize = 3;

impl Preview {
    pub(crate) fn new(documents: Option<Arc<dyn Documents>>) -> Self {
        Self {
            documents,
            state: Shown::Nothing,
            wanted: None,
            to_center: None,
            _reading: None,
        }
    }

    /// The path of the file that is shown, and the place in it.
    pub fn shown(&self) -> Option<(&str, &Location)> {
        match (&self.state, &self.wanted) {
            (Shown::File { path, .. }, Some(wanted)) if wanted.path == *path => {
                Some((path, wanted))
            }
            _ => None,
        }
    }

    /// What is marked as the match, as byte ranges of the text.
    pub fn marked(&self, cx: &gpui_kit::App) -> Vec<std::ops::Range<usize>> {
        match &self.state {
            Shown::File { marks, .. } => marks.get_ranges(cx),
            Shown::Nothing | Shown::Reading | Shown::Failed(_) => Vec::new(),
        }
    }

    /// The lines that the editor of the preview shows, once it has laid them out.
    pub fn visible_lines(&self, cx: &gpui_kit::App) -> Option<std::ops::Range<usize>> {
        match &self.state {
            Shown::File { editor, .. } => editor.read(cx).visible_row_range(),
            Shown::Nothing | Shown::Reading | Shown::Failed(_) => None,
        }
    }

    /// The line of the caret: the one that stands out.
    pub fn caret_line(&self, cx: &gpui_kit::App) -> Option<usize> {
        match &self.state {
            Shown::File { editor, .. } => Some(editor.read(cx).cursor_position().line as usize),
            Shown::Nothing | Shown::Reading | Shown::Failed(_) => None,
        }
    }

    /// The text the editor of the preview has.
    pub fn text(&self, cx: &gpui_kit::App) -> Option<String> {
        match &self.state {
            Shown::File { editor, .. } => Some(editor.read(cx).value().to_string()),
            Shown::Nothing | Shown::Reading | Shown::Failed(_) => None,
        }
    }

    pub(crate) fn clear(&mut self, cx: &mut Context<Self>) {
        self.wanted = None;
        self._reading = None;
        self.state = Shown::Nothing;
        cx.notify();
    }

    /// Shows a place; the file is read in the background unless it is shown already (AR-4).
    pub(crate) fn show(&mut self, place: Location, window: &mut Window, cx: &mut Context<Self>) {
        if self.wanted.as_ref() == Some(&place) {
            return;
        }
        let same_file = matches!(&self.state, Shown::File { path, .. } if *path == place.path);
        self.wanted = Some(place.clone());
        if same_file {
            self.mark(cx);
            return;
        }
        let Some(documents) = self.documents.clone() else {
            self.state = Shown::Failed(t!("find_in_files.no_preview").into());
            cx.notify();
            return;
        };
        if !matches!(self.state, Shown::File { .. }) {
            self.state = Shown::Reading;
        }
        let path = place.path.clone();
        let reading = cx.background_spawn(async move { documents.read(path).await });
        self._reading = Some(cx.spawn_in(window, async move |this, cx| {
            let text = reading.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.wanted.as_ref().map(|wanted| &wanted.path) != Some(&place.path) {
                    return; // another one is wanted by now
                }
                this.state = match text {
                    Ok(text) => {
                        let text: Arc<str> = text.into();
                        let editor = editor(&place.path, &text, window, cx);
                        let marks = editor.update(cx, |editor, cx| {
                            editor.create_range_decorations_collection(Vec::new(), cx)
                        });
                        Shown::File {
                            path: place.path.clone(),
                            text,
                            editor,
                            marks,
                        }
                    }
                    Err(error) => {
                        Shown::Failed(t!("find_in_files.unreadable", reason = error.message).into())
                    }
                };
                this.mark(cx);
            });
        }));
        cx.notify();
    }

    /// Marks the match and puts it in the middle, once the editor knows the size of its lines.
    fn mark(&mut self, cx: &mut Context<Self>) {
        let (
            Shown::File {
                text,
                editor,
                marks,
                ..
            },
            Some(wanted),
        ) = (&self.state, &self.wanted)
        else {
            return;
        };
        let lines = Lines::new(text);
        let range = lines.offsets(text, wanted.range);
        let line = wanted.range.start.line as usize;
        let marked = RangeDecoration::new(range.clone())
            .with_style(RangeDecorationStyle::Fill)
            .with_color(cx.theme().warning.opacity(0.35));
        marks.set(vec![marked], cx);
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(range.start..range.start, cx)
        });
        self.to_center = Some((line, FRAMES_TO_CENTER));
        cx.notify();
    }

    /// After a frame, when the editor has laid its lines out. The first layout of a new editor may see
    /// another number of lines than the next ones, so it is done for a few frames.
    fn center_after_frame(&mut self, cx: &mut Context<Self>) {
        let (Some((line, frames)), Shown::File { editor, .. }) = (self.to_center, &self.state)
        else {
            return;
        };
        editor.update(cx, |editor, cx| center(editor, line, cx));
        self.to_center = (frames > 1).then_some((line, frames - 1));
        cx.notify();
    }
}

fn editor(
    path: &str,
    text: &str,
    window: &mut Window,
    cx: &mut Context<Preview>,
) -> Entity<EditorState> {
    let language = highlighting(language_of(path));
    let text = SharedString::from(text.to_owned());
    cx.new(|cx| {
        let mut editor = EditorState::new(window, cx)
            .language(language)
            .line_number(true)
            // As in an editor tab: wrapping lays out every line first.
            .soft_wrap(false)
            .default_value(text);
        editor.set_readonly(true, cx);
        editor
    })
}

/// The name of the grammar of gpui-kit for a language of the API (`documents.wit`).
fn highlighting(language: &str) -> &'static str {
    match language {
        "typescript" => "typescript",
        "typescriptreact" => "tsx",
        "javascript" | "javascriptreact" => "javascript",
        "json" | "jsonc" => "json",
        "css" => "css",
        "scss" => "scss",
        "html" => "html",
        "markdown" => "markdown",
        _ => "text",
    }
}

/// Scrolls so that the line is in the middle of what is seen; nothing before the first layout.
fn center(editor: &mut EditorState, line: usize, cx: &mut Context<EditorState>) {
    let (Some(height), Some(visible)) = (editor.line_height(), editor.visible_row_range()) else {
        return;
    };
    let rows = visible.len().max(1);
    let top = line.saturating_sub(rows / 2);
    let y = -(top as f64) * f64::from(f32::from(height));
    editor.set_scroll_y_f64(y, cx);
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.to_center.is_some() {
            cx.defer_in(window, |this, _, cx| this.center_after_frame(cx));
        }
        let title = match &self.state {
            Shown::File { path, .. } => Some(title(path, cx)),
            Shown::Nothing | Shown::Reading | Shown::Failed(_) => None,
        };
        let note = |text: SharedString| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(crate::look::TEXT_SIZE)
                .text_color(cx.theme().muted_foreground)
                .child(text)
        };
        let content = match &self.state {
            Shown::Nothing => {
                note(t!("find_in_files.nothing_to_preview").into()).into_any_element()
            }
            Shown::Reading => note(t!("find_in_files.reading").into()).into_any_element(),
            Shown::Failed(reason) => note(reason.clone()).into_any_element(),
            Shown::File { editor, path, .. } => Editor::new(editor)
                .appearance(false)
                .aria_label(SharedString::from(path.clone()))
                .size_full()
                // The spacing of the lines of the editor (UI-15).
                .when_some(crate::code_line_height(window, cx), |editor, height| {
                    editor.line_height(height)
                })
                .into_any_element(),
        };
        div()
            .id(PREVIEW_ID)
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(cx.theme().border)
            .children(title)
            .child(div().flex_1().min_h_0().child(content))
    }
}

/// The icon and the name of the file, its directory muted after them.
fn title(path: &str, cx: &mut Context<Preview>) -> impl IntoElement + use<> {
    let (directory, name) = match path.rsplit_once('/') {
        Some((directory, name)) => (directory, name),
        None => ("", path),
    };
    let words = match directory.is_empty() {
        true => name.to_owned(),
        false => format!("{name} {directory}"),
    };
    let icon = crate::icons::file_picture(name)
        .element(cx)
        .with_size(crate::look::ICON_SIZE);
    div()
        .id(PREVIEW_TITLE_ID)
        .test_support()
        .aria_label(SharedString::from(words))
        .flex()
        .flex_none()
        .items_center()
        .gap(crate::look::ICON_GAP)
        .h(crate::look::FIND_IN_FILES_BAR - px(8.))
        .px_3()
        .border_b_1()
        .border_color(cx.theme().border)
        .text_size(crate::look::TEXT_SIZE)
        .child(div().flex_none().child(icon))
        .child(div().flex_none().child(SharedString::from(name.to_owned())))
        .when(!directory.is_empty(), |title| {
            title.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(directory.to_owned())),
            )
        })
}
