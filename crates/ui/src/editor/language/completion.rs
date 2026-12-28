//! The completion list (NAV-2): which items are shown and in what order, which one is chosen, what it puts into the
//! text. Without a window: the view is in `view.rs`. The model is the one of `main`
//! (`crates/editor/src/language/completion.rs`).
//!
//! While the word is typed, an item stays as long as the characters typed since the start of the word are in its text
//! in their order, whatever their case (`docs/decisions/0025`).

use std::{collections::HashSet, ops::Range as Offsets};

use webcyclone_core::api::{
    code_insight::TabStop,
    languages::{CompletionDetails, CompletionItem, CompletionList},
};

use crate::editor::completion::own::Own;

/// The most rows a list shows at once.
pub(crate) const ROWS: usize = 12;

/// What is shown.
pub(crate) struct Shown {
    pub provider: String,
    /// Where the word starts that the list is for, in bytes of the text of the editor.
    pub start: usize,
    /// The version of the document the items are for: their ranges belong to it.
    pub version: u32,
    pub items: Vec<Item>,
    /// Where the caret was then: what an item takes behind it, such as the second quote of a key of JSON, is behind the
    /// caret still when the person has typed on.
    pub caret: Option<usize>,
    pub incomplete: bool,
    /// Only the templates of the program and of the person: the list of their commands (E48).
    pub is_of_templates: bool,
    /// Only the names that fit the type of the place (E44).
    pub is_of_a_type: bool,
    /// The indexes of `items` that are shown, in order.
    pub visible: Vec<usize>,
    /// Of `visible`.
    pub selected: usize,
    /// The first row in sight, of `visible`: it moves only as far as the chosen one needs.
    first: usize,
    /// What was typed since `start`.
    pub query: String,
    /// The person asked for it by the command, it did not open by itself (E41).
    pub is_asked: bool,
    /// The person moved through it: the chosen item is theirs (E41).
    pub is_moved: bool,
    /// The names in the order of the letters, not in the one of the provider (E20).
    pub by_name: bool,
    /// Whether the menu of the button of the options is open (E20).
    pub options: bool,
}

pub(crate) struct Item {
    pub item: CompletionItem,
    /// In bytes of the text of the version the item is for: what Enter and Tab replace.
    pub insert: Option<Offsets<usize>>,
    pub replace: Option<Offsets<usize>>,
    /// What the provider said when asked about this item, for the version in it.
    pub details: Option<(u32, CompletionDetails)>,
    /// The places to fill in that the provider named when asked about this item (E21).
    pub stops: Option<Vec<TabStop>>,
    /// What the program itself puts for it: the provider does not know the item (E46–E48).
    pub own: Option<Own>,
}

impl Item {
    /// Whether it is a name that the provider may know too (L24).
    pub(crate) fn is_a_name(&self) -> bool {
        matches!(self.own, Some(Own::Name(_)))
    }

    /// Whether the registry said it (R26).
    pub(crate) fn is_a_package(&self) -> bool {
        matches!(self.own, Some(Own::Package { .. }))
    }

    /// Whether it is a method of a parent, whole (E46).
    pub(crate) fn is_a_method(&self) -> bool {
        matches!(self.own, Some(Own::Method(_)))
    }
}

impl Shown {
    /// The answer for `version`; the ranges of the items come in bytes, from `offsets`.
    pub(crate) fn new(
        provider: String,
        version: u32,
        word_start: usize,
        list: CompletionList,
        offsets: impl Fn(webcyclone_core::api::text::Range) -> Offsets<usize>,
    ) -> Self {
        // The items of one answer nearly always have the same two ranges (the word before the caret and
        // the whole word), and there are hundreds of them: each range is counted once (step 13).
        let mut known: Vec<(webcyclone_core::api::text::Range, Offsets<usize>)> = Vec::new();
        let mut offsets = move |range: webcyclone_core::api::text::Range| {
            if let Some((_, counted)) = known.iter().find(|(known, _)| *known == range) {
                return counted.clone();
            }
            let counted = offsets(range);
            if known.len() < 8 {
                known.push((range, counted.clone()));
            }
            counted
        };
        let items: Vec<Item> = list
            .items
            .into_iter()
            .map(|item| {
                let insert = item.edit.as_ref().map(|edit| offsets(edit.insert));
                let replace = item.edit.as_ref().map(|edit| offsets(edit.replace));
                Item {
                    item,
                    insert,
                    replace,
                    details: None,
                    stops: None,
                    own: None,
                }
            })
            .collect();
        // The word starts where the provider's ranges start.
        let start = items
            .iter()
            .find_map(|item| item.insert.as_ref().map(|insert| insert.start))
            .unwrap_or(word_start);
        Self {
            incomplete: list.incomplete,
            ..Self::of(provider, version, start, items)
        }
    }

