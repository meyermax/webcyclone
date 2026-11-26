//! One editor tab: a view of a document. The tab knows its document, the document knows no tab.

use gpui_kit::{
    Action as _, App, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, KeyContext, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Sizable as _,
        button::Button,
        dock::{BasePanel, Panel, PanelEvent},
        h_flex,
        input::{Editor, EditorState, Undo},
    },
    div,
    prelude::FluentBuilder as _,
};
use rust_i18n::t;
use webcyclone_ui::{commands::RunCommand, key_contexts};

use crate::{
    document::Document,
    plugin::{KEEP_CHANGES, RELOAD_FROM_DISK},
};

/// Element id of the editor in front.
pub const EDITOR_TAB_ID: &str = "editor-tab";
/// Element id of the bar that says that the file changed on the disk while the text had changes.
pub const CONFLICT_BAR_ID: &str = "conflict-bar";
/// Element id of the bar that says that the file is gone.
pub const DELETED_BAR_ID: &str = "deleted-bar";
/// Element ids of the buttons of the conflict bar.
pub const KEEP_CHANGES_ID: &str = "keep-changes";
pub const RELOAD_FROM_DISK_ID: &str = "reload-from-disk";

/// The tab is not in front any more: the time to save it (ED-5).
pub(crate) struct LeftTab;

pub struct EditorTab {
    document: Entity<Document>,
    /// The one of the document, which never changes.
    editor: Entity<EditorState>,
    _subscription: Subscription,
}

impl EventEmitter<PanelEvent> for EditorTab {}
impl EventEmitter<LeftTab> for EditorTab {}

impl EditorTab {
    pub(crate) fn new(document: Entity<Document>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&document, |_, _, cx| cx.notify());
        let editor = document.read(cx).editor().clone();
        Self {
            document,
            editor,
            _subscription: subscription,
        }
    }

    /// The path of the file, as the documents name it.
    pub fn path<'a>(&self, cx: &'a App) -> &'a str {
        self.document.read(cx).name()
    }

    pub fn document(&self) -> &Entity<Document> {
        &self.document
    }

    pub fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    /// The name of the file, which the tab shows.
    fn file_name(&self, cx: &App) -> SharedString {
        let name = self.document.read(cx).name();
        let name = name.rsplit('/').next().unwrap_or(name);
        SharedString::new(name)
    }

    fn bar(&self, cx: &App) -> Option<gpui_kit::AnyElement> {
        let document = self.document.read(cx);
        let bar = |id: &'static str, text: String| {
            h_flex()
                .id(id)
                .test_support()
                .aria_label(SharedString::from(text.clone()))
                .w_full()
                .px_2()
                .py_1()
                .gap_2()
                .border_b_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().warning)
                .text_color(cx.theme().warning_foreground)
                .child(div().flex_grow_1().child(text))
        };
        let command_button = |id: &'static str, text: String, command: &'static str| {
            Button::new(id)
                .label(text)
                .xsmall()
                .outline()
                .tab_stop(false)
                .on_click(move |_, window, cx| {
                    window.dispatch_action(RunCommand::new(command).boxed_clone(), cx);
                })
        };
        if document.has_conflict() {
            let bar = bar(CONFLICT_BAR_ID, t!("tab.conflict").into_owned())
                .child(command_button(
                    KEEP_CHANGES_ID,
                    t!("tab.keep_changes").into_owned(),
                    KEEP_CHANGES,
                ))
                .child(command_button(
                    RELOAD_FROM_DISK_ID,
                    t!("tab.reload_from_disk").into_owned(),
                    RELOAD_FROM_DISK,
                ));
            return Some(bar.into_any_element());
        }
        if document.is_deleted() {
            let bar = bar(DELETED_BAR_ID, t!("tab.deleted").into_owned());
            return Some(bar.into_any_element());
        }
        None
    }
}

impl Focusable for EditorTab {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.document.read(cx).editor().read(cx).focus_handle(cx)
    }
}

impl BasePanel for EditorTab {
    fn panel_name(&self) -> &'static str {
        "Editor"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        match active {
            true => self
                .document
                .update(cx, |document, cx| document.activate(cx)),
            false => cx.emit(LeftTab),
        }
    }
}

impl Panel for EditorTab {
    /// The name of the document: the tab bar draws the icon of its type (UI-5).
    fn tab_name(&self, cx: &App) -> Option<SharedString> {
        Some(SharedString::new(self.path(cx)))
    }

    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let document = self.document.read(cx);
        let name = self.file_name(cx);
        // The mark of a file with changes that are not saved, as the other editors have it.
        let mark = document.is_modified().then_some("*");
        let is_deleted = document.is_deleted();
        h_flex()
            .children(mark)
            .child(name)
            .when(is_deleted, |title| title.line_through())
            .when(document.has_conflict(), |title| {
                title.font_weight(FontWeight::BOLD)
            })
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for EditorTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.file_name(cx);
        let document = self.document.read(cx);
        let mut context = KeyContext::default();
        context.add(key_contexts::EDITOR);
        context.set(key_contexts::EDITOR_LANGUAGE, document.language());
        let editor = document.editor().clone();
        let undone = self.document.downgrade();
        // NAV-2: the completion list, the signature and the hover of the language providers.
        let assist = crate::language::assist(&self.document, window, cx);
        crate::language::keys(div().id(EDITOR_TAB_ID), &assist)
            .test_support()
            .aria_label(name.clone())
            .key_context(context)
            .size_full()
            .flex()
            .flex_col()
            // Before the editor takes it back: a change of several files may follow (PL-7).
            .capture_action(move |_: &Undo, _, cx| {
                let _ = undone.update(cx, |document, _| document.press_undo());
            })
            .children(self.bar(cx))
            .child(
                Editor::new(&editor)
                    .appearance(false)
                    .aria_label(name)
                    .size_full(),
            )
            .child(assist)
    }
}
