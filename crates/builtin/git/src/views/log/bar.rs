//! The bar of the filters of the log (UI-26, docs/decisions/0151, 0167): the field "Text or hash" with its buttons `.*`
//! and `Cc`, the filters Branch, User, Date and Paths — each shows its list of the core, and has a "×" while something is
//! chosen —, Refresh, and what the log is at in words. Every button is a command of the registry (UI-4).
//!
//! In a narrow window the field gives its room up first, down to its least, then the names of what was chosen and the
//! words at the right are cut; the buttons themselves stay.

use std::rc::Rc;

use rune::{
    El, Key, KeyEvent, KeyHandler, TextEdit, TextStyle, Tx, TxHandler, el, row, text, text_input,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
};
use webcyclone_view_api::{Glyph, Look, Says as _, UI_TEXT_SIZE};

use super::{
    super::parts::{Given, SMALL_TEXT, bar_height},
    BAR, Log, Spot, button, glyph, icon,
    model::{Model, Problem, Status},
};
use crate::{
    branch_tree::shown_filter,
    branches_together::{OTHER_SIDE, other_side},
    log::{
        DateFilter, Filter,
        commands::{
            CHOOSE_BRANCH, CHOOSE_DATE, CHOOSE_PATHS, CHOOSE_ROOT, CHOOSE_USER, REFRESH,
            RESET_BRANCH, RESET_DATE, RESET_PATHS, RESET_ROOT, RESET_USER, TOGGLE_MATCH_CASE,
            TOGGLE_REGEX, VIEW_OPTIONS,
        },
        select::shown_values,
    },
};

/// The key of the field "Text or hash".
pub const SEARCH: &str = "git-log-search";
/// The key of the line that says how many commits there are.
pub const STATUS: &str = "git-log-status";
pub const REFRESH_BUTTON: &str = "git-log-refresh";
pub const OPTIONS_BUTTON: &str = "git-log-options";
pub const OTHER_SIDE_BUTTON: &str = "git-log-other-side";

/// The key of the button of a filter by the command that shows its list, and the one of its "×".
pub fn filter_key(choose: &str) -> String {
    format!("git-log-filter:{choose}")
}
pub fn reset_key(reset: &str) -> String {
    format!("git-log-reset:{reset}")
}

const FIELD: f32 = 240.;
const FIELD_LEAST: f32 = 120.;
const FIELD_HEIGHT: f32 = 24.;
/// The widest the name of what was chosen gets, and the least that is left of a button.
const FILTER: f32 = 220.;
const FILTER_LEAST: f32 = 40.;
/// How much more of their width give up the field, and after it a filter with a value, than the names of the others: a
/// part of a point is enough to cut a word, and a long range of commits says enough by its start.
const FIELD_YIELDS: f32 = 1_000_000.;
const VALUE_YIELDS: f32 = 1000.;

