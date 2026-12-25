//! View Options of the window Problems (N41, NV-102, docs/decisions/0184): which problems it shows, in which order and in
//! which groups, and whether the editor goes after the selected one. Each is a setting, so the choice stays, and the
//! button of the title opens a menu of them.

use std::time::{Duration, Instant};

use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        commands::{Argument, Command},
        diagnostics::{Diagnostic, Severity},
        languages::Location,
        manifest::Contribution,
        settings::{Setting, SettingChoice},
        values::{Value, ValueKind},
    },
};

use super::{ProblemsWindow, tree};
use crate::{
    editor::{
        Editor,
        code_view::{
            menu::{Line, Menu, Place, choice, switch},
            settings,
        },
        language::windows::{PROBLEMS_WINDOW, Shared},
        plugin::PATH,
        tabs::preview,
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
pub const FOLLOWED: &str = "editor.problems-autoscroll";

const BY_PLACE: &str = "place";
const BY_SEVERITY: &str = "severity";
const BY_NAME: &str = "name";

/// How long a problem that was selected waits for its file.
const OPENS_WITHIN: Duration = Duration::from_secs(5);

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
    /// Autoscroll to Source.
    pub followed: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            errors: true,
            warnings: true,
            notes: true,
            grouped: false,
            order: Order::Place,
            followed: false,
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
            followed: is_on(FOLLOWED),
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
        setting(FOLLOWED, false, "editor.problems.settings.autoscroll"),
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
        Line::Separator,
        switch(
            s,
            t!("editor.problems.options.autoscroll").into_owned(),
            FOLLOWED,
        ),
    ];
    let place = Place::Under(action_key(PROBLEMS_WINDOW, VIEW_OPTIONS));
    s.editor.parts.code_view.menu = Some(Menu::new(place, lines));
}

/// A problem that was selected in the window, until its file is in front.
pub struct ToShow {
    place: Location,
    since: Instant,
}

impl ProblemsWindow {
    /// A row was selected: with Autoscroll to Source the editor shows the place, as a preview, and the keys stay in the
    /// window.
    pub fn selected(&self, id: &str, shared: &Shared) {
        let place = id.strip_prefix(tree::PROBLEM).and_then(tree::place);
        let mut state = self.state();
        state.to_show = None;
        let Some(place) = place.filter(|_| state.options.followed) else {
            return;
        };
        let path = Argument::new(PATH, place.path.as_str());
        state.to_show = Some(ToShow {
            place,
            since: Instant::now(),
        });
        drop(state);
        if let Ok(call) = shared.calls.run_command(preview::COMMAND, vec![path]) {
            shared.runtime.spawn(Box::pin(async move {
                let _ = call.await;
            }));
        }
    }
}

/// The start of a frame: the settings of a person reach the window, and the place of the selected problem the text.
/// Whether the text moved.
pub fn follow(editor: &mut Editor) -> bool {
    let Some(link) = &editor.link else {
        return false;
    };
    let options = Options::of(&link.settings);
    let front = editor.front().map(|tab| tab.id);
    let name = editor.front().map(|tab| &tab.name);
    let mut state = link.windows.problems.state();
    let is_new = std::mem::replace(&mut state.options, options) != options;
    state
        .to_show
        .take_if(|shown| shown.since.elapsed() > OPENS_WITHIN);
    let shown = state
        .to_show
        .take_if(|shown| Some(&shown.place.path) == name);
    drop(state);
    if is_new {
        super::refresh(&link.windows);
    }
    let (Some(id), Some(shown)) = (front, shown) else {
        return false;
    };
    crate::editor::place_the_caret(editor, id, shown.place.range);
    true
}
