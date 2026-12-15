//! The window Commit (GIT-2, step 6 of stage 3): the tree of the changes with a flag for every file,
//! directory and section, the message, Commit and Commit and Push, and what the last commit said
//! (docs/decisions/0058). What it shows and what the user chooses is the state of the plugin
//! ([`crate::commit::Commit`]): the commands of the registry change it too, and the view follows it.
//!
//! Nothing here waits (AR-4): the tree is made when the statuses come, on the task of the plugin; the view
//! draws the rows that are in sight, a few dozen a frame of thousands; a commit runs in the queue of the
//! operations of the plugin, and the buttons run the commands of the registry (UI-4).
//!
//! Keys, as in the tree of the project: Up and Down go through the rows, Left collapses or goes to the parent,
//! Right expands, Page Up and Page Down go by what is in sight, Home and End to the ends (the bindings of the
//! core in the context `tool-window`), Space checks or unchecks the row, Enter shows the difference of a file
//! with the flags of its groups, or expands a directory.

use std::{ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels, Render, Role,
    ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    TestSupportExt as _, Toggled, UniformListScrollHandle, Window,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectPageDown, SelectPageUp,
        SelectRight, SelectUp,
    },
    component::{
        ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{InputEvent, Textarea, TextareaState},
        scroll::ScrollableElement as _,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use webcyclone_plugin_api::texts::Message;
use webcyclone_view_api::{
    NativeView, NativeViews, ThemeRoles, ViewHost, guarded, guarded_listener, guarded_subscribe,
};

use crate::{
    commit::{
        COMMIT, COMMIT_AND_PUSH, Check, Commit, Kind, Row, RowKind, Rows, SHOW_COMMIT_DIFF, Said,
        Section, Tree, WINDOW,
    },
    failure::Reason,
};

const ROW_HEIGHT: Pixels = px(24.);
const INDENT: Pixels = px(14.);
const PADDING: Pixels = px(8.);
const CHEVRON: Pixels = px(16.);
const SELECTED_STRIPE: Pixels = px(2.);
/// How many rows Page Up and Page Down go before the list is laid out.
const PAGE_BEFORE_LAYOUT: usize = 10;

/// Trusts the project (the command of the core): the hooks of the repository may run then.
const TRUST: &str = "app.trust-project";

/// The factory of the window.
pub fn add(views: &mut NativeViews, commit: Arc<Commit>) {
    // Not `views.add(…)`: the policy of the disk reads that spelling as `GitignoreBuilder::add`.
    NativeViews::add(views, WINDOW, move |_, view_host, window, cx| {
        let commit = commit.clone();
        let view = cx.new(|cx| CommitView::new(commit, view_host.clone(), window, cx));
        NativeView::new(&view, cx)
    });
}

/// The view of the window.
pub struct CommitView {
    commit: Arc<Commit>,
    view_host: Rc<dyn ViewHost>,
    /// The focus of the tree: the window gives it to the view.
    focus: FocusHandle,
    message: Entity<TextareaState>,
    /// The version of the message the field has (`State::message_version`).
    message_version: u64,
    scroll: UniformListScrollHandle,
    _following: Task<()>,
    _typing: Subscription,
}

impl CommitView {
    pub fn new(
        commit: Arc<Commit>,
        view_host: Rc<dyn ViewHost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (text, version) = {
            let state = commit.lock();
            (state.message.clone(), state.message_version)
        };
        let placeholder = view_host.text("commit.message-placeholder");
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(placeholder)
                .rows(4)
                .default_value(text)
        });
        let typing = guarded_subscribe(
            cx,
            &message,
            "views/commit.rs the message",
            |view, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = field.read(cx).value().to_string();
                    view.commit.set_message(text);
                }
            },
        );
        let following = follow(commit.clone(), window, cx);
        Self {
            commit,
            view_host,
            focus: cx.focus_handle(),
            message,
            message_version: version,
            scroll: UniformListScrollHandle::new(),
            _following: following,
            _typing: typing,
        }
    }

    /// The field of the message, for the tests.
    pub fn message_field(&self) -> &Entity<TextareaState> {
        &self.message
    }

    /// The state of the plugin changed: the message the plugin set goes into the field.
    fn followed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (version, text) = {
            let state = self.commit.lock();
            (state.message_version, state.message.clone())
        };
        if version != self.message_version {
            self.message_version = version;
            self.message
                .update(cx, |field, cx| field.set_value(text, window, cx));
        }
        cx.notify();
    }

    fn rows(&self) -> Arc<Rows> {
        self.commit.lock().rows()
    }

    fn cursor(&self, rows: &Rows) -> Option<usize> {
        let cursor = self.commit.lock().cursor.clone()?;
        rows.position(&cursor)
    }

    fn go_to(&mut self, index: usize, rows: &Rows, cx: &mut Context<Self>) {
        let Some(row) = rows.rows.get(index) else {
            return;
        };
        self.commit.set_cursor(Some(row.id.clone()));
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Up or down by `by` rows, stopping at the ends.
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.rows();
        if rows.rows.is_empty() {
            return;
        }
        let last = rows.rows.len() - 1;
        let index = match self.cursor(&rows) {
            None if by > 0 => 0,
            None => last,
            Some(at) => at.saturating_add_signed(by).min(last),
        };
        self.go_to(index, &rows, cx);
    }

    fn page(&mut self, down: bool, cx: &mut Context<Self>) {
        let rows = self.rows().rows.len();
        let shown = self.scroll.0.borrow().last_item_size;
        let shown = shown.filter(|_| rows > 0).map(|size| {
            let row = size.contents.height / rows as f32;
            (size.item.height / row).floor() as usize
        });
        let in_sight = shown.unwrap_or(PAGE_BEFORE_LAYOUT).saturating_sub(1).max(1) as isize;
        self.step(if down { in_sight } else { -in_sight }, cx);
    }

    fn go_to_an_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let rows = self.rows();
        if let Some(index) = rows.rows.len().checked_sub(1) {
            self.go_to(if last { index } else { 0 }, &rows, cx);
        }
    }

    /// Left: collapses an expanded section or directory, else goes to the one it is in.
    fn left(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some(at) = self.cursor(&rows) else {
            return self.step(1, cx);
        };
        let row = &rows.rows[at];
        if row.expanded && !matches!(row.what, RowKind::File { .. }) {
            return self.commit.set_expanded(&row.id, false);
        }
        let parent = rows.rows[..at]
            .iter()
            .rposition(|above| above.depth + 1 == row.depth);
        if let Some(parent) = parent {
            self.go_to(parent, &rows, cx);
        }
    }

    /// Right: expands a collapsed section or directory, else goes into it.
    fn right(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some(at) = self.cursor(&rows) else {
            return self.step(1, cx);
        };
        let row = &rows.rows[at];
        match (&row.what, row.expanded) {
            (RowKind::File { .. }, _) => {}
            (_, false) => self.commit.set_expanded(&row.id, true),
            (_, true) => self.go_to(at + 1, &rows, cx),
        }
    }

    /// Enter: the difference of a file, with the flags of its groups; a directory expands or collapses.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some(at) = self.cursor(&rows) else {
            return;
        };
        let row = &rows.rows[at];
        match row.what {
            RowKind::File { .. } => self.view_host.run(SHOW_COMMIT_DIFF, window, cx),
            _ => self.commit.set_expanded(&row.id, !row.expanded),
        }
    }

    /// Space: checks or unchecks the row the user is on.
    pub fn toggle_cursor(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        if let Some(at) = self.cursor(&rows) {
            self.commit.toggle(&rows.rows[at].id);
            cx.notify();
        }
    }

    /// What a user sees of the window, in a line: for the tests of the application.
    pub fn describe(&self, _: &App) -> String {
        let mut state = self.commit.lock();
        let rows = state.rows();
        let said = match &state.said {
            None => String::new(),
            Some(Said::Refused(failure)) => format!(" refused: {}", failure.reason.key()),
            Some(Said::Committed { commit, .. }) => format!(" committed {commit}"),
        };
        let what = match (state.repository, &state.tree) {
            (Some(false), _) => "no repository".to_owned(),
            (_, None) => "loading".to_owned(),
            (_, Some(tree)) if tree.is_empty() => "no changes".to_owned(),
            _ => format!("{} of {} chosen", rows.chosen, rows.total),
        };
        let cursor = state.cursor.clone().unwrap_or_default();
        let busy = if state.busy { " busy" } else { "" };
        format!("{what} at {cursor:?}{busy}{said}")
    }

    fn text(&self, key: &str) -> SharedString {
        self.view_host.text(key)
    }

    fn render_rows(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut state = self.commit.lock();
        let rows = state.rows();
        let tree = state.tree.clone();
        let cursor = state.cursor.clone();
        let locked = state.is_locked();
        drop(state);
        let Some(tree) = tree else {
            return Vec::new();
        };
        let range = range.start.min(rows.rows.len())..range.end.min(rows.rows.len());
        rows.rows[range.clone()]
            .iter()
            .zip(range)
            .map(|(row, index)| {
                let selected = cursor.as_deref() == Some(row.id.as_str());
                self.render_row(index, row, &tree, selected, locked, cx)
            })
            .collect()
    }

    fn render_row(
        &self,
        index: usize,
        row: &Row,
        tree: &Tree,
        selected: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (label, color, detail, description, change_locked) = match &row.what {
            RowKind::Section(section) => {
                let key = match section {
                    Section::Changes => "commit.changes",
                    Section::Untracked => "commit.untracked",
                };
                let count = Message::new("commit.count")
                    .with("chosen", row.chosen.to_string())
                    .with("total", row.files.to_string());
                let locked = locked && *section == Section::Changes;
                (
                    self.text(key),
                    None,
                    Some(self.view_host.message(&count)),
                    None,
                    locked,
                )
            }
            RowKind::Directory { name } => {
                let count = Message::new("commit.count")
                    .with("chosen", row.chosen.to_string())
                    .with("total", row.files.to_string());
                let name: SharedString = format!("{name}/").into();
                (
                    name,
                    None,
                    Some(self.view_host.message(&count)),
                    None,
                    false,
                )
            }
            RowKind::File { change } => {
                let change = &tree.changes()[*change];
                let name = change.in_project.trim_end_matches('/');
                let name = name.rsplit('/').next().unwrap_or(name);
                let name: SharedString = match change.in_project.ends_with('/') {
                    true => format!("{name}/").into(),
                    false => name.to_owned().into(),
                };
                let detail =
                    match &change.kind {
                        Kind::Renamed { from } => Some(self.view_host.message(
                            &Message::new("commit.renamed-from").with("path", from.as_str()),
                        )),
                        _ => None,
                    };
                let color = kind_color(&change.kind, cx);
                let description = self.text(kind_key(&change.kind));
                let locked = locked && change.kind != Kind::Untracked;
                (name, Some(color), detail, Some(description), locked)
            }
        };
        let id = row.id.clone();
        let expandable = !matches!(row.what, RowKind::File { .. });
        let chevron = expandable.then(|| {
            let (commit, id, expanded) = (self.commit.clone(), id.clone(), row.expanded);
            let icon = match expanded {
                true => IconName::ChevronDown,
                false => IconName::ChevronRight,
            };
            div()
                .id("chevron")
                .test_support()
                .child(Icon::new(icon).xsmall())
                .on_click(guarded("views/commit.rs on_click", move |_, _, cx| {
                    cx.stop_propagation();
                    commit.set_expanded(&id, !expanded);
                }))
        });
        let toggled = match row.check {
            Check::Checked => Toggled::True,
            Check::Unchecked => Toggled::False,
            Check::Partial => Toggled::Mixed,
        };
        let check_label = match row.check {
            Check::Checked => self.text("commit.checked"),
            Check::Unchecked => self.text("commit.unchecked"),
            Check::Partial => self.text("commit.partial"),
        };
        let checkbox = {
            let (commit, id) = (self.commit.clone(), id.clone());
            let toggle = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                commit.toggle(&id);
            };
            let toggle = (!change_locked).then_some(toggle);
            checkbox(
                ("commit-check", index),
                row.check,
                toggle,
                check_label,
                toggled,
                cx,
            )
        };
        let commit = self.commit.clone();
        let host = self.view_host.clone();
        let click_id = id.clone();
        let is_file = !expandable;
        let expanded = row.expanded;
        div()
            .id(("commit-row", index))
            .test_support()
            .h(ROW_HEIGHT)
            .w_full()
            .flex()
            .items_center()
            .gap_1()
            .pl(PADDING + INDENT * row.depth as f32)
            .pr(PADDING)
            .role(Role::TreeItem)
            .aria_label(label.clone())
            .aria_level(row.depth + 1)
            .aria_selected(selected)
            .aria_toggled(toggled)
            .when(expandable, |this| this.aria_expanded(row.expanded))
            .when_some(description, |this, description| {
                this.aria_description(description)
            })
            .when(selected, |this| {
                this.bg(theme.list_active)
                    .border_l(SELECTED_STRIPE)
                    .border_color(theme.primary)
                    .pl(PADDING + INDENT * row.depth as f32 - SELECTED_STRIPE)
            })
            .when(!selected, |this| {
                let hover = theme.list_hover;
                this.hover(move |this| this.bg(hover))
            })
            .on_click(guarded(
                "views/commit.rs on_click",
                move |event: &ClickEvent, window, cx| {
                    commit.set_cursor(Some(click_id.clone()));
                    if event.click_count() == 2 {
                        match is_file {
                            true => host.run(SHOW_COMMIT_DIFF, window, cx),
                            false => commit.set_expanded(&click_id, !expanded),
                        }
                    }
                },
            ))
            .child(div().w(CHEVRON).flex_none().children(chevron))
            .child(checkbox)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(matches!(row.what, RowKind::Section(_)), |this| {
                        this.font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    })
                    .when_some(color, |this, color| this.text_color(color))
                    .child(label),
            )
            .children(detail.map(|detail| {
                div()
                    .flex_none()
                    .ml_2()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(detail)
            }))
            .into_any_element()
    }

    fn render_tree(&self, rows: &Rows, cx: &mut Context<Self>) -> AnyElement {
        let list = uniform_list(
            "commit-rows",
            rows.rows.len(),
            cx.processor(|this, range: Range<usize>, _, cx| this.render_rows(range, cx)),
        )
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .id("commit-tree")
            .test_support()
            .role(Role::Tree)
            .aria_label(self.text("commit.tree"))
            .size_full()
            .child(list)
            .vertical_scrollbar(&self.scroll)
            .into_any_element()
    }

    fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut state = self.commit.lock();
        let rows = state.rows();
        let shown = match (state.repository, &state.tree) {
            (Some(false), _) => Some("commit.no-repository"),
            (_, None) => Some("commit.loading"),
            (_, Some(tree)) if tree.is_empty() => Some("commit.no-changes"),
            _ => None,
        };
        drop(state);
        match shown {
            Some(key) => div()
                .id("commit-empty")
                .test_support()
                .role(Role::Status)
                .size_full()
                .p_4()
                .text_color(cx.theme().muted_foreground)
                .child(self.text(key))
                .into_any_element(),
            None => self.render_tree(&rows, cx),
        }
    }

    fn render_said(&self, said: Option<Said>, cx: &App) -> Option<AnyElement> {
        let theme = cx.theme();
        match said? {
            Said::Committed { commit, subject } => {
                let message = Message::new("commit.committed")
                    .with("commit", commit)
                    .with("subject", subject);
                Some(
                    div()
                        .id("commit-said")
                        .test_support()
                        .role(Role::Status)
                        .px_2()
                        .pb_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.view_host.message(&message))
                        .into_any_element(),
                )
            }
            Said::Refused(failure) => {
                let host = self.view_host.clone();
                let untrusted = failure.reason == Reason::Untrusted;
                let words = failure.text.trim().to_owned();
                Some(
                    v_flex()
                        .id("commit-said")
                        .test_support()
                        .role(Role::Alert)
                        .gap_1()
                        .px_2()
                        .pb_2()
                        .text_xs()
                        .child(
                            div()
                                .text_color(theme.danger)
                                .child(self.view_host.message(&failure.message())),
                        )
                        // The words of git or of the hook, all of them.
                        .when(!words.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("commit-git-words")
                                    .test_support()
                                    .max_h(px(160.))
                                    .overflow_y_scroll()
                                    .p_1()
                                    .rounded_sm()
                                    .bg(theme.muted)
                                    .font_family(theme.mono_font_family.clone())
                                    .whitespace_normal()
                                    .child(words),
                            )
                        })
                        .when(untrusted, |this| {
                            this.child(
                                Button::new("commit-trust")
                                    .label(self.text("commit.trust"))
                                    .small()
                                    .tab_stop(false)
                                    .on_click(guarded(
                                        "views/commit.rs on_click",
                                        move |_, window, cx| host.run(TRUST, window, cx),
                                    )),
                            )
                        })
                        .into_any_element(),
                )
            }
        }
    }
}

