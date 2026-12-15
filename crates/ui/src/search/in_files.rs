//! Find in Files (NAV-7): a dialog over the window, as in the reference IDE: the query with case, whole words
//! and regular expressions, masks of files and a directory; the lines found grouped by files; the preview
//! of the highlighted one below. Enter opens the place in the editor.
//!
//! The lines come from the sources of the kind `text` through `SearchResults`, in parts; the next key
//! cancels them.

use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, WeakEntity,
    Window, actions,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, IndexPath, Sizable as _,
        button::Toggle,
        command::{Command, CommandGroup, CommandItem, CommandState},
        input::{Input, InputEvent, InputState},
    },
    div, px,
};
use rust_i18n::t;
use webcyclone_core::api::{
    languages::Location,
    search::{SearchKind, SearchOptions, SearchResult, SearchTarget},
};

use super::{
    SearchServices,
    label::highlighted,
    live::{Live, Searching},
    open::open_result,
    preview::Preview,
};
use crate::{commands::CommandRunner, main_window::MainWindow};

/// Element id of the dialog.
pub const FIND_IN_FILES_ID: &str = "find-in-files";
/// Element ids of the options; each says what it is in its label.
pub const MATCH_CASE_ID: &str = "find-in-files-match-case";
pub const WHOLE_WORD_ID: &str = "find-in-files-whole-word";
pub const REGULAR_EXPRESSION_ID: &str = "find-in-files-regular-expression";
/// Element ids of the fields of the masks of files and of the directory.
pub const MASK_ID: &str = "find-in-files-mask";
pub const DIRECTORY_ID: &str = "find-in-files-directory";
/// Element id of the line that says how much was found, or what is wrong.
pub const STATUS_ID: &str = "find-in-files-status";

/// The key context of the dialog.
const CONTEXT: &str = "FindInFiles";

/// How many lines are found at most; the status says that there are more.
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

/// The lines of one file.
struct FileGroup {
    path: String,
    lines: Vec<SearchResult>,
}

pub(crate) struct FindInFiles {
    main_window: WeakEntity<MainWindow>,
    runner: CommandRunner,
    services: Option<SearchServices>,
    palette: Entity<CommandState>,
    mask: Entity<InputState>,
    directory: Entity<InputState>,
    match_case: bool,
    whole_word: bool,
    regular_expression: bool,
    query: SharedString,
    live: Live,
    groups: Rc<[FileGroup]>,
    preview: Entity<Preview>,
    /// What has to be highlighted again after more lines came.
    highlighted: Option<Location>,
    refusal: Option<SharedString>,
    _subscriptions: [Subscription; 2],
}

impl Searching for FindInFiles {
    fn live(&mut self) -> &mut Live {
        &mut self.live
    }

    fn shown_changed(&mut self, cx: &mut Context<Self>) {
        self.keep_highlight(cx);
        self.regroup();
        cx.notify();
    }
}

