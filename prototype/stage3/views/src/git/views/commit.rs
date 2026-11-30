//! The Commit window (GIT-2): a native view in a tool window at the left.
//!
//! The changed files as a tree with check marks of three states, names in the color of their status, the
//! message, Commit and Commit and Push. Keys: the arrows move and expand (the core binds them for a tool
//! window), Space checks the selected row, Tab goes to the message, Cmd+Enter commits (a command of the
//! registry with the condition `tool-window == git.commit`), Enter and Cmd+D show the diff.

use std::{ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels, Render,
    ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _,
    UniformListScrollHandle, Window,
    base::actions::{Confirm, SelectDown, SelectLeft, SelectRight, SelectUp},
    component::{
        ActiveTheme as _, Icon, IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{Textarea, TextareaState},
        scroll::ScrollableElement as _,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use rust_i18n::t;

use crate::{
    git::{
        DIFF, GitState, MadeCommit,
        changes::{Change, ChangeTree, Check, Kind, Status},
    },
    view_api::ViewHost,
};

const ROW_HEIGHT: Pixels = px(24.);
const INDENT: Pixels = px(14.);

pub struct CommitView {
    /// The focus of the list of files; the message has its own.
    focus: FocusHandle,
    tree: ChangeTree,
    selected: usize,
    scroll: UniformListScrollHandle,
    message: Entity<TextareaState>,
    state: Arc<GitState>,
    host: Rc<dyn ViewHost>,
    /// What the last commit said: done, or why not.
    note: Option<(SharedString, bool)>,
}

impl CommitView {
    pub fn new(
        changes: &[Change],
        state: Arc<GitState>,
        host: Rc<dyn ViewHost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let message = cx
            .new(|cx| TextareaState::new(window, cx).placeholder(t!("commit.message_placeholder")));
        Self {
            focus: cx.focus_handle(),
            tree: ChangeTree::new(changes),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            message,
            state,
            host,
            note: None,
        }
    }

    pub fn tree(&self) -> &ChangeTree {
        &self.tree
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn scroll(&self) -> &UniformListScrollHandle {
        &self.scroll
    }

    /// The check mark of the root: every file.
    pub fn toggle_all(&mut self, cx: &mut Context<Self>) {
        self.tree.toggle(0);
        cx.notify();
    }

    pub fn note(&self) -> Option<&SharedString> {
        self.note.as_ref().map(|(note, _)| note)
    }

    pub fn message_focus(&self, cx: &App) -> FocusHandle {
        self.message.read(cx).focus_handle(cx)
    }

    fn select(&mut self, row: usize, cx: &mut Context<Self>) {
        let count = self.tree.row_count();
        if count == 0 {
            return;
        }
        self.selected = row.min(count - 1);
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn toggle_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some((index, _)) = self.tree.node_at(row) {
            self.tree.toggle(index);
            cx.notify();
        }
    }

    fn expand_selected(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if let Some((index, node)) = self.tree.node_at(self.selected) {
            if node.is_file() || node.expanded == expanded {
                // Left on a file or a collapsed directory goes to the parent row, as in the core's tree.
                if !expanded && self.selected > 0 {
                    let depth = node.depth;
                    let parent = (0..self.selected)
                        .rev()
                        .find(|&row| self.tree.node_at(row).is_some_and(|(_, n)| n.depth < depth));
                    if let Some(parent) = parent {
                        self.select(parent, cx);
                    }
                }
                return;
            }
            self.tree.set_expanded(index, expanded);
            if let Some(row) = self.tree.row_of(index) {
                self.selected = row;
            }
            cx.notify();
        }
    }

    /// Commit and Commit and Push: Cmd+Enter, Cmd+Alt+K and the buttons. The probe has no git: the commit is
    /// written down in the state of the plugin, which a background task would hand to `git commit`.
    pub fn commit(&mut self, push: bool, window: &mut Window, cx: &mut Context<Self>) {
        let message = self.message.read(cx).value().trim().to_owned();
        let files = self.tree.checked_paths();
        if files.is_empty() {
            self.note = Some((t!("commit.nothing_checked").into(), true));
        } else if message.is_empty() {
            self.note = Some((t!("commit.no_message").into(), true));
            let focus = self.message_focus(cx);
            window.focus(&focus, cx);
        } else {
            let count = files.len();
            self.state.record(MadeCommit {
                message,
                files,
                push,
            });
            self.tree.remove_checked();
            self.selected = 0;
            self.message
                .update(cx, |message, cx| message.set_value("", window, cx));
            let note = match push {
                false => t!("commit.done", count = count),
                true => t!("commit.done_and_push", count = count),
            };
            self.note = Some((note.into(), false));
        }
        cx.notify();
    }

    /// Enter and Cmd+D on a file: its diff in an editor tab.
    pub fn show_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, node)) = self.tree.node_at(self.selected) else {
            return;
        };
        if node.is_file() {
            let key = format!("working:{}", self.tree.path(index));
            self.host.open_tab(DIFF, &key, window, cx);
        }
    }

    /// Space and Tab are the keys of this view alone: a listener of the list, not a binding of the process,
    /// so the message field keeps its Space and Tab.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return;
        }
        match keystroke.key.as_str() {
            "space" => {
                self.toggle_row(self.selected, cx);
                cx.stop_propagation();
            }
            "tab" => {
                let focus = self.message_focus(cx);
                window.focus(&focus, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn render_row(&self, row: usize, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let (index, node) = self.tree.node_at(row)?;
        let theme = cx.theme();
        let selected = row == self.selected;
        let check = node.check();
        let (label, color): (SharedString, _) = match &node.kind {
            Kind::Root => (
                t!("commit.changes", count = node.file_count()).into(),
                theme.foreground,
            ),
            Kind::Directory => (node.name.clone().into(), theme.foreground),
            Kind::File { status, .. } => {
                let color = match status {
                    Status::Modified | Status::Renamed => theme.info,
                    Status::Added => theme.success,
                    Status::Deleted => theme.muted_foreground,
                    Status::Untracked => theme.danger,
                };
                (node.name.clone().into(), color)
            }
        };
        let detail = (!node.is_file() && node.depth > 0).then(|| {
            div()
                .ml_2()
                .text_color(theme.muted_foreground)
                .child(t!("commit.files", count = node.file_count()).to_string())
        });
        let chevron = (!node.is_file()).then(|| {
            let icon = match node.expanded {
                true => IconName::ChevronDown,
                false => IconName::ChevronRight,
            };
            let expanded = node.expanded;
            div()
                .id("chevron")
                .child(Icon::new(icon).xsmall())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.tree.set_expanded(index, !expanded);
                    cx.notify();
                }))
        });
        let checkbox = Checkbox::new(("check", index))
            .checked(check == Check::All)
            .indeterminate(check == Check::Some)
            .tab_stop(false)
            .accessibility_label(label.clone())
            .on_click(cx.listener(move |this, _: &bool, _, cx| {
                this.tree.toggle(index);
                this.select(row, cx);
            }));
        Some(
            h_flex()
                .id(row)
                .h(ROW_HEIGHT)
                .w_full()
                .pl(px(6.) + INDENT * node.depth as f32)
                .gap_1()
                .text_sm()
                .when(selected, |row| row.bg(theme.list_active))
                .child(div().w(px(16.)).flex_none().children(chevron))
                .child(checkbox)
                .child(div().min_w_0().truncate().text_color(color).child(label))
                .children(detail)
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.select(row, cx);
                    if event.click_count() == 2 {
                        this.show_diff(window, cx);
                    }
                }))
                .into_any_element(),
        )
    }
}

