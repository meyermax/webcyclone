//! The panel of search and replace in a file (ED-3), above the text of an editor tab. The engine is
//! [`crate::find`]; here are the fields, the search in the background and what the actions do.
//!
//! The text is searched on a thread of the background, with the rope of that moment (AR-4): a search that
//! a newer one replaces is cancelled. A result belongs to a version of the text; an action that needs
//! matches of the text as it is now waits for them. Matches are drawn as decorations of the editor, which
//! move with the text until the next search.

use std::{
    ops::Range,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui_kit::{
    Action as _, App, AppContext as _, Context, Entity, EventEmitter, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, IconName, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{
            EditorState, Escape, Input, InputEvent, InputState, RangeDecoration,
            RangeDecorationCollection, RangeDecorationStyle,
        },
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};
use rust_i18n::t;
use webcyclone_ui::commands::RunCommand;

use crate::{
    actions::{FIND_NEXT, FIND_PREVIOUS, REPLACE_ALL, REPLACE_MATCH},
    find::{self, Matcher, Query, QueryError},
};

/// Element ids of the panel and of its parts.
pub const FIND_PANEL_ID: &str = "find-panel";
pub const FIND_FIELD_ID: &str = "find-field";
pub const REPLACE_FIELD_ID: &str = "replace-field";
pub const MATCH_CASE_ID: &str = "find-match-case";
pub const WHOLE_WORDS_ID: &str = "find-whole-words";
pub const REGEX_ID: &str = "find-regex";
pub const IN_SELECTION_ID: &str = "find-in-selection";
pub const FIND_COUNTER_ID: &str = "find-counter";
pub const FIND_PREVIOUS_ID: &str = "find-previous";
pub const FIND_NEXT_ID: &str = "find-next";
pub const CLOSE_FIND_ID: &str = "find-close";
pub const REPLACE_MATCH_ID: &str = "replace-match";
pub const REPLACE_ALL_ID: &str = "replace-all";

/// A text that changed is searched again after this pause.
const AFTER_TYPING: Duration = Duration::from_millis(50);

/// How many matches are drawn at most, around the caret.
const SHOWN: usize = 2000;

/// What an action asked for that needs the matches of the text as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Next,
    Previous,
    ReplaceMatch,
    ReplaceAll,
}

/// The matches of one version of the text.
struct Found {
    version: u64,
    matcher: Matcher,
    matches: Rc<Vec<Range<usize>>>,
}

/// How the panel looks to someone who checks it: for the tests and the state of the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindState {
    pub is_open: bool,
    pub replaces: bool,
    pub query: Query,
    pub replacement: String,
    pub in_selection: bool,
    /// What the counter says.
    pub counter: String,
}

pub struct FindPanel {
    editor: Entity<EditorState>,
    query_field: Entity<InputState>,
    replacement_field: Entity<InputState>,
    query: Query,
    is_open: bool,
    replaces: bool,
    /// Searched within this part of the text: it moves with the edits.
    scope: Option<RangeDecorationCollection>,
    /// Counted from every change of the text.
    version: u64,
    found: Option<Found>,
    error: Option<QueryError>,
    pending: Option<Pending>,
    cancelled: Arc<AtomicBool>,
    search: Option<Task<()>>,
    shown: Option<RangeDecorationCollection>,
    /// The numbers of the matches that `shown` draws.
    shown_matches: Range<usize>,
    current: Option<RangeDecorationCollection>,
    _subscriptions: [Subscription; 3],
}

/// The panel asks the tab to give the focus back to the text.
pub(crate) struct Closed;

impl EventEmitter<Closed> for FindPanel {}

