//! When the menu of a window is made again (U41, docs/decisions/0191). The system makes all of its items anew each time,
//! so that happens only when one of them changed: the keymap, a plugin with its commands, where the focus is, what a
//! command turned, the open and the last projects.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use rune::Tx;
use webcyclone_core::{Change, ContextKeys, Keymap, Registry, SettingChange};

use super::{Facts, Item, Of, items};
use crate::{
    bell::{Inbox, forward},
    editor::{
        carets,
        code_view::{breadcrumbs, hints, margin, settings, sticky, vision, whitespaces, wraps},
        status::indents,
        tabs::preview,
    },
    navigation_bar,
    own_menus::{self, Own},
    palettes,
    projects::{Program, WindowKind},
    shell::{power, status_widgets, title_menu},
    view_modes::{self, Mode, assistant},
    window::State,
};

/// What the window hears of the things its menu is made of, and how it made the menu last.
#[derive(Default)]
pub struct Follow {
    items: Option<Vec<Item>>,
    made_of: Option<MadeOf>,
    /// Of the project of the window, from the first menu with it on.
    heard: Option<Heard>,
}

struct Heard {
    registry: Inbox<Change>,
    settings: Inbox<SettingChange>,
}

/// What is looked at in each poll: it is cheap to compare.
struct MadeOf {
    of: Of,
    keymap: Arc<Keymap>,
    context: ContextKeys,
    is_full_screen: bool,
    has_others: bool,
    recent: Vec<PathBuf>,
    names: Vec<(PathBuf, String)>,
    now: [bool; 5],
}

impl MadeOf {
    fn is_as(&self, other: &Self) -> bool {
        self.of == other.of
            && Arc::ptr_eq(&self.keymap, &other.keymap)
            && self.context.has_the_keys_of(&other.context)
            && (self.is_full_screen, self.has_others) == (other.is_full_screen, other.has_others)
            && self.now == other.now
            && self.recent == other.recent
            && self.names == other.names
    }
}

/// The commands that turn what the window or the tab in front has itself, in the order of [`now`].
const OF_THE_WINDOW: [&str; 5] = [
    wraps::TOGGLE,
    carets::COLUMN_MODE,
    view_modes::PRESENTATION,
    view_modes::DISTRACTION_FREE,
    view_modes::ZEN,
];

fn now(s: &State) -> [bool; 5] {
    let mode = s.view_modes.mode();
    [
        wraps::wraps_in_front(&s.editor),
        carets::is_in_columns(&s.editor),
        mode == Mode::Presentation,
        mode == Mode::DistractionFree,
        mode == Mode::Zen,
    ]
}

/// The commands that turn a setting which is on or off.
const SWITCHES: [(&str, &str); 9] = [
    (whitespaces::TOGGLE, whitespaces::WHITESPACES),
    (margin::TOGGLE_INDENT_GUIDES, margin::INDENT_GUIDES),
    (sticky::TOGGLE, sticky::STICKY_LINES),
    (vision::TOGGLE, vision::VISION),
    (preview::TOGGLE, preview::SETTING),
    (status_widgets::TOGGLE, status_widgets::SHOWN_SETTING),
    (title_menu::TOGGLE_TOOLBAR, own_menus::TOOLBAR_SHOWN),
    (power::TOGGLE, power::SETTING),
    (assistant::TOGGLE, assistant::SETTING),
];

/// The ones that turn a setting with several choices, with the choice that is off.
const CHOICES: [(&str, &str, &str); 3] = [
    (
        margin::TOGGLE_LINE_NUMBERS,
        margin::LINE_NUMBERS,
        margin::HIDDEN,
    ),
    (
        breadcrumbs::TOGGLE,
        breadcrumbs::BREADCRUMBS,
        breadcrumbs::HIDDEN,
    ),
    (hints::TOGGLE, hints::HINTS, hints::NEVER),
];