    /// A list of these items for the word that starts at `start`.
    pub(crate) fn of(provider: String, version: u32, start: usize, items: Vec<Item>) -> Self {
        Self {
            provider,
            start,
            version,
            items,
            caret: None,
            incomplete: false,
            is_of_templates: false,
            is_of_a_type: false,
            visible: Vec::new(),
            selected: 0,
            first: 0,
            query: String::new(),
            is_asked: false,
            is_moved: false,
            by_name: false,
            options: false,
        }
    }

    /// Filters and orders the items for what was typed since the start of the word. `false` when none
    /// stays. The item that the person chose stays chosen if it is still there; else the first one is, which fits best.
    pub(crate) fn refine(&mut self, query: &str) -> bool {
        let chosen = self.chosen_index().filter(|_| self.is_moved);
        self.query = query.to_owned();
        // On every letter, over every item the provider sent (hundreds, thousands with the names for
        // automatic imports): the ranks borrow the texts of the items, nothing is copied (step 13).
        let by_name = self.by_name;
        let is_of_templates = self.is_of_templates;
        let mut visible: Vec<(Rank<'_>, usize)> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let rank = offered(query, item, is_of_templates)?;
                Some((if by_name { rank.by_name() } else { rank }, index))
            })
            .collect();
        // The index is the last key: no two are equal, the unstable sort gives the order of a stable one.
        visible.sort_unstable();
        self.visible = visible.into_iter().map(|(_, index)| index).collect();
        let preselected = self
            .visible
            .iter()
            .position(|index| self.items[*index].item.preselected);
        self.selected = chosen
            .and_then(|chosen| self.visible.iter().position(|index| *index == chosen))
            .or(preselected.filter(|_| query.is_empty()))
            .unwrap_or(0);
        self.keep_in_sight();
        !self.visible.is_empty()
    }

    /// Items that were found later come into the list: the methods of the parents in the place of the names the provider
    /// gave for them (E46), the packages of the registry beside what is installed (R26). To be refined after it.
    pub(crate) fn take(&mut self, more: Vec<Item>) {
        let (packages, methods): (Vec<_>, Vec<_>) = more.into_iter().partition(Item::is_a_package);
        let is_new = |item: &Item| methods.iter().all(|it| it.item.label != item.item.label);
        self.items.retain(is_new);
        self.items.extend(methods);
        let known: HashSet<&str> = self.items.iter().map(|it| it.item.label.as_str()).collect();
        let is_new = |item: &Item| !known.contains(item.item.label.as_str());
        let packages: Vec<_> = packages.into_iter().filter(is_new).collect();
        self.items.extend(packages);
        // The indexes are of the items as they were.
        self.visible.clear();
        self.selected = 0;
    }

    pub(crate) fn has_packages(&self) -> bool {
        self.items.iter().any(Item::is_a_package)
    }

    /// Chooses the item with the label, if it is shown.
    pub(crate) fn choose(&mut self, label: &str) {
        let is_it = |index: &usize| self.items[*index].item.label == label;
        if let Some(at) = self.visible.iter().position(is_it) {
            self.selected = at;
            self.keep_in_sight();
        }
    }

    /// Whether the items go around a piece of the text.
    pub(crate) fn is_around(&self) -> bool {
        let first = self.items.first().and_then(|item| item.own.as_ref());
        matches!(first, Some(Own::Around(..)))
    }

    pub(crate) fn chosen_index(&self) -> Option<usize> {
        self.visible.get(self.selected).copied()
    }

    pub(crate) fn chosen(&self) -> Option<&Item> {
        self.chosen_index().map(|index| &self.items[index])
    }

    pub(crate) fn move_by(&mut self, step: isize) {
        let count = self.visible.len();
        if count == 0 {
            return;
        }
        self.is_moved = true;
        let selected = self.selected as isize + step;
        self.selected = selected.rem_euclid(count as isize) as usize;
        self.keep_in_sight();
    }

    fn keep_in_sight(&mut self) {
        let count = self.visible.len();
        if self.selected < self.first {
            self.first = self.selected;
        } else if self.selected >= self.first + ROWS {
            self.first = self.selected + 1 - ROWS;
        }
        self.first = self.first.min(count.saturating_sub(ROWS));
    }

    /// The rows in sight: a window of [`ROWS`] around the chosen one.
    pub(crate) fn rows(&self) -> Offsets<usize> {
        let count = self.visible.len();
        self.first..(self.first + ROWS).min(count)
    }

    /// What the chosen item puts in the text now. `caret` and `word_end` are of the text now: when the
    /// user typed since the answer, the item's own ranges are of an older text, and the word between its
    /// start and the caret is what is replaced.
    pub(crate) fn edit(
        &self,
        version: u32,
        caret: usize,
        word_end: usize,
        replace: bool,
    ) -> Option<(Offsets<usize>, String)> {
        let item = self.chosen()?;
        let new_text = match &item.item.edit {
            Some(edit) => edit.new_text.clone(),
            None => item.item.label.clone(),
        };
        let own = match replace {
            true => item.replace.clone(),
            false => item.insert.clone(),
        };
        let range = match own {
            Some(range) if version == self.version => range,
            Some(range) => {
                let behind = self.caret.map_or(0, |then| range.end.saturating_sub(then));
                let taken = if replace && behind == 0 {
                    word_end
                } else {
                    caret + behind
                };
                range.start..taken
            }
            None => self.start..if replace { word_end } else { caret },
        };
        Some((range, new_text))
    }
}