impl FindPanel {
    pub(crate) fn new(
        editor: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query_field = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("find.query_placeholder").into_owned())
        });
        let replacement_field = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("find.replacement_placeholder").into_owned())
        });
        let subscriptions = [
            cx.subscribe_in(&query_field, window, Self::on_query_field),
            cx.subscribe_in(&replacement_field, window, Self::on_replacement_field),
            cx.subscribe_in(&editor, window, Self::on_editor),
        ];
        Self {
            editor,
            query_field,
            replacement_field,
            query: Query::default(),
            is_open: false,
            replaces: false,
            scope: None,
            version: 0,
            found: None,
            error: None,
            pending: None,
            cancelled: Arc::default(),
            search: None,
            shown: None,
            shown_matches: 0..0,
            current: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn state(&self, cx: &App) -> FindState {
        FindState {
            is_open: self.is_open,
            replaces: self.replaces,
            query: self.query.clone(),
            replacement: self.replacement(cx),
            in_selection: self.scope.is_some(),
            counter: self.counter(cx),
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// The matches of the text as it is now, if they are known.
    pub fn matches(&self) -> Option<Rc<Vec<Range<usize>>>> {
        let found = self.found.as_ref()?;
        (found.version == self.version).then(|| found.matches.clone())
    }

    /// Whether a search runs.
    pub fn is_searching(&self) -> bool {
        self.search.is_some()
    }

    pub(crate) fn focus_handles(&self, cx: &App) -> [gpui_kit::FocusHandle; 2] {
        [
            self.query_field.read(cx).focus_handle(cx),
            self.replacement_field.read(cx).focus_handle(cx),
        ]
    }

    fn replacement(&self, cx: &App) -> String {
        self.replacement_field.read(cx).value().to_string()
    }

    fn counter(&self, cx: &App) -> String {
        if let Some(QueryError::BadRegex(_)) = &self.error {
            return t!("find.bad_regex").into_owned();
        }
        let Some(matches) = self.matches() else {
            return String::new();
        };
        if matches.is_empty() {
            return t!("find.no_matches").into_owned();
        }
        let selected = self.editor.read(cx).selected_range();
        match matches.binary_search_by_key(&selected.start, |range| range.start) {
            Ok(index) if matches[index] == selected => {
                let (number, count) = (index + 1, matches.len());
                t!("find.match_of", number = number, count = count).into_owned()
            }
            _ => match matches.len() {
                1 => t!("find.matches_one").into_owned(),
                count => t!("find.matches_other", count = count).into_owned(),
            },
        }
    }

    /// Find and Replace: the panel opens, with the selected text as the query if it is on one line. A
    /// selection of several lines is searched in.
    pub(crate) fn open(&mut self, replaces: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (selected, text) = {
            let editor = self.editor.read(cx);
            let selected = editor.selected_range();
            (selected.clone(), editor.text().slice(selected).to_string())
        };
        self.is_open = true;
        self.replaces = replaces;
        if text.contains('\n') {
            self.set_scope(Some(selected), cx);
        } else if !text.is_empty() {
            self.set_scope(None, cx);
            self.query.text = text.clone();
            self.query_field
                .update(cx, |field, cx| field.set_value(text, window, cx));
        }
        self.query_field.update(cx, |field, cx| {
            field.select_all(window, cx);
            field.focus(window, cx);
        });
        self.search(window, cx);
        cx.notify();
    }

    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open {
            return;
        }
        self.is_open = false;
        self.set_scope(None, cx);
        self.cancel();
        self.found = None;
        self.show(cx);
        cx.emit(Closed);
        cx.notify();
        let _ = window;
    }

    /// Find Next and Find Previous: without a query, the selected text or the word at the caret is one.
    pub(crate) fn find(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.text.is_empty() {
            let editor = self.editor.read(cx);
            let selected = editor.selected_range();
            let range = match selected.is_empty() {
                true => crate::selection::word_at(editor.text(), selected.start),
                false => Some(selected),
            };
            let Some(range) = range else {
                return;
            };
            let text = editor.text().slice(range).to_string();
            if text.contains('\n') {
                return;
            }
            self.query.text = text.clone();
            self.query_field
                .update(cx, |field, cx| field.set_value(text, window, cx));
        }
        let pending = match forward {
            true => Pending::Next,
            false => Pending::Previous,
        };
        self.when_found(pending, window, cx);
    }

    /// Replace: the selected match is replaced and the next one selected; without one the next is
    /// selected first.
    pub(crate) fn replace_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.when_found(Pending::ReplaceMatch, window, cx);
    }

    /// Replace All: every match, as one step of undo.
    pub(crate) fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.when_found(Pending::ReplaceAll, window, cx);
    }

    pub(crate) fn toggle(&mut self, option: &str, window: &mut Window, cx: &mut Context<Self>) {
        match option {
            MATCH_CASE_ID => self.query.match_case = !self.query.match_case,
            WHOLE_WORDS_ID => self.query.whole_words = !self.query.whole_words,
            REGEX_ID => self.query.regex = !self.query.regex,
            IN_SELECTION_ID => {
                let scope = match self.scope {
                    Some(_) => None,
                    None => Some(self.editor.read(cx).selected_range()),
                };
                self.set_scope(scope.filter(|scope| !scope.is_empty()), cx);
            }
            _ => return,
        }
        self.search(window, cx);
        cx.notify();
    }

    fn set_scope(&mut self, scope: Option<Range<usize>>, cx: &mut Context<Self>) {
        if let Some(old) = self.scope.take() {
            old.dispose(cx);
        }
        self.scope = scope.map(|scope| {
            let frame = RangeDecoration::new(scope).with_style(RangeDecorationStyle::Frame);
            let color = cx.theme().border;
            self.editor.update(cx, |editor, cx| {
                editor.create_range_decorations_collection(vec![frame.with_color(color)], cx)
            })
        });
    }

    fn scope(&self, cx: &App) -> Option<Range<usize>> {
        let scope = self.scope.as_ref()?;
        scope.get_ranges(cx).into_iter().next()
    }

    /// Does what was asked when the matches of the text as it is now are there.
    fn when_found(&mut self, pending: Pending, window: &mut Window, cx: &mut Context<Self>) {
        self.pending = Some(pending);
        match self.matches().is_some() {
            true => self.do_pending(window, cx),
            false if self.search.is_none() => self.search(window, cx),
            false => {}
        }
    }

    fn do_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(pending), Some(matches)) = (self.pending.take(), self.matches()) else {
            return;
        };
        match pending {
            Pending::Next | Pending::Previous => {
                self.go(pending == Pending::Next, &matches, cx);
            }
            Pending::ReplaceMatch => {
                let selected = self.editor.read(cx).selected_range();
                match matches.binary_search_by_key(&selected.start, |range| range.start) {
                    Ok(index) if matches[index] == selected => {
                        self.replace(vec![selected], window, cx);
                        self.when_found(Pending::Next, window, cx);
                    }
                    _ => self.go(true, &matches, cx),
                }
            }
            Pending::ReplaceAll => self.replace(matches.to_vec(), window, cx),
        }
        self.show_current(cx);
        cx.notify();
    }

    fn go(&mut self, forward: bool, matches: &[Range<usize>], cx: &mut Context<Self>) {
        let selected = self.editor.read(cx).selected_range();
        let index = match forward {
            true => {
                let is_selected = matches.contains(&selected);
                let from = if is_selected {
                    selected.end
                } else {
                    selected.start
                };
                find::next_match(matches, from)
            }
            false => find::previous_match(matches, selected.start),
        };
        if let Some(index) = index {
            let range = matches[index].clone();
            self.editor
                .update(cx, |editor, cx| editor.set_selected_range(range, cx));
        }
    }

    fn replace(&mut self, ranges: Vec<Range<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.found.as_ref() else {
            return;
        };
        let template = self.replacement(cx);
        let text = self.editor.read(cx).text().to_string();
        let edits: Vec<_> = ranges
            .into_iter()
            .map(|range| {
                let new = found.matcher.replacement(&text, &range, &template);
                (range, new)
            })
            .collect();
        if edits.is_empty() {
            return;
        }
        // The matches are of the text before; the decorations would follow every edit, the next search
        // draws them again.
        self.found = None;
        for decorations in [&self.shown, &self.current].into_iter().flatten() {
            decorations.clear(cx);
        }
        self.shown_matches = 0..0;
        self.editor
            .update(cx, |editor, cx| editor.apply_edits(edits, window, cx));
    }

    fn cancel(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.search = None;
    }

    /// Searches the text as it is now in the background, the last search is cancelled.
    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel();
        let matcher = match self.query.matcher() {
            Ok(matcher) => matcher,
            Err(error) => {
                self.error = Some(error);
                self.found = None;
                self.pending = None;
                self.show(cx);
                return;
            }
        };
        self.error = None;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.cancelled = cancelled.clone();
        let rope = self.editor.read(cx).text().clone();
        let scope = self.scope(cx);
        let version = self.version;
        let searching = matcher.clone();
        let found = cx.background_spawn(async move {
            let text = rope.to_string();
            searching.find_all(&text, scope, &cancelled)
        });
        self.search = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(matches) = found.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.search = None;
                if this.version != version {
                    // The text changed meanwhile: the search that the change started comes.
                    return;
                }
                this.found = Some(Found {
                    version,
                    matcher,
                    matches: Rc::new(matches),
                });
                this.show(cx);
                cx.notify();
                this.do_pending(window, cx);
            });
        }));
    }

    /// Draws the matches around the caret, while the panel is open. Every edit moves every decoration of
    /// the editor, so there are not more than [`SHOWN`] of them.
    fn show(&mut self, cx: &mut Context<Self>) {
        let matches = match self.is_open {
            true => self.matches(),
            false => None,
        };
        let caret = self.editor.read(cx).selected_range().start;
        let around = matches.as_ref().map_or(0..0, |matches| {
            let at = matches.partition_point(|range| range.end <= caret);
            let start = at.saturating_sub(SHOWN / 2);
            start..(start + SHOWN).min(matches.len())
        });
        self.shown_matches = around.clone();
        let color = cx.theme().warning.opacity(0.35);
        let decorations: Vec<_> = matches
            .iter()
            .flat_map(|matches| matches[around.clone()].iter())
            .map(|range| {
                RangeDecoration::new(range.clone())
                    .with_style(RangeDecorationStyle::Fill)
                    .with_color(color)
            })
            .collect();
        match &self.shown {
            Some(shown) => shown.set(decorations, cx),
            None => {
                let shown = self.editor.update(cx, |editor, cx| {
                    editor.create_range_decorations_collection(decorations, cx)
                });
                self.shown = Some(shown);
            }
        }
        self.show_current(cx);
    }

    /// The selected match is framed. The matches are drawn again around it when it is far from the drawn
    /// ones.
    fn show_current(&mut self, cx: &mut Context<Self>) {
        let selected = self.editor.read(cx).selected_range();
        let index = self.matches().and_then(|matches| {
            matches
                .binary_search_by_key(&selected.start, |range| range.start)
                .ok()
        });
        if let Some(index) = index
            && self.is_open
            && !self.shown_matches.contains(&index)
        {
            // `show` draws the ones around the selection, this one among them.
            self.show(cx);
            return;
        }
        let is_match = self.is_open
            && self
                .matches()
                .is_some_and(|matches| matches.contains(&selected));
        let frame = is_match.then(|| {
            RangeDecoration::new(selected)
                .with_style(RangeDecorationStyle::Frame)
                .with_color(cx.theme().warning)
        });
        let frames: Vec<_> = frame.into_iter().collect();
        match &self.current {
            Some(current) => current.set(frames, cx),
            None => {
                let current = self.editor.update(cx, |editor, cx| {
                    editor.create_range_decorations_collection(frames, cx)
                });
                self.current = Some(current);
            }
        }
    }

    fn on_query_field(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.query.text = self.query_field.read(cx).value().to_string();
                self.search(window, cx);
                cx.notify();
            }
            InputEvent::PressEnter { shift, .. } => {
                let command = if *shift { FIND_PREVIOUS } else { FIND_NEXT };
                window.dispatch_action(RunCommand::new(command).boxed_clone(), cx);
            }
            _ => {}
        }
    }

    fn on_replacement_field(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => {
                window.dispatch_action(RunCommand::new(REPLACE_MATCH).boxed_clone(), cx);
            }
            InputEvent::Change => cx.notify(),
            _ => {}
        }
    }

    fn on_editor(
        &mut self,
        _: &Entity<EditorState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, InputEvent::Change) {
            return;
        }
        self.version += 1;
        // A search of the text before is of no use: an action waits for this one.
        if self.search.is_some() || self.pending.is_some() {
            self.search(window, cx);
            return;
        }
        if !self.is_open {
            return;
        }
        // Typing goes on: the matches move with the text meanwhile.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(AFTER_TYPING).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.matches().is_none() && this.search.is_none() {
                    this.search(window, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle_button(
        &self,
        id: &'static str,
        label: String,
        tooltip: String,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        let this = cx.weak_entity();
        Button::new(id)
            .xsmall()
            .ghost()
            .tab_stop(false)
            .label(label)
            .tooltip(tooltip)
            .selected(selected)
            .toggled(selected)
            .on_click(move |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.toggle(id, window, cx));
            })
    }
}

