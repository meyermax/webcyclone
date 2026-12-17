//! One editor tab: a view of a document. The tab knows its document, the document knows no view.
//!
//! The tab has what the actions of the editor work with besides the text (docs/decisions/0029): the panel of
//! search and replace, the bar of Go to Line, the menu of the right button, the column selection by keys and
//! what the last extensions and occurrences of the selection were.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui_kit::{
    Action as _, AnyElement, App, AppContext as _, ClipboardItem, Context, DismissEvent, Entity,
    EntityInputHandler as _, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, KeyContext, MouseButton, MouseUpEvent,
    ParentElement as _, Pixels, Point, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, anchored,
    base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp},
    component::{
        ActiveTheme as _, Sizable as _,
        button::Button,
        dock::{BasePanel, Panel, PanelEvent},
        h_flex,
        highlighter::{SyntaxHighlighter, read_syntax_highlighter},
        input::{Editor, EditorState, Escape, Rope, RopeExt as _, Undo},
        menu::PopupMenu,
    },
    deferred, div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{
    CommandCatalog,
    api::{menus::Menu, vcs::FileState},
};
use webcyclone_ui::{
    code_line_height,
    commands::{RunCommand, context_keys},
    key_contexts,
};

use crate::{
    changes::{Changes, StatusesChanged},
    decorations::PluginDecorations,
    document::Document,
    find_panel::{Closed, FindPanel, FindState},
    folding,
    go_to_line::{Done, GoToLine},
    gutter::{self, Drawn, Strip},
    lines::{self, Change},
    plugin::{KEEP_CHANGES, RELOAD_FROM_DISK},
    selection::{self, Column, Selected},
};

/// Element id of the editor in front.
pub const EDITOR_TAB_ID: &str = "editor-tab";
/// Element id of the text of the editor in front, without the bars above it.
pub const EDITOR_TEXT_ID: &str = "editor-text";
/// Element id of the bar that says that the file changed on the disk while the text had changes.
pub const CONFLICT_BAR_ID: &str = "conflict-bar";
/// Element id of the bar that says that the file is gone.
pub const DELETED_BAR_ID: &str = "deleted-bar";
/// Element ids of the buttons of the conflict bar.
pub const KEEP_CHANGES_ID: &str = "keep-changes";
pub const RELOAD_FROM_DISK_ID: &str = "reload-from-disk";
/// Element id of the bar that says that the last write of the document failed and why: its text is only in
/// the editor (docs/decisions/0047).
pub const UNWRITTEN_BAR_ID: &str = "unwritten-bar";
/// Element ids of its buttons: write again; put the whole text on the clipboard, which writes no file.
pub const TRY_AGAIN_ID: &str = "unwritten-try-again";
pub const COPY_TEXT_ID: &str = "unwritten-copy-text";
/// Element id of the text of the bar of a document, whichever bar it is.
pub const BAR_TEXT_ID: &str = "document-bar-text";

/// The tab is not in front any more: the time to save it (ED-5).
pub(crate) struct LeftTab;

/// The menu of the right button while it is open.
struct OpenMenu {
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    _subscription: Subscription,
}

/// A block of a column selection that keys make, and the selections it gave.
struct ColumnBlock {
    anchor: Column,
    head: Column,
    selections: Vec<Selected>,
}

/// What the tab looks like to someone who checks it: for the tests and the state of the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabState {
    pub selections: Vec<Selected>,
    /// The first lines of the folded regions.
    pub folded: Vec<usize>,
    pub find: Option<FindState>,
    pub column_mode: bool,
    pub go_to_line: bool,
    /// The titles of the items of the menu of the right button, while it is open, and whether their
    /// commands are available.
    pub menu: Option<Vec<(String, bool)>>,
}

/// A field of a tab that has the focus, other than the text.
pub(crate) enum Field {
    /// Of the find panel or of Go to Line: the actions of the search work from there.
    Bar(FocusHandle),
    /// The new name of Rename, over the text.
    Tool(FocusHandle),
}

impl Field {
    pub(crate) fn focus_handle(&self) -> &FocusHandle {
        match self {
            Self::Bar(field) | Self::Tool(field) => field,
        }
    }
}

