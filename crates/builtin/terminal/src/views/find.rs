//! The bar of the search in the output (U4, UI-144, docs/decisions/0190): it lies over the top of the screen at the
//! right, so that the program keeps its size. There is one for the window; the tab in front is the one that is looked
//! through ([`crate::search`]).

use std::{cell::RefCell, rc::Rc};

use rune::{
    El, Key, KeyEvent, KeyHandler, TextEdit, TextStyle, Tx, TxHandler, row, text, text_input,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE, controls::RADIUS};

use super::{SCREEN, Terminal, guarded, keys, texts};
use crate::{
    FIND_CONTEXT, FIND_MATCH_CASE, FIND_NEXT, FIND_PREVIOUS,
    search::{Count, Query},
};

/// The keys of the elements of the bar.
pub const FIND_BAR: &str = "terminal-find";
pub const FIND_FIELD: &str = "terminal-find-field";
pub const FIND_COUNT: &str = "terminal-find-count";
pub const FIND_CLOSE: &str = "terminal-find-close";

/// The key of the button of a command of the bar.
pub fn find_button_key(command: &str) -> String {
    format!("terminal-find:{command}")
}

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);
const HEIGHT: f32 = 24.;
const FIELD: f32 = 200.;
/// From the right edge of the screen: the bar of the scrollback stays free.
const RIGHT: f32 = 16.;

/// The search of the window.
#[derive(Default)]
pub(super) struct Find {
    pub(super) is_open: bool,
    /// What was looked for last: a bar that opens again has it.
    query: Query,
    /// The text is another one than the tab was asked for.
    is_new: bool,
    /// The tab whose output is looked through.
    tab: Option<usize>,
    /// The field gets the focus when it is there.
    takes_focus: bool,
}

