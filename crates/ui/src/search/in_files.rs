//! Find in Files (NAV-7, UI-21): a window over the main window, as the reference IDE has it (docs/decisions/0145).
//! From the top: the title with how much was found and the mask of files; the query with case, whole words and
//! regular expressions; the scope — the project or a directory —; one row for each line found, the line on the
//! left and its file and number on the right; the preview of the selected line under the name of its file; Open in
//! Find Window at the bottom. Enter opens the place in the editor.
//!
//! The mouse moves the window by its top row, inside the main window; it stays where it was put while the main
//! window is open, and so do the query, the options and the scope.
//!
//! The lines come from the sources of the kind `text` through `SearchResults`, in parts; the next key cancels
//! them.

use std::{cell::Cell, ops::Range, rc::Rc};

use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Point, Render, Role, ScrollStrategy, SharedString,
    Size, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    UniformListScrollHandle, WeakEntity, Window, actions,
    base::actions::{Cancel, Confirm},
    canvas,
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, Toggle, ToggleGroup, ToggleVariants as _},
        checkbox::Checkbox,
        dialog::Dialog,
        input::{Input, InputEvent, InputState, MoveDown, MovePageDown, MovePageUp, MoveUp},
        kbd::Kbd,
    },
    div, point,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use rust_i18n::t;
use webcyclone_core::{
    KeymapStore,
    api::{
        errors::ApiError,
        languages::Location,
        search::{SearchKind, SearchOptions, SearchResult, SearchTarget},
    },
};

use super::{
    FoundLines, FoundState, OPEN_IN_FIND_WINDOW, SearchServices,
    label::highlighted,
    live::{Live, Searching},
    open::open_result,
    preview::Preview,
};
use crate::{
    commands::{self, CommandRunner, RunCommand},
    look::{
        self, FIND_IN_FILES_BAR, FIND_IN_FILES_FIELD, FIND_IN_FILES_HEIGHT, FIND_IN_FILES_PLACE,
        FIND_IN_FILES_ROWS, FIND_IN_FILES_WIDTH, PADDING, PLATE_MARGIN, PLATE_RADIUS, ROW_HEIGHT,
        RowLook, TEXT_SIZE,
    },
    main_window::MainWindow,
};

/// Element id of the window.
pub const FIND_IN_FILES_ID: &str = "find-in-files";
/// Element id of the top row: the title and the counter, which the mouse drags the window by.
pub const TOP_ROW_ID: &str = "find-in-files-top";
/// Element id of the counter: how much was found, or what is wrong.
pub const STATUS_ID: &str = "find-in-files-status";
/// Element ids of the check box of the mask of files and of its field.
pub const MASK_ON_ID: &str = "find-in-files-mask-on";
pub const MASK_ID: &str = "find-in-files-mask";
/// Element id of the field of the query.
pub const QUERY_ID: &str = "find-in-files-query";
/// Element ids of the options; each says what it is in its label.
pub const MATCH_CASE_ID: &str = "find-in-files-match-case";
pub const WHOLE_WORD_ID: &str = "find-in-files-whole-word";
pub const REGULAR_EXPRESSION_ID: &str = "find-in-files-regular-expression";
/// Element ids of the scopes and of the field of the directory.
pub const IN_PROJECT_ID: &str = "find-in-files-in-project";
pub const IN_DIRECTORY_ID: &str = "find-in-files-in-directory";
pub const DIRECTORY_ID: &str = "find-in-files-directory";
/// Element id of the list of the lines found.
pub const LINES_ID: &str = "find-in-files-lines";
/// Element id of the file and the number of the line, on the right of a row.
pub const LINE_PLACE_ID: &str = "find-in-files-line-place";
/// Element id of the button Open in Find Window.
pub const OPEN_IN_FIND_WINDOW_ID: &str = "find-in-files-open-in-find-window";

/// The key context of the window: the keys of its options, and `find-in-files` for the bindings of the keymap
/// that work in it (Open in Find Window, docs/decisions/0145).
const CONTEXT: &str = "find-in-files";

/// How many lines are found at most; the counter says that there are more.
const LIMIT: u32 = 1000;

actions!(
    find_in_files,
    [ToggleMatchCase, ToggleWholeWord, ToggleRegularExpression]
);

