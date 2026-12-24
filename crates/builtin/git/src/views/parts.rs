//! What the views of the plugin draw alike (docs/decisions/0163): the buttons of a bar, the box of a flag of three
//! states, a text of the resources.

use std::rc::Rc;

use rune::{Color, El, TextStyle, TxHandler, el, row, text};
use webcyclone_plugin_api::{icons::Icon, texts::Message};
use webcyclone_view_api::{Glyph, Look, Texts, ViewHost};

use super::with;
use crate::commit::Check;

/// The size of the pictures of a bar, and of its small text.
pub(super) const PICTURE: f32 = 16.;
pub(super) const SMALL_TEXT: f32 = 12.;
/// The side of a button of a bar.
const BUTTON: f32 = 24.;
/// The side of the box of a flag.
const BOX: f32 = 14.;

/// What a view has from the window: the texts of its plugin and the host. Both come once the view is made.
#[derive(Clone, Default)]
pub(super) struct Given {
    pub(super) texts: Option<Texts>,
    pub(super) host: Option<Rc<dyn ViewHost>>,
}

impl Given {
    /// A text of the resources of the plugin.
    pub(super) fn text(&self, key: &str) -> String {
        match &self.texts {
            Some(texts) => texts(key),
            None => key.to_owned(),
        }
    }

    /// A message of the plugin: its text with its arguments.
    pub(super) fn message(&self, message: &Message) -> String {
        let arguments = message.arguments.iter();
        let arguments: Vec<(&str, String)> = arguments
            .map(|argument| (argument.name.as_str(), argument.value.clone()))
            .collect();
        with(self.text(&message.key), &arguments)
    }

    /// Runs a command as the person does with its keys.
    pub(super) fn run(&self, command: &str) {
        if let Some(host) = &self.host {
            host.run(command);
        }
    }

    pub(super) fn icon(&self, icon: &Icon, look: &Look, tint: Option<Color>) -> El {
        self.icon_of(icon, PICTURE, look, tint)
    }

    /// An icon of a size.
    pub(super) fn icon_of(&self, icon: &Icon, size: f32, look: &Look, tint: Option<Color>) -> El {
        match &self.host {
            Some(host) => host.icon(icon, size, look.dark, tint),
            None => el().size(size, size),
        }
    }

    pub(super) fn glyph(&self, glyph: Glyph, look: &Look, tint: Option<Color>) -> El {
        self.glyph_of(glyph, PICTURE, look, tint)
    }

    /// A glyph of a size.
    pub(super) fn glyph_of(&self, glyph: Glyph, size: f32, look: &Look, tint: Option<Color>) -> El {
        match &self.host {
            Some(host) => host.glyph(glyph, size, look.dark, tint),
            None => el().size(size, size),
        }
    }

    /// The title of a button with the keys of its command, as Find Action writes them.
    pub(super) fn tooltip(&self, title: &str, command: &str) -> String {
        let keys = self.host.as_ref().and_then(|host| host.shortcut(command));
        match keys {
            Some(keys) => format!("{title}  {keys}"),
            None => title.to_owned(),
        }
    }
}

/// The colors of the icons of a button that can be pressed, and of one that cannot.
pub(super) fn button_color(look: &Look, enabled: bool) -> Color {
    match enabled {
        true => look.text(),
        false => look.muted().alpha(0.5),
    }
}

/// A button of a bar: a picture, its title for a reader of the screen and under the pointer.
pub(super) struct Button<'a> {
    pub(super) key: &'a str,
    pub(super) title: &'a str,
    /// The title with the keys of the command ([`Given::tooltip`]).
    pub(super) tooltip: String,
    pub(super) picture: El,
    pub(super) enabled: bool,
    /// A switch that is on or off; `None`: not a switch.
    pub(super) on: Option<bool>,
}

impl Button<'_> {
    pub(super) fn draw(self, look: &Look, press: TxHandler) -> El {
        let mut button = row()
            .key(self.key)
            .role("button")
            .label(self.title.to_owned())
            .help(self.tooltip)
            .size(BUTTON, BUTTON)
            .focusable(self.enabled)
            .keyboard_focus_only()
            .center()
            .radius(6.)
            .child(self.picture.a11y_hidden());
        if let Some(on) = self.on {
            button = button.checked(on);
            if on {
                button = button.fill(look.selected_row());
            }
        }
        match self.enabled {
            true => button.hover(look.hover()).on_press(press),
            false => button.disabled(true),
        }
    }
}

/// The picture of a button: an icon of the contract, or one of the interface where the contract has none
/// (docs/decisions/0143).
#[derive(Clone)]
pub(super) enum Picture {
    Icon(Icon),
    Glyph(Glyph),
}

/// A button of a bar that runs a command of the registry (UI-4): its tooltip has the keys of the command.
pub(super) struct Tool<'a> {
    pub(super) key: &'a str,
    pub(super) command: &'a str,
    pub(super) title: &'a str,
    pub(super) picture: Picture,
    pub(super) enabled: bool,
    /// A switch that is on or off; `None`: not a switch.
    pub(super) on: Option<bool>,
}

impl Tool<'_> {
    pub(super) fn draw(self, given: &Given, look: &Look, press: TxHandler) -> El {
        let color = Some(button_color(look, self.enabled));
        let button = Button {
            key: self.key,
            title: self.title,
            tooltip: given.tooltip(self.title, self.command),
            picture: match &self.picture {
                Picture::Icon(icon) => given.icon(icon, look, color),
                Picture::Glyph(glyph) => given.glyph(*glyph, look, color),
            },
            enabled: self.enabled,
            on: self.on,
        };
        button.draw(look, press)
    }
}

/// A line between two groups of buttons of a bar.
pub(super) fn separator(look: &Look) -> El {
    el().w(1.).h(16.).mx(4.).fill(look.border())
}

/// A small text of a bar.
pub(super) fn small(words: impl Into<String>, color: Color) -> El {
    text(words.into())
        .font(TextStyle::new(SMALL_TEXT, 400.))
        .color(color)
}

/// The box of a flag of three states, dim when it cannot be changed. The one who draws it gives it its key, its name
/// and what a press does.
pub(super) fn flag(given: &Given, check: Check, enabled: bool, look: &Look) -> El {
    let mark = match check {
        Check::Checked => Some(Glyph::Check),
        Check::Partial => Some(Glyph::Minus),
        Check::Unchecked => None,
    };
    let mut shown = row().size(BOX, BOX).center().radius(3.);
    shown = match mark {
        // On the accent: the color of the card stands out on it in both themes.
        Some(mark) => shown.fill(look.accent()).child(
            given
                .glyph(mark, look, Some(look.editor_card()))
                .a11y_hidden(),
        ),
        None => shown.border(1., look.muted()),
    };
    match enabled {
        true => shown,
        false => shown.opacity(0.5),
    }
}

/// The state of a flag for a reader of the screen.
pub(super) fn checkbox(element: El, check: Check) -> El {
    let element = element.role("checkbox");
    match check {
        Check::Checked => element.checked(true),
        Check::Unchecked => element.checked(false),
        Check::Partial => element.checked_mixed(),
    }
}