/// How well an item fits what was typed; less is better.
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Rank<'a> {
    /// 0: starts with it in its case, 1: in another case, 2: its characters in their order.
    fit: u8,
    sort_text: &'a str,
    label: &'a str,
}

impl Rank<'_> {
    /// Without the order of the provider: what fits better is still first.
    fn by_name(self) -> Self {
        Self {
            sort_text: "",
            ..self
        }
    }
}

/// The rank of an item that is offered for what was typed. The beginning of a template finds it, not letters here and
/// there; a live one is not offered among the names before a letter of it is typed.
fn offered<'a>(query: &str, item: &'a Item, is_of_templates: bool) -> Option<Rank<'a>> {
    let rank = rank(query, &item.item)?;
    let is_offered = item.own.as_ref().is_none_or(|own| {
        let is_begun = !query.is_empty() || is_of_templates || own.is_offered_at_once();
        is_begun && (rank.fit < 2 || !own.is_template())
    });
    is_offered.then_some(rank)
}

fn rank<'a>(query: &str, item: &'a CompletionItem) -> Option<Rank<'a>> {
    let text = item.filter_text.as_deref().unwrap_or(&item.label);
    let fit = if text.starts_with(query) {
        0
    } else if starts_with_in_any_case(text, query) {
        1
    } else if has_in_order(text, query) {
        2
    } else {
        return None;
    };
    Some(Rank {
        fit,
        sort_text: item.sort_text.as_deref().unwrap_or(&item.label),
        label: &item.label,
    })
}

fn same_in_any_case(left: char, right: char) -> bool {
    left == right || left.to_lowercase().eq(right.to_lowercase())
}

fn starts_with_in_any_case(text: &str, query: &str) -> bool {
    let mut text = text.chars();
    query.chars().all(|wanted| {
        text.next()
            .is_some_and(|found| same_in_any_case(wanted, found))
    })
}

pub(crate) fn has_in_order(text: &str, query: &str) -> bool {
    let mut text = text.chars();
    query
        .chars()
        .all(|wanted| text.any(|found| same_in_any_case(wanted, found)))
}

/// The bytes of the label that match what was typed, for the view.
pub(crate) fn matched(label: &str, query: &str) -> Vec<Offsets<usize>> {
    let mut ranges: Vec<Offsets<usize>> = Vec::new();
    let mut wanted = query.chars().peekable();
    for (at, character) in label.char_indices() {
        let Some(next) = wanted.peek() else {
            break;
        };
        if same_in_any_case(*next, character) {
            wanted.next();
            let end = at + character.len_utf8();
            match ranges.last_mut() {
                Some(last) if last.end == at => last.end = end,
                _ => ranges.push(at..end),
            }
        }
    }
    if wanted.peek().is_some() {
        return Vec::new();
    }
    ranges
}

