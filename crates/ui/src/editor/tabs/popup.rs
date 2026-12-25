//! A list that is open over the bar of the tabs: the menu of a tab (ED-02) and the tabs that did not fit (ED-01). Here is
//! what is in it, what is highlighted and what a key does; the window draws it and does what was chosen.
//!
//! The arrows go over the items that can be chosen, round; Enter chooses, Escape closes. In the list of the hidden tabs
//! typing leaves the ones that match, as in the lists of WebStorm: the first Escape takes back what was typed.

use rune::{Key, KeyEvent};
use webcyclone_core::fuzzy_score;

/// An item of a list; `T` is what choosing it means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item<T> {
    pub what: T,
    /// Of its element, for the tests and the scenarios.
    pub name: String,
    pub title: String,
    /// The strongest keys that do the same, as Find Action shows them (`⌘W`).
    pub keys: Option<String>,
    /// Gray and not chosen otherwise.
    pub is_available: bool,
}

/// A line of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line<T> {
    /// Between two groups of items.
    Separator,
    Item(Item<T>),
}

/// What a key did to the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed<T> {
    /// The key is not the list's.
    NotMine,
    /// The list stays open, maybe with something else highlighted.
    Stays,
    Closes,
    /// The item was chosen: the list closes.
    Chose(T),
}

/// An open list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popup<T> {
    lines: Vec<Line<T>>,
    /// The line the keys are at.
    highlighted: Option<usize>,
    /// What was typed; `None` for a menu, where typing does nothing.
    typed: Option<String>,
}

impl<T: Copy> Popup<T> {
    /// A menu: a separator between two groups that have items. `None` without any.
    pub fn menu(groups: Vec<Vec<Item<T>>>) -> Option<Self> {
        let mut lines = Vec::new();
        for group in groups.into_iter().filter(|group| !group.is_empty()) {
            if !lines.is_empty() {
                lines.push(Line::Separator);
            }
            lines.extend(group.into_iter().map(Line::Item));
        }
        (!lines.is_empty()).then_some(Self {
            lines,
            highlighted: None,
            typed: None,
        })
    }

    /// A list to choose from, its first item highlighted. `None` without items.
    pub fn list(items: Vec<Item<T>>) -> Option<Self> {
        let lines: Vec<Line<T>> = items.into_iter().map(Line::Item).collect();
        let mut list = (!lines.is_empty()).then_some(Self {
            lines,
            highlighted: None,
            typed: Some(String::new()),
        })?;
        list.highlight_the_first();
        Some(list)
    }

    /// The lines to draw, each with its number: the ones that match what was typed.
    pub fn shown(&self) -> impl Iterator<Item = (usize, &Line<T>)> {
        let typed = self.typed();
        let lines = self.lines.iter().enumerate();
        lines.filter(move |(_, line)| match line {
            Line::Separator => true,
            Line::Item(item) => fuzzy_score(typed, &item.title).is_some(),
        })
    }

    pub fn highlighted(&self) -> Option<usize> {
        self.highlighted
    }

    /// Highlights a line that can be chosen.
    pub fn highlight(&mut self, line: usize) {
        if self.choices().contains(&line) {
            self.highlighted = Some(line);
        }
    }

    pub fn typed(&self) -> &str {
        self.typed.as_deref().unwrap_or_default()
    }

    /// What the line stands for, if it can be chosen: for a click on it.
    pub fn choice(&self, line: usize) -> Option<T> {
        match self.lines.get(line)? {
            Line::Item(item) if item.is_available => Some(item.what),
            _ => None,
        }
    }

    /// The numbers of the shown lines that can be chosen.
    fn choices(&self) -> Vec<usize> {
        let shown = self.shown().map(|(line, _)| line);
        shown.filter(|line| self.choice(*line).is_some()).collect()
    }

    fn highlight_the_first(&mut self) {
        self.highlighted = self.choices().first().copied();
    }

    /// Moves the highlight by `step` lines that can be chosen, round.
    fn step(&mut self, step: isize) {
        let choices = self.choices();
        let now = self
            .highlighted
            .and_then(|line| choices.iter().position(|choice| *choice == line));
        let count = choices.len() as isize;
        self.highlighted = match now {
            _ if count == 0 => None,
            Some(now) => Some(choices[(now as isize + step).rem_euclid(count) as usize]),
            None if step > 0 => choices.first().copied(),
            None => choices.last().copied(),
        };
    }

    /// A key while the list is open.
    pub fn key(&mut self, event: &KeyEvent) -> Pressed<T> {
        match &event.key {
            Key::Down => self.step(1),
            Key::Up => self.step(-1),
            Key::Enter => {
                let chosen = self.highlighted.and_then(|line| self.choice(line));
                return chosen.map_or(Pressed::Stays, Pressed::Chose);
            }
            Key::Escape => match &mut self.typed {
                Some(typed) if !typed.is_empty() => {
                    typed.clear();
                    self.highlight_the_first();
                }
                _ => return Pressed::Closes,
            },
            Key::Backspace => {
                if let Some(typed) = &mut self.typed {
                    typed.pop();
                    self.highlight_the_first();
                }
            }
            Key::Text(text) if !event.mods.cmd && !event.mods.ctrl => {
                // A menu takes what is typed too: it is not for the text behind it.
                if let Some(typed) = &mut self.typed {
                    typed.push_str(text);
                    self.highlight_the_first();
                }
            }
            _ => return Pressed::NotMine,
        }
        Pressed::Stays
    }
}

#[cfg(test)]
mod tests {
    use rune::Mods;

    use super::*;

