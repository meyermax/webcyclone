//! The window of the members to generate (N20, N51): a list with check boxes, what else may be chosen under it. The arrows
//! go over the list, the space bar checks a line, ⌘A all of them; Return writes the code, Escape does nothing.

use rune::{El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, TxHandler, col, row, text};
use rust_i18n::t;

use super::{
    accessors::What,
    parents::{Inherited, Which},
};
use crate::{
    dialog,
    editor::{
        Editor,
        source::controls::{Line, Sign, line, option},
    },
    surface::{self, Face},
    window::State,
};

pub const CARD: &str = "generate";
pub const WRITE: &str = "generate-write";
/// The keys of the options.
pub const AS_PARAMETERS: &str = "generate-as-parameters";
pub const WITH_DOC: &str = "generate-with-doc";

pub fn row_key(at: usize) -> String {
    format!("generate-member-{at}")
}

/// What is written when the window is answered.
#[derive(Debug)]
pub enum Made {
    /// The names of the fields, as the rows.
    Fields(What, Vec<String>),
    Members(Which, Vec<Inherited>),
}

/// Something to choose beside the members.
#[derive(Debug)]
pub struct Offer {
    pub key: &'static str,
    pub title: String,
    pub is_on: bool,
}

#[derive(Debug)]
pub struct Choosing {
    pub tab: u64,
    /// The text the members were read from.
    pub version: u32,
    pub title: String,
    /// The member, where it is from, whether it is chosen.
    pub rows: Vec<(String, Option<String>, bool)>,
    pub current: usize,
    pub options: Vec<Offer>,
    pub made: Made,
}

pub(in crate::editor) fn open(editor: &mut Editor, choosing: Choosing) {
    editor.parts.source.choosing = Some(choosing);
    editor.touched();
}

fn close(s: &mut State) {
    s.editor.parts.source.choosing = None;
}

/// The button: without a chosen member the current one is meant.
fn write(s: &mut State) {
    let Some(mut choosing) = s.editor.parts.source.choosing.take() else {
        return;
    };
    let is_a_constructor = matches!(choosing.made, Made::Fields(What::Constructor, _));
    if !is_a_constructor && !choosing.rows.iter().any(|(_, _, is_on)| *is_on) {
        choosing.rows[choosing.current].2 = true;
    }
    super::write(&mut s.editor, choosing);
}

fn toggle(s: &mut State, at: usize) {
    if let Some(choosing) = &mut s.editor.parts.source.choosing
        && let Some((_, _, is_on)) = choosing.rows.get_mut(at)
    {
        *is_on = !*is_on;
        choosing.current = at;
    }
}

fn on_key(s: &mut State, event: &KeyEvent) -> bool {
    let Some(choosing) = &mut s.editor.parts.source.choosing else {
        return false;
    };
    let last = choosing.rows.len() - 1;
    match &event.key {
        Key::Enter => write(s),
        Key::Up => choosing.current = choosing.current.checked_sub(1).unwrap_or(last),
        Key::Down => {
            choosing.current = if choosing.current == last {
                0
            } else {
                choosing.current + 1
            }
        }
        Key::Text(typed) if &**typed == " " => {
            let current = choosing.current;
            toggle(s, current);
        }
        _ if event.edit_command() == Some('a') => {
            let is_on = !choosing.rows.iter().all(|(_, _, is_on)| *is_on);
            for row in &mut choosing.rows {
                row.2 = is_on;
            }
        }
        _ => return false,
    }
    true
}

pub(in crate::editor) fn view(s: &State) -> Option<El> {
    let choosing = s.editor.parts.source.choosing.as_ref()?;
    let look = &s.look;
    let mut list = col()
        .role("group")
        .label(choosing.title.clone())
        .max_h(28. * 12.)
        .scroll(ScrollSpec::default());
    for (at, (title, origin, is_on)) in choosing.rows.iter().enumerate() {
        let of = Line {
            key: row_key(at),
            title,
            detail: origin.as_deref(),
            sign: Sign::Check,
            is_on: *is_on,
        };
        let is_current = at == choosing.current;
        let line = line(look, &of)
            .px(8.)
            .radius(4.)
            .fill(surface::row_ground(is_current, look))
            .on_press(move |s: &mut State, _tx: &mut Tx| toggle(s, at));
        list = list.child(line);
    }
    let options = choosing.options.iter().map(|offer| {
        let of = Line {
            key: offer.key.to_owned(),
            title: &offer.title,
            detail: None,
            sign: Sign::Check,
            is_on: offer.is_on,
        };
        let key = offer.key;
        option(look, &of, true, move |s| {
            let choosing = s.editor.parts.source.choosing.as_mut();
            let options = choosing.into_iter().flat_map(|it| &mut it.options);
            for offer in options.filter(|offer| offer.key == key) {
                offer.is_on = !offer.is_on;
            }
        })
    });
    let cancel = t!("confirm.cancel").into_owned();
    let buttons = row()
        .justify_end()
        .gap(8.)
        .child(dialog::button(
            look,
            "generate-cancel",
            cancel,
            false,
            |s, _| close(s),
        ))
        .child(surface::button(
            WRITE,
            t!("editor.source.generate.ok").into_owned(),
            Face::Main,
            look,
            TxHandler::new(|s: &mut State, _tx: &mut Tx| write(s)),
        ));
    let card = surface::card(look.editor_card(), look)
        .key(CARD)
        .role("dialog")
        .label(choosing.title.clone())
        .w(560.)
        .padding(16.)
        .gap(12.)
        .modal(true, close)
        .key_layer(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| on_key(s, event))
        .child(
            text(choosing.title.as_str())
                .role("heading")
                // The focus comes here, and what has it takes the space bar before the layer of the keys does.
                .focusable(true)
                .on_key(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
                    matches!(&event.key, Key::Text(typed) if &**typed == " ") && on_key(s, event)
                })
                .wrap()
                .pr(24.)
                .font(TextStyle::new(16., 600.))
                .color(look.text()),
        )
        .child(list)
        .children(options)
        .child(buttons)
        .child(surface::cross(
            "generate-close",
            t!("dialog.close").into_owned(),
            look,
            TxHandler::new(|s: &mut State, _tx: &mut Tx| close(s)),
        ));
    Some(dialog::layer("generate-layer", look, card))
}
