//! The tab Console of the window Git (UI-25, docs/decisions/0150, 0157, 0167): the lines of the commands of `git` the
//! plugin ran, with the secrets closed — a command line with its time and folder muted, what the run wrote, an error of
//! `git` and how a run ended in the color of errors. At the left the strip of its buttons: soft wrap, the end, clear, each
//! a command of the registry (UI-4).
//!
//! The list follows its end until the person scrolls up. Without soft wrap a line is one line, and the lines scroll
//! sideways together; with it a long line wraps. The text is selected with the mouse over the lines, and Copy from Git
//! Console puts it on the clipboard. Only the lines in sight are built.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::Arc,
};

use rune::{El, GrowthSpec, ScrollSpec, Span, TextStyle, Tx, TxHandler, Waker, col, el, row, text};
use webcyclone_plugin_api::{errors::ApiError, themes::ColorRole};
use webcyclone_view_api::{Glyph, Look, UI_TEXT_SIZE, not_open};

use super::{
    alarm::Alarm,
    parts::{Given, Picture, Tool},
};
use crate::console::{CLEAR, COPY, Console, Line, LineKind, SCROLL_TO_END, SOFT_WRAP};

#[cfg(test)]
mod tests;

/// The key of the tab: it takes the focus.
pub const CONSOLE: &str = "git-console";
/// The key of the list of the lines of the console.
pub const LINES: &str = "git-console-lines";
/// The key of what an empty console says.
pub const NO_LINES: &str = "git-console-empty";

/// The key of a line of the console by its number, which stays while the oldest lines go.
pub fn line_key(number: u64) -> String {
    format!("git-console-line-{number}")
}

/// The key of a button of the strip, by its command.
pub fn console_button_key(command: &str) -> String {
    format!("git-console:{command}")
}

const LINE: f32 = 18.;
const STRIP: f32 = 32.;
const PADDING: f32 = 8.;
/// How wide a sign of the monospace font is at most, of its size.
const SIGN: f32 = 0.65;
/// What scrolls with the lines.
const PLACE: &str = "git-console-place";

/// What a command asks that only a transaction of the window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wish {
    Copy,
    End,
}

/// What the handlers of the tab hold.
pub(super) struct ConsoleTab {
    console: Arc<Console>,
    alarm: Arc<Alarm>,
    given: RefCell<Given>,
    lines: RefCell<VecDeque<Arc<Line>>>,
    /// The most signs of a line: how wide the lines are without soft wrap.
    widest: Cell<usize>,
    wrap: Cell<bool>,
    /// The news of the console the tab took last, and the ones after which the alarm is asked to ring.
    seen: Cell<u64>,
    asked: Cell<Option<u64>>,
    version: Cell<u64>,
    wishes: RefCell<Vec<Wish>>,
}

impl ConsoleTab {
    pub(super) fn new(console: Arc<Console>) -> Rc<Self> {
        let tab = Self {
            console,
            alarm: Alarm::new(),
            given: RefCell::default(),
            lines: RefCell::default(),
            widest: Cell::new(0),
            wrap: Cell::new(false),
            seen: Cell::new(0),
            asked: Cell::new(None),
            version: Cell::new(0),
            wishes: RefCell::default(),
        };
        tab.take_lines();
        Rc::new(tab)
    }

    pub(super) fn connect(&self, window: Waker) {
        self.alarm.connect(window);
    }

    pub(super) fn give(&self, change: impl FnOnce(&mut Given)) {
        change(&mut self.given.borrow_mut());
    }

    /// Takes the lines that came; whether the tab changed, and whether `git.show-console` asked for it.
    pub(super) fn poll(&self) -> (bool, bool) {
        if !self.alarm.take() {
            return (false, false);
        }
        let (mut changed, mut show) = (false, false);
        loop {
            let news = self.console.news(self.seen.get());
            if news.generation > self.seen.get() {
                self.seen.set(news.generation);
                changed |= news.lines;
                show |= news.show;
            }
            let seen = self.seen.get();
            if self.asked.replace(Some(seen)) == Some(seen) {
                break;
            }
            let after = std::pin::pin!(self.console.after(seen));
            if self.alarm.look(after).is_none() {
                break;
            }
        }
        if changed {
            self.take_lines();
        }
        (changed, show)
    }

    fn take_lines(&self) {
        let mut lines = self.lines.borrow_mut();
        let last = lines.back().map(|line| line.number);
        let (oldest, newer) = self.console.since(last);
        while lines.front().is_some_and(|line| line.number < oldest) {
            lines.pop_front();
        }
        if lines.is_empty() {
            self.widest.set(0);
        }
        for line in newer {
            let signs = line.text.chars().count();
            self.widest.set(self.widest.get().max(signs));
            lines.push_back(line);
        }
        self.version.set(self.version.get() + 1);
    }

    /// Does a command of the tab on the main thread.
    pub(super) fn run(&self, command: &str) -> Result<(), ApiError> {
        match command {
            CLEAR => {
                self.console.clear();
                self.take_lines();
            }
            SOFT_WRAP => {
                self.wrap.set(!self.wrap.get());
                self.version.set(self.version.get() + 1);
            }
            SCROLL_TO_END => self.wish(Wish::End),
            COPY => self.wish(Wish::Copy),
            _ => return Err(not_open(command)),
        }
        Ok(())
    }

    fn wish(&self, wish: Wish) {
        self.wishes.borrow_mut().push(wish);
        self.alarm.ring();
    }

