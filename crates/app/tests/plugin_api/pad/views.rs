//! The module `views` of the plugin `pad`: the only one with GPUI (docs/decisions/0052). It sees
//! `webcyclone-view-api`, gpui-kit and the state of its own plugin; nothing of the crates of the core.

use std::{
    rc::Rc,
    sync::{Arc, atomic::Ordering},
};

use gpui_kit::{
    App, AppContext as _, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    Keystroke, ParentElement as _, Render, SharedString, Styled as _, Window,
    component::{ActiveTheme as _, button::Button, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use webcyclone_plugin_api::{Host, texts::Message};
use webcyclone_view_api::{NativeView, NativeViews, ThemeRoles, ViewHost};

use super::{BOARD, CLEAR, NEXT_LINE, PAGE, Pad};

/// The factories of the two views. Each one captures what its view needs: the state of the plugin and the
/// services of the core (`host`). The core calls a factory in the main thread when the window or the tab
/// is shown the first time; `view_host` is what the view asks of the core there.
pub fn views(pad: Arc<Pad>, host: Host) -> NativeViews {
    let mut views = NativeViews::new();
    let of_board = pad.clone();
    views.add(BOARD, move |_, view_host, _, cx| {
        of_board.made.fetch_add(1, Ordering::SeqCst);
        let (pad, host, view_host) = (of_board.clone(), host.clone(), view_host.clone());
        let board = cx.new(|cx| Board::new(pad, host, view_host, cx));
        NativeView::new(&board, cx)
            .command(CLEAR, &board, |board, _, _, cx| {
                board.clear(cx);
                Ok(())
            })
            .keys(&board, Board::key)
    });
    views.add(PAGE, move |key, view_host, _, cx| {
        pad.made.fetch_add(1, Ordering::SeqCst);
        let page = cx.new(|cx| Page::new(key, view_host.clone(), cx));
        NativeView::new(&page, cx)
            .title_with(&page, |page, _| page.title.clone())
            .command(NEXT_LINE, &page, |page, _, _, cx| {
                page.next_line(cx);
                Ok(())
            })
    });
    views
}

/// A window that takes the keys, as a terminal does: what is typed, and the other keys it got.
pub struct Board {
    focus: FocusHandle,
    pub pad: Arc<Pad>,
    host: Host,
    view_host: Rc<dyn ViewHost>,
    /// The text since the last Enter.
    pub typed: String,
    /// The keystrokes that are not text, as GPUI writes them: `ctrl-m`, `escape`.
    pub keys: Vec<String>,
}

impl Board {
    fn new(pad: Arc<Pad>, host: Host, view_host: Rc<dyn ViewHost>, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            pad,
            host,
            view_host,
            typed: String::new(),
            keys: Vec::new(),
        }
    }

    /// Every keystroke the core gives it: text in any layout, Enter, and the rest.
    fn key(&mut self, keystroke: &Keystroke, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let modifiers = keystroke.modifiers;
        let text = keystroke.key_char.as_deref();
        match text {
            _ if keystroke.key == "enter" && !modifiers.modified() => self.enter(),
            Some(text) if !modifiers.control && !modifiers.alt => self.typed.push_str(text),
            _ => self.keys.push(keystroke.unparse(cx.platform_info().os)),
        }
        cx.notify();
        true
    }

    /// Opens the page of what was typed with a service of the core: it returns at once (AR-4).
    fn enter(&mut self) {
        let name = std::mem::take(&mut self.typed);
        if !name.is_empty() {
            // A page that cannot open says why in the statistics of the plugin; the board goes on.
            let _ = self.host.native_views.open(PAGE.into(), name, true);
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.typed.clear();
        self.keys.clear();
        cx.notify();
    }
}

impl Focusable for Board {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = match self.typed.is_empty() {
            true => self.view_host.text("board.hint"),
            false => self.typed.clone().into(),
        };
        // A button runs a command of the registry, so that Find Action has it too (UI-4).
        let clear = Button::new("clear")
            .label(self.view_host.text("board.clear"))
            .on_click(cx.listener(|board, _, window, cx| {
                board.view_host.run(CLEAR, window, cx);
            }));
        v_flex()
            .id("board")
            .track_focus(&self.focus)
            .size_full()
            .p_2()
            .gap_1()
            .bg(cx.theme().background)
            .child(div().child(text))
            .child(div().child(self.keys.join(" ")))
            .child(clear)
    }
}

/// A tab of a page, as a difference is a tab of a file: its key is its name.
pub struct Page {
    focus: FocusHandle,
    pub title: SharedString,
    view_host: Rc<dyn ViewHost>,
    /// Made in the background; none until then.
    pub lines: Option<Vec<SharedString>>,
    pub line: usize,
}

impl Page {
    fn new(key: &str, view_host: Rc<dyn ViewHost>, cx: &mut Context<Self>) -> Self {
        let title = view_host.message(&Message::new("page.title").with("name", key));
        // What takes time is done in the background; the view shows it when it is there (AR-4).
        let name = key.to_owned();
        let making = cx.background_spawn(async move {
            let lines = (1..=40).map(|number| format!("{name} {number}"));
            lines.map(SharedString::from).collect::<Vec<_>>()
        });
        cx.spawn(async move |page, cx| {
            let lines = making.await;
            let _ = page.update(cx, |page, cx| {
                page.lines = Some(lines);
                cx.notify();
            });
        })
        .detach();
        Self {
            focus: cx.focus_handle(),
            title,
            view_host,
            lines: None,
            line: 0,
        }
    }

    fn next_line(&mut self, cx: &mut Context<Self>) {
        if let Some(lines) = &self.lines {
            self.line = (self.line + 1) % lines.len();
            cx.notify();
        }
    }
}

impl Focusable for Page {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The roles of the theme that gpui-kit has no place for: the states of files, the graph, the terminal.
        let current = ThemeRoles::global(cx).vcs.added;
        let lines = match &self.lines {
            None => vec![div().child(self.view_host.text("page.loading"))],
            Some(lines) => lines
                .iter()
                .enumerate()
                .map(|(number, line)| {
                    let shown = div().px_2().child(line.clone());
                    shown.when(number == self.line, |shown| shown.text_color(current))
                })
                .collect(),
        };
        v_flex()
            .id("page")
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.theme().background)
            .children(lines)
    }
}
