//! The names under the field of an expression (R21, RN-50, docs/decisions/0203): the variables of the call that the person
//! looks at, and after a dot what the value before it has. The program says them itself, and nothing changes in it for
//! that.

use std::{ops::Range, time::Duration};

use rune::{Align, Cx, El, ScrollSpec, Side, Tx, col, row, text};
use webcyclone_core::debugger::inspect::Manner;
use webcyclone_view_api::Says as _;

use super::{
    evaluate::FIELD,
    expression,
    opened::TEXT,
    variables::{self, At},
};
use crate::{
    editor::language::view::{GAP, card},
    surface,
    window::State,
};

pub const LIST: &str = "debugger-names";
const ROW: f32 = 22.;
/// So many names are offered.
const MOST: usize = 12;
/// The program works on the names no longer than this.
const WITHIN: Duration = Duration::from_millis(500);
/// The names of a value and of what it inherits, a line each.
const NAMES: &str = "(of => { const names = []; let from = Object(of); \
                     for (let depth = 0; from && depth < 20; depth++) { \
                     names.push(...Object.getOwnPropertyNames(from)); from = Object.getPrototypeOf(from) } \
                     return names.join('\\n') })";

pub fn row_key(at: usize) -> String {
    format!("{LIST}-{at}")
}

/// What is offered for a field.
#[derive(Default)]
pub struct Complete {
    /// The number of the last question: the answers to the ones before it come too late.
    number: u64,
    /// The names of the last answer, and the value that they are of: more letters need no new question.
    known: Option<(String, Vec<String>)>,
    offered: Option<Offered>,
    answer: Option<async_channel::Receiver<(u64, Vec<String>)>>,
}

struct Offered {
    names: Vec<String>,
    chosen: usize,
}

/// The name that is being typed at the caret: its bytes, and the value before its dot.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Typed {
    name: Range<usize>,
    of: String,
}

/// `None`: nothing is typed that a name goes on, as after a space or in a number.
fn typed(code: &str, caret: usize) -> Option<Typed> {
    let before = code.get(..caret)?;
    let is_of_a_name = |sign: char| sign.is_alphanumeric() || matches!(sign, '_' | '$');
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, sign)| is_of_a_name(*sign))
        .last()
        .map_or(caret, |(at, _)| at);
    if before[start..].starts_with(|sign: char| sign.is_ascii_digit()) {
        return None;
    }
    let whole = before[..start].strip_suffix('.');
    let whole = whole.map(|whole| whole.strip_suffix('?').unwrap_or(whole));
    let Some(whole) = whole else {
        // Without a dot the first letter begins it.
        return (start < caret).then(|| Typed {
            name: start..caret,
            of: String::new(),
        });
    };
    let end = whole.trim_end().len();
    let found = expression::ends_at(whole, end)?;
    Some(Typed {
        name: start..caret,
        of: found,
    })
}

/// The names that go on what is typed: the ones that begin with it first.
fn matching(names: &[String], typed: &str) -> Vec<String> {
    let typed = typed.to_lowercase();
    let mut found: Vec<(bool, &String)> = names
        .iter()
        .filter_map(|name| {
            let lower = name.to_lowercase();
            lower
                .contains(&typed)
                .then(|| (!lower.starts_with(&typed), name))
        })
        .collect();
    found.sort_by(|(one_is_later, one), (is_later, other)| {
        let order = |name: &str| (name.starts_with('_'), name.to_lowercase());
        (one_is_later, order(one)).cmp(&(is_later, order(other)))
    });
    found.dedup();
    let found = found.into_iter().map(|(_, name)| name.clone());
    found.take(MOST).collect()
}

impl Complete {
    pub fn close(&mut self) -> bool {
        self.number += 1;
        self.known = None;
        self.answer = None;
        self.offered.take().is_some()
    }

    fn offer(&mut self, field: &rune::TextEdit) {
        let found = typed(&field.text, field.focus);
        let names = found.and_then(|typed| {
            let (of, names) = self.known.as_ref()?;
            let name = &field.text[typed.name.clone()];
            let names = matching(names, name);
            // Nothing is left to add to a name that is whole.
            let is_whole = names.len() == 1 && names[0] == name;
            (*of == typed.of && !names.is_empty() && !is_whole).then_some(names)
        });
        self.offered = names.map(|names| Offered { names, chosen: 0 });
    }

    /// Up and Down over the names; whether there are any.
    pub fn go(&mut self, is_down: bool) -> bool {
        let Some(offered) = &mut self.offered else {
            return false;
        };
        let count = offered.names.len();
        let step = if is_down { 1 } else { count - 1 };
        offered.chosen = (offered.chosen + step) % count;
        true
    }

    /// The chosen name.
    pub fn chosen(&self) -> Option<&str> {
        let offered = self.offered.as_ref()?;
        Some(&offered.names[offered.chosen])
    }
}

/// The chosen name takes the place of what is typed. Whether there was one.
pub(super) fn accept(s: &mut State) -> bool {
    let own = &mut s.editor.parts.debugger;
    let Some(name) = own.complete.chosen().map(str::to_owned) else {
        return false;
    };
    let field = &mut own.evaluating.field;
    if let Some(typed) = typed(&field.text, field.focus) {
        field.set_selection(typed.name.start, typed.name.end);
        field.insert(&name);
    }
    own.complete.close();
    true
}