/// A button that runs a command of the registry, as its keys would (docs/decisions/0016).
fn command_button(id: &'static str, command: &'static str, tooltip: String) -> Button {
    Button::new(id)
        .xsmall()
        .ghost()
        .tab_stop(false)
        .tooltip(tooltip)
        .on_click(move |_, window, cx| {
            window.dispatch_action(RunCommand::new(command).boxed_clone(), cx);
        })
}

impl Render for FindPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let counter = SharedString::from(self.counter(cx));
        let this = cx.weak_entity();
        let close = this.clone();
        let query = &self.query;
        let options = [
            (
                MATCH_CASE_ID,
                t!("find.match_case_label"),
                t!("find.match_case"),
                query.match_case,
            ),
            (
                WHOLE_WORDS_ID,
                t!("find.whole_words_label"),
                t!("find.whole_words"),
                query.whole_words,
            ),
            (
                REGEX_ID,
                t!("find.regex_label"),
                t!("find.regex"),
                query.regex,
            ),
            (
                IN_SELECTION_ID,
                t!("find.in_selection_label"),
                t!("find.in_selection"),
                self.scope.is_some(),
            ),
        ];
        let toggles: Vec<_> = options
            .into_iter()
            .map(|(id, label, tooltip, selected)| {
                let (label, tooltip) = (label.into_owned(), tooltip.into_owned());
                self.toggle_button(id, label, tooltip, selected, cx)
            })
            .collect();
        let field = |id: &'static str, state: &Entity<InputState>, label: String| {
            div()
                .id(id)
                .test_support()
                .w(gpui_kit::px(280.))
                .child(Input::new(state).small().aria_label(label))
        };
        let search_row = h_flex()
            .gap_1()
            .child(field(
                FIND_FIELD_ID,
                &self.query_field,
                t!("find.query").into_owned(),
            ))
            .children(toggles)
            .child(
                div()
                    .id(FIND_COUNTER_ID)
                    .test_support()
                    .aria_label(counter.clone())
                    .px_2()
                    .text_size(webcyclone_ui::look::TEXT_SIZE)
                    .text_color(cx.theme().muted_foreground)
                    .child(counter),
            )
            .child(
                command_button(
                    FIND_PREVIOUS_ID,
                    FIND_PREVIOUS,
                    t!("find.previous").into_owned(),
                )
                .icon(IconName::ArrowUp),
            )
            .child(
                command_button(FIND_NEXT_ID, FIND_NEXT, t!("find.next").into_owned())
                    .icon(IconName::ArrowDown),
            )
            .child(
                Button::new(CLOSE_FIND_ID)
                    .xsmall()
                    .ghost()
                    .tab_stop(false)
                    .icon(IconName::Close)
                    .tooltip(t!("find.close").into_owned())
                    .on_click(move |_, window, cx| {
                        let _ = close.update(cx, |this, cx| this.close(window, cx));
                    }),
            );
        let replace_row = h_flex()
            .gap_1()
            .child(field(
                REPLACE_FIELD_ID,
                &self.replacement_field,
                t!("find.replacement").into_owned(),
            ))
            .child(
                command_button(
                    REPLACE_MATCH_ID,
                    REPLACE_MATCH,
                    t!("find.replace").into_owned(),
                )
                .label(t!("find.replace").into_owned()),
            )
            .child(
                command_button(
                    REPLACE_ALL_ID,
                    REPLACE_ALL,
                    t!("find.replace_all").into_owned(),
                )
                .label(t!("find.replace_all").into_owned()),
            );
        v_flex()
            .id(FIND_PANEL_ID)
            .test_support()
            .aria_label(SharedString::from(t!("find.panel").into_owned()))
            .w_full()
            .px_2()
            .py_1()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            // Escape in a field closes the panel and the text has the focus again.
            .capture_action(move |_: &Escape, window, cx| {
                let _ = this.update(cx, |this, cx| this.close(window, cx));
                cx.stop_propagation();
            })
            .child(search_row)
            .when(self.replaces, |panel| panel.child(replace_row))
    }
}
