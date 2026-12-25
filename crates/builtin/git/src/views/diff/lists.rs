//! The lists of the bar of a difference (G19, G48, docs/decisions/0198): Ignore Differences, and the one of the gear with
//! how the differences are drawn. A line of a list is a value of a setting of the plugin: the window marks the one that
//! is on and writes the one that is chosen, and the open differences read it as they read a change of their files.

use std::{cell::Cell, rc::Rc};

use rune::{El, Tx, TxHandler, row};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    values::Value,
};
use webcyclone_view_api::{Glyph, Look, MenuLine};

use super::{Core, Inner};
use crate::{
    diff::{
        commands::{COLLAPSE_UNCHANGED, IGNORE_DIFFERENCES, SHOW_OPTIONS},
        options::{self, CONTEXTS},
    },
    views::parts::{Picture, SMALL_PICTURE, Tool, small},
};

/// Where the buttons of the two lists are, `[x, y, width, height]` in the window.
#[derive(Default)]
pub(super) struct Places {
    ignore: Cell<[f32; 4]>,
    options: Cell<[f32; 4]>,
}

impl Places {
    fn of(&self, command: &str) -> &Cell<[f32; 4]> {
        match command {
            IGNORE_DIFFERENCES => &self.ignore,
            _ => &self.options,
        }
    }
}

impl Core {
    /// Opens a list under its button.
    pub(super) fn open_list(&self, command: &str) {
        let inner = self.inner.borrow();
        let Some(host) = inner.given.host.clone() else {
            return;
        };
        let lines = match command {
            IGNORE_DIFFERENCES => inner.ignores(),
            _ => inner.options_of_the_view(),
        };
        drop(inner);
        let [x, y, _, height] = self.lists.of(command).get();
        host.open_menu((x, y + height), lines);
    }
}

/// A line that gives a setting a value.
fn choice(setting: &str, value: Value, title: String) -> MenuLine {
    MenuLine::Choice {
        setting: setting.into(),
        value,
        title,
    }
}

impl Inner {
    /// What is no difference (GT-137).
    fn ignores(&self) -> Vec<MenuLine> {
        let choices = options::ignores().map(|(value, title)| {
            let title = self.given.text(title);
            choice(options::IGNORE, Value::Text(value.into()), title)
        });
        choices.collect()
    }

    /// The list of the gear (GT-138, GT-139).
    fn options_of_the_view(&self) -> Vec<MenuLine> {
        let highlightings = options::highlightings().map(|(value, title)| {
            let title = self.given.text(title);
            choice(options::HIGHLIGHTING, Value::Text(value.into()), title)
        });
        let contexts = CONTEXTS
            .map(|lines| choice(options::CONTEXT, Value::Integer(lines), lines.to_string()));
        let submenu = |name: &str, title: &str, lines: Vec<MenuLine>| MenuLine::Submenu {
            name: name.into(),
            title: self.given.text(title),
            lines,
        };
        // A switch that is on is turned off by its line, and the other way.
        let switch = |setting: &str, title: &str| MenuLine::Switch {
            setting: setting.into(),
            title: self.given.text(title),
        };
        vec![
            submenu(
                "highlighting",
                "diff.options.highlighting",
                highlightings.collect(),
            ),
            submenu("context", "diff.options.context", contexts.into()),
            MenuLine::Item {
                command: COLLAPSE_UNCHANGED.into(),
                title: self.given.text("commands.diff-collapse-unchanged"),
                available: true,
            },
            MenuLine::Separator,
            switch(options::WRAPS, "diff.options.wraps"),
            switch(options::WHITESPACE, "diff.options.whitespace"),
            switch(options::NUMBERS, "diff.options.numbers"),
            MenuLine::Separator,
            switch(options::NEXT_FILE_AFTER_LAST, "diff.options.next-file"),
        ]
    }
}

/// The button of Ignore Differences: it says what is ignored now.
pub(super) fn ignore_button(core: &Rc<Core>, inner: &Inner, look: &Look, press: TxHandler) -> El {
    let given = &inner.given;
    let says = options::title_of(inner.options.ignore);
    let says = given.text(says);
    let title = given.text("commands.diff-ignore-differences");
    let arrow = given.glyph_of(Glyph::Expanded, SMALL_PICTURE, look, Some(look.muted()));
    let button = row()
        .key(IGNORE_DIFFERENCES)
        .role("button")
        .label(format!("{title}: {says}"))
        .help(given.tooltip(&title, IGNORE_DIFFERENCES))
        .h(24.)
        .px(6.)
        .gap(4.)
        .center_y()
        .shrink_by(0.)
        .radius(6.)
        .focusable(true)
        .keyboard_focus_only()
        .hover(look.button_hover())
        .child(small(says, look.text()).nowrap().a11y_hidden())
        .child(arrow.a11y_hidden())
        .on_press(press);
    placed(core, IGNORE_DIFFERENCES, button)
}

/// The gear.
pub(super) fn options_button(core: &Rc<Core>, inner: &Inner, look: &Look, press: TxHandler) -> El {
    let title = inner.given.text("commands.diff-options");
    let tool = Tool {
        key: SHOW_OPTIONS,
        command: SHOW_OPTIONS,
        title: &title,
        picture: Picture::Icon(Icon::Action(ActionIcon::Settings)),
        enabled: true,
        on: None,
    };
    placed(core, SHOW_OPTIONS, tool.in_bar(&inner.given, look, press))
}

/// A button that remembers where it is.
fn placed(core: &Rc<Core>, command: &'static str, button: El) -> El {
    let core = core.clone();
    button.on_layout_any(move |place, tx: &mut Tx| {
        core.lists.of(command).set(place);
        tx.live_only();
    })
}
