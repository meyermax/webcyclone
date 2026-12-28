//! How the window that gives a command its keys looks.

use rune::{El, PointerEvent, TextStyle, Tx, TxHandler, col, row, text, text_input};
use rust_i18n::t;
use webcyclone_core::{
    Binding, Source,
    api::{commands::Command, themes::ColorRole},
};
use webcyclone_view_api::Look;

use super::{
    ABBREVIATION_ID, ASSIGN_ID, CANCEL_ID, COMMAND_ID, FIELD_ID, Open, RESET_ID, SECOND_ID,
    TAKE_ID, TITLE_ID, WARNINGS_ID, WINDOW_ID, clicked, finish, leave, of_the_mouse, pressed,
    remove, remove_key, reset, turn_second, turn_takes,
};
use crate::{
    dialog::{self, Words, button},
    palettes::keys::{label, side_button},
    settings_window::system_shortcut,
    surface,
    window::State,
};

const BODY: TextStyle = TextStyle::new(13., 400.);

fn said(line: String, look: &Look) -> El {
    text(line).wrap().font(BODY).color(look.muted())
}

pub(super) fn layer(s: &State, open: &Open) -> El {
    let look = &s.look;
    let title = t!("assign_keys.title").into_owned();
    let words = Words {
        key: WINDOW_ID,
        title_key: TITLE_ID,
        title: &title,
        detail_key: COMMAND_ID,
        detail: &open.title,
        is_private: false,
    };
    let mut content = col()
        .gap(12.)
        .child(bound(open, look))
        .child(field(open, look))
        .child(dialog::check(
            look,
            SECOND_ID,
            t!("assign_keys.second").into_owned(),
            open.has_second,
            |s, _| turn_second(s),
        ));
    if open.keys.is_some() {
        content = content.children(warnings(s, open));
    }
    content = content.child(abbreviation(open, look));
    if let Some(error) = &open.error {
        let error = text(error.as_str())
            .role("alert")
            .wrap()
            .font(BODY)
            .color(look.color(ColorRole::Error));
        content = content.child(error);
    }
    let mut buttons = Vec::new();
    if open.is_changed {
        let title = t!("assign_keys.reset").into_owned();
        buttons.push(button(look, RESET_ID, title, false, |s, _| reset(s)));
    }
    let cancel = t!("assign_keys.cancel").into_owned();
    buttons.push(button(look, CANCEL_ID, cancel, false, |s, _| leave(s)));
    let title = t!("assign_keys.assign").into_owned();
    buttons.push(match open.can_finish() {
        true => button(look, ASSIGN_ID, title, true, finish),
        false => surface::idle_button(ASSIGN_ID, title, surface::Face::Main, look),
    });
    let card = dialog::card_with(look, words, leave, Some(content), buttons);
    dialog::layer("assign-keys-layer", look, card)
}

/// The keys the command has, each with where they come from and the cross that takes them away.
fn bound(open: &Open, look: &Look) -> El {
    if open.bound.is_empty() {
        return said(t!("assign_keys.none").into_owned(), look);
    }
    let rows = open
        .bound
        .iter()
        .enumerate()
        .map(|(index, (keys, source))| {
            let from = match source {
                Source::Default => t!("settings_window.keymap.default").into_owned(),
                Source::Plugin(plugin) => {
                    t!("settings_window.keymap.plugin", plugin = plugin.as_str()).into_owned()
                }
                Source::User { .. } => t!("assign_keys.yours").into_owned(),
            };
            let shown = label(keys);
            let title = t!("assign_keys.remove", keys = shown).into_owned();
            row()
                .key(format!("assign-keys-bound-{index}"))
                .h(28.)
                .gap(12.)
                .center_y()
                .child(surface::key_plates(&shown, look))
                .child(said(from, look).grow(1.))
                .child(surface::small(surface::button(
                    &remove_key(index),
                    title,
                    surface::Face::Plain,
                    look,
                    TxHandler::new(move |s: &mut State, _: &mut Tx| remove(s, index)),
                )))
        });
    col().gap(4.).children(rows)
}