    pub(super) fn settle(&self, tx: &mut Tx) {
        for wish in self.wishes.take() {
            match wish {
                Wish::End => tx.scroll_to_bottom_instant(PLACE),
                Wish::Copy => {
                    let selected = tx.text_selection().map(|selected| selected.text.clone());
                    if let Some(text) = selected.filter(|text| !text.is_empty()) {
                        tx.copy(text);
                    }
                }
            }
        }
    }

    pub(super) fn view(self: &Rc<Self>, look: &Look) -> El {
        let given = self.given.borrow().clone();
        row()
            .key(CONSOLE)
            .focusable(true)
            .no_focus_ring()
            .w_full()
            .h_full()
            .min_h(0.)
            .fill(look.editor_card())
            .child(self.strip(&given, look))
            .child(self.lines(&given, look))
    }

    fn strip(self: &Rc<Self>, given: &Given, look: &Look) -> El {
        let buttons = [
            (
                SOFT_WRAP,
                "commands.console-soft-wrap",
                Picture::Glyph(Glyph::SoftWrap),
                Some(self.wrap.get()),
            ),
            (
                SCROLL_TO_END,
                "commands.console-scroll-to-end",
                Picture::Glyph(Glyph::ScrollToEnd),
                None,
            ),
            (
                CLEAR,
                "commands.console-clear",
                Picture::Glyph(Glyph::Delete),
                None,
            ),
        ];
        let buttons = buttons.map(|(command, title, picture, on)| {
            let tab = self.clone();
            let press = TxHandler::any(move |tx: &mut Tx| {
                if !tx.focus_within(CONSOLE) {
                    tx.focus(CONSOLE, false);
                }
                tab.given.borrow().run(command);
            });
            let title = given.text(title);
            let tool = Tool {
                key: &console_button_key(command),
                command,
                title: &title,
                picture,
                enabled: true,
                on,
            };
            let button = tool.draw(given, look, press);
            button.shrink_by(0.).preserve_focus_on_press(true)
        });
        col()
            .key("git-console-strip")
            .role("toolbar")
            .label(given.text("console.label"))
            .w(STRIP)
            .shrink_by(0.)
            .h_full()
            .min_h(0.)
            .py(4.)
            .gap(4.)
            .items_center()
            .border_sides([0., 1., 0., 0.], look.border())
            .scroll(ScrollSpec::default())
            .children(buttons)
    }

    fn lines(self: &Rc<Self>, given: &Given, look: &Look) -> El {
        let place = col().grow(1.).min_w(0.).h_full().min_h(0.);
        let count = self.lines.borrow().len();
        if count == 0 {
            let words = given.text("console.empty");
            let words = text(words).key(NO_LINES).role("status");
            return place.child(words.color(look.muted()).wrap().padding(16.));
        }
        let (keys, rows) = (self.clone(), self.clone());
        let (row_given, row_look) = (given.clone(), look.clone());
        let wrap = self.wrap.get();
        let shown = col()
            .key(LINES)
            .role("log")
            .label(given.text("console.tab-console"))
            .w_full()
            .selection_group(true)
            .growth(GrowthSpec::default())
            .virtual_rows_erased(
                count,
                LINE,
                move |_, index| {
                    let number = keys.lines.borrow().get(index).map(|line| line.number);
                    Cow::Owned(line_key(number.unwrap_or_default()))
                },
                move |_, index| rows.line(index, wrap, &row_given, &row_look),
            )
            .virtual_rows_version((self.version.get(), look.id.clone(), look.dark));
        let list = col()
            .key(PLACE)
            .min_w_frac(1.)
            .h_full()
            .min_h(0.)
            .py(4.)
            .scroll(ScrollSpec::stick_bottom())
            .child(shown);
        match wrap {
            true => place.child(list.w_full()),
            false => {
                let signs = self.widest.get() as f32;
                let width = signs * UI_TEXT_SIZE * SIGN + 2. * PADDING;
                place.child(
                    row()
                        .key("git-console-sideways")
                        .w_full()
                        .h_full()
                        .min_h(0.)
                        .scroll_x()
                        .child(list.w(width).shrink_by(0.)),
                )
            }
        }
    }

    fn line(&self, index: usize, wrap: bool, given: &Given, look: &Look) -> El {
        let lines = self.lines.borrow();
        let Some(line) = lines.get(index) else {
            return el().h(LINE);
        };
        // How a run ended, in the words of the interface.
        let words = match &line.ending {
            Some(message) => given.message(message),
            None => line.text.clone(),
        };
        let color = match line.kind {
            LineKind::Error => look.color(ColorRole::Error),
            LineKind::Command | LineKind::Output => look.text(),
        };
        let mut shown = text(words.clone())
            .key(format!("{}-text", line_key(line.number)))
            .font(TextStyle::new(UI_TEXT_SIZE, 400.).mono())
            .color(color)
            .selectable(true);
        if line.muted > 0 && line.muted <= words.len() && line.ending.is_none() {
            shown = shown.spans(vec![Span::new(0, line.muted).color(look.muted())]);
        }
        shown = match wrap {
            true => shown.w_full().wrap(),
            false => shown.nowrap(),
        };
        let mut place = row()
            .role("listitem")
            .label(words)
            .w_full()
            .min_h(LINE)
            .px(PADDING)
            .child(shown);
        if let Some(whole) = &line.whole {
            place = place.help(whole.clone()).description(whole.clone());
        }
        place
    }
}