/// The keys of the reference IDE for the options of the dialog.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("alt-c", ToggleMatchCase, Some(CONTEXT)),
        KeyBinding::new("alt-w", ToggleWholeWord, Some(CONTEXT)),
        KeyBinding::new("alt-x", ToggleRegularExpression, Some(CONTEXT)),
    ]);
}

/// Where Find in Files looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// Every file of the project.
    #[default]
    Project,
    /// The files of the directory in the field, from the root of the project.
    Directory,
}

/// The window is being moved: where the mouse and the window were when the button went down.
#[derive(Clone, Copy, Debug)]
struct Drag {
    mouse: Point<Pixels>,
    origin: Point<Pixels>,
}

pub(crate) struct FindInFiles {
    main_window: WeakEntity<MainWindow>,
    runner: CommandRunner,
    keymap: KeymapStore,
    services: Option<SearchServices>,
    query: Entity<InputState>,
    mask: Entity<InputState>,
    /// The mask is used: unchecked, its text stays and does nothing.
    mask_on: bool,
    directory: Entity<InputState>,
    scope: Scope,
    match_case: bool,
    whole_word: bool,
    regular_expression: bool,
    live: Live,
    /// What is shown: one result for each line, in the order the files came.
    lines: Rc<[SearchResult]>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    preview: Entity<Preview>,
    refusal: Option<SharedString>,
    /// Where the top left corner of the window was put, in the main window; none: where the dialogs open.
    place: Option<Point<Pixels>>,
    drag: Option<Drag>,
    /// Where the window was drawn last, in the main window.
    drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// How the selected row was drawn last (UI-14).
    drawn_look: Cell<Option<RowLook>>,
    /// The tool window Find shows this search and gets the lines that come (Open in Find Window).
    feeding: bool,
    /// The query of the search that runs or ran last.
    searched: String,
    _subscriptions: Vec<Subscription>,
}

impl Searching for FindInFiles {
    fn live(&mut self) -> &mut Live {
        &mut self.live
    }

    fn shown_changed(&mut self, cx: &mut Context<Self>) {
        self.take_lines();
        self.feed();
        cx.notify();
    }
}