/// The state of the plugin changes on any thread: the view follows it at an `await`.
fn follow(commit: Arc<Commit>, window: &mut Window, cx: &mut Context<CommitView>) -> Task<()> {
    cx.spawn_in(window, async move |view, cx| {
        let mut seen = commit.signal().seen();
        loop {
            seen = commit.signal().after(seen).await;
            let followed = view.update_in(cx, |view, window, cx| view.followed(window, cx));
            if followed.is_err() {
                return;
            }
        }
    })
}

/// A flag of three states, drawn by the view: the one of gpui-kit has two. Without `toggle` it is locked.
fn checkbox(
    id: (&'static str, usize),
    check: Check,
    toggle: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    label: SharedString,
    toggled: Toggled,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let disabled = toggle.is_none();
    let on = check != Check::Unchecked;
    let icon = match check {
        Check::Checked => Some(IconName::Check),
        Check::Partial => Some(IconName::Minus),
        Check::Unchecked => None,
    };
    div()
        .id(id)
        .test_support()
        .flex_none()
        .size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .border_1()
        .border_color(if on { theme.primary } else { theme.input })
        .when(on, |this| {
            this.bg(theme.primary).text_color(theme.primary_foreground)
        })
        .when(disabled, |this| this.opacity(0.5))
        .role(Role::CheckBox)
        .aria_label(label)
        .aria_toggled(toggled)
        .when_some(toggle, |this, toggle| {
            this.cursor_pointer()
                .on_click(guarded("views/commit.rs on_click", toggle))
        })
        .children(icon.map(|icon| Icon::new(icon).xsmall()))
        .into_any_element()
}

fn kind_color(kind: &Kind, cx: &App) -> gpui_kit::Hsla {
    let colors = ThemeRoles::global(cx).vcs;
    match kind {
        Kind::Added => colors.added,
        Kind::Modified => colors.modified,
        Kind::Deleted => colors.deleted,
        Kind::Renamed { .. } => colors.renamed,
        Kind::Untracked => colors.untracked,
        Kind::Conflicted => colors.conflicted,
    }
}

/// What the color of a file says, in words, for whoever does not see it.
fn kind_key(kind: &Kind) -> &'static str {
    match kind {
        Kind::Added => "commit.kinds.added",
        Kind::Modified => "commit.kinds.modified",
        Kind::Deleted => "commit.kinds.deleted",
        Kind::Renamed { .. } => "commit.kinds.renamed",
        Kind::Untracked => "commit.kinds.untracked",
        Kind::Conflicted => "commit.kinds.conflicted",
    }
}

