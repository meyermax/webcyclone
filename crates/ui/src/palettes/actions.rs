//! The rows of Find Action and of the tab Actions of Search Everywhere (U16, docs/decisions/0191): the commands with their
//! keys, their place in the menus and whether what they turn is on; before anything is typed the ones the person ran last;
//! with a query also the settings, which Enter turns in the list, and the pages of the settings window. A query with a slip
//! of the hand finds what it was meant to.

use std::{cmp::Reverse, collections::HashMap};

use rune::Tx;
use webcyclone_core::{
    ContextKeys,
    api::{
        commands::Command,
        icons::{ActionIcon, Icon},
        tool_windows::ToolWindow,
    },
    fuzzy_score,
};

use super::{Decor, Kind, Row, Tab, Target, find_actions, matched, slash};
use crate::{
    abbreviations, assign_keys,
    project::Project,
    projects::{
        Program,
        menu::{follow, table},
    },
    settings_window::listed,
    whose,
    window::State,
};

/// How many of the last actions are shown.
const SHOWN: usize = 10;
/// How many are kept.
pub(crate) const KEPT: usize = 30;
/// A shorter query is in the names of nearly all settings.
const LEAST: usize = 3;

/// What the window knows of the actions besides the registry.
pub(super) struct Known {
    /// The actions the person ran, the last one first.
    pub ran: Vec<String>,
    /// The commands that turn something, and whether it is on.
    pub marks: HashMap<&'static str, bool>,
}

impl Known {
    pub(super) fn of(s: &State) -> Self {
        Self {
            ran: ran(s),
            marks: follow::of_commands(s),
        }
    }
}

/// The actions the person ran from the lists, the last one first: of the whole program, when there is one.
fn ran(s: &State) -> Vec<String> {
    let program = s.projects.program.as_ref();
    program.map_or_else(|| s.palettes.ran.clone(), Program::actions)
}

/// The person ran an action from a list.
pub(super) fn remember(s: &mut State, command: &str) {
    match &s.projects.program {
        Some(program) => program.ran_action(command),
        None => put_first(&mut s.palettes.ran, command),
    }
}

/// Puts a command before the others, which it may be among.
pub(crate) fn put_first(ran: &mut Vec<String>, command: &str) {
    ran.retain(|known| known != command);
    ran.insert(0, command.to_owned());
    ran.truncate(KEPT);
}

/// The rows of a query.
pub(super) fn rows(
    query: &str,
    project: &Project,
    context: &ContextKeys,
    known: &Known,
) -> Vec<Row> {
    let windows = project.registry.all::<ToolWindow>();
    let shows_a_window = |command: &str| {
        let mut commands = windows.iter().map(|entry| &entry.value.toggle_command);
        commands.any(|toggle| toggle == command)
    };
    let say_more = |mut row: Row| {
        if let Target::Action(command) = &row.target {
            let place = match shows_a_window(command) {
                true => Some(rust_i18n::t!("find_action.tool_window").into_owned()),
                false => table::place_of(command),
            };
            let entry = project.registry.find::<Command>(command);
            let whose = entry.and_then(|entry| {
                whose::beside(&project.registry, entry.plugin.as_str(), &row.label)
            });
            let said: Vec<String> = place.into_iter().chain(whose).collect();
            row.detail = (!said.is_empty()).then(|| said.join(", "));
            row.decor.is_on = known.marks.get(command.as_str()).copied();
        }
        row
    };
    if query.trim().is_empty() {
        let all = find_actions("", project, context).into_iter();
        return with_the_last_ones(all.map(say_more).collect(), &known.ran);
    }
    let actions = find_actions(query, project, context);
    let settings = settings(query, project);
    let meant = abbreviations::meant(&project.settings, query);
    if actions.is_empty() && settings.is_empty() && meant.is_empty() {
        let mut meant: Vec<(u32, Row)> = find_actions("", project, context)
            .into_iter()
            .filter_map(|row| Some((slips(query, &row.label)?, row)))
            .collect();
        // Stable: the rest is by the titles.
        meant.sort_by_key(|(slips, _)| *slips);
        return meant.into_iter().map(|(_, row)| say_more(row)).collect();
    }
    let score = |row: &Row| fuzzy_score(query, &row.label).unwrap_or(0);
    let place = |row: &Row| match &row.target {
        Target::Action(command) => known.ran.iter().position(|ran| ran == command),
        _ => None,
    };
    let mut rows: Vec<Row> = actions.into_iter().map(say_more).chain(settings).collect();
    // The action of an abbreviation is above all the others, whatever its title is (UI-133).
    let is_meant = |row: &Row| match &row.target {
        Target::Action(command) => meant.contains(command),
        _ => false,
    };
    if !meant.is_empty() {
        rows.retain(|row| !is_meant(row));
        let all = find_actions("", project, context).into_iter();
        rows.extend(all.filter(|row| is_meant(row)).map(say_more));
    }
    // Of equal ones an action of the last ones first, then the other actions, then the settings.
    rows.sort_by_key(|row| {
        let place = place(row).unwrap_or(usize::MAX);
        (!is_meant(row), Reverse(score(row)), place)
    });
    rows
}

