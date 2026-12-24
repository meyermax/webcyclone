//! How Search Everywhere looks for a text (NV-57, N34, docs/decisions/0185): with the case, whole words, as a regular
//! expression, only in the files of a mask. They are at the end of the row of the query on the tab of text and stay as
//! they are until the window closes.

use rune::{Color, El, KeyEvent, TextEdit, TextStyle, Tx, TxHandler, row, text, text_input};
use webcyclone_core::{Keys, api::search::SearchOptions};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{Kind, Tab, refresh};
use crate::{
    shell::stripes::tooltip_text,
    surface::{self, CONTROL_RADIUS},
    window::{Done, State},
};

/// The commands of the switches, in the order of their buttons.
pub const MATCH_CASE: &str = "ui.search-match-case";
pub const WORDS: &str = "ui.search-words";
pub const REGEX: &str = "ui.search-regex";
/// The commands with the keys of their titles.
pub const COMMANDS: [(&str, &str); 3] = [
    (MATCH_CASE, "commands.search_match_case"),
    (WORDS, "commands.search_words"),
    (REGEX, "commands.search_regex"),
];
/// The key context of the field of the query on the tab of text: there the switches have their keys.
pub const CONTEXT: &str = "search-text";
/// The field of the mask.
pub const MASK_ID: &str = "search-everywhere-mask";

const HEIGHT: f32 = 24.;
const MASK_WIDTH: f32 = 132.;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);

#[derive(Default)]
pub struct TextOptions {
    pub match_case: bool,
    pub words: bool,
    pub is_regex: bool,
    /// Masks of files with commas between them, such as `*.ts, !*.test.ts`.
    pub mask: TextEdit,
}

impl TextOptions {
    /// What the sources of the text are asked with.
    pub fn options(&self) -> SearchOptions {
        let masks = self.mask.text.split(',').map(str::trim);
        SearchOptions {
            match_case: self.match_case,
            whole_word: self.words,
            regular_expression: self.is_regex,
            files: masks
                .filter(|mask| !mask.is_empty())
                .map(str::to_owned)
                .collect(),
            ..plain()
        }
    }

    fn switch(&mut self, command: &str) -> Option<&mut bool> {
        match command {
            MATCH_CASE => Some(&mut self.match_case),
            WORDS => Some(&mut self.words),
            REGEX => Some(&mut self.is_regex),
            _ => None,
        }
    }
}

/// The options of a search without any.
pub fn plain() -> SearchOptions {
    SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    }
}

/// Whether the tab of text is open: there the switches are.
pub fn is_shown(s: &State) -> bool {
    let open = s.palettes.open.as_ref();
    open.is_some_and(|palette| palette.kind == Kind::Everywhere(Tab::Text))
}

/// Turns a switch and looks for the text again. Nothing happens while the tab is not open.
pub fn run(s: &mut State, command: &str) -> Option<Done> {
    let is_shown = is_shown(s);
    let switch = s.palettes.text.switch(command)?;
    if is_shown {
        *switch = !*switch;
        refresh(s, true);
    }
    Some(Done::Did(Ok(())))
}

/// The first keys of a command.
fn keys_of(s: &State, command: &str) -> Option<Keys> {
    let keymap = s.project.as_ref()?.keymap.keymap();
    keymap.shortcuts(command).first().cloned()
}

/// The switches and the mask, at the end of the row of the query.
pub fn view(s: &State) -> El {
    let look = &s.look;
    let options = &s.palettes.text;
    row()
        .key("search-everywhere-options")
        .gap(4.)
        .center_y()
        .child(switch(s, MATCH_CASE, "Cc", options.match_case))
        .child(switch(s, WORDS, "W", options.words))
        .child(switch(s, REGEX, ".*", options.is_regex))
        .child(mask(&options.mask, look))
}

fn switch(s: &State, command: &'static str, sign: &str, is_on: bool) -> El {
    let look = &s.look;
    let title = match command {
        MATCH_CASE => rust_i18n::t!("search_everywhere.match_case"),
        WORDS => rust_i18n::t!("search_everywhere.words"),
        _ => rust_i18n::t!("search_everywhere.regex"),
    }
    .into_owned();
    let color = if is_on { look.text() } else { look.muted() };
    let ground = match is_on {
        true => look.button_on(),
        false => Color::TRANSPARENT,
    };
    let pressed = move |s: &mut State, _: &mut Tx| {
        run(s, command);
    };
    row()
        .key(command)
        .role("switch")
        .help(tooltip_text(&title, keys_of(s, command).as_ref()))
        .label(title)
        .says_checked(is_on)
        .h(HEIGHT)
        .min_w(HEIGHT)
        .px(4.)
        .center()
        .radius(CONTROL_RADIUS)
        .fill(ground)
        .hover(look.button_hover())
        .keyboard_focus_only()
        .on_press(TxHandler::new(pressed))
        .child(text(sign).font(TEXT).color(color).a11y_hidden())
}

fn mask(mask: &TextEdit, look: &Look) -> El {
    let title = rust_i18n::t!("search_everywhere.mask").into_owned();
    let input = text_input(mask, TEXT)
        .key(MASK_ID)
        .label(title.clone())
        .single_line()
        .grow(1.)
        .placeholder("*.ts", look.muted())
        .caret_color(look.color(webcyclone_core::api::themes::ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(|s: &mut State| Some(&mut s.palettes.text.mask))
        .on_input_change(super::query_changed)
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            super::field_key(s, event, tx)
        });
    surface::field_box(false, look)
        .h(HEIGHT)
        .w(MASK_WIDTH)
        .help(title)
        .child(input)
}