/// The commands with a check mark, and whether it is there.
fn marks(s: &State, now: [bool; 5]) -> HashMap<&'static str, bool> {
    let mut marks: HashMap<&'static str, bool> = OF_THE_WINDOW.into_iter().zip(now).collect();
    if let Some(project) = &s.project {
        let of = &project.settings;
        let switches = SWITCHES.iter().chain(&indents::SWITCHES);
        marks.extend(switches.map(|(command, key)| (*command, settings::is_on(of, key))));
        let choices = CHOICES.iter();
        marks.extend(
            choices.map(|(command, key, off)| (*command, settings::choice(of, key) != *off)),
        );
        let place = settings::choice(of, navigation_bar::SETTING);
        let places = navigation_bar::PLACES.iter();
        marks.extend(places.map(|(command, of)| (*command, *of == place)));
    }
    marks
}

/// The commands that turn something the person goes on to work with, and whether it is on: not the modes, which change the
/// whole window.
pub(crate) fn of_commands(s: &State) -> HashMap<&'static str, bool> {
    let mut marks = marks(s, now(s));
    for mode in [
        view_modes::PRESENTATION,
        view_modes::DISTRACTION_FREE,
        view_modes::ZEN,
    ] {
        marks.remove(mode);
    }
    marks
}

/// Gives the system the menu of this window when it is not the one it has.
pub(in crate::projects) fn follow(s: &mut State, program: &Program, tx: &Tx) {
    let is_new = hear(s);
    let made_of = look(s, program, tx);
    let follow = &s.projects.menu;
    let is_same = follow
        .made_of
        .as_ref()
        .is_some_and(|known| known.is_as(&made_of));
    if is_same && !is_new {
        return;
    }
    let process = program.process();
    let registry: &Registry = match &s.project {
        Some(project) => &project.registry,
        None => &process.registry,
    };
    let items = items(&Facts {
        of: made_of.of,
        is_full_screen: made_of.is_full_screen,
        has_others: made_of.has_others,
        keymap: &made_of.keymap,
        registry,
        context: &made_of.context,
        marks: &marks(s, made_of.now),
        recent: &made_of.recent,
        names: &made_of.names,
        own: &s
            .project
            .as_ref()
            .map(|project| Own::of(&project.settings))
            .unwrap_or_default(),
    });
    if s.projects.menu.items.as_ref() != Some(&items) {
        program.0.windows.set_menu(&s.projects.key, items.clone());
        s.projects.menu.items = Some(items);
    }
    s.projects.menu.made_of = Some(made_of);
}

/// Whether the commands or the settings changed since the last time.
fn hear(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let heard = s.projects.menu.heard.get_or_insert_with(|| {
        let runtime = &*project.runtime;
        Heard {
            registry: forward(runtime, &s.bell, project.registry.subscribe(), |changes| {
                Box::pin(changes.next())
            }),
            settings: forward(runtime, &s.bell, project.settings.subscribe(), |changes| {
                Box::pin(changes.next())
            }),
        }
    });
    let registry = heard.registry.drain();
    let settings = heard.settings.drain();
    !registry.is_empty() || !settings.is_empty()
}

fn look(s: &State, program: &Program, tx: &Tx) -> MadeOf {
    let (keymap, context) = match &s.project {
        Some(project) => (project.keymap.keymap(), palettes::place_keys(s, tx)),
        None => (program.process().keymap.keymap(), ContextKeys::default()),
    };
    let key = &s.projects.key;
    let open = program.open_projects();
    let own = open.iter().find(|open| open.key == *key);
    let (mut recent, _) = program.recent();
    recent.retain(|root| own.is_none_or(|own| own.root != *root));
    MadeOf {
        of: match (s.projects.kind, s.project.is_some()) {
            (WindowKind::Welcome, _) => Of::Welcome,
            (WindowKind::Project, true) => Of::Project,
            (WindowKind::Project, false) => Of::Waiting,
        },
        keymap,
        context,
        is_full_screen: program.0.windows.is_full_screen(key),
        has_others: open.iter().any(|open| open.key != *key),
        recent,
        names: program.names(),
        now: now(s),
    }
}