/// Whether a character is a part of a name: what a completion goes on with.
pub(crate) fn is_part_of_a_name(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

/// The same in a language: `background-color`, `@media` and `%card` are names of a style sheet; a key and a value of JSON
/// have their quotes, and signs such as the ones of `"@types/node"` and `"^1.2.0"` in them, and one of YAML the ones of
/// `runs-on`.
pub(crate) fn is_part_of_a_name_in(language: &str, character: char) -> bool {
    let others = match language {
        "css" | "scss" => "-@%",
        "json" | "jsonc" => "\"-@/.^~",
        "yaml" => "-./",
        // The names of files in the links, as `my-notes.md`.
        "markdown" => "-.%",
        _ => "",
    };
    is_part_of_a_name(character) || others.contains(character)
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{
        languages::{CompletionEdit, SymbolKind},
        text::{Position, Range},
    };

    use super::*;

    fn item(label: &str, sort_text: Option<&str>) -> CompletionItem {
        CompletionItem {
            label: label.into(),
            kind: SymbolKind::Function,
            detail: None,
            origin: None,
            filter_text: None,
            sort_text: sort_text.map(str::to_owned),
            edit: None,
            preselected: false,
            deprecated: false,
            data: String::new(),
        }
    }

    fn shown(items: Vec<CompletionItem>) -> Shown {
        let list = CompletionList {
            items,
            incomplete: false,
        };
        Shown::new("p".into(), 1, 10, list, |_| 0..0)
    }

    /// E20: by name the order of the provider does not count, what fits better is first all the same.
    #[test]
    fn e20_the_list_is_in_the_order_of_the_names() {
        let mut list = shown(vec![
            item("sum", Some("1")),
            item("size", Some("2")),
            item("Sort", Some("0")),
        ]);
        let labels = |list: &Shown| {
            let labels = list.visible.iter();
            labels
                .map(|index| list.items[*index].item.label.clone())
                .collect::<Vec<_>>()
        };
        assert!(list.refine("s"));
        assert_eq!(labels(&list), ["sum", "size", "Sort"]);
        list.by_name = true;
        assert!(list.refine("s"));
        assert_eq!(labels(&list), ["size", "sum", "Sort"]);
    }

    /// Step 13 of stage 2: an answer has hundreds of items with the same two ranges; each is counted in
    /// bytes once, not twice for every item.
    #[test]
    fn rs1_nav2_the_ranges_of_an_answer_are_counted_once_each() {
        let range =
            |start: u32, end: u32| Range::new(Position::new(3, start), Position::new(3, end));
        let edit = |new_text: &str, replace_end: u32| CompletionEdit {
            new_text: new_text.into(),
            insert: range(4, 6),
            replace: range(4, replace_end),
        };
        let items = (0..1000).map(|index| CompletionItem {
            edit: Some(edit(
                &format!("name{index}"),
                if index == 7 { 9 } else { 8 },
            )),
            ..item(&format!("name{index}"), None)
        });
        let list = CompletionList {
            items: items.collect(),
            incomplete: false,
        };
        let counted = std::cell::Cell::new(0);
        let shown = Shown::new("p".into(), 1, 10, list, |range: Range| {
            counted.set(counted.get() + 1);
            range.start.character as usize * 10..range.end.character as usize * 10
        });
        assert_eq!(
            counted.get(),
            3,
            "insert, replace, and the one other replace"
        );
        assert_eq!(shown.items[0].insert, Some(40..60));
        assert_eq!(shown.items[0].replace, Some(40..80));
        assert_eq!(shown.items[7].replace, Some(40..90));
        assert_eq!(shown.items[999].replace, Some(40..80));
        assert_eq!(shown.start, 40);
    }

    fn labels(shown: &Shown) -> Vec<&str> {
        shown
            .visible
            .iter()
            .map(|index| shown.items[*index].item.label.as_str())
            .collect()
    }

    #[test]
    fn rs1_nav2_the_items_that_fit_what_was_typed_are_shown_the_best_first() {
        let mut shown = shown(vec![
            item("Приветствие", Some("2")),
            item("приветствовать", Some("1")),
            item("получить_привет", Some("0")),
            item("пока", None),
            item("ПРИВЕТ", Some("0")),
        ]);
        assert!(shown.refine("прив"));
        assert_eq!(
            labels(&shown),
            ["приветствовать", "ПРИВЕТ", "Приветствие", "получить_привет"]
        );
        assert!(shown.refine(""));
        assert_eq!(labels(&shown).len(), 5);
        assert!(!shown.refine("нет"));
    }

    #[test]
    fn rs1_nav2_the_chosen_item_stays_chosen_while_it_fits() {
        let mut shown = shown(vec![
            item("alpha", None),
            item("alphabet", None),
            item("also", None),
        ]);
        shown.refine("al");
        shown.move_by(1);
        assert_eq!(shown.chosen().unwrap().item.label, "alphabet");
        shown.refine("alp");
        assert_eq!(shown.chosen().unwrap().item.label, "alphabet");
        shown.move_by(-2);
        assert_eq!(shown.chosen().unwrap().item.label, "alphabet", "around");
    }

    #[test]
    fn rs1_nav2_enter_inserts_and_tab_replaces_the_word() {
        let edit = CompletionEdit {
            new_text: "greeting".into(),
            insert: Range::new(Position::new(0, 0), Position::new(0, 3)),
            replace: Range::new(Position::new(0, 0), Position::new(0, 5)),
        };
        let with_edit = CompletionItem {
            edit: Some(edit),
            ..item("greeting", None)
        };
        let list = CompletionList {
            items: vec![with_edit],
            incomplete: false,
        };
        // `gre|et`, bytes as positions here.
        let mut shown = Shown::new("p".into(), 7, 0, list, |range| {
            range.start.character as usize..range.end.character as usize
        });
        shown.refine("gre");
        assert_eq!(shown.edit(7, 3, 5, false), Some((0..3, "greeting".into())));
        assert_eq!(shown.edit(7, 3, 5, true), Some((0..5, "greeting".into())));
        // Typed on: the item's start, the caret and the word of the text now.
        assert_eq!(shown.edit(8, 4, 6, false), Some((0..4, "greeting".into())));
        assert_eq!(shown.edit(8, 4, 6, true), Some((0..6, "greeting".into())));
        // What it takes behind the caret goes with the caret: here the answer was for `gr|eet`.
        shown.caret = Some(2);
        assert_eq!(shown.edit(8, 4, 6, false), Some((0..5, "greeting".into())));
        assert_eq!(shown.edit(8, 4, 6, true), Some((0..7, "greeting".into())));
    }

    #[test]
    fn rs1_nav2_the_item_the_provider_preselects_is_chosen_until_something_is_typed() {
        let preselected = CompletionItem {
            preselected: true,
            ..item("beta", Some("9"))
        };
        let mut shown = shown(vec![item("alpha", Some("0")), preselected]);
        assert!(shown.refine(""));
        assert_eq!(shown.chosen().unwrap().item.label, "beta");
        let mut shown = self::shown(vec![
            item("alpha", Some("0")),
            CompletionItem {
                preselected: true,
                ..item("ab", Some("9"))
            },
        ]);
        assert!(shown.refine("a"));
        assert_eq!(shown.chosen().unwrap().item.label, "alpha", "the best fit");
    }

    #[test]
    fn rs1_nav2_the_rows_shown_have_the_chosen_one() {
        let labels: Vec<String> = (0..30).map(|number| format!("item{number:02}")).collect();
        let mut shown = shown(labels.iter().map(|label| item(label, None)).collect());
        shown.refine("");
        assert_eq!(shown.rows(), 0..ROWS);
        shown.move_by(20);
        assert_eq!(shown.rows(), 9..21);
        shown.move_by(-1);
        assert_eq!(
            shown.rows(),
            9..21,
            "the rows stay while the chosen one is seen"
        );
        shown.move_by(-19);
        assert_eq!(shown.rows(), 0..ROWS, "up to the first one");
    }

    #[test]
    fn rs1_nav2_the_matched_characters_of_a_label_are_marked() {
        assert_eq!(matched("приветствовать", "прв"), [0..4, 6..8]);
        assert_eq!(matched("Greeting", "gt"), [0..1, 4..5]);
        assert_eq!(matched("Greeting", "x"), Vec::<Offsets<usize>>::new());
    }
}