impl FindInFiles {
    pub(crate) fn new(
        main_window: WeakEntity<MainWindow>,
        runner: CommandRunner,
        keymap: KeymapStore,
        services: Option<SearchServices>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let documents = services.as_ref().map(|services| services.documents.clone());
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("find_in_files.placeholder")));
        let mask = cx.new(|cx| {
            let mut mask = InputState::new(window, cx).placeholder(t!("find_in_files.mask_hint"));
            mask.set_disabled(true, cx);
            mask
        });
        let directory = cx
            .new(|cx| InputState::new(window, cx).placeholder(t!("find_in_files.directory_hint")));
        let on_change =
            |this: &mut Self, _: Entity<InputState>, event: &InputEvent, cx: &mut Context<Self>| {
                if matches!(event, InputEvent::Change) {
                    this.search(cx);
                }
            };
        let subscriptions = vec![
            cx.subscribe(&query, on_change),
            cx.subscribe(&mask, on_change),
            cx.subscribe(&directory, on_change),
        ];
        Self {
            main_window,
            runner,
            keymap,
            services,
            query,
            mask,
            mask_on: false,
            directory,
            scope: Scope::Project,
            match_case: false,
            whole_word: false,
            regular_expression: false,
            live: Live::default(),
            lines: Rc::from([]),
            selected: None,
            scroll: UniformListScrollHandle::new(),
            preview: cx.new(|_| Preview::new(documents)),
            refusal: None,
            place: None,
            drag: None,
            drawn: Rc::default(),
            drawn_look: Cell::new(None),
            feeding: false,
            searched: String::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn options(&self, cx: &App) -> SearchOptions {
        let mask = self.mask.read(cx).value();
        let files = mask
            .split(',')
            .map(str::trim)
            .filter(|mask| !mask.is_empty() && self.mask_on);
        let directory = self.directory.read(cx).value();
        let directory = directory.trim().trim_matches('/');
        let directory =
            (self.scope == Scope::Directory && !directory.is_empty()).then(|| directory.to_owned());
        SearchOptions {
            directory,
            match_case: self.match_case,
            whole_word: self.whole_word,
            regular_expression: self.regular_expression,
            files: files.map(str::to_owned).collect(),
        }
    }

    pub fn preview(&self) -> &Entity<Preview> {
        &self.preview
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn mask_on(&self) -> bool {
        self.mask_on
    }

    /// The lines shown and the one selected.
    pub fn lines(&self) -> (&[SearchResult], Option<usize>) {
        (&self.lines, self.selected)
    }

    /// Where the window was drawn last, in the main window.
    pub fn drawn(&self) -> Option<Bounds<Pixels>> {
        self.drawn.get()
    }

    /// How the selected row was drawn last.
    pub fn drawn_look(&self) -> Option<RowLook> {
        self.drawn_look.get()
    }

    /// Whether the tool window Find gets the lines of this search as they come.
    pub fn feeds_find_window(&self) -> bool {
        self.feeding
    }

    pub(crate) fn has_query(&self, cx: &App) -> bool {
        !self.query.read(cx).value().is_empty()
    }

    /// Opened again: the query is selected, so what is typed replaces it, and the files are searched again; a
    /// search that goes on for the window Find goes on as it is.
    pub(crate) fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query
            .update(cx, |query, cx| query.select_all(window, cx));
        if !self.feeding {
            self.search(cx);
        }
    }

    /// Find in Files… of the window Project (UI-23): the scope is the directory, with its path in the field, and the
    /// query keeps the focus; the empty path, the root of the project, is the scope of the whole project.
    pub(crate) fn search_in(
        &mut self,
        directory: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scope = match directory {
            "" => Scope::Project,
            _ => Scope::Directory,
        };
        let directory = directory.to_owned();
        self.directory
            .update(cx, |field, cx| field.set_value(directory, window, cx));
        self.query.update(cx, |query, cx| query.focus(window, cx));
        self.search(cx);
    }

    /// The dialog is closed: the search stops, unless the window Find gets its lines.
    pub(crate) fn closed(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        if self.feeding {
            return;
        }
        self.live.clear();
        self.lines = Rc::from([]);
        self.selected = None;
        self.preview.update(cx, |preview, cx| preview.clear(cx));
    }

    /// The dialog is about to close for Open in Find Window: its search and its lines stay.
    pub(crate) fn keep_lines_when_closed(&mut self) {
        self.feeding = true;
    }

    /// Open in Find Window: the lines go to the window Find, which comes in front with the focus; a search that
    /// has not ended goes on for it. `again`: the dialog is closed, its search runs anew.
    pub(crate) fn hand_to_find_window(
        &mut self,
        again: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), ApiError> {
        // Not a search the window Find showed: the one of the dialog.
        self.feeding = false;
        let Some(window) = self.find_window() else {
            self.closed(cx);
            return Err(webcyclone_core::ErrorCode::HostNotConnected.error(
                "command ui.open-in-find-window",
                "this build has no tool window Find",
                "a build with the editor",
                "open the lines from Find in Files with Enter",
            ));
        };
        if again {
            self.search(cx);
        }
        self.feeding = !self.live.has_ended();
        window.show(self.found())
    }

    fn find_window(&self) -> Option<std::sync::Arc<dyn super::FindWindow>> {
        self.services.as_ref()?.find_window.clone()
    }

    /// What the window Find is given.
    fn found(&self) -> FoundLines {
        let state = match self.live.has_ended() {
            true => FoundState::Ended,
            false => FoundState::Searching,
        };
        FoundLines {
            query: self.searched.clone(),
            lines: self.lines.to_vec(),
            state,
            more: self.lines.len() >= LIMIT as usize,
        }
    }

    /// The window Find gets what came; once the search ended, nothing more.
    fn feed(&mut self) {
        if !self.feeding {
            return;
        }
        let Some(window) = self.find_window() else {
            return;
        };
        let found = self.found();
        self.feeding = found.state == FoundState::Searching;
        window.update(found);
    }

    fn toggle(&mut self, option: fn(&mut Self) -> &mut bool, cx: &mut Context<Self>) {
        let value = option(self);
        *value = !*value;
        self.search(cx);
    }

    /// The field of the mask gets the focus with it, the query without it.
    fn set_mask_on(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.mask_on = on;
        self.mask.update(cx, |mask, cx| mask.set_disabled(!on, cx));
        let field = if on { &self.mask } else { &self.query };
        field.update(cx, |field, cx| field.focus(window, cx));
        self.search(cx);
    }

    /// The field of the directory gets the focus with its scope, the query with the project.
    fn set_scope(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        let field = match scope {
            Scope::Directory => &self.directory,
            Scope::Project => &self.query,
        };
        field.update(cx, |field, cx| field.focus(window, cx));
        self.search(cx);
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.stop_feeding();
        self.refusal = None;
        let query = self.query.read(cx).value();
        let services = self.services.clone();
        match services.filter(|_| !query.is_empty()) {
            Some(services) => {
                let options = self.options(cx);
                let run = services
                    .search
                    .start(SearchKind::Text, &query, LIMIT, &options);
                self.searched = query.to_string();
                self.live.start(vec![(SearchKind::Text, run)], cx);
            }
            None => {
                self.searched.clear();
                self.live.clear();
                self.preview.update(cx, |preview, cx| preview.clear(cx));
            }
        }
        self.take_lines();
        cx.notify();
    }

    /// Another search replaces the one the window Find shows: it keeps what came, said to be stopped.
    fn stop_feeding(&mut self) {
        if !std::mem::take(&mut self.feeding) {
            return;
        }
        if let Some(window) = self.find_window() {
            let found = FoundLines {
                state: FoundState::Stopped,
                ..self.found()
            };
            window.update(found);
        }
    }

    /// The lines of the search; the selected line stays selected when more came above or below it.
    fn take_lines(&mut self) {
        let wanted = self.selected_line().and_then(location_of).cloned();
        self.lines = self.live.shown().results(SearchKind::Text).into();
        let kept = wanted.and_then(|wanted| {
            self.lines
                .iter()
                .position(|line| location_of(line) == Some(&wanted))
        });
        self.selected = kept.or((!self.lines.is_empty()).then_some(0));
        if kept.is_none()
            && let Some(selected) = self.selected
        {
            self.scroll.scroll_to_item(selected, ScrollStrategy::Top);
        }
    }

    fn selected_line(&self) -> Option<&SearchResult> {
        self.lines.get(self.selected?)
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.lines.len() {
            return;
        }
        self.selected = Some(index);
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn move_selection(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(last) = self.lines.len().checked_sub(1) else {
            return;
        };
        let at = self.selected.map_or(0, |at| at as isize + by);
        self.select(at.clamp(0, last as isize) as usize, cx);
    }

    /// The preview follows the selected line.
    fn follow(&self, window: &mut Window, cx: &mut Context<Self>) {
        let location = self.selected_line().and_then(location_of);
        if let Some(location) = location.cloned() {
            self.preview
                .update(cx, |preview, cx| preview.show(location, window, cx));
        }
    }

    fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(line) = self.selected_line().cloned() {
            self.open(line, window, cx);
        }
    }

    fn open(&mut self, result: SearchResult, window: &mut Window, cx: &mut Context<Self>) {
        match open_result(&result.target, &self.runner) {
            Ok(()) => self.close(window, cx),
            Err(error) => {
                self.refusal = Some(t!("search_everywhere.refused", reason = error.message).into());
                cx.notify();
            }
        }
    }

    /// Closes the dialog once this update is over: the main window tells this one that it is closed.
    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let main_window = self.main_window.clone();
        window.defer(cx, move |window, cx| {
            let _ = main_window.update(cx, |main_window, cx| {
                main_window.close_palette(window, cx);
            });
        });
    }

    /// How much was found, or what is wrong.
    fn status(&self) -> SharedString {
        if let Some(refusal) = &self.refusal {
            return refusal.clone();
        }
        let found = self.live.shown();
        if let Some(error) = found.errors(SearchKind::Text).first() {
            return t!("search_everywhere.failed", reason = error.message).into();
        }
        if self.services.is_none() {
            return t!("search_everywhere.not_connected").into();
        }
        // Nothing is looked for: the field says what to type.
        if self.searched.is_empty() {
            return SharedString::default();
        }
        if self.lines.is_empty() {
            return match self.live.has_ended() {
                true => t!("search_everywhere.nothing").into(),
                false => t!("search_everywhere.searching").into(),
            };
        }
        let (matches, files) = counted(&self.lines);
        let more = if self.lines.len() >= LIMIT as usize {
            "+"
        } else {
            ""
        };
        // QA-4: the English text of one is not the one of many.
        let matches = match (matches, more) {
            (1, "") => t!("find_in_files.matches_one"),
            (matches, more) => t!("find_in_files.matches_other", count = matches, more = more),
        };
        let files = match files {
            1 => t!("find_in_files.files_one"),
            files => t!("find_in_files.files_other", count = files),
        };
        let status = match self.live.has_ended() {
            true => t!("find_in_files.found", matches = matches, files = files),
            false => t!("find_in_files.finding", matches = matches, files = files),
        };
        status.into()
    }

    /// Where the dialog puts the window: where it was put, inside the main window as it is now (UI-21).
    pub(crate) fn place_dialog(&self, dialog: Dialog, window: &mut Window, cx: &App) -> Dialog {
        let Some(place) = self.place else {
            return dialog;
        };
        let frame = Frame::of(window, cx);
        let surface = frame.clamp(place) - point(SURFACE_BORDER, SURFACE_BORDER);
        // The dialog puts the window in the middle, at a whole pixel; it is moved from there.
        dialog
            .margin_top(surface.y)
            .relative()
            .left(surface.x - frame.middle_x().round())
    }

    fn start_drag(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(drawn) = self.drawn.get() else {
            return;
        };
        self.drag = Some(Drag {
            mouse: event.position,
            origin: drawn.origin,
        });
        cx.notify();
    }

    fn drag_to(&mut self, mouse: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else {
            return;
        };
        let place = drag.origin + (mouse - drag.mouse);
        let place = Frame::of(window, cx).clamp(place);
        if self.place != Some(place) {
            self.place = Some(place);
            cx.notify();
        }
    }

    fn top_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let status = self.status();
        let this = cx.weak_entity();
        let handle = div()
            .id(TOP_ROW_ID)
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap_3()
            .cursor_move()
            // The focus stays in the query while the window moves.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.start_drag(event, cx);
                }),
            )
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(SharedString::from(t!("commands.find_in_files"))),
            )
            .child(
                div()
                    .id(STATUS_ID)
                    .test_support()
                    .aria_label(status.clone())
                    .min_w_0()
                    .truncate()
                    .text_color(muted)
                    .child(status),
            );
        let mask_on = self.mask_on;
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(FIND_IN_FILES_BAR)
            .px_3()
            .gap_3()
            .child(handle)
            .child(
                Checkbox::new(MASK_ON_ID)
                    .label(SharedString::from(t!("find_in_files.mask")))
                    .checked(mask_on)
                    .small()
                    .text_size(TEXT_SIZE)
                    .on_click(move |checked: &bool, window, cx| {
                        let checked = *checked;
                        let _ = this.update(cx, |this, cx| this.set_mask_on(checked, window, cx));
                    }),
            )
            .child(
                div()
                    .id(MASK_ID)
                    .test_support()
                    .on_mouse_down(MouseButton::Left, focus_on_press(&self.mask))
                    .w(FIND_IN_FILES_FIELD)
                    .flex_none()
                    .child(
                        Input::new(&self.mask)
                            .small()
                            .disabled(!mask_on)
                            .aria_label(SharedString::from(t!("find_in_files.mask"))),
                    ),
            )
    }

    fn query_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let toggle = |id: &'static str,
                      label: &'static str,
                      tooltip: SharedString,
                      on: bool,
                      option: fn(&mut Self) -> &mut bool,
                      cx: &mut Context<Self>| {
            let this = cx.weak_entity();
            Toggle::new(id)
                .label(label)
                .xsmall()
                .text_size(TEXT_SIZE)
                .checked(on)
                .tooltip(tooltip)
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.toggle(option, cx));
                })
        };
        let options = div()
            .flex()
            .items_center()
            .gap_0p5()
            // A press on an option leaves the focus in the query.
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .child(toggle(
                MATCH_CASE_ID,
                "Cc",
                t!("find_in_files.match_case").into(),
                self.match_case,
                |this| &mut this.match_case,
                cx,
            ))
            .child(toggle(
                WHOLE_WORD_ID,
                "W",
                t!("find_in_files.whole_word").into(),
                self.whole_word,
                |this| &mut this.whole_word,
                cx,
            ))
            .child(toggle(
                REGULAR_EXPRESSION_ID,
                ".*",
                t!("find_in_files.regular_expression").into(),
                self.regular_expression,
                |this| &mut this.regular_expression,
                cx,
            ));
        div().flex_none().px_3().pb_2().child(
            div()
                .id(QUERY_ID)
                .test_support()
                .on_mouse_down(MouseButton::Left, focus_on_press(&self.query))
                .child(
                    Input::new(&self.query)
                        .aria_label(SharedString::from(t!("find_in_files.query")))
                        .suffix(options),
                ),
        )
    }

    fn scope_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let scope = self.scope;
        let scope_toggle = |id: &'static str, label: SharedString, of: Scope| {
            Toggle::new(id)
                .label(label.clone())
                .small()
                .text_size(TEXT_SIZE)
                .tooltip(label)
                .checked(scope == of)
        };
        let scopes = ToggleGroup::new("find-in-files-scopes")
            .segmented()
            .single()
            .outline()
            .small()
            .child(scope_toggle(
                IN_PROJECT_ID,
                t!("find_in_files.in_project").into(),
                Scope::Project,
            ))
            .child(scope_toggle(
                IN_DIRECTORY_ID,
                t!("find_in_files.in_directory").into(),
                Scope::Directory,
            ))
            .on_click(move |checked: &Vec<bool>, window, cx| {
                // A press on the chosen one leaves it chosen.
                let scope = match checked.as_slice() {
                    [_, true] => Scope::Directory,
                    [true, _] => Scope::Project,
                    _ => scope,
                };
                let _ = this.update(cx, |this, cx| this.set_scope(scope, window, cx));
            });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .px_3()
            .h(FIND_IN_FILES_BAR)
            .child(scopes)
            .when(scope == Scope::Directory, |row| {
                row.child(
                    div()
                        .id(DIRECTORY_ID)
                        .test_support()
                        .on_mouse_down(MouseButton::Left, focus_on_press(&self.directory))
                        .w(FIND_IN_FILES_FIELD * 2.)
                        .child(
                            Input::new(&self.directory)
                                .small()
                                .aria_label(SharedString::from(t!("find_in_files.directory"))),
                        ),
                )
            })
    }

    fn lines_list(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // The window has the focus in any of its fields.
        let fields = [&self.query, &self.mask, &self.directory];
        let has_focus = fields
            .iter()
            .any(|field| field.read(cx).focus_handle(cx).contains_focused(window, cx));
        let rows = cx.processor(move |this, rows: Range<usize>, _, cx| {
            rows.filter_map(|row| this.row(row, has_focus, cx))
                .collect::<Vec<_>>()
        });
        div()
            .id(LINES_ID)
            .test_support()
            .role(Role::ListBox)
            .aria_label(SharedString::from(t!("find_in_files.lines")))
            .flex_none()
            .h(ROW_HEIGHT * FIND_IN_FILES_ROWS as f32)
            .border_t_1()
            .border_color(cx.theme().border)
            // A press on a row leaves the focus in the query.
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .child(
                uniform_list("lines", self.lines.len(), rows)
                    .track_scroll(&self.scroll)
                    .size_full(),
            )
    }

    /// A line found: the line with its matches on the left, its file and number on the right, the plate of a
    /// selected row of a window (UI-14).
    fn row(
        &self,
        row: usize,
        has_focus: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let line = self.lines.get(row)?;
        let selected = self.selected == Some(row);
        let theme = cx.theme();
        let (file, number) = file_and_line(line);
        let place = match number {
            Some(number) => format!("{file} {number}"),
            None => file.to_owned(),
        };
        let place = SharedString::from(place);
        let look = RowLook::of(selected, has_focus);
        if selected {
            self.drawn_look.set(Some(look));
        }
        let hovered = look::hovered_row(cx);
        let label = line.label.trim_start();
        let trimmed = line.label.len() - label.len();
        let shift = webcyclone_core::api::positions::utf16_len(&line.label[..trimmed]);
        let matches: Vec<_> = line
            .matches
            .iter()
            .map(|span| webcyclone_core::api::text::Span {
                start: span.start.saturating_sub(shift),
                end: span.end.saturating_sub(shift),
            })
            .collect();
        let text = highlighted(label, &matches, cx);
        let plate = div()
            .size_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .rounded(PLATE_RADIUS)
            .px(PADDING)
            .when_some(look.background(cx), |plate, background| {
                plate.bg(background)
            })
            .when(!selected, |plate| {
                plate.group_hover("line", move |plate| plate.bg(hovered))
            })
            .child(div().flex_1().min_w_0().truncate().child(text))
            .child(
                div()
                    .id(LINE_PLACE_ID)
                    .test_support()
                    .aria_label(place.clone())
                    .flex_none()
                    .max_w(FIND_IN_FILES_PLACE)
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(place.clone()),
            );
        let this = cx.weak_entity();
        Some(
            div()
                .id(row)
                .test_support()
                .group("line")
                .role(Role::ListBoxOption)
                .aria_label(SharedString::from(line.label.clone()))
                .aria_description(place)
                .aria_selected(selected)
                .h(ROW_HEIGHT)
                .w_full()
                .flex()
                .px(PLATE_MARGIN)
                .on_click(move |event, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.select(row, cx);
                        if event.click_count() >= 2 {
                            this.open_selected(window, cx);
                        }
                    });
                })
                .child(plate)
                .into_any_element(),
        )
    }

    fn bottom_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let keys = self
            .keymap
            .keymap()
            .shortcuts(OPEN_IN_FIND_WINDOW)
            .first()
            .cloned();
        let keys = keys
            .map(|keys| commands::keystrokes(&keys))
            .unwrap_or_default();
        let title = SharedString::from(t!("commands.open_in_find_window"));
        let tooltip = crate::stripes::tooltip_text(
            &title,
            self.keymap.keymap().shortcuts(OPEN_IN_FIND_WINDOW).first(),
        );
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap_2()
            .px_3()
            .h(FIND_IN_FILES_BAR)
            .border_t_1()
            .border_color(cx.theme().border)
            .children(keys.into_iter().map(Kbd::new))
            .child(
                Button::new(OPEN_IN_FIND_WINDOW_ID)
                    .label(title)
                    .small()
                    .text_size(TEXT_SIZE)
                    .tooltip(tooltip)
                    .tab_stop(false)
                    // A command of the registry (UI-4).
                    .on_click(|_, window, cx| {
                        let action = RunCommand::new(OPEN_IN_FIND_WINDOW);
                        window.dispatch_action(gpui_kit::Action::boxed_clone(&action), cx);
                    }),
            )
    }

    /// Records where the window is drawn, and moves it while the button of the mouse is down.
    fn tracker(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let drawn = self.drawn.clone();
        let dragging = self.drag.is_some();
        let this = cx.weak_entity();
        canvas(
            move |bounds, _, _| drawn.set(Some(bounds)),
            move |_, (), window, _| {
                if !dragging {
                    return;
                }
                let moving = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    let _ = moving.update(cx, |this, cx| match event.pressed_button {
                        Some(MouseButton::Left) => this.drag_to(event.position, window, cx),
                        _ => this.drag = None,
                    });
                });
                let ending = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        let _ = ending.update(cx, |this, cx| {
                            this.drag = None;
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}

/// The line around the surface of a dialog of gpui-kit: the window is inside it.
const SURFACE_BORDER: Pixels = px(1.);

/// The main window as the window of Find in Files sees it: where the dialog puts the window and where it may be.
/// The sizes and the places are the ones of the surface of the dialog, the line around the window included.
#[derive(Clone, Copy, Debug)]
struct Frame {
    viewport: Size<Pixels>,
    size: Size<Pixels>,
    /// What the dialog keeps clear at the edges of the main window.
    margin: Pixels,
}

impl Frame {
    fn of(window: &Window, cx: &App) -> Self {
        let viewport = window.viewport_size();
        let margin = cx.theme().spacing_tokens().lg;
        let room = |length: Pixels| (length - margin * 2.).max(px(0.));
        Self {
            viewport,
            size: Size {
                width: FIND_IN_FILES_WIDTH.min(room(viewport.width)),
                height: (FIND_IN_FILES_HEIGHT + SURFACE_BORDER * 2.).min(room(viewport.height)),
            },
            margin,
        }
    }

    /// The height of the window inside the line of the surface.
    fn content_height(&self) -> Pixels {
        (self.size.height - SURFACE_BORDER * 2.).max(px(0.))
    }

    /// Where the dialog puts the left edge: in the middle.
    fn middle_x(&self) -> Pixels {
        (self.viewport.width - self.size.width) / 2.
    }

    /// The place of the window, moved so that the surface is inside the main window.
    fn clamp(&self, place: Point<Pixels>) -> Point<Pixels> {
        let border = point(SURFACE_BORDER, SURFACE_BORDER);
        let surface = place - border;
        let right = (self.viewport.width - self.size.width - self.margin).max(self.margin);
        let bottom = (self.viewport.height - self.size.height - self.margin).max(self.margin);
        let surface = point(
            surface.x.clamp(self.margin, right),
            surface.y.clamp(self.margin, bottom),
        );
        surface + border
    }
}

/// A press anywhere on a field puts the focus in its text: the frame of a field of gpui-kit takes the focus itself
/// when the press is on its edge, and then the keys of the window do not reach it.
fn focus_on_press(
    field: &Entity<InputState>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let field = field.downgrade();
    move |_, window, cx| {
        let Some(field) = field.upgrade() else {
            return;
        };
        let handle = field.read(cx).focus_handle(cx);
        if !handle.is_focused(window) && field.read(cx).is_editable() {
            window.focus(&handle, cx);
        }
    }
}

/// How many matches are in the lines and in how many files (QA-4).
/// A line counts its matches, at least one: a match the label does not show is still one (docs/decisions/0028).
fn counted(lines: &[SearchResult]) -> (usize, usize) {
    let matches = lines.iter().map(|line| line.matches.len().max(1)).sum();
    let paths: std::collections::BTreeSet<&str> = lines.iter().map(path_of).collect();
    (matches, paths.len())
}

fn location_of(result: &SearchResult) -> Option<&Location> {
    match &result.target {
        SearchTarget::Location(location) => Some(location),
        SearchTarget::File(_) | SearchTarget::Command(_) => None,
    }
}

fn path_of(result: &SearchResult) -> &str {
    match &result.target {
        SearchTarget::Location(location) => &location.path,
        SearchTarget::File(path) => path,
        SearchTarget::Command(command) => &command.command,
    }
}

/// The name of the file of a line and the number of the line from one.
fn file_and_line(result: &SearchResult) -> (&str, Option<u32>) {
    let path = path_of(result);
    let name = path.rsplit('/').next().unwrap_or(path);
    let number = location_of(result).map(|location| location.range.start.line + 1);
    (name, number)
}

impl Focusable for FindInFiles {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.query.focus_handle(cx)
    }
}

impl Render for FindInFiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The preview shows the selected line once this frame is drawn.
        cx.defer_in(window, |this, window, cx| this.follow(window, cx));
        let frame = Frame::of(window, cx);
        div()
            .id(FIND_IN_FILES_ID)
            .test_support()
            .key_context(CONTEXT)
            .role(Role::Group)
            .aria_label(SharedString::from(t!("commands.find_in_files")))
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .h(frame.content_height())
            .text_size(TEXT_SIZE)
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
            // Enter in a field: the dialog would close itself, the selected line opens instead.
            .capture_action(cx.listener(|this, _: &Confirm, window, cx| {
                cx.stop_propagation();
                this.open_selected(window, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                this.move_selection(-1, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                this.move_selection(1, cx);
            }))
            .capture_action(cx.listener(|this, _: &MovePageUp, _, cx| {
                cx.stop_propagation();
                this.move_selection(-(FIND_IN_FILES_ROWS as isize - 1), cx);
            }))
            .capture_action(cx.listener(|this, _: &MovePageDown, _, cx| {
                cx.stop_propagation();
                this.move_selection(FIND_IN_FILES_ROWS as isize - 1, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleMatchCase, _, cx| {
                this.toggle(|this| &mut this.match_case, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleWholeWord, _, cx| {
                this.toggle(|this| &mut this.whole_word, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleRegularExpression, _, cx| {
                this.toggle(|this| &mut this.regular_expression, cx);
            }))
            .child(self.tracker(cx))
            .child(self.top_row(cx))
            .child(self.query_row(cx))
            .child(self.scope_row(cx))
            .child(self.lines_list(window, cx))
            .child(div().flex_1().min_h_0().child(self.preview.clone()))
            .child(self.bottom_row(cx))
    }
}
