//! Search by typing in the rows of a tree or of a list (U6, docs/decisions/0189): what a person types while the window
//! has the focus is looked for in the names of the rows that are shown. The next row that has it is selected, the arrows go
//! over such rows round, and what was found is marked in every one of them. The windows of the plugins and of the core
//! have it alike: Project, Structure, Find, Problems, Bookmarks and TODO are such trees.
//!
//! Escape ends the search and leaves the selection where it is. So does Enter, which opens the row as ever, a press of
//! the pointer and the focus that goes elsewhere.

use std::ops::Range;

use rune::{El, Key, TextStyle, row, text};
use rust_i18n::t;
use webcyclone_core::api::{commands::Command, manifest::Contribution, themes::ColorRole};
use webcyclone_view_api::Look;

use super::{
    elements::Elements,
    panel::{Content, Panel, Requester},
};
use crate::{
    icons,
    look::{PLATE_RADIUS, ROW_HEIGHT, TAB_ICON},
    theme::TEXT_SIZE,
};

/// How many characters of a name are looked at, and of what is typed: a name of a plugin may be of any length (REL-1).
const NAME_LIMIT: usize = 300;
const TYPED_LIMIT: usize = 60;

/// Command that opens the search in the window with the focus, or the one that had it last; typing there opens it too.
pub const SPEED_SEARCH: &str = "editor.speed-search";
const WITH_ROWS: &str = "tool-window-content == tree || tool-window-content == list";

/// The commands of the search, for the manifest.
pub(crate) fn contributions() -> [Contribution; 1] {
    let command = Command {
        id: SPEED_SEARCH.into(),
        title_key: "editor.menu.commands.speed_search".into(),
        condition: Some(WITH_ROWS.into()),
        parameters: Vec::new(),
    };
    [command.into()]
}

/// The key of the plate with what was typed in a window.
pub fn search_key(window: &str) -> String {
    format!("tool-window-search-{window}")
}

/// A search while it is open.
#[derive(Debug, Default)]
pub(crate) struct Search {
    typed: String,
    /// Whether a row has it.
    finds: bool,
}

/// A character of a name as it is compared, and where it is.
struct Letter {
    at: usize,
    lowercase: char,
    /// The first one of a word: `s` and `t` of `speedTest`, `speed_test` and `speed test`.
    is_start: bool,
}

fn letters(name: &str) -> Vec<Letter> {
    let mut previous: Option<char> = None;
    let letters = name.char_indices().take(NAME_LIMIT).map(|(at, character)| {
        let is_start = match previous.replace(character) {
            None => true,
            Some(before) => {
                !before.is_alphanumeric()
                    || character.is_uppercase() && !before.is_uppercase()
                    || character.is_numeric() && !before.is_numeric()
            }
        };
        Letter {
            at,
            lowercase: lowercase(character),
            is_start: is_start && character.is_alphanumeric(),
        }
    });
    letters.collect()
}

fn lowercase(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

/// Where a name has what was typed, as byte ranges; `None` when it has not. The letters are side by side somewhere in the
/// name, however large they are, or else they are the beginnings of its words in their order: `prtree` and `pt` find
/// `project_tree`.
pub(crate) fn found(typed: &str, name: &str) -> Option<Vec<Range<usize>>> {
    let typed: Vec<char> = typed.chars().take(TYPED_LIMIT).map(lowercase).collect();
    if typed.is_empty() {
        return Some(Vec::new());
    }
    let letters = letters(name);
    let together = letters.windows(typed.len()).position(|letters| {
        let mut both = letters.iter().zip(&typed);
        both.all(|(letter, typed)| letter.lowercase == *typed)
    });
    let places: Vec<usize> = match together {
        Some(from) => (from..from + typed.len()).collect(),
        None => beginnings(&typed, &letters)?,
    };
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut last = None;
    for place in places {
        let end = letters.get(place + 1).map(|letter| letter.at);
        let start = letters[place].at;
        // The last letter that is looked at may not be the last one of the name.
        let end =
            end.unwrap_or_else(|| start + name[start..].chars().next().map_or(0, char::len_utf8));
        match ranges.last_mut() {
            Some(range) if last == place.checked_sub(1) => range.end = end,
            _ => ranges.push(start..end),
        }
        last = Some(place);
    }
    Some(ranges)
}

/// The places of the letters when each of them begins a word or stands right after the one before.
fn beginnings(typed: &[char], letters: &[Letter]) -> Option<Vec<usize>> {
    let mut left = letters.iter();
    if !typed
        .iter()
        .all(|typed| left.any(|letter| letter.lowercase == *typed))
    {
        return None;
    }
    // For each letter that is typed, from the last one: at which places it can stand so that the rest fits after it.
    let mut fits: Vec<Vec<bool>> = Vec::with_capacity(typed.len());
    for typed in typed.iter().rev() {
        let mut here = vec![false; letters.len()];
        let mut rest_fits_at_a_start = false;
        for at in (0..letters.len()).rev() {
            let rest = match fits.last() {
                None => true,
                Some(next) => {
                    let after = next.get(at + 1).copied().unwrap_or(false);
                    rest_fits_at_a_start |= after && letters[at + 1].is_start;
                    after || rest_fits_at_a_start
                }
            };
            here[at] = rest && letters[at].lowercase == *typed;
        }
        fits.push(here);
    }
    fits.reverse();
    let mut places: Vec<usize> = Vec::with_capacity(typed.len());
    for fits in &fits {
        let from = places.last().map_or(0, |last| last + 1);
        let right_after = (from > 0 && fits.get(from) == Some(&true)).then_some(from);
        let place = right_after
            .or_else(|| (from..letters.len()).find(|at| fits[*at] && letters[*at].is_start))?;
        places.push(place);
    }
    Some(places)
}

/// Which row to go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum To {
    /// The selected one if it has what is typed, else the next one that does.
    Nearest,
    Next,
    Previous,
    First,
    Last,
}