pub(super) fn view(
    log: &Rc<Log>,
    given: &Given,
    filter: &Filter,
    search: &TextEdit,
    look: &Look,
) -> El {
    let branch = filter.branch.as_deref().map(shown_filter);
    let date = filter.date.map(|date| date_label(given, date));
    // Only a project with several repositories has something to choose (G51).
    let of_the_roots = {
        let model = log.model.borrow();
        let chosen = filter.root.as_ref().map(|place| {
            let root = model.roots.iter().find(|root| root.place == *place);
            root.map_or_else(|| place.clone(), |root| root.name.clone())
        });
        (model.roots.len() > 1 && !log.is_of_a_file()).then_some(Chosen {
            title: "log.filter.root-button",
            with_value: "log.filter.root",
            value: chosen,
            choose: CHOOSE_ROOT,
            reset: RESET_ROOT,
        })
    };
    let filters = [
        Chosen {
            title: "log.filter.branch-button",
            with_value: "log.filter.branch",
            value: branch,
            choose: CHOOSE_BRANCH,
            reset: RESET_BRANCH,
        },
        Chosen {
            title: "log.filter.user-button",
            with_value: "log.filter.author",
            value: filter.author.as_deref().map(shown_values),
            choose: CHOOSE_USER,
            reset: RESET_USER,
        },
        Chosen {
            title: "log.filter.date-button",
            with_value: "log.filter.date",
            value: date,
            choose: CHOOSE_DATE,
            reset: RESET_DATE,
        },
        Chosen {
            title: "log.filter.paths-button",
            with_value: "log.filter.paths",
            value: filter.path.as_deref().map(shown_values),
            choose: CHOOSE_PATHS,
            reset: RESET_PATHS,
        },
    ];
    // Two branches against each other: one side, then the other (GT-15).
    let compares = filter.branch.as_deref().and_then(other_side).is_some();
    let of_a_comparison = compares.then(|| {
        button(
            log,
            given,
            look,
            OTHER_SIDE_BUTTON,
            (OTHER_SIDE, "log.other-side"),
            (glyph(Glyph::Compare), true),
            None,
        )
    });
    let words = status(&log.model.borrow(), given);
    row()
        .key("git-log-bar")
        .role("toolbar")
        .label(given.text("log.bar"))
        .w_full()
        .h(bar_height(look, BAR))
        .shrink_by(0.)
        .min_w(0.)
        .px(8.)
        .gap(4.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .child(field(log, given, search, look))
        .children(of_the_roots.map(|filter| filter.draw(log, given, look)))
        .children(filters.map(|filter| filter.draw(log, given, look)))
        .children(of_a_comparison)
        .child(el().grow(1.).min_w(4.))
        .child(button(
            log,
            given,
            look,
            OPTIONS_BUTTON,
            (VIEW_OPTIONS, "log.look.title"),
            (icon(ActionIcon::Settings), true),
            None,
        ))
        .child(button(
            log,
            given,
            look,
            REFRESH_BUTTON,
            (REFRESH, "log.refresh"),
            (icon(ActionIcon::Refresh), true),
            None,
        ))
        .child(
            text(words.clone())
                .key(STATUS)
                .role("status")
                .label(words.clone())
                .help(words)
                .color(look.muted())
                .truncate()
                .min_w(0.)
                .shrink_by(FIELD_YIELDS),
        )
}

/// What the log is at: how many commits, or what is wrong.
pub(super) fn status(model: &Model, given: &Given) -> String {
    let count = |key: &str, count: usize| Message::new(key).with("count", count.to_string());
    let reason = |key: &str, reason: String| Message::new(key).with("reason", reason);
    given.message(&match model.status() {
        Status::Problem(Problem::NoRepository) => Message::new("log.no-repository"),
        Status::Problem(Problem::Failed(words)) => reason("log.failed", words),
        Status::Problem(Problem::WrongPattern(words)) => reason("log.wrong-pattern", words),
        Status::NotFound(commit) => Message::new("log.not-found").with("commit", commit),
        Status::Done(1) => Message::new("log.count-one"),
        Status::Loading(1) => Message::new("log.loading-one"),
        Status::Searching(1) => Message::new("log.searching-one"),
        Status::Done(commits) => count("log.count", commits),
        Status::Loading(commits) => count("log.loading", commits),
        Status::Searching(commits) => count("log.searching", commits),
    })
}

/// The field "Text or hash" with its picture, its "×" and its two buttons. Down goes into the commits.
fn field(log: &Rc<Log>, given: &Given, search: &TextEdit, look: &Look) -> El {
    let input = text_input(search, TextStyle::new(UI_TEXT_SIZE, 400.))
        .key(SEARCH)
        .label(given.text("log.search"))
        .placeholder(given.text("log.search"), look.muted())
        .single_line()
        .color(look.text());
    let input = match &given.host {
        Some(host) => host.field(SEARCH, input),
        None => input,
    };
    // The keys of a field are heard before the field only: the ones around it hear none while it has the focus.
    let keys = log.clone();
    let input =
        input.on_input_key_handler(KeyHandler::any(move |event: &KeyEvent, tx: &mut Tx| {
            if event.key != Key::Down {
                return false;
            }
            {
                let mut model = keys.model.borrow_mut();
                let row = model.selected.unwrap_or(0);
                model.choose(row);
            }
            keys.go_to(Spot::Commits, tx);
            true
        }));
    let (_, regex, match_case) = log.source.state().query();
    let search_icon = Icon::Action(ActionIcon::Search);
    let search_icon = given.icon(&search_icon, look, Some(look.muted()));
    let mut place = row()
        .key("git-log-search-place")
        .w(FIELD)
        .min_w(FIELD_LEAST)
        .shrink_by(FIELD_YIELDS)
        .h(FIELD_HEIGHT)
        .px(4.)
        .gap(4.)
        .center_y()
        .radius(6.)
        .fill(look.editor_card())
        .border(
            1.,
            match log.spot.get() {
                Spot::Search => look.accent(),
                _ => look.border(),
            },
        )
        .child(row().shrink_by(0.).child(search_icon).a11y_hidden())
        .child(row().grow(1.).min_w(0.).child(input.grow(1.).min_w(0.)));
    if !search.text.is_empty() {
        let clear = log.clone();
        let press = TxHandler::any(move |tx: &mut Tx| {
            clear.source.state().set_query("");
            clear.go_to(Spot::Search, tx);
        });
        place = place.child(cross(
            given,
            look,
            "git-log-search-clear",
            "log.clear",
            press,
        ));
    }
    let place = place
        .child(switch(log, given, look, TOGGLE_REGEX, regex))
        .child(switch(log, given, look, TOGGLE_MATCH_CASE, match_case));
    log.watch(Spot::Search, place)
}

/// A small "×" beside what it takes away.
pub(super) fn cross(given: &Given, look: &Look, key: &str, title: &str, press: TxHandler) -> El {
    let title = given.text(title);
    small_cross(given, look, key, title.clone(), title, press)
}

fn small_cross(
    given: &Given,
    look: &Look,
    key: &str,
    title: String,
    tooltip: String,
    press: TxHandler,
) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(title)
        .help(tooltip)
        .size(18., 18.)
        .shrink_by(0.)
        .center()
        .radius(4.)
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .hover(look.hover())
        .child(
            given
                .glyph(Glyph::Clear, look, Some(look.muted()))
                .a11y_hidden(),
        )
        .on_press(press)
}