impl Focusable for CommitView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for CommitView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = cx.processor(|this, rows: Range<usize>, _, cx| {
            rows.filter_map(|row| this.render_row(row, cx))
                .collect::<Vec<_>>()
        });
        let theme = cx.theme().clone();
        let note = self.note.clone().map(|(note, is_error)| {
            div()
                .id("commit-note")
                .text_sm()
                .text_color(if is_error {
                    theme.danger
                } else {
                    theme.muted_foreground
                })
                .child(note)
        });
        v_flex()
            .id("git-commit")
            .size_full()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .child(
                div()
                    .id("commit-files")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                        this.select(this.selected.saturating_sub(1), cx);
                    }))
                    .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                        this.select(this.selected + 1, cx);
                    }))
                    .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                        this.expand_selected(false, cx);
                    }))
                    .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                        this.expand_selected(true, cx);
                    }))
                    .on_action(
                        cx.listener(|this, _: &Confirm, window, cx| this.show_diff(window, cx)),
                    )
                    .child(
                        uniform_list("commit-rows", self.tree.row_count(), rows)
                            .track_scroll(&self.scroll)
                            .size_full(),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
            .child(
                v_flex()
                    .flex_none()
                    .p_2()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(Textarea::new(&self.message).h(px(96.)))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("commit")
                                    .primary()
                                    .small()
                                    .label(t!("commit.commit"))
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.commit(false, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("commit-and-push")
                                    .small()
                                    .label(t!("commit.commit_and_push"))
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.commit(true, window, cx);
                                    })),
                            ),
                    )
                    .children(note),
            )
    }
}