/// The row that has what is typed, round: after the last one comes the first.
fn row_to(elements: &Elements, typed: &str, to: To) -> Option<usize> {
    let count = elements.row_count();
    let has = |row: &usize| {
        let element = elements.element_at(*row);
        element.is_some_and(|element| found(typed, &element.label).is_some())
    };
    let selected = elements.selected_row();
    let from = |start: usize| (start..count).chain(0..start.min(count));
    match (to, selected) {
        (To::Nearest, Some(selected)) => from(selected).find(has),
        (To::Next, Some(selected)) => from(selected + 1).find(has),
        (To::Previous, Some(selected)) => {
            let after = (selected + 1..count).rev();
            (0..selected).rev().chain(after).chain([selected]).find(has)
        }
        (To::Nearest | To::Next | To::First, _) => (0..count).find(has),
        (To::Previous | To::Last, _) => (0..count).rev().find(has),
    }
}

impl Panel {
    /// What was typed in the window while the search is open.
    pub(super) fn searched(&self) -> Option<&str> {
        self.search.as_ref().map(|search| search.typed.as_str())
    }

    /// Opens an empty search, or leaves the one that is open. A window without rows has none.
    pub(super) fn open_search(&mut self) {
        if matches!(self.content, Content::Elements(_)) {
            self.search.get_or_insert_default();
            self.look_for_rows();
        }
    }

    pub(super) fn close_search(&mut self) -> bool {
        self.search.take().is_some()
    }

    /// Other rows may have come: whether one of them has what is typed.
    pub(super) fn look_for_rows(&mut self) {
        if let (Some(search), Content::Elements(elements)) = (&mut self.search, &self.content) {
            search.finds = row_to(elements, &search.typed, To::First).is_some();
        }
    }

    /// A key while the rows have the focus; `false`: it is not one of the search.
    pub(super) fn search_key(&mut self, key: &Key, requester: &Requester) -> bool {
        let Content::Elements(_) = &self.content else {
            return false;
        };
        let to = match (key, &mut self.search) {
            (Key::Text(typed), search) => {
                let is_blank = typed.trim().is_empty();
                // Space checks a box, and it begins no name.
                if typed.chars().any(char::is_control) || is_blank && search.is_none() {
                    return false;
                }
                search.get_or_insert_default().typed.push_str(typed);
                To::Nearest
            }
            (_, None) => return false,
            (Key::Escape, _) => {
                self.search = None;
                self.changed(requester);
                return true;
            }
            // Never the key that deletes the file, also with nothing left to take back.
            (Key::Backspace, Some(search)) => {
                search.typed.pop();
                To::Nearest
            }
            (Key::Enter, _) => {
                self.search = None;
                return false;
            }
            // Nothing is looked for yet: they go over all the rows.
            (_, Some(search)) if search.typed.is_empty() => return false,
            (Key::Down, _) => To::Next,
            (Key::Up, _) => To::Previous,
            (Key::Home, _) => To::First,
            (Key::End, _) => To::Last,
            _ => return false,
        };
        let typed = self.searched().unwrap_or_default().to_owned();
        self.act(requester, |elements| {
            let row = (!typed.is_empty()).then(|| row_to(elements, &typed, to))??;
            elements.select(row)
        });
        true
    }
}