pub struct EditorTab {
    document: Entity<Document>,
    /// The one of the document, which never changes.
    editor: Entity<EditorState>,
    find: Option<Entity<FindPanel>>,
    go_to_line: Option<Entity<GoToLine>>,
    menu: Option<OpenMenu>,
    /// The titles of the open menu, as it was built, and whether they are available.
    menu_titles: Vec<(String, bool)>,
    column_mode: bool,
    column: Option<ColumnBlock>,
    /// The selections before each extension, and the ones the last extension made.
    extended: Vec<Vec<Selected>>,
    extended_to: Option<Vec<Selected>>,
    /// The occurrences in the order they were added, and the selections they gave.
    occurrences: Vec<Range<usize>>,
    occurrences_to: Option<Vec<Selected>>,
    /// The marks of inheritance before the line numbers (NAV-8).
    marks: Entity<crate::language::Marks>,
    /// The changes against the base of version control and the annotations (GIT-1, GIT-6).
    changes: Entity<Changes>,
    /// What plugins mark in the text and their icons on the margin (PL-8).
    decorations: Entity<PluginDecorations>,
    /// The strip before the line numbers that the layer of the margin draws over.
    strip: Strip,
    /// What the layer drew in the last frame.
    drawn: Rc<RefCell<Drawn>>,
    /// The version of the document whose text Copy Text of the bar put on the clipboard.
    copied: Option<u32>,
    subscriptions: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for EditorTab {}
impl EventEmitter<LeftTab> for EditorTab {}

impl EditorTab {
    pub(crate) fn new(document: Entity<Document>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&document, |_, _, cx| cx.notify());
        let marks = cx.new(|cx| crate::language::Marks::new(&document, cx));
        let marked = cx.observe(&marks, |this, _, cx| {
            this.fit_strip(cx);
            cx.notify();
        });
        let changes = cx.new(|cx| Changes::new(&document, cx));
        let changed = cx.observe(&changes, |this, _, cx| {
            this.fit_strip(cx);
            cx.notify();
        });
        // Made before the assistant of the document: its collection of text decorations is the first one,
        // so the look a plugin gives the text is over the one of a tag of a diagnostic (docs/decisions/0075).
        let decorations = cx.new(|cx| PluginDecorations::new(&document, cx));
        let decorated = cx.observe(&decorations, |this, _, cx| {
            this.fit_strip(cx);
            cx.notify();
        });
        // The color of the title follows the status of the file.
        let statuses = cx.subscribe(&changes, |_, _, _: &StatusesChanged, cx| cx.notify());
        let editor = document.read(cx).editor().clone();
        editor.update(cx, |editor, cx| {
            // The panel of the tab searches, and the menu of the right button is the tab's (UI-4).
            editor.set_searchable(false, cx);
            editor.set_context_menu_enabled(false);
        });
        // The strip is there for the first frame: the text does not move when the marks come.
        let mut strip = Strip::default();
        let widths = gutter::widths(marks.read(cx), changes.read(cx), decorations.read(cx));
        strip.fit(&editor, widths.total(), cx);
        Self {
            document,
            editor,
            find: None,
            go_to_line: None,
            menu: None,
            menu_titles: Vec::new(),
            column_mode: false,
            column: None,
            extended: Vec::new(),
            extended_to: None,
            occurrences: Vec::new(),
            occurrences_to: None,
            marks,
            changes,
            decorations,
            strip,
            drawn: Rc::default(),
            copied: None,
            subscriptions: vec![subscription, marked, changed, decorated, statuses],
        }
    }

    /// The state of the file in version control, which colors the title (GIT-1).
    pub fn vcs_state(&self, cx: &App) -> Option<FileState> {
        let document = self.document.read(cx);
        let vcs = document.services().vcs.as_ref()?;
        vcs.statuses().of(document.name())
    }

    /// The changes and the annotations of the document of the tab (GIT-1, GIT-6).
    pub fn changes(&self) -> &Entity<Changes> {
        &self.changes
    }

    /// What the layer of the margin drew in the last frame: the bars of the changes and the annotations.
    pub fn gutter_drawn(&self) -> Drawn {
        self.drawn.borrow().clone()
    }

    /// How wide the strip before the line numbers is: the columns that are on.
    pub fn strip_width(&self) -> Pixels {
        self.strip.width()
    }

    /// What plugins mark in the text of the tab and their icons (PL-8).
    pub fn plugin_decorations(&self) -> &Entity<PluginDecorations> {
        &self.decorations
    }

    /// The strip is as wide as the columns of the layer that are on.
    fn fit_strip(&mut self, cx: &mut Context<Self>) {
        let widths = gutter::widths(
            self.marks.read(cx),
            self.changes.read(cx),
            self.decorations.read(cx),
        );
        self.strip.fit(&self.editor, widths.total(), cx);
    }

