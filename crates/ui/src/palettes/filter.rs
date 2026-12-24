//! What Search Everywhere leaves out (N56, NV-58, docs/decisions/0185): the kinds of files on the tabs of files,
//! classes and symbols, the groups on the tab "all". A button at the end of the row of the query shows a checkbox for
//! each of them; they stay as they are until the window closes.

use std::collections::BTreeSet;

use rune::{Color, El, Tx, TxHandler, row};
use webcyclone_core::{LANGUAGES, api::languages::Language};

use super::{Tab, extras, refresh};
use crate::{editor::kinds::types, project::Project, window::State};

/// The button.
pub const FILTER_ID: &str = "search-everywhere-filter";
/// The row of the checkboxes, and the one that brings everything back.
pub const FILTERS_ID: &str = "search-everywhere-filters";
pub const ALL_ID: &str = "search-everywhere-filter-all";

/// The groups that can be left out.
const GROUPS: [Tab; 5] = [
    Tab::Files,
    Tab::Classes,
    Tab::Symbols,
    Tab::Actions,
    Tab::Text,
];

/// The element of a checkbox: of a language by its id, of a group by the one of its tab.
pub fn key_of(what: &str) -> String {
    format!("{FILTER_ID}-{what}")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// The checkboxes are shown.
    pub is_open: bool,
    /// The groups that are left out of the tab "all".
    groups: Vec<Tab>,
    /// The languages whose files are left out.
    languages: BTreeSet<String>,
}

impl Filter {
    /// Whether the tab "all" has a group.
    pub(super) fn has(&self, group: Tab) -> bool {
        !self.groups.contains(&group)
    }

    /// Whether a tab leaves something out.
    pub(super) fn is_on(&self, tab: Tab) -> bool {
        match tab {
            Tab::All => !self.groups.is_empty(),
            tab => is_of_files(tab) && !self.languages.is_empty(),
        }
    }

    /// Whether a tab shows what is in a file; the tab "all" shows every kind.
    pub(super) fn takes(&self, tab: Tab, path: Option<&str>, project: &Project) -> bool {
        let is_left_out = |path| self.languages.contains(&project.registry.language_of(path));
        !(is_of_files(tab) && self.is_on(tab) && path.is_some_and(is_left_out))
    }

    fn turn_group(&mut self, group: Tab) {
        match self.groups.iter().position(|it| *it == group) {
            Some(index) => {
                self.groups.remove(index);
            }
            None => self.groups.push(group),
        }
    }

    fn turn_language(&mut self, language: &str) {
        if !self.languages.remove(language) {
            self.languages.insert(language.to_owned());
        }
    }

    fn clear(&mut self, tab: Tab) {
        match tab {
            Tab::All => self.groups.clear(),
            _ => self.languages.clear(),
        }
    }
}

/// Whether the rows of a tab are files, or places in files of a language.
fn is_of_files(tab: Tab) -> bool {
    matches!(tab, Tab::Files | Tab::Classes | Tab::Symbols)
}

/// Whether a tab can leave something out: the text has its mask, the actions and Git have one kind of rows.
pub(super) fn is_there(tab: Tab) -> bool {
    tab == Tab::All || is_of_files(tab)
}

/// Changes what is left out and looks again.
fn change(s: &mut State, change: impl FnOnce(&mut Filter)) {
    change(&mut s.palettes.filter);
    refresh(s, true);
}

/// The button at the end of the row of the query: on while something is left out or the checkboxes are shown.
pub(super) fn button(s: &State, tab: Tab) -> El {
    let filter = &s.palettes.filter;
    let title = rust_i18n::t!("search_everywhere.filter").into_owned();
    let is_on = filter.is_open || filter.is_on(tab);
    let turn = TxHandler::new(|s: &mut State, _: &mut Tx| {
        let filter = &mut s.palettes.filter;
        filter.is_open = !filter.is_open;
    });
    extras::checkbox(FILTER_ID, title, is_on, &s.look, turn)
}

/// The checkboxes, under the row of the query.
pub(super) fn view(s: &State, tab: Tab) -> Option<El> {
    let filter = &s.palettes.filter;
    if !filter.is_open || !is_there(tab) {
        return None;
    }
    let look = &s.look;
    let title = rust_i18n::t!("search_everywhere.filter").into_owned();
    let mut boxes = row()
        .key(FILTERS_ID)
        .role("group")
        .label(title)
        .w_full()
        .px(12.)
        .py(6.)
        .gap(4.)
        .flex_wrap()
        .border_sides([0., 0., 1., 0.], look.border());
    let clear = TxHandler::new(move |s: &mut State, _: &mut Tx| change(s, |it| it.clear(tab)));
    let all = rust_i18n::t!("search_everywhere.filter_all").into_owned();
    boxes = boxes.child(
        extras::button(ALL_ID.to_owned(), all, Color::TRANSPARENT, look, clear)
            .role("button")
            .hover(look.button_hover()),
    );
    if tab == Tab::All {
        return Some(boxes.children(GROUPS.map(|group| {
            let turn = move |s: &mut State, _: &mut Tx| change(s, |it| it.turn_group(group));
            let (key, title) = (key_of(group.id()), group.title());
            extras::checkbox(key, title, filter.has(group), look, TxHandler::new(turn))
        })));
    }
    let languages = s.project.as_ref().map(|project| languages(project));
    let languages = languages.into_iter().flatten().map(|(id, title)| {
        let is_on = !filter.languages.contains(&id);
        let key = key_of(&id);
        let turn = move |s: &mut State, _: &mut Tx| change(s, |it| it.turn_language(&id));
        extras::checkbox(key, title, is_on, look, TxHandler::new(turn))
    });
    Some(boxes.children(languages))
}

/// Every language with its name for a person, by the names.
fn languages(project: &Project) -> Vec<(String, String)> {
    let built_in = LANGUAGES.map(|id| (id.to_owned(), types::title(id).to_owned()));
    let of_plugins = project.registry.all::<Language>().into_iter();
    let of_plugins = of_plugins.map(|entry| {
        let id = entry.value.id.clone();
        (id.clone(), id)
    });
    let mut languages: Vec<_> = built_in.into_iter().chain(of_plugins).collect();
    languages.sort_by_key(|(_, title)| title.to_lowercase());
    languages
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N56, NV-58: the groups are the ones of the tab "all", the languages the ones of the tabs of files; each tab
    /// brings its own back.
    #[test]
    fn n56_nv58_what_is_left_out() {
        let mut filter = Filter::default();
        filter.turn_group(Tab::Files);
        filter.turn_group(Tab::Text);
        filter.turn_group(Tab::Files);
        assert!(filter.has(Tab::Files) && !filter.has(Tab::Text));
        assert!(filter.is_on(Tab::All) && !filter.is_on(Tab::Files));
        filter.turn_language("css");
        assert!(filter.is_on(Tab::Files) && filter.is_on(Tab::Symbols));
        assert!(!filter.is_on(Tab::Text));
        filter.clear(Tab::All);
        assert!(!filter.is_on(Tab::All) && filter.is_on(Tab::Classes));
        filter.turn_language("css");
        assert!(!filter.is_on(Tab::Classes));
        filter.turn_language("css");
        filter.clear(Tab::Files);
        assert_eq!(filter, Filter::default());
        assert!(is_there(Tab::All) && !is_there(Tab::Text));
    }
}
