//! View Options of the window Problems (N41, NV-102, docs/decisions/0184): which problems it shows, in which order and in
//! which groups. Each is a setting, so the choice stays, and the
//! button of the title opens a menu of them.

use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        commands::Command,
        diagnostics::{Diagnostic, Severity},
        manifest::Contribution,
        settings::{Setting, SettingChoice},
        values::{Value, ValueKind},
    },
};

use super::tree;
use crate::{
    editor::{
        Editor,
        code_view::{
            menu::{Line, Menu, Place, choice, switch},
            settings,
        },
        language::windows::PROBLEMS_WINDOW,
    },
    tool_windows::action_key,
    window::State,
};

/// Opens the menu.
pub const VIEW_OPTIONS: &str = "editor.problems-view-options";

pub const ERRORS: &str = "editor.problems-errors";
pub const WARNINGS: &str = "editor.problems-warnings";
pub const NOTES: &str = "editor.problems-notes";
pub const GROUPED: &str = "editor.problems-by-severity";
pub const ORDER: &str = "editor.problems-order";

const BY_PLACE: &str = "place";
const BY_SEVERITY: &str = "severity";
const BY_NAME: &str = "name";

/// The order of the problems of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    /// As they are in the text.
    #[default]
    Place,
    Severity,
    /// By what they say.
    Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub errors: bool,
    pub warnings: bool,
    /// The weak warnings.
    pub notes: bool,
    pub grouped: bool,
    pub order: Order,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            errors: true,
            warnings: true,
            notes: true,
            grouped: false,
            order: Order::Place,
        }
    }
}

impl Options {
    fn of(settings: &SettingsStore) -> Self {
        let is_on = |key| settings::is_on(settings, key);
        Self {
            errors: is_on(ERRORS),
            warnings: is_on(WARNINGS),
            notes: is_on(NOTES),
            grouped: is_on(GROUPED),
            order: match settings::choice(settings, ORDER).as_str() {
                BY_SEVERITY => Order::Severity,
                BY_NAME => Order::Name,
                _ => Order::Place,
            },
        }
    }

    pub fn shows(&self, severity: Severity) -> bool {
        match severity {
            Severity::Error => self.errors,
            Severity::Warning => self.warnings,
            Severity::Information => self.notes,
            Severity::Hint => false,
        }
    }

    /// Puts the problems of a file, which are in the order of the text, in the one of the window.
    pub fn sort(&self, found: &mut [Diagnostic]) {
        match self.order {
            Order::Place => {}
            Order::Severity => found.sort_by_key(|problem| tree::severity_order(problem.severity)),
            Order::Name => found.sort_by_cached_key(|problem| problem.message.to_lowercase()),
        }
    }
}

pub fn contributions() -> Vec<Contribution> {
    let setting = |key: &str, default: bool, description_key: &str| {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(default),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    };
    let order = |(value, title_key): (&str, &str)| SettingChoice {
        value: value.into(),
        title_key: title_key.into(),
    };
    let orders = [
        (BY_PLACE, "editor.problems.options.by_place"),
        (BY_SEVERITY, "editor.problems.options.by_severity"),
        (BY_NAME, "editor.problems.options.by_name"),
    ];
    vec![
        setting(ERRORS, true, "editor.problems.settings.errors"),
        setting(WARNINGS, true, "editor.problems.settings.warnings"),
        setting(NOTES, true, "editor.problems.settings.notes"),
        setting(GROUPED, false, "editor.problems.settings.by_severity"),
        Setting {
            key: ORDER.into(),
            kind: ValueKind::Text,
            default: Value::Text(BY_PLACE.into()),
            description_key: "editor.problems.settings.order".into(),
            choices: orders.map(order).into(),
            program: false,
        }
        .into(),
        Command {
            id: VIEW_OPTIONS.into(),
            title_key: "editor.problems.commands.view_options".into(),
            condition: Some(format!("tool-window == {PROBLEMS_WINDOW}")),
            parameters: Vec::new(),
        }
        .into(),
    ]
}

/// The menu under the button of the title.
pub fn open(s: &mut State) {
    let lines = vec![
        Line::Title(t!("editor.problems.options.show").into_owned()),
        switch(s, t!("editor.problems.options.errors").into_owned(), ERRORS),
        switch(
            s,
            t!("editor.problems.options.warnings").into_owned(),
            WARNINGS,
        ),
        switch(s, t!("editor.problems.options.notes").into_owned(), NOTES),
        Line::Separator,
        switch(
            s,
            t!("editor.problems.options.grouped").into_owned(),
            GROUPED,
        ),
        Line::Separator,
        Line::Title(t!("editor.problems.options.sort").into_owned()),
        choice(
            s,
            t!("editor.problems.options.by_place").into_owned(),
            ORDER,
            BY_PLACE,
        ),
        choice(
            s,
            t!("editor.problems.options.by_severity").into_owned(),
            ORDER,
            BY_SEVERITY,
        ),
        choice(
            s,
            t!("editor.problems.options.by_name").into_owned(),
            ORDER,
            BY_NAME,
        ),
    ];
    let place = Place::Under(action_key(PROBLEMS_WINDOW, VIEW_OPTIONS));
    s.editor.parts.code_view.menu = Some(Menu::new(place, lines));
}

/// The start of a frame: the settings of a person reach the window.
pub fn follow(editor: &Editor) {
    let Some(link) = &editor.link else {
        return;
    };
    let options = Options::of(&link.settings);
    let was = std::mem::replace(&mut link.windows.problems.state().options, options);
    if was != options {
        super::refresh(&link.windows);
    }
}
