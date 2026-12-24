//! Presentation Assistant (U58, UI-105, docs/decisions/0192): the people who watch see the name and the keys of every
//! action the person runs, at the bottom of the window, for a few seconds.

use std::time::Duration;

use rune::{El, TextStyle, Tx, row, text};
use webcyclone_core::api::{commands::Command, settings::Settings as _, values::Value};

use crate::{surface, tool_windows::shown_keys, window::State};

/// Command that switches it on and off.
pub const TOGGLE: &str = "ui.toggle-presentation-assistant";
/// Whether it is on.
pub const SETTING: &str = "ui.presentation-assistant";

/// How long an action is said, in seconds.
const SAID_FOR: f64 = 4.;
/// How far from the bottom of the window.
const BOTTOM: f32 = 48.;
const TITLE: TextStyle = TextStyle::new(20., 500.);
const KEYS: TextStyle = TextStyle::new(20., 400.);
/// The key of the message and of its wake.
pub const SAID_ID: &str = "presentation-assistant";

/// What is said now.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub title: String,
    pub keys: Option<String>,
    until: f64,
}

/// Whether the person wants the actions said.
pub fn is_on(s: &State) -> bool {
    let settings = s.project.as_ref().map(|project| &project.settings);
    settings.is_some_and(|settings| settings.get(SETTING.into()) == Ok(Value::Boolean(true)))
}

/// The person runs a command: with its keys, from a menu, from Find Action.
pub fn ran(s: &mut State, command: &str, tx: &mut Tx) {
    if !is_on(s) || command == TOGGLE {
        return;
    }
    let Some(project) = &s.project else {
        return;
    };
    let Some(entry) = project.registry.find::<Command>(command) else {
        return;
    };
    let (plugin, title) = (entry.plugin.as_str(), &entry.value.title_key);
    let title = project
        .registry
        .text(plugin, title, &rust_i18n::locale())
        .trim_end_matches('…')
        .to_owned();
    let keymap = project.keymap.keymap();
    s.view_modes.said = Some(Said {
        title,
        keys: keymap.shortcuts(command).first().map(shown_keys),
        until: tx.clock() + SAID_FOR,
    });
    tx.wake_after_key(SAID_ID, Duration::from_secs_f64(SAID_FOR));
    tx.animated();
}

/// What was said long enough goes.
pub(super) fn poll(s: &mut State, now: f64) -> bool {
    let is_over = s.view_modes.said.as_ref().is_some_and(|it| now >= it.until);
    if is_over {
        s.view_modes.said = None;
    }
    is_over
}

/// The action over the window. It takes no presses: what is under it works.
pub fn overlay(s: &State) -> Option<El> {
    let said = s.view_modes.said.as_ref()?;
    let look = &s.look;
    let title = text(said.title.clone())
        .font(TITLE)
        .color(look.popup_text());
    let keys = said
        .keys
        .clone()
        .map(|keys| text(keys).font(KEYS).color(look.muted()));
    let card = surface::card(look.popup(), look)
        .key(SAID_ID)
        .role("status")
        .label(match &said.keys {
            Some(keys) => format!("{} {keys}", said.title),
            None => said.title.clone(),
        })
        .instant_changes()
        .child(
            row()
                .px(20.)
                .py(12.)
                .gap(16.)
                .center_y()
                .child(title)
                .children(keys),
        );
    let layer = row()
        .key("presentation-assistant-layer")
        .pin(Some(0.), None, Some(0.), Some(BOTTOM))
        .justify_center()
        .child(card);
    Some(layer)
}