    /// Next Change and Previous Change (GIT-1): the caret goes to the start of the next or the previous
    /// group of changed lines, round.
    pub(crate) fn go_to_change(&mut self, forward: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.changes
            .update(cx, |changes, cx| changes.go_to_change(forward, cx));
    }

    /// Revert the change at the carets (GIT-1): one edit, one step of undo.
    pub(crate) fn revert_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.changes.update(cx, |changes, cx| {
            let groups = changes.groups_at_selections(cx);
            changes.revert(&groups, window, cx);
        });
    }

    /// Annotate (GIT-6): the column of who last changed each line goes on or off.
    pub(crate) fn toggle_annotations(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.changes
            .update(cx, |changes, cx| changes.toggle_annotations(cx));
    }

    /// The marks of inheritance of the tab.
    pub fn line_marks(&self) -> &Entity<crate::language::LineMarks> {
        &self.marks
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

    pub fn find_panel(&self) -> Option<&Entity<FindPanel>> {
        self.find.as_ref()
    }

    pub fn state(&self, cx: &App) -> TabState {
        let editor = self.editor.read(cx);
        let folded = editor.display_map().folded_ranges().iter();
        TabState {
            selections: editor.selected_ranges(),
            folded: folded.map(|region| region.start_line).collect(),
            find: self
                .find
                .as_ref()
                .map(|find| find.read(cx).state(cx))
                .filter(|find| find.is_open || !find.query.text.is_empty()),
            column_mode: self.column_mode,
            go_to_line: self.go_to_line.is_some(),
            menu: self.menu.as_ref().map(|_| self.menu_titles.clone()),
        }
    }

    pub(crate) fn editor_focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.read(cx).focus_handle(cx)
    }

    /// A field of the tab other than the text that has the focus: of the find panel, of Go to Line, or the
    /// new name of Rename over the text.
    pub(crate) fn focused_field(&self, window: &Window, cx: &App) -> Option<Field> {
        let find = self
            .find
            .iter()
            .flat_map(|find| find.read(cx).focus_handles(cx));
        let go_to_line = self
            .go_to_line
            .iter()
            .map(|bar| bar.read(cx).focus_handle(cx));
        let mut bars = find.chain(go_to_line);
        if let Some(bar) = bars.find(|field| field.is_focused(window)) {
            return Some(Field::Bar(bar));
        }
        let assist = crate::language::assist_of(&self.document, cx)?;
        let tool = assist.read(cx).field(cx)?;
        tool.is_focused(window).then_some(Field::Tool(tool))
    }

    /// Whether the focus is somewhere in the tab: in the text, in a field or in the menu.
    pub(crate) fn has_focus(&self, window: &Window, cx: &App) -> bool {
        let menu = self.menu.as_ref().map(|open| open.menu.focus_handle(cx));
        self.editor_focus_handle(cx).is_focused(window)
            || menu.is_some_and(|menu| menu.contains_focused(window, cx))
            || self.focused_field(window, cx).is_some()
    }

    /// The name of the file, which the tab shows.
    fn file_name(&self, cx: &App) -> SharedString {
        let name = self.document.read(cx).name();
        let name = name.rsplit('/').next().unwrap_or(name);
        SharedString::new(name)
    }

    /// `cards`: how much of the right side of the window the cards take, while one is shown: the text and
    /// the buttons of the bar stay out of it (docs/decisions/0047).
    fn bar(&self, cards: Option<Pixels>, cx: &Context<Self>) -> Option<AnyElement> {
        let document = self.document.read(cx);
        let colored = |id: &'static str, text: String, danger: bool| {
            // The themes set the color of errors, not one for a text on it: the background of the window
            // is dark on the light red of the dark theme, and light on the dark red of the light one.
            let (background, foreground) = match danger {
                true => (cx.theme().danger, cx.theme().background),
                false => (cx.theme().warning, cx.theme().warning_foreground),
            };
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
                .bg(background)
                .text_color(foreground)
                .when_some(cards, |bar, cards| bar.pr(cards))
        };
        // A long text wraps: the buttons stay in view.
        let text_of = |text: String| {
            let element = div().id(BAR_TEXT_ID).test_support().flex_grow_1();
            element.min_w_0().child(text)
        };
        let bar =
            |id: &'static str, text: String| colored(id, text.clone(), false).child(text_of(text));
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
            let text = match document.not_text() {
                Some(reason) => t!("tab.not_text", reason = reason),
                None => t!("tab.conflict"),
            };
            let bar = bar(CONFLICT_BAR_ID, text.into_owned())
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
        // Before the one of a deleted file: saving it again is what failed.
        if let Some(unwritten) = document.unwritten() {
            let text = t!("tab.unwritten", reason = unwritten.reason.as_str()).into_owned();
            let saved = self.document.downgrade();
            let try_again = Button::new(TRY_AGAIN_ID)
                .label(t!("tab.try_again").into_owned())
                .xsmall()
                .outline()
                .tab_stop(false)
                .on_click(move |_, window, cx| {
                    if let Some(document) = saved.upgrade() {
                        crate::language::save(
                            &document,
                            webcyclone_core::writes::Patience::Again,
                            window,
                            cx,
                        )
                        .detach();
                    }
                });
            let version = document.version();
            let copy = match self.copied == Some(version) {
                true => t!("tab.text_copied"),
                false => t!("tab.copy_text"),
            };
            let this = cx.entity().downgrade();
            let copy_text = Button::new(COPY_TEXT_ID)
                .label(copy.into_owned())
                .xsmall()
                .outline()
                .tab_stop(false)
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.copy_text(cx));
                });
            // The buttons first: the cards of the window come over the right end of the bar.
            let bar = colored(UNWRITTEN_BAR_ID, text.clone(), true)
                .child(try_again)
                .child(copy_text)
                .child(text_of(text));
            return Some(bar.into_any_element());
        }
        if document.is_deleted() {
            let bar = bar(DELETED_BAR_ID, t!("tab.deleted").into_owned());
            return Some(bar.into_any_element());
        }
        None
    }

    /// Puts the whole text of the document on the clipboard: what the user keeps when the disk refuses to
    /// write it. The clipboard is not a file (docs/decisions/0047).
    pub fn copy_text(&mut self, cx: &mut Context<Self>) {
        let document = self.document.read(cx);
        let text = document.text().to_string();
        self.copied = Some(document.version());
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        cx.notify();
    }

    // What the actions do (crate::actions).

    fn selections(&self, cx: &App) -> Vec<Selected> {
        self.editor.read(cx).selected_ranges()
    }

    /// Edits as one step of undo, then the selections.
    fn apply(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            if !change.edits.is_empty() && !editor.apply_edits(change.edits, window, cx) {
                return; // an input method composes text
            }
            if let Some(selections) = change.selections {
                set_selections(editor, selections, cx);
            }
        });
    }

    /// What a function of the text and the selections changes, with the tree of the editor if it has one.
    fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(Option<&SyntaxHighlighter>, &Rope, &[Selected], lines::Comments) -> Change,
    ) {
        let document = self.document.read(cx);
        let comments = document.comments();
        let editor = self.editor.read(cx);
        let selections = editor.selected_ranges();
        let text = editor.text().clone();
        let mut change = Some(change);
        let with_tree = read_syntax_highlighter(editor, |highlighter| {
            let change = change.take().expect("called once");
            change(Some(highlighter), &text, &selections, comments)
        });
        let made = match (with_tree, change) {
            (Some(made), _) => made,
            (None, Some(change)) => change(None, &text, &selections, comments),
            (None, None) => return,
        };
        self.apply(made, window, cx);
    }

    fn find_panel_or_new(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FindPanel> {
        if let Some(find) = &self.find {
            return find.clone();
        }
        let editor = self.editor.clone();
        let find = cx.new(|cx| FindPanel::new(editor, window, cx));
        let closed = cx.subscribe_in(&find, window, |this, _, _: &Closed, window, cx| {
            this.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
            cx.notify();
        });
        self.subscriptions.push(closed);
        self.find = Some(find.clone());
        find
    }

    pub(crate) fn open_find(
        &mut self,
        replaces: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_go_to_line(window, cx);
        let find = self.find_panel_or_new(window, cx);
        find.update(cx, |find, cx| find.open(replaces, window, cx));
        cx.notify();
    }

    pub(crate) fn find(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let find = self.find_panel_or_new(window, cx);
        find.update(cx, |find, cx| find.find(forward, window, cx));
    }

    pub(crate) fn replace_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = self.find_panel_or_new(window, cx);
        find.update(cx, |find, cx| find.replace_match(window, cx));
    }

    pub(crate) fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = self.find_panel_or_new(window, cx);
        find.update(cx, |find, cx| find.replace_all(window, cx));
    }

    /// Extend Selection: every selection grows to the next node of the tree around it.
    pub(crate) fn extend_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.selections(cx);
        if self.extended_to.as_ref() != Some(&current) {
            self.extended.clear();
        }
        let extended = {
            let editor = self.editor.read(cx);
            read_syntax_highlighter(editor, |highlighter| {
                let grown = current.iter().map(|(range, reversed)| {
                    let larger = selection::extend(highlighter, range);
                    (larger.unwrap_or_else(|| range.clone()), *reversed)
                });
                grown.collect::<Vec<_>>()
            })
        };
        let Some(extended) = extended.filter(|extended| *extended != current) else {
            return;
        };
        self.extended.push(current);
        self.editor
            .update(cx, |editor, cx| set_selections(editor, extended, cx));
        self.extended_to = Some(self.selections(cx));
        let _ = window;
        cx.notify();
    }

    /// Shrink Selection: back to what the selections were before the last extension.
    pub(crate) fn shrink_selection(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let current = self.selections(cx);
        if self.extended_to.as_ref() != Some(&current) {
            self.extended.clear();
            return;
        }
        let Some(before) = self.extended.pop() else {
            return;
        };
        self.editor
            .update(cx, |editor, cx| set_selections(editor, before, cx));
        self.extended_to = Some(self.selections(cx));
        cx.notify();
    }

    pub(crate) fn toggle_column_mode(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.column_mode = !self.column_mode;
        self.column = None;
        cx.notify();
    }

    /// Shift with an arrow in the column selection mode: the block grows by a line or a column.
    fn column_move(&mut self, lines: isize, columns: isize, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text().clone();
        let current = self.selections(cx);
        let block = self
            .column
            .take()
            .filter(|block| block.selections == current);
        let (anchor, head) = match block {
            Some(block) => (block.anchor, block.head),
            None => {
                let (range, reversed) = &current[0];
                let caret = if *reversed { range.start } else { range.end };
                let at = Column::of(&text, caret);
                (at, at)
            }
        };
        let last = text.lines_len().saturating_sub(1) as isize;
        let head = Column {
            line: (head.line as isize + lines).clamp(0, last) as usize,
            column: (head.column as isize + columns).max(0) as usize,
        };
        let block = selection::block(&text, anchor, head);
        self.editor
            .update(cx, |editor, cx| set_selections(editor, block, cx));
        self.column = Some(ColumnBlock {
            anchor,
            head,
            selections: self.selections(cx),
        });
        cx.notify();
    }

    /// Add Selection for Next Occurrence: the word at the caret first, then the next occurrence of the
    /// selected text after the last one added.
    pub(crate) fn select_next_occurrence(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let current = self.selections(cx);
        let editor = self.editor.read(cx);
        let text = editor.text().clone();
        let (active, _) = current[0].clone();
        if self.occurrences_to.as_ref() != Some(&current) {
            if current.len() == 1 && active.is_empty() {
                let Some(word) = selection::word_at(&text, active.start) else {
                    return;
                };
                self.editor
                    .update(cx, |editor, cx| editor.set_selected_range(word.clone(), cx));
                self.occurrences = vec![word];
                self.occurrences_to = Some(self.selections(cx));
                return;
            }
            self.occurrences = vec![active.clone()];
        }
        let wanted = text.slice(active.clone()).to_string();
        let whole = text.to_string();
        let after = self.occurrences.last().map_or(active.end, |last| last.end);
        let taken: Vec<_> = current.iter().map(|(range, _)| range.clone()).collect();
        let Some(next) = selection::next_occurrence(&whole, &wanted, after, &taken) else {
            return;
        };
        self.editor
            .update(cx, |editor, cx| editor.add_selection(next.clone(), cx));
        self.occurrences.push(next);
        self.occurrences_to = Some(self.selections(cx));
        cx.notify();
    }

    /// Select All Occurrences of the selected text, or of the word at the caret.
    pub(crate) fn select_all_occurrences(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let text = editor.text().clone();
        let (active, _) = editor.selected_ranges()[0].clone();
        let wanted = match active.is_empty() {
            true => selection::word_at(&text, active.start),
            false => Some(active.clone()),
        };
        let Some(wanted) = wanted else {
            return;
        };
        let wanted_text = text.slice(wanted.clone()).to_string();
        let all = selection::all_occurrences(&text.to_string(), &wanted_text);
        let others = all.iter().filter(|range| **range != wanted).cloned();
        let selections: Vec<Selected> = std::iter::once((wanted.clone(), false))
            .chain(others.map(|range| (range, false)))
            .collect();
        self.editor
            .update(cx, |editor, cx| set_selections(editor, selections, cx));
        self.occurrences = all;
        self.occurrences_to = Some(self.selections(cx));
        cx.notify();
    }

    /// Unselect Occurrence: the last occurrence added goes; a single selection becomes a caret at its end.
    pub(crate) fn unselect_occurrence(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let current = self.selections(cx);
        let is_ours = self.occurrences_to.as_ref() == Some(&current);
        if current.len() == 1 {
            let (range, _) = &current[0];
            if range.is_empty() {
                return;
            }
            let end = range.end;
            self.editor
                .update(cx, |editor, cx| editor.set_selected_range(end..end, cx));
            self.occurrences.clear();
            self.occurrences_to = None;
            cx.notify();
            return;
        }
        let gone = match is_ours {
            true => self.occurrences.pop(),
            false => current
                .iter()
                .map(|(range, _)| range.clone())
                .max_by_key(|range| range.start),
        };
        let Some(gone) = gone else {
            return;
        };
        let left: Vec<Selected> = current
            .into_iter()
            .filter(|(range, _)| *range != gone)
            .collect();
        self.editor
            .update(cx, |editor, cx| set_selections(editor, left, cx));
        self.occurrences_to = is_ours.then(|| self.selections(cx));
        cx.notify();
    }

    /// The lines of the carets.
    fn caret_lines(&self, cx: &App) -> Vec<usize> {
        let editor = self.editor.read(cx);
        let text = editor.text();
        let mut lines: Vec<usize> = editor
            .selected_ranges()
            .iter()
            .map(|(range, reversed)| {
                let caret = if *reversed { range.start } else { range.end };
                text.offset_to_point(caret).row
            })
            .collect();
        lines.dedup();
        lines
    }

    fn folds(
        &mut self,
        cx: &mut Context<Self>,
        which: impl Fn(
            &[gpui_kit::component::input::FoldRange],
            &[gpui_kit::component::input::FoldRange],
            usize,
        ) -> Vec<(usize, bool)>,
    ) {
        let lines = self.caret_lines(cx);
        self.editor.update(cx, |editor, cx| {
            for line in lines {
                let candidates = editor.fold_candidates().to_vec();
                let folded = editor.display_map().folded_ranges().to_vec();
                for (start, fold) in which(&candidates, &folded, line) {
                    editor.set_folded(start, fold, cx);
                }
            }
        });
        cx.notify();
    }

    pub(crate) fn fold(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.folds(cx, |candidates, folded, line| {
            let start = folding::to_fold(candidates, folded, line);
            start.map(|start| (start, true)).into_iter().collect()
        });
    }

    pub(crate) fn unfold(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.folds(cx, |_, folded, line| {
            let start = folding::to_unfold(folded, line);
            start.map(|start| (start, false)).into_iter().collect()
        });
    }

    pub(crate) fn fold_recursively(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.folds(cx, |candidates, folded, line| {
            let starts = folding::to_fold_recursively(candidates, folded, line);
            starts.into_iter().map(|start| (start, true)).collect()
        });
    }

    pub(crate) fn unfold_recursively(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.folds(cx, |_, folded, line| {
            let starts = folding::to_unfold_recursively(folded, line);
            starts.into_iter().map(|start| (start, false)).collect()
        });
    }

    pub(crate) fn fold_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.fold_all(cx));
        cx.notify();
    }

    pub(crate) fn unfold_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.unfold_all(cx));
        cx.notify();
    }

    pub(crate) fn comment_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |highlighter, text, selections, comments| {
            lines::comment_lines(text, selections, |offset| {
                lines::comments_at(highlighter, comments, offset)
            })
        });
    }

    pub(crate) fn comment_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |highlighter, text, selections, comments| {
            lines::comment_block(highlighter, text, selections, |offset| {
                lines::comments_at(highlighter, comments, offset)
            })
        });
    }

    pub(crate) fn duplicate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |_, text, selections, _| {
            lines::duplicate(text, selections)
        });
    }

    pub(crate) fn delete_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |_, text, selections, _| {
            lines::delete_lines(text, selections)
        });
    }

    pub(crate) fn move_lines(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |_, text, selections, _| {
            lines::move_lines(text, selections, up)
        });
    }

    pub(crate) fn move_statement(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |highlighter, text, selections, _| {
            lines::move_statement(highlighter, text, selections, up)
        });
    }

    pub(crate) fn join_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |_, text, selections, _| {
            lines::join_lines(text, selections)
        });
    }

    pub(crate) fn toggle_case(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |_, text, selections, _| {
            lines::toggle_case(text, selections)
        });
    }

    /// Indent and Unindent Line or Selection, by the indentation of the document (`.editorconfig`).
    pub(crate) fn indent(&mut self, outdent: bool, window: &mut Window, cx: &mut Context<Self>) {
        let indentation = self.document.read(cx).indentation();
        let unit = match indentation.tabs {
            true => "\t".to_owned(),
            false => " ".repeat(indentation.size.max(1) as usize),
        };
        self.change(window, cx, |_, text, selections, _| {
            lines::indent_lines(text, selections, &unit, outdent)
        });
    }

    pub(crate) fn new_line_before(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |_, text, selections, _| {
            lines::new_line_before(text, selections)
        });
    }

    pub(crate) fn split_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |_, text, selections, _| {
            lines::split_lines(text, selections)
        });
    }

    /// Move Caret to Matching Brace, for every caret.
    pub(crate) fn match_brace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |highlighter, _, selections, _| {
            let Some(highlighter) = highlighter else {
                return Change::default();
            };
            let carets = selections.iter().map(|(range, reversed)| {
                let caret = if *reversed { range.start } else { range.end };
                let at = lines::matching_brace(highlighter, caret).unwrap_or(caret);
                (at..at, false)
            });
            Change {
                edits: Vec::new(),
                selections: Some(carets.collect()),
            }
        });
    }

    pub(crate) fn open_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = self.find.clone() {
            find.update(cx, |find, cx| find.close(window, cx));
        }
        let editor = self.editor.clone();
        let bar = cx.new(|cx| GoToLine::new(editor, window, cx));
        let done = cx.subscribe_in(&bar, window, |this, _, _: &Done, window, cx| {
            // The user asked for the place: Back returns to where the caret was (NAV-7).
            crate::history::mark_jump(&this.document, cx);
            this.close_go_to_line(window, cx);
        });
        self.subscriptions.push(done);
        self.go_to_line = Some(bar);
        cx.notify();
    }

    fn close_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.go_to_line.take().is_some() {
            self.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
            cx.notify();
        }
    }

    /// The menu of the right button (PL-5, UI-4): the items that plugins add to the menu of the editor, gray
    /// where their command is not available. The caret goes where the button was pressed, unless that is in
    /// the selection.
    fn open_menu(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let position = event.position;
        self.editor.update(cx, |editor, cx| {
            let at = editor.character_index_for_point(position, window, cx);
            let at = at.map(|utf16| editor.text().offset_utf16_to_offset(utf16));
            let is_selected = |offset: usize| {
                let selections = editor.selected_ranges();
                selections
                    .iter()
                    .any(|(range, _)| range.start <= offset && offset <= range.end)
            };
            if let Some(offset) = at.filter(|offset| !is_selected(*offset)) {
                editor.set_selected_range(offset..offset, cx);
            }
            editor.focus(window, cx);
        });
        let catalog = CommandCatalog::new(self.document.read(cx).calls().clone());
        let entries = catalog.menu(&Menu::Editor, &context_keys(window), &rust_i18n::locale());
        if entries.is_empty() {
            return;
        }
        let titles = entries
            .iter()
            .map(|entry| (entry.title.clone(), entry.is_available));
        self.menu_titles = titles.collect();
        let focus = self.editor_focus_handle(cx);
        let menu = PopupMenu::build(window, cx, move |mut menu, _, _| {
            let mut group = None;
            for entry in entries {
                if group.is_some_and(|group| group != entry.group) {
                    menu = menu.separator();
                }
                group = Some(entry.group);
                let action = RunCommand::new(entry.command).boxed_clone();
                menu = menu.menu_with_disabled(entry.title, action, !entry.is_available);
            }
            menu.action_context(focus)
        });
        let menu_focus = menu.focus_handle(cx);
        self.editor.update(cx, |editor, cx| {
            editor.set_selection_focus(Some(menu_focus.clone()), cx);
        });
        menu_focus.focus(window, cx);
        let dismissed = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            this.editor
                .update(cx, |editor, cx| editor.set_selection_focus(None, cx));
            cx.notify();
        });
        self.menu = Some(OpenMenu {
            menu,
            position,
            _subscription: dismissed,
        });
        cx.notify();
    }
}