/// The actions of the last time before all the others, each part under its heading.
pub(super) fn with_the_last_ones(all: Vec<Row>, ran: &[String]) -> Vec<Row> {
    let place = |row: &Row| match &row.target {
        // An action that does nothing here would only take the place.
        Target::Action(command) if row.available => ran.iter().position(|ran| ran == command),
        _ => None,
    };
    let (mut last, mut others): (Vec<Row>, Vec<Row>) =
        all.into_iter().partition(|row| place(row).is_some());
    last.sort_by_key(place);
    others.extend(last.split_off(last.len().min(SHOWN)));
    others.sort_by(|row, other| row.label.cmp(&other.label));
    let Some(first) = last.first_mut() else {
        return others;
    };
    first.group = Some(rust_i18n::t!("find_action.recent").into_owned());
    if let Some(first) = others.first_mut() {
        first.group = Some(rust_i18n::t!("find_action.all").into_owned());
    }
    last.extend(others);
    last
}

/// The settings and the pages of their window that a query names: each of its words is in what the window says of them.
fn settings(query: &str, project: &Project) -> Vec<Row> {
    if query.trim().chars().count() < LEAST {
        return Vec::new();
    }
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let is_named = |text: &str| words.iter().all(|word| text.contains(word.as_str()));
    let icon = || Some(Icon::Action(ActionIcon::Settings));
    let row = |label: String, detail: String, target: Target, is_on: Option<bool>| Row {
        matches: matched(query, &label),
        label,
        detail: Some(detail),
        keys: None,
        available: true,
        group: None,
        target,
        decor: Decor {
            icon: icon().map(Into::into),
            is_on,
            ..Decor::default()
        },
    };
    let mut rows = Vec::new();
    for setting in listed::settings(project) {
        if is_named(&setting.words) {
            let is_on = slash::is_on(project, &setting.key);
            let target = Target::Setting(setting.key);
            rows.push(row(setting.name, setting.place, target, is_on));
        }
    }
    for page in listed::pages(project) {
        if is_named(&page.name.to_lowercase()) {
            rows.push(row(page.name, page.place, Target::Page(page.page), None));
        }
    }
    rows
}

/// How many slips of the hand are between a query and a title whose words it means: a letter that is missing, too much,
/// another one, or two that changed their places. One in a word of four letters, two in one of eight. `None`: more.
fn slips(query: &str, title: &str) -> Option<u32> {
    let lower = |text: &str| -> Vec<char> { text.chars().flat_map(char::to_lowercase).collect() };
    let words: Vec<Vec<char>> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(lower)
        .collect();
    let mut all = 0;
    for wanted in query.split_whitespace().map(lower) {
        let most = match wanted.len() {
            0..4 => 0,
            4..8 => 1,
            _ => 2,
        };
        // The person may not have typed the word to its end.
        let near = words.iter().map(|word| {
            let ends = wanted.len().saturating_sub(most)..=wanted.len() + most;
            let ends = ends.filter(|end| *end <= word.len());
            let starts = ends.map(|end| distance(&wanted, &word[..end]));
            starts.min().unwrap_or(usize::MAX)
        });
        let nearest = near.min().filter(|slips| *slips <= most)?;
        all += u32::try_from(nearest).ok()?;
    }
    Some(all)
}