impl FindInFiles {
    pub(crate) fn new(
        main_window: WeakEntity<MainWindow>,
        runner: CommandRunner,
        services: Option<SearchServices>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let documents = services.as_ref().map(|services| services.documents.clone());
        let mask =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("find_in_files.mask_hint")));
        let directory = cx
            .new(|cx| InputState::new(window, cx).placeholder(t!("find_in_files.directory_hint")));
        let on_change =
            |this: &mut Self, _: Entity<InputState>, event: &InputEvent, cx: &mut Context<Self>| {
                if matches!(event, InputEvent::Change) {
                    this.search(cx);
                }
            };
        let subscriptions = [
            cx.subscribe(&mask, on_change),
            cx.subscribe(&directory, on_change),
        ];
        Self {
            main_window,
            runner,
            services,
            palette: cx.new(|cx| CommandState::new(window, cx)),
            mask,
            directory,
            match_case: false,
            whole_word: false,
            regular_expression: false,
            query: SharedString::default(),
            live: Live::default(),
            groups: Rc::from([]),
            preview: cx.new(|_| Preview::new(documents)),
            highlighted: None,
            refusal: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn options(&self, cx: &App) -> SearchOptions {
        let mask = self.mask.read(cx).value();
        let files = mask
            .split(',')
            .map(str::trim)
            .filter(|mask| !mask.is_empty());
        let directory = self.directory.read(cx).value();
        let directory = directory.trim().trim_matches('/');
        SearchOptions {
            directory: (!directory.is_empty()).then(|| directory.to_owned()),
            match_case: self.match_case,
            whole_word: self.whole_word,
            regular_expression: self.regular_expression,
            files: files.map(str::to_owned).collect(),
        }
    }

    pub fn preview(&self) -> &Entity<Preview> {
        &self.preview
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = SharedString::new(query);
        self.search(cx);
    }

    fn toggle(&mut self, option: fn(&mut Self) -> &mut bool, cx: &mut Context<Self>) {
        let value = option(self);
        *value = !*value;
        self.search(cx);
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.highlighted = None;
        self.refusal = None;
        let services = self.services.clone();
        match services.filter(|_| !self.query.is_empty()) {
            Some(services) => {
                let options = self.options(cx);
                let run = services
                    .search
                    .start(SearchKind::Text, &self.query, LIMIT, &options);
                self.live.start(vec![(SearchKind::Text, run)], cx);
            }
            None => {
                self.live.clear();
                self.preview.update(cx, |preview, cx| preview.clear(cx));
            }
        }
        self.regroup();
        cx.notify();
    }

    /// The lines by their files, the files in the order they came.
    fn regroup(&mut self) {
        let mut groups: Vec<FileGroup> = Vec::new();
        for result in self.live.shown().results(SearchKind::Text) {
            let path = path_of(result);
            match groups.iter_mut().find(|group| group.path == path) {
                Some(group) => group.lines.push(result.clone()),
                None => groups.push(FileGroup {
                    path: path.to_owned(),
                    lines: vec![result.clone()],
                }),
            }
        }
        self.groups = groups.into();
    }

    fn result(&self, index: IndexPath) -> Option<&SearchResult> {
        self.groups.get(index.section)?.lines.get(index.row)
    }

    fn keep_highlight(&mut self, cx: &App) {
        if self.highlighted.is_some() {
            return;
        }
        let index = self.palette.read(cx).selected_index();
        let result = index.and_then(|index| self.result(index));
        self.highlighted = result.and_then(location_of).cloned();
    }

    fn highlight(&self, wanted: &Location, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.groups.iter().enumerate().find_map(|(section, group)| {
            let row = group
                .lines
                .iter()
                .position(|line| location_of(line) == Some(wanted))?;
            Some(IndexPath::new(row).section(section))
        });
        if let Some(index) = found {
            self.palette.update(cx, |palette, cx| {
                palette.set_selected_index(Some(index), window, cx);
            });
        }
    }

    /// The preview follows the highlighted line.
    fn follow(&self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.palette.read(cx).selected_index();
        let location = index
            .and_then(|index| self.result(index))
            .and_then(location_of);
        if let Some(location) = location.cloned() {
            self.preview
                .update(cx, |preview, cx| preview.show(location, window, cx));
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

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.close_palette(window, cx);
        });
    }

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
        if self.query.is_empty() {
            return t!("find_in_files.type").into();
        }
        let lines = found.results(SearchKind::Text).len();
        if lines == 0 {
            return match self.live.has_ended() {
                true => t!("search_everywhere.nothing").into(),
                false => t!("search_everywhere.searching").into(),
            };
        }
        let more = if lines >= LIMIT as usize { "+" } else { "" };
        // QA-4: the English text of one is not the one of many.
        let lines = match (lines, more) {
            (1, "") => t!("find_in_files.lines_one"),
            (lines, more) => t!("find_in_files.lines_other", count = lines, more = more),
        };
        let files = match self.groups.len() {
            1 => t!("find_in_files.files_one"),
            files => t!("find_in_files.files_other", count = files),
        };
        let status = match self.live.has_ended() {
            true => t!("find_in_files.found", lines = lines, files = files),
            false => t!("find_in_files.finding", lines = lines, files = files),
        };
        status.into()
    }

    fn options_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let toggle = |id: &'static str,
                      label: &'static str,
                      tooltip: SharedString,
                      on: bool,
                      option: fn(&mut Self) -> &mut bool,
                      cx: &mut Context<Self>| {
            let this = cx.weak_entity();
            Toggle::new(id)
                .label(label)
                .small()
                .checked(on)
                .tooltip(tooltip)
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.toggle(option, cx));
                })
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .pt_2()
            .child(
                div()
                    .flex_1()
                    .text_size(crate::look::TEXT_SIZE)
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(SharedString::from(t!("commands.find_in_files"))),
            )
            .child(toggle(
                MATCH_CASE_ID,
                "Aa",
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
            ))
    }

    fn filters_row(&self, cx: &App) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let field = |id: &'static str, title: SharedString, state: &Entity<InputState>| {
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_size(crate::look::TEXT_SIZE)
                        .text_color(muted)
                        .child(title),
                )
                .child(
                    div()
                        .id(id)
                        .test_support()
                        .flex_1()
                        .child(Input::new(state).small()),
                )
        };
        div()
            .flex()
            .gap_3()
            .px_3()
            .py_2()
            .child(field(MASK_ID, t!("find_in_files.mask").into(), &self.mask))
            .child(field(
                DIRECTORY_ID,
                t!("find_in_files.directory").into(),
                &self.directory,
            ))
    }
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