/// The field: it hears every key that is pressed in it.
fn field(open: &Open, look: &Look) -> El {
    let title = t!("assign_keys.field").into_owned();
    let shown = open.keys.as_ref().map(label);
    let inside = match &shown {
        Some(keys) => surface::key_plates(keys, look),
        None => said(title.clone(), look),
    };
    surface::field_box(false, look)
        .key(FIELD_ID)
        .role("textbox")
        .label(title)
        .a11y_value(shown.unwrap_or_default())
        .w_full()
        .focusable(true)
        .on_physical_input(pressed)
        .on_press(clicked)
        .on_any_press(|s: &mut State, button, at: PointerEvent, tx: &mut Tx| {
            let is_inside = (0. ..=at.w).contains(&at.x) && (0. ..=at.h).contains(&at.y);
            if is_inside && let Some(did) = side_button(button, tx.mods()) {
                of_the_mouse(s, did);
            }
        })
        .child(inside.a11y_hidden())
}

/// The words that find the command (UI-133).
fn abbreviation(open: &Open, look: &Look) -> El {
    let title = t!("assign_keys.abbreviation").into_owned();
    let hint = t!("assign_keys.abbreviation_hint").into_owned();
    let input = text_input(&open.typed, BODY)
        .key(ABBREVIATION_ID)
        .label(title.clone())
        .placeholder(hint, look.muted())
        .single_line()
        .grow(1.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(|s: &mut State| Some(&mut s.assign_keys.open.as_mut()?.typed))
        .on_submit(finish);
    row()
        .gap(12.)
        .center_y()
        .child(said(title, look).a11y_hidden())
        .child(surface::field_box(false, look).grow(1.).child(input))
}

/// The title of a command, with its keys when they are others than the new ones.
fn named(s: &State, open: &Open, binding: &Binding) -> String {
    let found = s.project.as_ref().and_then(|project| {
        let commands = project.registry.all::<Command>().into_iter();
        let mut commands = commands.filter(|entry| entry.value.id == binding.command);
        let entry = commands.next()?;
        let registry = &project.registry;
        Some(registry.text(entry.plugin.as_str(), &entry.value.title_key, "en"))
    });
    let title = found.unwrap_or_else(|| binding.command.clone());
    match open.keys.as_ref() == Some(&binding.keys) {
        true => title,
        false => format!("{title} ({})", label(&binding.keys)),
    }
}

/// The titles of bindings, each once.
fn all_named(s: &State, open: &Open, bindings: &[Binding]) -> String {
    let mut titles: Vec<String> = Vec::new();
    for binding in bindings {
        let title = named(s, open, binding);
        if !titles.contains(&title) {
            titles.push(title);
        }
    }
    titles.join(", ")
}

/// What the person has to know before the keys are written; nothing when nobody has them.
fn warnings(s: &State, open: &Open) -> Vec<El> {
    use webcyclone_core::Reserved;
    let look = &s.look;
    let trial = &open.trial;
    let mut lines = Vec::new();
    if trial.is_bound {
        lines.push(t!("assign_keys.bound").into_owned());
    }
    if !trial.loses.is_empty() {
        let commands = all_named(s, open, &trial.loses);
        lines.push(t!("assign_keys.taken", commands = commands).into_owned());
    }
    if !trial.waits.is_empty() {
        let commands = all_named(s, open, &trial.waits);
        lines.push(t!("assign_keys.waits", commands = commands).into_owned());
    }
    for reserved in &trial.reserved {
        lines.push(match reserved {
            Reserved::Typing => t!("settings_window.keymap.typing").into_owned(),
            Reserved::System(shortcut) => {
                let what = system_shortcut(*shortcut);
                t!("settings_window.keymap.system", what = what).into_owned()
            }
        });
    }
    if lines.is_empty() {
        return Vec::new();
    }
    let lines = lines.into_iter().map(|line| {
        text(line)
            .wrap()
            .font(BODY)
            .color(look.color(ColorRole::Warning))
    });
    let mut parts = vec![
        col()
            .key(WARNINGS_ID)
            .role("status")
            .gap(4.)
            .children(lines),
    ];
    if trial.must_take {
        parts.push(said(t!("assign_keys.must_take").into_owned(), look));
    } else if !trial.loses.is_empty() {
        let title = t!("assign_keys.take").into_owned();
        parts.push(dialog::check(look, TAKE_ID, title, open.takes, |s, _| {
            turn_takes(s);
        }));
    }
    parts
}
