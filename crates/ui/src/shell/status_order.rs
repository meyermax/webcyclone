//! The order of the items of the status bar is the person's (U57, UI-90, docs/decisions/0192): an item is dragged onto
//! another one of its side and takes its place. The setting has the names from the left; an item that is not in it, of a
//! plugin that came later, stays where its plugin put it.

use rune::{DragPayload, El, PayloadHover, PointerEvent, Transition, Tx, el};
use webcyclone_core::{
    SettingsStore,
    api::{
        manifest::Contribution,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use crate::{editor::code_view::settings, window::State};

/// The names of the items as [`super::status_widgets::HIDDEN_SETTING`] has them, from the left.
pub const SETTING: &str = "ui.status-widgets-order";

/// The line at the side of the item where the dragged one goes.
pub const GAP_KEY: &str = "status-drop-gap";
const GAP: f32 = 2.;

pub(super) fn contribution() -> Contribution {
    Setting {
        key: SETTING.into(),
        kind: ValueKind::Texts,
        default: Value::Texts(Vec::new()),
        description_key: "settings.status_widgets_order".into(),
        choices: Vec::new(),
        program: false,
    }
    .into()
}

fn wanted(settings: &SettingsStore) -> Vec<String> {
    match settings.get(SETTING.into()) {
        Ok(Value::Texts(names)) => names,
        _ => Vec::new(),
    }
}

/// Puts the items of a side in the order of the person: the ones the setting names change their places among themselves.
pub(super) fn put<T>(s: &State, items: Vec<T>, name: impl Fn(&T) -> &str) -> Vec<T> {
    let wanted = s.project.as_ref().map(|project| wanted(&project.settings));
    in_order(items, &wanted.unwrap_or_default(), name)
}

fn in_order<T>(items: Vec<T>, wanted: &[String], name: impl Fn(&T) -> &str) -> Vec<T> {
    let place = |item: &T| wanted.iter().position(|it| it == name(item));
    let places: Vec<Option<usize>> = items.iter().map(place).collect();
    let mut named: Vec<(usize, T)> = Vec::new();
    let mut others: Vec<Option<T>> = Vec::new();
    for (item, place) in items.into_iter().zip(places) {
        match place {
            Some(place) => {
                named.push((place, item));
                others.push(None);
            }
            None => others.push(Some(item)),
        }
    }
    named.sort_by_key(|(place, _)| *place);
    let mut named = named.into_iter().map(|(_, item)| item);
    let items = others
        .into_iter()
        .filter_map(|other| other.or_else(|| named.next()));
    items.collect()
}

/// `dragged` takes the place of `target`: before it when it comes from the right, after it when it comes from the left.
fn moved(mut names: Vec<String>, dragged: &str, target: &str) -> Vec<String> {
    let at = |name: &str| names.iter().position(|it| it == name);
    if let Some((from, to)) = at(dragged).zip(at(target)) {
        let name = names.remove(from);
        names.insert(to, name);
    }
    names
}

/// What is dragged: an item of the bar of a window of the program.
struct Dragged {
    program_window: String,
    name: String,
}

/// The names of a side of the bar as they stand there now, and the item `name` of it as one that is dragged onto another.
pub(super) fn draggable(s: &State, name: &str, side: &std::rc::Rc<Vec<String>>, item: El) -> El {
    let dragged = {
        let side = side.clone();
        move |s: &State, payload: &DragPayload| -> Option<String> {
            let dragged = payload.downcast_ref::<Dragged>()?;
            let is_here = dragged.program_window == s.projects.key && side.contains(&dragged.name);
            is_here.then(|| dragged.name.clone())
        }
    };
    let (over, dropped) = (name.to_owned(), name.to_owned());
    let (takes, hovers) = (dragged.clone(), dragged.clone());
    let side = side.clone();
    let is_target = s.shell.status.target.as_ref();
    let from = is_target
        .filter(|(target, _)| target == name)
        .map(|(_, from)| *from);
    let gap = from.map(|is_from_the_left| {
        let (left, right) = match is_from_the_left {
            true => (None, Some(0.)),
            false => (Some(0.), None),
        };
        el().key(GAP_KEY)
            .pin(left, Some(2.), right, Some(2.))
            .w(GAP)
            .fill(s.look.accent())
            .transition(Transition::none())
            .instant_changes()
            .a11y_hidden()
    });
    let names = side.clone();
    item.drag_payload(Dragged {
        program_window: s.projects.key.clone(),
        name: name.to_owned(),
    })
    .accepts_payload(move |s: &State, payload| takes(s, payload).is_some())
    .on_payload_hover(move |s: &mut State, hover: &PayloadHover, _: &mut Tx| {
        let at = |name: &str| side.iter().position(|it| it == name);
        let dragged = hovers(s, hover.payload());
        let dragged = dragged.filter(|it| hover.point().is_some() && *it != over);
        s.shell.status.target = dragged.map(|dragged| (over.clone(), at(&dragged) < at(&over)));
    })
    .on_payload_drop(
        move |s: &mut State, payload: &DragPayload, _: PointerEvent, _: &mut Tx| {
            s.shell.status.target = None;
            if let Some(dragged) = dragged(s, payload) {
                keep(s, &moved(names.to_vec(), &dragged, &dropped));
            }
        },
    )
    .children(gap)
}

/// The order of a side is the one of these names; the names of the other side and of what is not in the bar now stay.
fn keep(s: &mut State, side: &[String]) {
    let Some(project) = &s.project else { return };
    let mut names = wanted(&project.settings);
    names.retain(|name| !side.contains(name));
    names.extend_from_slice(side);
    settings::set(s, SETTING, Value::Texts(names));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    /// UI-90: the items the person ordered change places among themselves; one that came later stays where it was put.
    #[test]
    fn u57_ui90_the_order_of_the_person_and_an_item_they_never_saw() {
        let ordered = |wanted: &[&str]| {
            let items = vec!["caret", "breaks", "new", "encoding"];
            in_order(items, &names(wanted), |item| item)
        };
        assert_eq!(ordered(&[]), ["caret", "breaks", "new", "encoding"]);
        assert_eq!(
            ordered(&["encoding", "gone", "caret", "breaks"]),
            ["encoding", "caret", "new", "breaks"]
        );
    }

    #[test]
    fn u57_ui90_an_item_takes_the_place_of_the_other() {
        let bar = names(&["a", "b", "c", "d"]);
        assert_eq!(moved(bar.clone(), "a", "c"), names(&["b", "c", "a", "d"]));
        assert_eq!(moved(bar.clone(), "d", "b"), names(&["a", "d", "b", "c"]));
        assert_eq!(moved(bar.clone(), "a", "a"), bar);
        assert_eq!(moved(bar.clone(), "x", "a"), bar);
    }
}