/// A line: its number and the text with the match.
fn line_item(result: &SearchResult) -> CommandItem {
    let result = result.clone();
    let number = location_of(&result).map(|location| location.range.start.line + 1);
    CommandItem::new()
        .label(result.label.clone())
        .child(move |_, cx| {
            let number = number.map(|number| SharedString::from(number.to_string()));
            div()
                .text_size(crate::look::TEXT_SIZE)
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .w(px(40.))
                        .flex_none()
                        .text_right()
                        .text_color(cx.theme().muted_foreground)
                        .children(number),
                )
                .child(div().flex_1().min_w_0().truncate().child(highlighted(
                    &result.label,
                    &result.matches,
                    cx,
                )))
        })
}

impl Focusable for FindInFiles {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl Render for FindInFiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(wanted) = self.highlighted.take() {
            cx.defer_in(window, move |this, window, cx| {
                this.highlight(&wanted, window, cx)
            });
        }
        // The palette knows its highlighted line after this frame.
        cx.defer_in(window, |this, window, cx| this.follow(window, cx));
        let this = cx.weak_entity();
        let groups = self.groups.clone();
        let mut palette = Command::new(&self.palette)
            .filterable(false)
            .bordered(false)
            .max_h(px(300.))
            .placeholder(t!("find_in_files.placeholder"))
            .empty(|_, _, _| div())
            .on_query({
                let this = this.clone();
                move |query, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_query(query, cx));
                }
            })
            .on_confirm(move |index, window, cx| {
                let line = groups
                    .get(index.section)
                    .and_then(|group| group.lines.get(index.row));
                if let Some(line) = line.cloned() {
                    let _ = this.update(cx, |this, cx| this.open(line, window, cx));
                }
            });
        for group in self.groups.iter() {
            let lines = group.lines.iter().map(line_item);
            palette = palette.group(CommandGroup::new().label(group.path.clone()).items(lines));
        }
        let status = self.status();
        let muted = cx.theme().muted_foreground;
        div()
            .id(FIND_IN_FILES_ID)
            .test_support()
            .key_context(CONTEXT)
            .flex()
            .flex_col()
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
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
            .child(self.options_row(cx))
            .child(palette)
            .child(self.filters_row(cx))
            .child(
                div()
                    .id(STATUS_ID)
                    .test_support()
                    .aria_label(status.clone())
                    .px_3()
                    .pb_2()
                    .text_xs()
                    .text_color(muted)
                    .child(status),
            )
            .child(self.preview.clone())
    }
}
