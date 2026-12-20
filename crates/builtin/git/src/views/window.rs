//! The tool window Git with the tabs of its content in its title (UI-25, decision 47 of docs/plans/stage-6b.md,
//! docs/decisions/0150): the log and the console of the commands of `git`. Both are always there: no tab closes and
//! none is added. The core draws the tabs and asks this view which one it shows ([`NativeView::tabs`]); the view
//! keeps both inside and draws the one in front, so the log goes on reading and the console on hearing its lines
//! while the other tab is shown.
//!
//! `git.show-console` reaches the view through the console ([`Console::ask_to_show`]): the command runs on a thread of
//! the plugin, and the window may not have its view yet — the request is there when it is made.

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div,
};
use webcyclone_view_api::{ContentTab, ContentTabs, NativeView, ViewHost};

use super::{ConsoleView, LogView};
use crate::{
    console::{CLEAR, CONSOLE_TAB, COPY, Console, LOG_TAB, SCROLL_TO_END, SOFT_WRAP},
    log::commands::{
        COLLAPSE_ALL, COPY_PATH, COPY_REVISION, EXPAND_ALL, FOCUS_SEARCH, JUMP_TO_SOURCE, SHOW_DIFF,
    },
};

/// The tabs of the window, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Log,
    Console,
}

impl Tab {
    pub const ALL: [Self; 2] = [Self::Log, Self::Console];

    /// What the core keeps between runs and the conditions see as `tool-window-tab`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Log => LOG_TAB,
            Self::Console => CONSOLE_TAB,
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Log => "console.tab-log",
            Self::Console => "console.tab-console",
        }
    }
}

/// The view of the window Git.
pub struct GitWindow {
    /// Of the element of the whole window: the core asks it whether the focus is in the window.
    focus: FocusHandle,
    log: Entity<LogView>,
    console: Entity<ConsoleView>,
    shown: Tab,
    /// Where the focus was in each tab when another one came in front, by `Tab as usize`: the tree of the branches or the
    /// files of a commit in the log, not only its list.
    left_focus: [Option<FocusHandle>; 2],
    host: Rc<dyn ViewHost>,
    /// The requests of `git.show-console`.
    _requests: Task<()>,
}

impl GitWindow {
    pub fn new(
        log: Entity<LogView>,
        console: Entity<ConsoleView>,
        lines: Arc<Console>,
        host: Rc<dyn ViewHost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let requests = cx.spawn_in(window, async move |this, cx| {
            // From the start: a request made before the window had its view shows the console when it is made.
            let mut seen = 0;
            loop {
                let generation = lines.after(seen).await;
                let news = lines.news(seen);
                seen = generation.max(news.generation);
                if !news.show {
                    continue;
                }
                let shown = this.update_in(cx, |this, window, cx| {
                    this.select(Tab::Console, window, cx);
                });
                if shown.is_err() {
                    return;
                }
            }
        });
        Self {
            focus: cx.focus_handle(),
            log,
            console,
            shown: Tab::Log,
            left_focus: [None, None],
            host,
            _requests: requests,
        }
    }

    /// The log: the tab that the window shows first.
    pub fn log(&self) -> &Entity<LogView> {
        &self.log
    }

    /// The console of the commands of `git`.
    pub fn console(&self) -> &Entity<ConsoleView> {
        &self.console
    }

    /// The tab in front.
    pub fn shown(&self) -> Tab {
        self.shown
    }

    /// The tabs as the core draws them in the title.
    pub fn tabs(&self) -> ContentTabs {
        let tabs = Tab::ALL.map(|tab| ContentTab {
            id: tab.id().into(),
            label: self.host.text(tab.label_key()),
        });
        ContentTabs {
            tabs: tabs.to_vec(),
            selected: self.shown.id().into(),
        }
    }

    /// Shows a tab; the focus goes into it if it was in the window, where it was in that tab when the tab was left.
    pub fn select(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let had_focus = self.focus.contains_focused(window, cx);
        if had_focus && tab != self.shown {
            self.left_focus[self.shown as usize] = window.focused(cx);
        }
        self.shown = tab;
        if had_focus {
            let target = self.focused_part(cx);
            // Used once: later the focus comes as the person moves it in the tab.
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
            Tab::Log => self.log.read(cx).focus_handle(cx),
            Tab::Console => self.console.read(cx).focus_handle(cx),
        }
    }
}

impl Focusable for GitWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for GitWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shown = match self.shown {
            Tab::Log => self.log.clone().into_any_element(),
            Tab::Console => self.console.clone().into_any_element(),
        };
        div()
            .id("git-window")
            .track_focus(&self.focus)
            .size_full()
            .child(shown)
    }
}

/// The view of the window Git, with the tabs of its content and the commands of its console.
pub(crate) fn made(
    log: Entity<LogView>,
    lines: Arc<Console>,
    host: &Rc<dyn ViewHost>,
    window: &mut Window,
    cx: &mut App,
) -> NativeView {
    let console = cx.new(|cx| ConsoleView::new(lines.clone(), host.clone(), window, cx));
    let host = host.clone();
    let view = cx.new(|cx| GitWindow::new(log.clone(), console.clone(), lines, host, window, cx));
    NativeView::new(&view, cx)
        .focus_in(&view, GitWindow::focused_part)
        .tabs(
            &view,
            |view, _| view.tabs(),
            |view, id, window, cx| {
                if let Some(tab) = Tab::of(id) {
                    view.select(tab, window, cx);
                }
            },
        )
        .command(SOFT_WRAP, &console, |console, _, _, cx| {
            console.toggle_wrap(cx);
            Ok(())
        })
        .command(SCROLL_TO_END, &console, |console, _, _, cx| {
            console.scroll_to_end(cx);
            Ok(())
        })
        .command(CLEAR, &console, |console, _, _, cx| {
            console.clear(cx);
            Ok(())
        })
        .command(COPY, &console, |console, _, _, cx| {
            console.copy(cx);
            Ok(())
        })
        // The bar of the log and the panel of its commit (UI-26, docs/decisions/0151).
        .command(FOCUS_SEARCH, &log, |log, _, window, cx| {
            log.focus_search(window, cx);
            Ok(())
        })
        .command(SHOW_DIFF, &log, |log, _, _, _| {
            log.show_diff();
            Ok(())
        })
        .command(EXPAND_ALL, &log, |log, _, _, cx| {
            log.expand_all(cx);
            Ok(())
        })
        .command(COLLAPSE_ALL, &log, |log, _, _, cx| {
            log.collapse_all(cx);
            Ok(())
        })
        .command(JUMP_TO_SOURCE, &log, |log, _, _, _| {
            log.jump_to_source();
            Ok(())
        })
        .command(COPY_PATH, &log, |log, _, _, cx| {
            log.copy_path(cx);
            Ok(())
        })
        .command(COPY_REVISION, &log, |log, _, _, cx| {
            log.copy_revision(cx);
            Ok(())
        })
}