impl Terminal {
    /// Opens the bar, or goes back to it. What is selected on one line is looked for.
    pub(super) fn open_find(&mut self, field: &mut TextEdit) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let selected = tab.session.selected();
        let selected = selected.filter(|text| !text.trim().is_empty() && !text.contains('\n'));
        if let Some(selected) = selected {
            *field = TextEdit::new(selected);
        }
        field.set_selection(0, field.text.len());
        self.find.is_open = true;
        self.find.takes_focus = true;
        self.look_for(field.text.clone(), self.find.query.match_case);
    }

    fn look_for(&mut self, text: String, match_case: bool) {
        self.find.query = Query { text, match_case };
        self.find.is_new = true;
        self.changed = true;
    }

    /// The text of the field changed.
    pub(super) fn find_typed(&mut self, text: String) {
        if text != self.find.query.text {
            self.look_for(text, self.find.query.match_case);
        }
    }

    pub(super) fn toggle_match_case(&mut self) {
        let Query { text, match_case } = self.find.query.clone();
        self.look_for(text, !match_case);
    }

    /// The next match or the previous one; a bar that is closed opens first.
    pub(super) fn find_next(&mut self, is_forward: bool, field: &mut TextEdit) {
        if !self.find.is_open {
            return self.open_find(field);
        }
        self.step_to_a_match(is_forward);
    }

    fn step_to_a_match(&mut self, is_forward: bool) {
        // What was typed in this frame is looked for first.
        self.follow_the_tab();
        if let Some(tab) = self.active_tab() {
            tab.session.find_next(is_forward);
        }
    }

    /// The bar goes, the screen has the keys again. The match in front stays selected.
    fn close_find(&mut self, tx: &mut Tx) {
        self.find.is_open = false;
        self.find.takes_focus = false;
        self.changed = true;
        tx.focus(self.key_in(SCREEN, self.active_slot()), false);
    }

    /// The tab in front is looked through while the bar is open, the others are not. A tab that only came to the front
    /// stays where it is scrolled.
    pub(super) fn follow_the_tab(&mut self) {
        let wanted = match self.find.is_open {
            true => self.active_tab().map(|tab| tab.id),
            false => None,
        };
        let is_new = std::mem::take(&mut self.find.is_new);
        if wanted == self.find.tab && !is_new {
            return;
        }
        for tab in &self.tabs {
            if wanted == Some(tab.id) {
                tab.session.find(Some(self.find.query.clone()), is_new);
            } else if self.find.tab == Some(tab.id) {
                tab.session.find(None, false);
            }
        }
        self.find.tab = wanted;
    }

    /// A tab has another session, which was not asked yet.
    pub(super) fn find_again(&mut self) {
        self.find.tab = None;
    }

    pub(super) fn field_takes_focus(&mut self) -> bool {
        std::mem::take(&mut self.find.takes_focus)
    }

    /// The keys that the field does not take for the text: Enter and the arrows go over the matches, Escape closes.
    fn find_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let is_plain = keys::is_plain(event);
        match event.key {
            Key::Enter if keys::is_plain_or_shift(event) => {
                self.step_to_a_match(!event.mods.shift);
            }
            Key::Down if is_plain => self.step_to_a_match(true),
            Key::Up if is_plain => self.step_to_a_match(false),
            Key::Escape if is_plain => self.close_find(tx),
            // The keymap has the same keys: the field would type the character that macOS makes of them.
            _ if keys::is_match_case(event, tx.key_base()) => self.toggle_match_case(),
            _ => return false,
        }
        true
    }

    /// The bar, while it is open.
    pub(super) fn find_bar(
        &self,
        field: &TextEdit,
        look: &Look,
        state: &Rc<RefCell<Terminal>>,
    ) -> Option<El> {
        let tab = self.active_tab().filter(|_| self.find.is_open)?;
        let count = tab.last.found.filter(|_| !self.find.query.text.is_empty());
        let says = count.map(said).unwrap_or_default();
        let is_missing = count.is_some_and(|count| count.matches == 0);
        let count = text(says.clone())
            .key(self.key_of(FIND_COUNT))
            .role("status")
            .label(says)
            .font(TEXT)
            .color(match is_missing {
                true => look.color(ColorRole::Error),
                false => look.muted(),
            })
            .px(4.);
        let picture = |icon: ActionIcon| match &self.window {
            Some(window) => window.icon(&Icon::Action(icon), 16., look.dark, None),
            None => row(),
        };
        let word = |word: &str| text(word.to_owned()).font(TEXT).color(look.text());
        let button = |command: &'static str, title: &str, picture: El, press: Press| {
            self.find_button(command, texts::text(title), picture, look, state, press)
        };
        let close_state = state.clone();
        let close = shape(self.key_of(FIND_CLOSE), texts::text("find.close"), look)
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                guarded(&close_state, (), |terminal| terminal.close_find(tx));
            }))
            .child(word("×").color(look.muted()).a11y_hidden());
        let match_case = button(
            FIND_MATCH_CASE,
            "commands.find_match_case",
            word("Cc"),
            |terminal| terminal.toggle_match_case(),
        );
        let is_on = self.find.query.match_case;
        let match_case = match_case.says_checked(is_on);
        let match_case = match is_on {
            true => match_case.fill(look.button_on()),
            false => match_case,
        };
        let bar = row()
            .key(self.key_of(FIND_BAR))
            .role("group")
            .label(texts::text("find.bar"))
            .key_context(FIND_CONTEXT)
            .preserve_focus_on_press(true)
            .pin(None, Some(4.), Some(RIGHT), None)
            .padding(4.)
            .gap(2.)
            .center_y()
            .radius(RADIUS)
            .fill(look.popup())
            .border(1., look.border())
            .child(self.find_field(field, look, state, is_missing))
            .child(count)
            .child(button(
                FIND_PREVIOUS,
                "commands.find_previous",
                picture(ActionIcon::Previous),
                |terminal| terminal.step_to_a_match(false),
            ))
            .child(button(
                FIND_NEXT,
                "commands.find_next",
                picture(ActionIcon::Next),
                |terminal| terminal.step_to_a_match(true),
            ))
            .child(match_case)
            .child(close);
        Some(bar)
    }

    fn find_field(
        &self,
        field: &TextEdit,
        look: &Look,
        state: &Rc<RefCell<Terminal>>,
        is_missing: bool,
    ) -> El {
        let input = text_input(field, TEXT)
            .key(self.key_of(FIND_FIELD))
            .label(texts::text("find.query"))
            .placeholder(texts::text("find.placeholder"), look.muted())
            .single_line()
            .caret_color(look.accent())
            .color(look.text());
        let input = match &self.window {
            Some(window) => window.field(FIND_FIELD, input),
            None => input,
        };
        let key_state = state.clone();
        let input =
            input.on_input_key_handler(KeyHandler::any(move |event: &KeyEvent, tx: &mut Tx| {
                guarded(&key_state, false, |terminal| terminal.find_key(event, tx))
            }));
        let border = match is_missing {
            true => look.color(ColorRole::Error),
            false => look.field_border(),
        };
        row()
            .w(FIELD)
            .h(HEIGHT)
            .px(6.)
            .center_y()
            .radius(RADIUS)
            .fill(look.field())
            .border(1., border)
            .child(input.grow(1.).min_w(0.))
    }

    fn find_button(
        &self,
        command: &'static str,
        title: String,
        picture: El,
        look: &Look,
        state: &Rc<RefCell<Terminal>>,
        press: Press,
    ) -> El {
        let keys = self.window.as_ref().and_then(|it| it.shortcut(command));
        let help = match keys {
            Some(keys) => format!("{title} {keys}"),
            None => title.clone(),
        };
        let state = state.clone();
        shape(self.key_of(&find_button_key(command)), title, look)
            .help(help)
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                guarded(&state, (), press);
            }))
            .child(row().child(picture).a11y_hidden())
    }
}

/// What a button of the bar does.
type Press = fn(&mut Terminal);

fn shape(key: String, label: String, look: &Look) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(HEIGHT)
        .min_w(HEIGHT)
        .px(4.)
        .center()
        .radius(4.)
        .hover_fill(look.button_hover())
        .focusable(true)
        .keyboard_focus_only()
        // The field keeps the focus while the buttons are pressed.
        .preserve_focus_on_press(true)
}

/// The words of a count, as the search in a file has them.
fn said(count: Count) -> String {
    let more = if count.is_cut { "+" } else { "" };
    let matches = format!("{}{more}", count.matches);
    let message = match (count.current, count.matches) {
        (Some(current), _) => Message::new("find.match_of")
            .with("number", (current + 1).to_string())
            .with("count", matches),
        (None, 0) => Message::new("find.no_matches"),
        (None, 1) => Message::new("find.matches_one"),
        (None, _) => Message::new("find.matches_other").with("count", matches),
    };
    texts::message(&message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U4: the words beside the field.
    #[test]
    fn u4_the_count_is_said() {
        let count = |matches, is_cut, current| {
            said(Count {
                matches,
                is_cut,
                current,
            })
        };
        assert_eq!(count(0, false, None), "0 results");
        assert_eq!(count(1, false, None), "1 result");
        assert_eq!(count(17, false, None), "17 results");
        assert_eq!(count(17, false, Some(2)), "3/17");
        assert_eq!(count(10_000, true, Some(9_999)), "10000/10000+");
        assert_eq!(count(10_000, true, None), "10000+ results");
    }
}