/// The selections of an editor: the first one is the active one.
fn set_selections(
    editor: &mut EditorState,
    selections: Vec<Selected>,
    cx: &mut Context<EditorState>,
) {
    let mut selections = selections.into_iter();
    let Some((first, reversed)) = selections.next() else {
        return;
    };
    editor.set_selected_range_with_direction(first, reversed, cx);
    for (range, _) in selections {
        editor.add_selection(range, cx);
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
            false => {
                // A tab behind another one draws no frames and asks nothing for the text after the line of its caret
                // until it is in front again (UI-22).
                self.changes.update(cx, |changes, _| changes.went_behind());
                cx.emit(LeftTab);
            }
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
        // A text that cannot be written is only here: the tab says so in front of the name too
        // (docs/decisions/0047).
        let unwritten = document.unwritten().is_some();
        let danger = cx.theme().danger;
        // The color of its status in version control (GIT-1); a text that cannot be written keeps the color
        // that says so.
        let status = self
            .vcs_state(cx)
            .map(|state| webcyclone_ui::vcs_color(state, cx));
        h_flex()
            .when_some(status, |title, color| title.text_color(color))
            .children(mark)
            .when(unwritten, |title| title.child("!"))
            .child(name)
            .when(is_deleted, |title| title.line_through())
            .when(document.has_conflict(), |title| {
                title.font_weight(FontWeight::BOLD)
            })
            .when(unwritten, |title| {
                title.text_color(danger).font_weight(FontWeight::BOLD)
            })
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for EditorTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cards = webcyclone_ui::cards_width(window, cx);
        let name = self.file_name(cx);
        let document = self.document.read(cx);
        let mut context = KeyContext::default();
        context.add(key_contexts::EDITOR);
        context.set(key_contexts::EDITOR_LANGUAGE, document.language_id());
        let editor = document.editor().clone();
        let undone = self.document.downgrade();
        let text_focus = editor.read(cx).focus_handle(cx);
        let find = self.find.clone().filter(|find| find.read(cx).is_open());
        let menu = self.menu.as_ref().map(|open| {
            deferred(
                anchored()
                    .position(open.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(open.menu.clone()),
            )
            .with_priority(1)
        });
        let column_mode = self.column_mode;
        // NAV-2: the completion list, the signature and the hover of the language providers. Their keys
        // are the ones of the text, not of the fields of the panels above it.
        let assist = crate::language::assist(&self.document, window, cx);
        let text = crate::language::keys(div().id(EDITOR_TEXT_ID), &assist);
        // Cmd+click and Cmd+Alt+click are the commands of their keys (NAV-3, docs/decisions/0016).
        let text = crate::language::clicks(text, &assist)
            .test_support()
            .flex_1()
            .min_h_0()
            .w_full()
            // Before the editor takes it back: a change of several files may follow (PL-7). Not the undo
            // of the field of a new name, which is over the text: the next change of the document would be
            // taken for an undo.
            .capture_action(move |_: &Undo, window, cx| {
                if text_focus.is_focused(window) {
                    let _ = undone.update(cx, |document, _| document.press_undo());
                }
            })
            .when(column_mode, |text| {
                text.capture_action(cx.listener(|this, _: &SelectUp, _, cx| {
                    this.column_move(-1, 0, cx);
                    cx.stop_propagation();
                }))
                .capture_action(cx.listener(|this, _: &SelectDown, _, cx| {
                    this.column_move(1, 0, cx);
                    cx.stop_propagation();
                }))
                .capture_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                    this.column_move(0, -1, cx);
                    cx.stop_propagation();
                }))
                .capture_action(cx.listener(|this, _: &SelectRight, _, cx| {
                    this.column_move(0, 1, cx);
                    cx.stop_propagation();
                }))
            })
            // The press of the right button never comes here: the window keeps it from the text fields of
            // gpui-kit, whose menus are not of the registry (docs/decisions/0016).
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, event, window, cx| this.open_menu(event, window, cx)),
            )
            .child(
                Editor::new(&editor)
                    .appearance(false)
                    .aria_label(name.clone())
                    .size_full()
                    // The spacing of the lines of the settings (UI-15); without one the height of gpui-kit.
                    .when_some(code_line_height(window, cx), |editor, height| {
                        editor.line_height(height)
                    }),
            )
            // Over the strip the editor keeps before its numbers, after the editor: its frame is laid out.
            .child(gutter::element(
                &self.marks,
                &self.changes,
                &self.decorations,
                &self.drawn,
            ))
            .children(gutter::panel(&self.changes, cx))
            .children(menu)
            .child(assist);
        div()
            .id(EDITOR_TAB_ID)
            .test_support()
            .aria_label(name)
            .key_context(context)
            // GIT-1: Escape closes the panel of a change on the margin first, as in the reference; the text keeps
            // the focus (step 11 of stage 3, docs/backlog.md 2026-12-01).
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.changes.read(cx).open_panel().is_some() {
                    this.changes
                        .update(cx, |changes, cx| changes.close_panel(cx));
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .children(self.bar(cards, cx))
            .children(self.go_to_line.clone())
            .children(find)
            .child(text)
    }
}