/// The plate with what was typed, over the title of the window; red when no row has it.
pub(super) fn plate(panel: &Panel, look: &Look) -> Option<El> {
    let search = panel.search.as_ref()?;
    let is_empty = search.typed.is_empty();
    let (words, color) = match (is_empty, search.finds) {
        (true, _) => (t!("menus.search.hint").into_owned(), look.muted()),
        (false, true) => (search.typed.clone(), look.text()),
        (false, false) => (search.typed.clone(), look.color(ColorRole::Error)),
    };
    let said = match is_empty || search.finds {
        true => words.clone(),
        false => t!("menus.search.nothing", typed = words).into_owned(),
    };
    let lens = icons::search().element(look.dark, TAB_ICON, Some(look.muted()));
    let plate = row()
        .key(search_key(panel.id()))
        .role("status")
        .label(said)
        .absolute(8., 4.)
        .h(ROW_HEIGHT)
        .px(8.)
        .gap(6.)
        .center_y()
        .radius(PLATE_RADIUS)
        .fill(look.popup())
        .border(1., look.line_on(look.popup()))
        .child(lens.a11y_hidden())
        .child(
            text(words)
                .font(TextStyle::new(TEXT_SIZE, 400.))
                .color(color)
                .truncate(),
        );
    Some(plate)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name with what was found in brackets.
    fn marked(typed: &str, name: &str) -> Option<String> {
        let mut marked = String::new();
        let mut last = 0;
        for range in found(typed, name)? {
            let (before, inside) = (&name[last..range.start], &name[range.clone()]);
            marked.push_str(&format!("{before}[{inside}]"));
            last = range.end;
        }
        Some(marked + &name[last..])
    }

    /// U6: the letters are found side by side anywhere in a name, however large they are.
    #[test]
    fn u6_what_is_typed_is_found_anywhere_in_a_name() {
        let cases = [
            ("util", "util.ts", "[util].ts"),
            ("TIL", "util.ts", "u[til].ts"),
            ("rea", "README.md", "[REA]DME.md"),
            ("d.t", "read.ts", "rea[d.t]s"),
            ("файл", "Мой Файл.txt", "Мой [Файл].txt"),
            ("a b", "a b.ts", "[a b].ts"),
            ("s", "class.ts", "cla[s]s.ts"),
            ("", "util.ts", "util.ts"),
        ];
        for (typed, name, shown) in cases {
            assert_eq!(marked(typed, name).as_deref(), Some(shown), "{typed}");
        }
        for (typed, name) in [("utill", "util.ts"), ("ts.", "util.ts"), ("a", "")] {
            assert_eq!(marked(typed, name), None, "{typed}");
        }
    }

    /// U6: or they begin the words of the name, in their order.
    #[test]
    fn u6_what_is_typed_is_found_by_the_beginnings_of_the_words() {
        let cases = [
            ("pt", "project_tree.rs", "[p]roject_[t]ree.rs"),
            ("prtre", "project_tree.rs", "[pr]oject_[tre]e.rs"),
            ("ptr", "projectTreeRow.ts", "[p]roject[Tr]eeRow.ts"),
            ("ptro", "projectTreeRow.ts", "[p]roject[T]ree[Ro]w.ts"),
            ("v2", "view-old2.ts", "[v]iew-old[2].ts"),
            // The first way to begin does not fit, a later one does.
            ("sab", "s-a-sa-b.ts", "[s]-[a]-sa-[b].ts"),
            ("sat", "s-sa-t", "s-[sa]-[t]"),
        ];
        for (typed, name, shown) in cases {
            assert_eq!(marked(typed, name).as_deref(), Some(shown), "{typed}");
        }
        for (typed, name) in [("pe", "project_tree.rs"), ("tp", "project_tree.rs")] {
            assert_eq!(marked(typed, name), None, "{typed}");
        }
    }

    /// U6, REL-1: a name of any length is looked at only at its beginning, and its letters stay whole.
    #[test]
    fn u6_a_long_name_is_looked_at_up_to_a_limit() {
        let name = format!("{}яb", "я".repeat(NAME_LIMIT - 1));
        let one = |range: Range<usize>| Some(Vec::from([range]));
        assert_eq!(found("я", &name), one(0..2));
        assert_eq!(found("b", &name), None);
        let whole = "я".repeat(TYPED_LIMIT);
        assert_eq!(found(&whole, &name), one(0..2 * TYPED_LIMIT));
        let last = format!("{}b{}", "-".repeat(NAME_LIMIT - 1), "я");
        assert_eq!(found("b", &last), one(NAME_LIMIT - 1..NAME_LIMIT));
    }
}