impl Focusable for CommitView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for CommitView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        let (said, busy, locked, rows) = {
            let mut state = self.commit.lock();
            (
                state.said.clone(),
                state.busy,
                state.is_locked(),
                state.rows(),
            )
        };
        let host = self.view_host.clone();
        let run = move |command: &'static str| {
            let host = host.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| host.run(command, window, cx)
        };
        let chosen = Message::new("commit.chosen")
            .with("chosen", rows.chosen.to_string())
            .with("total", rows.total.to_string());
        let theme = cx.theme().clone();
        v_flex()
            .id("git-commit")
            .size_full()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
            .child(
                div()
                    .id("commit-keys")
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.focus)
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectUp, _, cx| this.step(-1, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectDown, _, cx| this.step(1, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectLeft, _, cx| this.left(cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectRight, _, cx| this.right(cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &Confirm, window, cx| this.confirm(window, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectPageUp, _, cx| this.page(false, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectPageDown, _, cx| this.page(true, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectFirst, _, cx| this.go_to_an_end(false, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectLast, _, cx| this.go_to_an_end(true, cx),
                    ))
                    .on_key_down(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, event: &KeyDownEvent, _, cx| {
                            let keystroke = &event.keystroke;
                            let plain = !keystroke.modifiers.modified();
                            if keystroke.key == "space" && plain {
                                cx.stop_propagation();
                                this.toggle_cursor(cx);
                            }
                        },
                    ))
                    .child(self.render_body(cx)),
            )
            .when(locked, |this| {
                this.child(
                    div()
                        .id("commit-operation")
                        .test_support()
                        .role(Role::Note)
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(theme.warning)
                        .child(self.text("commit.operation")),
                )
            })
            .child(
                div()
                    .id("commit-count")
                    .test_support()
                    .role(Role::Status)
                    .px_2()
                    .py_1()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(match busy {
                        true => self.text("commit.committing"),
                        false => self.view_host.message(&chosen),
                    }),
            )
            .child(
                div().px_2().child(
                    Textarea::new(&self.message)
                        .aria_label(self.text("commit.message"))
                        .h(px(92.)),
                ),
            )
            .child(
                h_flex()
                    .id("commit-buttons")
                    .gap_2()
                    .p_2()
                    .child(
                        Button::new("commit-commit")
                            .label(self.text("commit.commit"))
                            .primary()
                            .small()
                            .disabled(busy)
                            .loading(busy)
                            .on_click(guarded("views/commit.rs on_click", run(COMMIT))),
                    )
                    .child(
                        Button::new("commit-and-push")
                            .label(self.text("commit.commit-and-push"))
                            .small()
                            .disabled(busy)
                            .on_click(guarded("views/commit.rs on_click", run(COMMIT_AND_PUSH))),
                    ),
            )
            .children(self.render_said(said, cx))
    }
}