/// A button of the field, `.*` or `Cc`: a press leaves the focus in the field.
fn switch(log: &Rc<Log>, given: &Given, look: &Look, command: &'static str, on: bool) -> El {
    let (label, title) = match command {
        TOGGLE_REGEX => (".*", "log.regex"),
        _ => ("Cc", "log.match-case"),
    };
    let title = given.text(title);
    let button = row()
        .key(command)
        .role("button")
        .label(title.clone())
        .help(given.tooltip(&title, command))
        .size(22., 18.)
        .shrink_by(0.)
        .center()
        .radius(4.)
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .says_checked(on)
        .child(
            text(label)
                .font(TextStyle::new(SMALL_TEXT, 500.))
                .color(if on { look.accent() } else { look.muted() })
                .a11y_hidden(),
        )
        .on_press(log.command(command, None));
    match on {
        true => button.fill(look.selected_row()),
        false => button.hover(look.hover()),
    }
}

/// A filter of the bar: "Branch" with an arrow while nothing is chosen, "Branch: main" with its "×" while something is.
struct Chosen {
    title: &'static str,
    with_value: &'static str,
    value: Option<String>,
    choose: &'static str,
    reset: &'static str,
}

impl Chosen {
    fn draw(self, log: &Rc<Log>, given: &Given, look: &Look) -> El {
        let title = given.text(self.title);
        let label = match &self.value {
            Some(value) => {
                given.message(&Message::new(self.with_value).with("name", value.as_str()))
            }
            None => title.clone(),
        };
        let is_chosen = self.value.is_some();
        let mut choose = row()
            .key(filter_key(self.choose))
            .role("button")
            .label(label.clone())
            .help(given.tooltip(&label, self.choose))
            .h(FIELD_HEIGHT)
            .min_w(0.)
            .shrink()
            .px(6.)
            .gap(2.)
            .center_y()
            .radius(6.)
            .focusable(true)
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .hover(look.hover())
            .child(
                text(label)
                    .color(look.text())
                    .truncate()
                    .min_w(0.)
                    .shrink()
                    .a11y_hidden(),
            )
            .on_press(log.command(self.choose, None));
        if !is_chosen {
            let arrow = given.glyph(Glyph::Expanded, look, Some(look.muted()));
            choose = choose.child(row().shrink_by(0.).child(arrow).a11y_hidden());
        }
        let mut plate = row()
            .min_w(FILTER_LEAST)
            .max_w(FILTER)
            .shrink_by(if is_chosen { VALUE_YIELDS } else { 1. })
            .center_y()
            .radius(6.)
            .child(choose);
        if is_chosen {
            let reset = Message::new("log.filter.reset").with("filter", title);
            let reset = given.message(&reset);
            let tooltip = given.tooltip(&reset, self.reset);
            let press = log.command(self.reset, None);
            let cross = small_cross(given, look, &reset_key(self.reset), reset, tooltip, press);
            plate = plate.fill(look.hover()).pr(4.).child(cross);
        }
        plate
    }
}

/// What the button Date says of a filter: "Last 7 Days", "2026-12-01 – 2026-12-15", "since 2026-12-01".
fn date_label(given: &Given, date: DateFilter) -> String {
    given.message(&match date {
        DateFilter::Last24Hours => Message::new("log.filter.last-24-hours"),
        DateFilter::Last7Days => Message::new("log.filter.last-7-days"),
        DateFilter::Last30Days => Message::new("log.filter.last-30-days"),
        DateFilter::Between { since, until } => match (since, until) {
            (Some(since), Some(until)) if since == until => {
                Message::new("log.filter.on-day").with("day", since.to_string())
            }
            (Some(since), Some(until)) => Message::new("log.filter.between")
                .with("since", since.to_string())
                .with("until", until.to_string()),
            (Some(since), None) => Message::new("log.filter.since").with("day", since.to_string()),
            (None, Some(until)) => Message::new("log.filter.until").with("day", until.to_string()),
            (None, None) => Message::new("log.filter.all-dates"),
        },
    })
}
