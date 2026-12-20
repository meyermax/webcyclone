//! The tool window Commit with the tabs of its content in its title (UI-27, decision 60 of docs/plans/stage-6b.md,
//! docs/decisions/0153), by the mechanism of the window Git (UI-25, docs/decisions/0150): Commit — the changes, Amend,
//! the message — and Shelf, the entries of the stash. Both are always there. The core draws the tabs and asks this view
//! which one it shows; the view keeps both inside and draws the one in front, and tells the plugin which one it is
//! (`State::tab`): Expand All and Collapse All act on it.
//!
//! `git.show-shelf` reaches the view through the state of the plugin (`Commit::ask_to_show`): the command runs on a
//! thread of the plugin, and the window may not have its view yet — the request is there when it is made.

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div,
};
use webcyclone_view_api::{ContentTab, ContentTabs, NativeView, ViewHost};

use super::{CommitView, ShelfView};
use crate::{
    commit::{Commit, WindowTab},
    shelf::ShelfSource,
};

fn label_key(tab: WindowTab) -> &'static str {
    match tab {
        WindowTab::Commit => "commit.tab-commit",
        WindowTab::Shelf => "commit.tab-shelf",
    }
}

/// The view of the window Commit.
pub struct CommitWindow {
    /// Of the element of the whole window: the core asks it whether the focus is in the window.
    focus: FocusHandle,
    commit_tab: Entity<CommitView>,
    shelf: Entity<ShelfView>,
    state: Arc<Commit>,
    shown: WindowTab,
    /// Where the focus was in each tab when another one came in front, by `WindowTab as usize`: the field of the
    /// message, not only the list.
    left_focus: [Option<FocusHandle>; 2],
    host: Rc<dyn ViewHost>,
    _requests: Task<()>,
}

impl CommitWindow {
    pub fn new(
        commit_tab: Entity<CommitView>,
        shelf: Entity<ShelfView>,
        state: Arc<Commit>,
        host: Rc<dyn ViewHost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let requests = {
            let state = state.clone();
            cx.spawn_in(window, async move |this, cx| {
                // A request made before the window had its view is taken first.
                let mut seen = 0;
                loop {
                    let request = state.take_tab_request();
                    if let Some(tab) = request {
                        let shown =
                            this.update_in(cx, |this, window, cx| this.select(tab, window, cx));
                        if shown.is_err() {
                            return;
                        }
                    }
                    seen = state.signal().after(seen).await;
                }
            })
        };
        state.set_tab(WindowTab::Commit);
        Self {
            focus: cx.focus_handle(),
            commit_tab,
            shelf,
            state,
            shown: WindowTab::Commit,
            left_focus: [None, None],
            host,
            _requests: requests,
        }
    }

    /// The tab Commit.
    pub fn commit_tab(&self) -> &Entity<CommitView> {
        &self.commit_tab
    }

    /// The tab Shelf.
    pub fn shelf(&self) -> &Entity<ShelfView> {
        &self.shelf
    }

    /// The tab in front.
    pub fn shown(&self) -> WindowTab {
        self.shown
    }

    /// The tabs as the core draws them in the title.
    pub fn tabs(&self) -> ContentTabs {
        let tabs = WindowTab::ALL.map(|tab| ContentTab {
            id: tab.id().into(),
            label: self.host.text(label_key(tab)),
        });
        ContentTabs {
            tabs: tabs.to_vec(),
            selected: self.shown.id().into(),
        }
    }

    /// Shows a tab; the focus goes into it if it was in the window, where it was in that tab when the tab was left.
    pub fn select(&mut self, tab: WindowTab, window: &mut Window, cx: &mut Context<Self>) {
        let had_focus = self.focus.contains_focused(window, cx);
        if had_focus && tab != self.shown {
            self.left_focus[self.shown as usize] = window.focused(cx);
        }
        self.shown = tab;
        self.state.set_tab(tab);
        if had_focus {
            let target = self.focused_part(cx);
            self.left_focus[tab as usize] = None;
            window.focus(&target, cx);
        }
        cx.notify();
    }

    /// Where the focus goes when the core gives it to the window: into the tab in front, where it was when the tab was
    /// left, else into its list.
    pub fn focused_part(&self, cx: &App) -> FocusHandle {
        if let Some(left) = &self.left_focus[self.shown as usize] {
            return left.clone();
        }
        match self.shown {
            WindowTab::Commit => self.commit_tab.read(cx).focus_handle(cx),
            WindowTab::Shelf => self.shelf.read(cx).focus_handle(cx),
        }
    }

    /// What a user sees of the window, in a line: the tab in front.
    pub fn describe(&self, cx: &App) -> String {
        match self.shown {
            WindowTab::Commit => self.commit_tab.read(cx).describe(cx),
            WindowTab::Shelf => format!("shelf: {}", self.shelf.read(cx).describe()),
        }
    }
}

impl Focusable for CommitWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for CommitWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shown = match self.shown {
            WindowTab::Commit => self.commit_tab.clone().into_any_element(),
            WindowTab::Shelf => self.shelf.clone().into_any_element(),
        };
        div()
            .id("git-commit-window")
            .track_focus(&self.focus)
            .size_full()
            .child(shown)
    }
}

/// The view of the window Commit with the tabs of its content.
pub(crate) fn made(
    state: Arc<Commit>,
    source: Arc<dyn ShelfSource>,
    host: &Rc<dyn ViewHost>,
    window: &mut Window,
    cx: &mut App,
) -> NativeView {
    let commit_tab = cx.new(|cx| CommitView::new(state.clone(), host.clone(), window, cx));
    let shelf = cx.new(|cx| ShelfView::new(state.clone(), source, host.clone(), window, cx));
    let host = host.clone();
    let view = cx.new(|cx| CommitWindow::new(commit_tab, shelf, state, host, window, cx));
    NativeView::new(&view, cx)
        .focus_in(&view, CommitWindow::focused_part)
        .tabs(
            &view,
            |view, _| view.tabs(),
            |view, id, window, cx| {
                if let Some(tab) = WindowTab::of(id) {
                    view.select(tab, window, cx);
                }
            },
        )
}