/// The slips between two words.
fn distance(left: &[char], right: &[char]) -> usize {
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=right.len()).collect();
    for (at, letter) in left.iter().enumerate() {
        let mut next = vec![at + 1];
        for (to, other) in right.iter().enumerate() {
            let is_other = usize::from(letter != other);
            let mut least = (last[to] + is_other)
                .min(last[to + 1] + 1)
                .min(next[to] + 1);
            let is_swapped = at > 0 && to > 0 && left[at - 1] == *other && right[to - 1] == *letter;
            if is_swapped {
                least = least.min(before[to - 1] + 1);
            }
            next.push(least);
        }
        before = std::mem::replace(&mut last, next);
    }
    last[right.len()]
}

/// Whether the list is one of actions, whose keys ⌥Enter gives.
pub(super) fn is_list_of_actions(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::FindAction | Kind::Everywhere(Tab::All | Tab::Actions)
    )
}

/// ⌥Enter on an action: the window that gives it keys comes instead of the list (UI-131). Whether there was an action.
pub(super) fn give_keys(s: &mut State, tx: &mut Tx) -> bool {
    let palette = s.palettes.open.as_ref();
    let palette = palette.filter(|palette| is_list_of_actions(palette.kind));
    let chosen = palette.and_then(|palette| palette.rows.get(palette.selected?));
    let Some(Target::Action(command)) = chosen.map(|row| &row.target) else {
        return false;
    };
    let command = command.clone();
    let closed = s.palettes.open.take();
    let return_to = closed.and_then(|closed| closed.return_to);
    assign_keys::open(s, &command, return_to, tx);
    true
}

/// The rows follow what the commands turned. Whether one of them changed.
pub(super) fn is_stale(s: &State) -> bool {
    let Some(palette) = &s.palettes.open else {
        return false;
    };
    let mut turned = palette.rows.iter().filter(|row| row.decor.is_on.is_some());
    if !turned.any(|row| matches!(row.target, Target::Action(_))) {
        return false;
    }
    let marks = follow::of_commands(s);
    palette.rows.iter().any(|row| match &row.target {
        Target::Action(command) if row.decor.is_on.is_some() => {
            marks.get(command.as_str()).copied() != row.decor.is_on
        }
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U16, UI-137: a letter that is missing, too much, wrong or in the place of its neighbor.
    #[test]
    fn u16_ui137_a_slip_of_the_hand_is_forgiven() {
        assert_eq!(slips("serch", "Search Everywhere"), Some(1));
        assert_eq!(slips("saerch", "Search Everywhere"), Some(1));
        assert_eq!(slips("seaarch", "Search Everywhere"), Some(1));
        assert_eq!(slips("search evrywere", "Search Everywhere"), Some(2));
        assert_eq!(slips("search", "Search Everywhere"), Some(0));
        // The word may go on.
        assert_eq!(slips("evreyw", "Search Everywhere"), Some(1));
        // A short word has to be right, and a long one nearly.
        assert_eq!(slips("fnd", "Find Action"), None);
        assert_eq!(slips("sxrxh", "Search Everywhere"), None);
        assert_eq!(slips("saxch", "Search Everywhere"), None, "two in five");
        assert_eq!(slips("поикс", "Поиск действий"), Some(1));
        assert_eq!(slips("", "Find Action"), Some(0));
    }

    /// U16: a command that runs again goes to the front, and the old ones are forgotten.
    #[test]
    fn u16_the_last_action_is_the_first() {
        let mut ran = Vec::new();
        for command in ["a", "b", "c", "a"] {
            put_first(&mut ran, command);
        }
        assert_eq!(ran, ["a", "c", "b"]);
        for at in 0..100 {
            put_first(&mut ran, &format!("x{at}"));
        }
        assert_eq!(ran.len(), KEPT);
        assert_eq!(ran[0], "x99");
    }
}