    fn item(what: u64, title: &str) -> Item<u64> {
        Item {
            what,
            name: String::new(),
            title: title.to_owned(),
            keys: None,
            is_available: true,
        }
    }

    fn press(popup: &mut Popup<u64>, key: Key) -> Pressed<u64> {
        popup.key(&KeyEvent {
            key,
            mods: Mods::default(),
        })
    }

    fn typed(popup: &mut Popup<u64>, text: &str) {
        let pressed = press(popup, Key::Text(text.to_owned()));
        assert_eq!(pressed, Pressed::Stays);
    }

    /// The numbers of the items that are shown; 0 is a separator.
    fn shown(popup: &Popup<u64>) -> Vec<u64> {
        let lines = popup.shown().map(|(_, line)| match line {
            Line::Separator => 0,
            Line::Item(item) => item.what,
        });
        lines.collect()
    }

    fn files() -> Popup<u64> {
        let items = [(1, "main.ts"), (2, "a/index.ts"), (3, "b/index.ts")];
        let items = items.map(|(id, title)| item(id, title));
        Popup::list(items.into()).unwrap()
    }

    /// ED-02: a line is only between two groups that have items; without items there is no menu.
    #[test]
    fn e2_a_line_is_between_the_groups_that_have_items() {
        let groups = vec![
            vec![],
            vec![item(1, "Close"), item(2, "Close All")],
            vec![],
            vec![item(3, "Pin")],
            vec![],
        ];
        let menu = Popup::menu(groups).unwrap();
        assert_eq!(shown(&menu), [1, 2, 0, 3]);
        assert_eq!(menu.highlighted(), None, "nothing until a key");
        assert_eq!(Popup::<u64>::menu(vec![vec![], vec![]]), None);
        assert_eq!(Popup::<u64>::list(vec![]), None);
    }

    /// ED-02: the arrows go round over what can be chosen, past the lines and the gray items; Enter chooses it.
    #[test]
    fn e2_the_arrows_go_over_the_items_that_can_be_chosen() {
        let gray = Item {
            is_available: false,
            ..item(2, "Close All")
        };
        let groups = vec![vec![item(1, "Close"), gray], vec![item(3, "Pin")]];
        let mut menu = Popup::menu(groups).unwrap();
        assert_eq!(press(&mut menu, Key::Enter), Pressed::Stays, "nothing yet");
        press(&mut menu, Key::Down);
        assert_eq!(menu.highlighted(), Some(0));
        press(&mut menu, Key::Down);
        assert_eq!(
            menu.highlighted(),
            Some(3),
            "past the gray one and the line"
        );
        press(&mut menu, Key::Down);
        assert_eq!(menu.highlighted(), Some(0), "round");
        press(&mut menu, Key::Up);
        assert_eq!(press(&mut menu, Key::Enter), Pressed::Chose(3));
        assert_eq!((menu.choice(0), menu.choice(1)), (Some(1), None));
        assert_eq!(menu.choice(2), None, "a line");
        let mut fresh = Popup::menu(vec![vec![item(1, "a"), item(2, "b")]]).unwrap();
        press(&mut fresh, Key::Up);
        assert_eq!(fresh.highlighted(), Some(1), "up begins at the end");
    }

    /// What is typed over a menu does nothing, and does not go to the text behind it; a key of the keymap is not the
    /// menu's.
    #[test]
    fn e2_a_menu_keeps_what_is_typed_from_the_text() {
        let mut menu = Popup::menu(vec![vec![item(1, "Close")]]).unwrap();
        typed(&mut menu, "x");
        assert_eq!(shown(&menu), [1]);
        assert_eq!(press(&mut menu, Key::Tab), Pressed::NotMine);
        for (ctrl, cmd) in [(true, false), (false, true)] {
            let mods = Mods {
                ctrl,
                cmd,
                ..Mods::default()
            };
            let key = Key::Text("w".into());
            assert_eq!(menu.key(&KeyEvent { key, mods }), Pressed::NotMine);
        }
        assert_eq!(press(&mut menu, Key::Escape), Pressed::Closes);
    }

    /// ED-01: typing leaves the tabs that match, the first of them highlighted; Backspace and the first Escape bring the
    /// others back, the second Escape closes the list.
    #[test]
    fn e1_typing_leaves_the_hidden_tabs_that_match() {
        let mut list = files();
        assert_eq!(list.highlighted(), Some(0));
        typed(&mut list, "in");
        typed(&mut list, "d");
        assert_eq!((list.typed(), shown(&list)), ("ind", vec![2, 3]));
        assert_eq!(list.highlighted(), Some(1));
        press(&mut list, Key::Down);
        assert_eq!(press(&mut list, Key::Enter), Pressed::Chose(3));
        press(&mut list, Key::Backspace);
        // `main.ts` has these letters too.
        assert_eq!((list.typed(), shown(&list)), ("in", vec![1, 2, 3]));
        assert_eq!(list.highlighted(), Some(0));
        typed(&mut list, "d");
        assert_eq!(list.highlighted(), Some(1));
        assert_eq!(press(&mut list, Key::Escape), Pressed::Stays);
        assert_eq!((list.typed(), shown(&list)), ("", vec![1, 2, 3]));
        assert_eq!(list.highlighted(), Some(0));
        typed(&mut list, "zzz");
        assert_eq!((shown(&list), list.highlighted()), (vec![], None));
        assert_eq!(
            press(&mut list, Key::Enter),
            Pressed::Stays,
            "nothing matches"
        );
        press(&mut list, Key::Escape);
        assert_eq!(press(&mut list, Key::Escape), Pressed::Closes);
    }
}
