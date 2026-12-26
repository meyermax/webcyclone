//! What the views of the plugin draw alike (docs/decisions/0163): the buttons of a bar, the box of a flag of three
//! states, a text of the resources.

use std::rc::Rc;

use rune::{Color, El, TextStyle, TxHandler, el, row, text};
use webcyclone_plugin_api::{icons::Icon, texts::Message, themes::ColorRole};
use webcyclone_view_api::{Glyph, Look, Measures, Texts, ViewHost};

use super::with;
use crate::{commit::Check, log::ChangeKind};

/// The size of the pictures of a bar, and of its small text.
pub(super) const PICTURE: f32 = 16.;
pub(super) const SMALL_TEXT: f32 = 12.;
/// The picture of a mark in a box and beside a line.
pub(super) const SMALL_PICTURE: f32 = 12.;
/// The side of a button of a bar.
const BUTTON: f32 = 24.;

/// The height of a row that is `own` high: lower in Compact Mode, as the trees of the core (U14). A row of two lines gives
/// up twice as much.
pub(super) fn row_height(look: &Look, own: f32) -> f32 {
    let less = Measures::REGULAR.row - look.measures().row;
    match own > Measures::REGULAR.row {
        true => own - 2. * less,
        false => own.min(look.measures().row),
    }
}

/// The height of a bar that is `own` high: in Compact Mode it gives up what the title of a tool window does.
pub(super) fn bar_height(look: &Look, own: f32) -> f32 {
    own - (Measures::REGULAR.title - look.measures().title)
}
/// The width of a button of a bar with a picture of the contract, and the picture of the others ([`Tool::in_bar`]).
pub(super) const WIDE_BUTTON: f32 = 32.;
const GLYPH: f32 = 14.;
/// The same of the lower buttons over the files of a commit ([`Tool::in_low_bar`]): the height, the width with a picture
/// of the contract, that picture, and the picture of the others.
const LOW_BUTTON: f32 = 20.;
const LOW_WIDE_BUTTON: f32 = 22.;
const LOW_ICON: f32 = 14.;
const LOW_GLYPH: f32 = 12.;
/// The side of the box of a flag, and of one beside the lines of a difference.
pub(super) const BOX: f32 = 14.;
pub(super) const SMALL_BOX: f32 = 12.;

/// The ring around a field while the person writes in it: `focus_within_ring(2., 0., ring(look))`, as the fields of the core
/// have.
pub(super) fn ring(look: &Look) -> Color {
    look.color(ColorRole::FocusBorder).alpha(0.5)
}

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

    /// What scrolls with the bar of the window beside it (E18).
    pub(super) fn scroll_bar(&self, viewport: El, sideways: bool, look: &Look) -> El {
        match &self.host {
            Some(host) => host.scroll_bar(viewport, sideways, look),
            None => viewport,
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
        let side = BUTTON - (Measures::REGULAR.title_button - look.measures().title_button);
        let mut button = row()
            .key(self.key)
            .role("button")
            .label(self.title.to_owned())
            .help(self.tooltip)
            .size(side, side)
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

    /// [`Tool::in_bar`] with a picture of its own.
    pub(super) fn in_bar(self, width: f32, look: &Look, press: TxHandler) -> El {
        let (enabled, is_on) = (self.enabled, self.on == Some(true));
        let button = self.draw(look, press).w(width);
        match (enabled, is_on) {
            (true, true) => button.fill(look.button_on()).hover(look.button_on()),
            (true, false) => button.hover(look.button_hover()),
            // What is on and cannot be turned off by itself — the layout that is shown — is only pale.
            (false, _) => button.fill(Color::TRANSPARENT),
        }
    }
}

/// The picture of a button: an icon of the contract, or one of the interface where the contract has none
/// (docs/decisions/0143).
#[derive(Clone)]
pub(super) enum Picture {
    Icon(Icon),
    /// An icon of the contract in the color of the text of its button.
    Tinted(Icon),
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
                Picture::Icon(icon) | Picture::Tinted(icon) => given.icon(icon, look, color),
                // A picture of Lucide has the size of `main`; the ones drawn for WebCyclone are drawn for 16 points.
                Picture::Glyph(Glyph::Compare) => {
                    given.glyph_of(Glyph::Compare, GLYPH, look, color)
                }
                Picture::Glyph(glyph) => given.glyph(*glyph, look, color),
            },
            enabled: self.enabled,
            on: self.on,
        };
        button.draw(look, press)
    }

    /// The button as the bars of Commit, of the shelf and of a difference have it in `main` (RS-12, docs/decisions/0173): an
    /// icon of the contract keeps its own gray, whether the button can be pressed or not, in a wide button; a picture of
    /// the interface is smaller, has the color of the text and is pale when nothing can be done.
    pub(super) fn in_bar(self, given: &Given, look: &Look, press: TxHandler) -> El {
        self.of_size(given, look, press, [WIDE_BUTTON, PICTURE, BUTTON, GLYPH])
    }

    /// The same button, lower: the bar over the files of a commit has it.
    pub(super) fn in_low_bar(self, given: &Given, look: &Look, press: TxHandler) -> El {
        let sizes = [LOW_WIDE_BUTTON, LOW_ICON, LOW_BUTTON, LOW_GLYPH];
        self.of_size(given, look, press, sizes).h(LOW_BUTTON)
    }

    /// `sizes`: the width of a button with a picture of the contract and that picture, the same of the others.
    fn of_size(self, given: &Given, look: &Look, press: TxHandler, sizes: [f32; 4]) -> El {
        let [wide, icon_size, narrow, glyph_size] = sizes;
        let color = Some(button_color(look, self.enabled));
        let (picture, width) = match &self.picture {
            Picture::Icon(icon) => (given.icon_of(icon, icon_size, look, None), wide),
            Picture::Tinted(icon) => (given.icon_of(icon, icon_size, look, color), wide),
            Picture::Glyph(glyph) => (given.glyph_of(*glyph, glyph_size, look, color), narrow),
        };
        let button = Button {
            key: self.key,
            title: self.title,
            tooltip: given.tooltip(self.title, self.command),
            picture,
            enabled: self.enabled,
            on: self.on,
        };
        button.in_bar(width, look, press)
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

/// The color of a file by what a commit did to it, and the key of the words that a reader of the screen hears.
pub(super) fn of_change(kind: ChangeKind) -> (ColorRole, &'static str) {
    match kind {
        ChangeKind::Added => (ColorRole::VcsAdded, "log.change.added"),
        ChangeKind::Modified => (ColorRole::VcsModified, "log.change.modified"),
        ChangeKind::Deleted => (ColorRole::VcsDeleted, "log.change.deleted"),
        ChangeKind::Renamed => (ColorRole::VcsRenamed, "log.change.renamed"),
        ChangeKind::Copied => (ColorRole::VcsAdded, "log.change.copied"),
    }
}

/// The box of a flag of three states, `side` points square, dim when it cannot be changed. The one who draws it gives it
/// its key, its name and what a press does.
pub(super) fn flag(given: &Given, check: Check, enabled: bool, side: f32, look: &Look) -> El {
    let mark = match check {
        Check::Checked => Some(Glyph::Check),
        Check::Partial => Some(Glyph::Minus),
        Check::Unchecked => None,
    };
    let mut shown = row().size(side, side).center().radius(4.);
    shown = match mark {
        Some(mark) => {
            let color = Some(look.on_accent());
            let mark = given.glyph_of(mark, SMALL_PICTURE, look, color);
            shown.fill(look.accent()).child(mark.a11y_hidden())
        }
        None => shown.border(1., look.field_border()),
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