/// Something was typed in the field.
pub(super) fn ask(s: &mut State) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let own = &mut s.editor.parts.debugger;
    let field = &own.evaluating.field;
    let Some(Typed { of, .. }) = typed(&field.text, field.focus) else {
        own.complete.close();
        return;
    };
    if own
        .complete
        .known
        .as_ref()
        .is_some_and(|(known, _)| *known == of)
    {
        return own.complete.offer(&own.evaluating.field);
    }
    let looking = project.debugger.looking.clone();
    // While nothing stands the program as a whole is asked.
    let running = own.threads.first().and_then(|(run, thread)| {
        let run = project.debugger.runs.get(*run)?;
        Some((run.session, thread.key.clone()))
    });
    let complete = &mut own.complete;
    complete.close();
    complete.known = Some((of.clone(), Vec::new()));
    let (number, bell) = (complete.number, s.bell.clone());
    let (sender, answer) = async_channel::bounded(1);
    complete.answer = Some(answer);
    project.runtime.spawn(Box::pin(async move {
        let manner = Manner {
            changes_nothing: true,
            within: Some(WITHIN),
        };
        let code = match of.as_str() {
            "" => format!("{NAMES}(globalThis)"),
            of => format!("{NAMES}({of})"),
        };
        let evaluated = match looking.at() {
            Some(At {
                session,
                thread,
                stop,
                frame,
            }) => {
                let frame = stop.frames.get(frame);
                session.evaluate(&thread, frame, &code, manner).await
            }
            None => match running {
                Some((session, thread)) => session.evaluate(&thread, None, &code, manner).await,
                None => return,
            },
        };
        let mut names = match of.as_str() {
            "" => variables::names(&looking).await,
            _ => Vec::new(),
        };
        let said = evaluated.map(|said| said.text).unwrap_or_default();
        // An element of a list has no name that goes after a dot.
        let is_a_name =
            |name: &&str| !name.is_empty() && !name.starts_with(|sign: char| sign.is_ascii_digit());
        names.extend(said.lines().filter(is_a_name).map(str::to_owned));
        let _ = sender.try_send((number, names));
        bell.ring();
    }));
}

/// The names came. Whether the window has to be built again.
pub(super) fn poll(s: &mut State) -> bool {
    let own = &mut s.editor.parts.debugger;
    let answer = own.complete.answer.as_ref();
    let Some((number, names)) = answer.and_then(|answer| answer.try_recv().ok()) else {
        return false;
    };
    own.complete.answer = None;
    if number != own.complete.number {
        return false;
    }
    if let Some((_, known)) = &mut own.complete.known {
        *known = names;
    }
    own.complete.offer(&own.evaluating.field);
    true
}

/// The names beside the field.
pub(in crate::editor) fn view(s: &State, cx: &Cx<State>) -> Option<El> {
    let own = &s.editor.parts.debugger;
    let offered = own.complete.offered.as_ref()?;
    if !own.evaluating.field.focused {
        return None;
    }
    let place = cx.window_layout(FIELD)?;
    let look = &s.look;
    let rows = offered.names.iter().enumerate().map(|(at, name)| {
        let is_on = at == offered.chosen;
        row()
            .key(row_key(at))
            .role("option")
            .label(name.clone())
            .says_selected(is_on)
            .h(ROW)
            .px(8.)
            .center_y()
            .radius(3.)
            .fill(surface::row_ground(is_on, look))
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| {
                let offered = s.editor.parts.debugger.complete.offered.as_mut();
                if let Some(offered) = offered {
                    offered.chosen = at;
                    accept(s);
                }
            })
            .child(
                text(name.clone())
                    .font(TEXT)
                    .color(look.popup_text())
                    .nowrap(),
            )
    });
    let list = col().w_full().scroll(ScrollSpec::default()).children(rows);
    let card = card(LIST, look)
        .role("listbox")
        .min_w(180.)
        .max_w(420.)
        .padding(4.)
        .child(list);
    let side = match own.console.is_shown {
        true => Side::Top,
        false => Side::Bottom,
    };
    Some(card.anchored_rect(place, side, Align::Start, GAP))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R21, RN-50: what is typed at the caret, and the value that it is of.
    #[test]
    fn r21_rn50_the_name_that_is_typed() {
        let at = |code: &str| {
            let caret = code.find('|').expect("a caret");
            let code = code.replacen('|', "", 1);
            let found = typed(&code, caret)?;
            Some((code[found.name.clone()].to_owned(), found.of))
        };
        let found = |name: &str, of: &str| Some((name.to_owned(), of.to_owned()));
        assert_eq!(at("or|"), found("or", ""));
        assert_eq!(at("1 + or|der"), found("or", ""));
        assert_eq!(at("order.|"), found("", "order"));
        assert_eq!(at("f(order.items[0].na|)"), found("na", "order.items[0]"));
        assert_eq!(at("a?.b|"), found("b", "a"));
        assert_eq!(at("order.total().|"), found("", "order.total()"));
        for nothing in ["|", "a |", "12|", "a + |", ".|"] {
            assert_eq!(at(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn r21_rn50_the_names_that_go_on() {
        let names = ["total", "_total", "subtotal", "Tally", "id", "total"].map(str::to_owned);
        assert_eq!(
            matching(&names, "t"),
            ["Tally", "total", "subtotal", "_total"]
        );
        assert_eq!(matching(&names, "TOT"), ["total", "subtotal", "_total"]);
        assert_eq!(matching(&names, "x"), [""; 0]);
        assert_eq!(matching(&names, "").len(), 5);
    }
}
