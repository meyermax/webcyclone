//! The groups of the tab "all" of Search Everywhere (N56, NV-64, docs/decisions/0185): the keys go from one to the
//! next, and the last row of a group that has more shows all of it.

use rune::{Key, KeyEvent, Tx};
use webcyclone_core::api::search::SearchKind;

use super::{Decor, Kind, Palette, Row, Tab, Target, refresh, search, view};
use crate::window::State;

/// So many rows of a group are shown until the person asks for more.
pub(super) const FIRST: usize = 8;
/// So many of one that was asked for.
const ALL: usize = 100;

/// The groups that show all they have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown(Vec<Tab>);

impl Shown {
    fn has(&self, group: Tab) -> bool {
        self.0.contains(&group)
    }

    fn most(&self, group: Tab) -> usize {
        if self.has(group) { ALL } else { FIRST }
    }

    /// How many results the sources of a kind are asked for: one more than is shown says that there are more.
    pub(super) fn asked(&self, kind: SearchKind) -> u32 {
        let most = match kind {
            SearchKind::Files => self.most(Tab::Files),
            // The classes and the other symbols are parted among the ones that come.
            SearchKind::Symbols => ALL,
            SearchKind::Actions => self.most(Tab::Actions),
            SearchKind::Text => self.most(Tab::Text),
        };
        most as u32 + 1
    }

    /// Whether the text is asked for with the other kinds, not after them.
    pub(super) fn has_text(&self) -> bool {
        self.has(Tab::Text)
    }

    /// The rows of a group as far as they are shown, with a row that stands for the others.
    pub(super) fn cut(&self, group: Tab, mut rows: Vec<Row>) -> Vec<Row> {
        let has_more = rows.len() > self.most(group);
        rows.truncate(self.most(group));
        if has_more && !self.has(group) {
            rows.push(Row {
                label: rust_i18n::t!("search_everywhere.more").into_owned(),
                matches: Vec::new(),
                detail: None,
                keys: None,
                available: true,
                group: None,
                target: Target::More(group),
                decor: Decor {
                    faint: true,
                    ..Decor::default()
                },
            });
        }
        rows
    }
}

/// The row that stood for the others gives them its place; the first of them is highlighted.
pub(super) fn show_all(s: &mut State, group: Tab, index: usize, tx: &mut Tx) {
    let palettes = &mut s.palettes;
    let (Some(palette), Some(project)) = (palettes.open.as_mut(), s.project.as_ref()) else {
        return;
    };
    if !palette.groups.has(group) {
        palette.groups.0.push(group);
    }
    search::ask_again(palette, project, &s.bell, &palettes.filter);
    refresh(s, false);
    if let Some(palette) = s.palettes.open.as_mut()
        && palette.rows.get(index).is_some_and(|row| row.available)
    {
        palette.selected = Some(index);
        tx.scroll_into_view(view::row_key(index));
    }
}

/// Whether a key goes from group to group, and to the next one: Page Down and Page Up, Command with an arrow.
pub(super) fn direction(palette: &Palette, event: &KeyEvent) -> Option<bool> {
    if palette.kind != Kind::Everywhere(Tab::All) {
        return None;
    }
    match event.key {
        Key::PageDown => Some(true),
        Key::PageUp => Some(false),
        Key::Down if event.mods.cmd => Some(true),
        Key::Up if event.mods.cmd => Some(false),
        _ => None,
    }
}

/// Highlights the first row of the next group, or the last row of all; the first row of this group, or of the one
/// before when it is highlighted already.
pub(super) fn step(palette: &mut Palette, is_forward: bool, tx: &mut Tx) {
    let Some(index) = next(&palette.rows, palette.selected.unwrap_or(0), is_forward) else {
        return;
    };
    palette.selected = Some(index);
    tx.scroll_into_view(view::row_key(index));
}

fn next(rows: &[Row], at: usize, is_forward: bool) -> Option<usize> {
    let mut starts = Vec::new();
    // A group starts with a row that can be chosen: the ones before it are only looked at.
    let mut is_new = true;
    for (index, row) in rows.iter().enumerate() {
        is_new |= row.group.is_some();
        if is_new && row.available {
            starts.push(index);
            is_new = false;
        }
    }
    match is_forward {
        true => {
            let next = starts.into_iter().find(|start| *start > at);
            next.or_else(|| rows.iter().rposition(|row| row.available))
        }
        false => {
            let before = starts.iter().rev().find(|start| **start < at);
            before.or(starts.first()).copied()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(group: Option<&str>, available: bool) -> Row {
        Row {
            label: String::new(),
            matches: Vec::new(),
            detail: None,
            keys: None,
            available,
            group: group.map(str::to_owned),
            target: Target::Cancel,
            decor: Decor::default(),
        }
    }

    /// N56, NV-64: forward to the start of the next group and to the last row, back to the start of this one and of the
    /// one before; a row that cannot be chosen is stepped over.
    #[test]
    fn n56_nv64_the_steps_between_the_groups() {
        let rows = [
            row(Some("a"), true),
            row(None, true),
            row(Some("b"), false),
            row(None, true),
            row(None, true),
            row(Some("c"), true),
            row(None, true),
            row(None, false),
        ];
        let forward = |at| next(&rows, at, true);
        assert_eq!(
            [forward(0), forward(1), forward(3)],
            [Some(3), Some(3), Some(5)]
        );
        assert_eq!([forward(5), forward(6)], [Some(6), Some(6)]);
        let back = |at| next(&rows, at, false);
        assert_eq!([back(6), back(5), back(4)], [Some(5), Some(3), Some(3)]);
        assert_eq!([back(3), back(1), back(0)], [Some(0), Some(0), Some(0)]);
        assert_eq!(next(&[], 0, true), None);
    }

    /// N56, NV-64: a group shows its first rows and one that stands for the others, until it was asked for.
    #[test]
    fn n56_nv64_a_group_with_more_says_so() {
        let rows = |count: usize| vec![row(None, true); count];
        let mut shown = Shown::default();
        assert_eq!(shown.cut(Tab::Files, rows(FIRST)).len(), FIRST);
        let cut = shown.cut(Tab::Files, rows(FIRST + 1));
        assert_eq!(cut.len(), FIRST + 1);
        assert_eq!(cut[FIRST].target, Target::More(Tab::Files));
        assert_eq!(shown.asked(SearchKind::Files) as usize, FIRST + 1);
        shown.0.push(Tab::Files);
        let all = shown.cut(Tab::Files, rows(ALL + 5));
        assert_eq!((all.len(), &all[ALL - 1].target), (ALL, &Target::Cancel));
        assert_eq!(shown.asked(SearchKind::Files) as usize, ALL + 1);
        assert_eq!(shown.asked(SearchKind::Text) as usize, FIRST + 1);
    }
}
