//! A menu as plain data: its lines, where the keys and the pointer are in it, and what a key does. A submenu is a line
//! with lines of its own, so there may be one in another.
//!
//! What adds items knows nothing of the submenus: the parts of the editor and the plugins add to one flat list
//! (`MenuItem`), and [`arranged`] puts the ones of a theme into a submenu. It stands where the first of its items would.
//! With one item it is that item: there is nothing to choose there. An item does not repeat the words of its submenu:
//! `New TSX File…` is `TSX File…` in New ▸.

use crate::tool_windows::speed_search::found;

/// An item with a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// What choosing it runs; in a list that is not of commands, what the list calls the row.
    pub command: String,
    pub title: String,
    /// What the item is about, beside the title: the path that is copied.
    pub detail: Option<String>,
    /// The strongest keys of the command, as Find Action shows them (`⌘C`).
    pub keys: Option<String>,
    /// Gray and not pressed otherwise.
    pub is_available: bool,
    /// Whether the setting of the item is on; `None`: the item has none.
    pub is_checked: Option<bool>,
}

impl Item {
    /// One that can be chosen, with nothing beside its title.
    pub fn new(command: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            command: command.into(),
            title: title.into(),
            detail: None,
            keys: None,
            is_available: true,
            is_checked: None,
        }
    }
}

/// An item as it was added, with its group.
pub struct Added {
    pub group: i32,
    pub item: Item,
}

/// The items that are in a menu of their own.
#[derive(Debug, PartialEq, Eq)]
pub struct Theme {
    /// Of the element, for the tests and the readers of the screen.
    pub name: &'static str,
    /// A command that nobody has, or whose item nobody adds, is not shown.
    pub commands: &'static [&'static str],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// Between two groups.
    Separator,
    Item(Item),
    Submenu {
        name: String,
        title: String,
        lines: Vec<Line>,
    },
}

impl Line {
    /// Whether the keys stop at it: a submenu does when something in it can be chosen.
    fn is_available(&self) -> bool {
        match self {
            Self::Separator => false,
            Self::Item(item) => item.is_available,
            Self::Submenu { lines, .. } => lines.iter().any(Self::is_available),
        }
    }
}

/// The lines of a menu that are made one after another, with a separator between two groups.
#[derive(Default)]
struct Grouped {
    lines: Vec<Line>,
    last: Option<i32>,
}

impl Grouped {
    fn add(&mut self, group: i32, line: Line) {
        if self.last.is_some_and(|last| last != group) {
            self.lines.push(Line::Separator);
        }
        self.last = Some(group);
        self.lines.push(line);
    }
}

/// The lines of the menu: the items in the order they are given, a separator between two groups, and the submenus of the
/// themes, called by `title_of`.
pub fn arranged(
    added: Vec<Added>,
    themes: &[Theme],
    title_of: impl Fn(&Theme) -> String,
) -> Vec<Line> {
    let mut menu = Grouped::default();
    let mut submenus: Vec<Grouped> = themes.iter().map(|_| Grouped::default()).collect();
    for Added { group, item } in added {
        let of_a_theme = themes
            .iter()
            .position(|theme| theme.commands.contains(&&*item.command));
        let Some(at) = of_a_theme else {
            menu.add(group, Line::Item(item));
            continue;
        };
        if submenus[at].lines.is_empty() {
            let theme = &themes[at];
            let submenu = Line::Submenu {
                name: theme.name.to_owned(),
                title: title_of(theme),
                lines: Vec::new(),
            };
            menu.add(group, submenu);
        }
        submenus[at].add(group, Line::Item(item));
    }
    for line in &mut menu.lines {
        let Line::Submenu { name, title, lines } = line else {
            continue;
        };
        let at = themes.iter().position(|theme| theme.name == name.as_str());
        *lines = at
            .map(|at| std::mem::take(&mut submenus[at].lines))
            .unwrap_or_default();
        if lines.len() == 1 {
            *line = lines.remove(0);
            continue;
        }
        for line in lines {
            if let Line::Item(item) = line
                && let Some(rest) = without(&item.title, title)
            {
                item.title = rest;
            }
        }
    }
    menu.lines
}

/// The title after the words it begins with, whatever the size of their letters; `None` when it does not begin with them.
fn without(title: &str, words: &str) -> Option<String> {
    let begins = title.get(..words.len())?;
    if begins.to_lowercase() != words.to_lowercase() {
        return None;
    }
    let rest = title[words.len()..].strip_prefix(' ')?;
    (!rest.is_empty()).then(|| rest.to_owned())
}

/// Where the keys go when a person types over the open menu: the first line of the submenu that is open whose title
/// begins with that, else one that has it (as [`found`] looks for it).
pub fn typed(lines: &[Line], place: &Place, typed: &str) -> Option<Place> {
    let here = within(lines, &place.open);
    let available = available(here);
    let title = |at: usize| match &here[at] {
        Line::Item(Item { title, .. }) | Line::Submenu { title, .. } => title.as_str(),
        Line::Separator => "",
    };
    let begins = |at: &&usize| {
        title(**at)
            .to_lowercase()
            .starts_with(&typed.to_lowercase())
    };
    let has = |at: &&usize| found(typed, title(**at)).is_some();
    let at = available.iter().find(begins);
    let at = at.or_else(|| available.iter().find(has))?;
    Some(Place {
        open: place.open.clone(),
        at: Some(*at),
    })
}

/// What the keys or the pointer are at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The submenus that are open: the line of the first one in the menu, of the next one in that submenu.
    pub open: Vec<usize>,
    /// The line of the last of them, or of the menu when none is open.
    pub at: Option<usize>,
}

impl Place {
    /// A line of the menu itself.
    pub fn line(at: usize) -> Self {
        Self {
            open: Vec::new(),
            at: Some(at),
        }
    }

    /// Whether the line `at` is highlighted in the menu (`level` 0) or in the submenu that is open at that level: the one
    /// the keys are at, or the one whose submenu is open.
    pub fn is_at(&self, level: usize, at: usize) -> bool {
        match self.open.get(level) {
            Some(open) => *open == at,
            None => self.open.len() == level && self.at == Some(at),
        }
    }

    /// The pointer came to the line `at` of a level: what was open from there on closes, and the submenu of the line
    /// opens.
    pub fn pointed(&self, level: usize, at: usize, is_a_submenu: bool) -> Self {
        if is_a_submenu && self.open.get(level) == Some(&at) {
            return self.clone();
        }
        let mut open = self.open[..level.min(self.open.len())].to_vec();
        if is_a_submenu {
            open.push(at);
        }
        Self {
            open,
            at: (!is_a_submenu).then_some(at),
        }
    }
}

/// The lines of the submenu that is open last; of the menu when none is.
pub fn within<'a>(lines: &'a [Line], open: &[usize]) -> &'a [Line] {
    open.iter().fold(lines, |lines, at| match lines.get(*at) {
        Some(Line::Submenu { lines, .. }) => lines,
        _ => &[],
    })
}

/// A key the menu knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
}

/// What a key does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    Goes(Place),
    Chooses(String),
    Closes,
}

/// The next line that can be chosen, round; from nothing, the first or the last one.
fn next(available: &[usize], now: Option<usize>, is_down: bool) -> Option<usize> {
    let last = available.len().checked_sub(1)?;
    let at = now.and_then(|now| available.iter().position(|place| *place == now));
    let next = match (at, is_down) {
        (None, true) => 0,
        (None, false) => last,
        (Some(at), true) if at == last => 0,
        (Some(at), true) => at + 1,
        (Some(0), false) => last,
        (Some(at), false) => at - 1,
    };
    Some(available[next])
}

fn available(lines: &[Line]) -> Vec<usize> {
    let lines = lines.iter().enumerate();
    lines
        .filter(|(_, line)| line.is_available())
        .map(|(at, _)| at)
        .collect()
}

/// What a key does in the menu when `place` is highlighted.
pub fn press(lines: &[Line], place: &Place, press: Press) -> Does {
    let here = within(lines, &place.open);
    let line = place.at.and_then(|at| here.get(at));
    match (press, line) {
        (Press::Up | Press::Down, _) => Does::Goes(Place {
            open: place.open.clone(),
            at: next(&available(here), place.at, press == Press::Down),
        }),
        // Into the submenu, at the first line that can be chosen.
        (Press::Right | Press::Enter, Some(Line::Submenu { lines, .. })) => {
            let mut open = place.open.clone();
            open.extend(place.at);
            Does::Goes(Place {
                open,
                at: available(lines).first().copied(),
            })
        }
        (Press::Enter, Some(Line::Item(item))) if item.is_available => {
            Does::Chooses(item.command.clone())
        }
        (Press::Enter, None) if place.open.is_empty() => Does::Closes,
        (Press::Left | Press::Escape, _) => match place.open.split_last() {
            Some((last, open)) => Does::Goes(Place {
                open: open.to_vec(),
                at: Some(*last),
            }),
            None if press == Press::Escape => Does::Closes,
            None => Does::Goes(place.clone()),
        },
        (Press::Right | Press::Enter, _) => Does::Goes(place.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static THEMES: [Theme; 2] = [
        Theme {
            name: "go",
            commands: &["go.a", "go.b", "go.gray"],
        },
        Theme {
            name: "fold",
            commands: &["fold.a", "fold.b"],
        },
    ];

    fn item(command: &str) -> Item {
        Item {
            is_available: !command.ends_with("gray"),
            ..Item::new(command, command.to_uppercase())
        }
    }

    fn menu(added: &[(i32, &str)]) -> Vec<Line> {
        let added = added.iter().map(|(group, command)| Added {
            group: *group,
            item: item(command),
        });
        arranged(added.collect(), &THEMES, |theme| theme.name.to_uppercase())
    }

    /// `x | go(a b)`: the items by their commands, `|` between the groups.
    fn shown(lines: &[Line]) -> String {
        let lines = lines.iter().map(|line| match line {
            Line::Separator => "|".to_owned(),
            Line::Item(item) => item.command.clone(),
            Line::Submenu { name, lines, .. } => format!("{name}({})", shown(lines)),
        });
        lines.collect::<Vec<_>>().join(" ")
    }

    /// `x`, `gray`, and the submenu `more` with `a.gray`, `b` and the submenu `deep` with `c`.
    fn nested() -> Vec<Line> {
        let submenu = |name: &str, lines| Line::Submenu {
            name: name.into(),
            title: name.into(),
            lines,
        };
        let line = |command| Line::Item(item(command));
        let deep = submenu("deep", vec![line("c")]);
        let more = submenu(
            "more",
            vec![line("a.gray"), line("b"), Line::Separator, deep],
        );
        vec![line("x"), line("gray"), more]
    }

    fn goes(lines: &[Line], place: &Place, key: Press) -> Place {
        match press(lines, place, key) {
            Does::Goes(place) => place,
            does => panic!("{does:?}"),
        }
    }

    /// U9: an item of a submenu does not repeat its words, one that stands alone does.
    #[test]
    fn u9_an_item_does_not_repeat_the_words_of_its_submenu() {
        assert_eq!(without("Go to Test", "Go To").as_deref(), Some("Test"));
        assert_eq!(
            without("New a.json File", "New").as_deref(),
            Some("a.json File")
        );
        for title in ["Newer", "New", "New ", "Renew", "Ne", ""] {
            assert_eq!(without(title, "New"), None, "{title}");
        }
        let added = |titles: &[(&str, &str)]| {
            let added = titles.iter().map(|(command, title)| Added {
                group: 1,
                item: Item::new(*command, *title),
            });
            arranged(added.collect(), &THEMES, |_| "Go".to_owned())
        };
        let alone = added(&[("go.a", "Go Up")]);
        assert_eq!(alone, [Line::Item(Item::new("go.a", "Go Up"))]);
        let [Line::Submenu { lines, .. }] = &added(&[("go.a", "Go Up"), ("go.b", "Back")])[..]
        else {
            panic!("a submenu");
        };
        let titles = lines.iter().map(|line| match line {
            Line::Item(item) => item.title.as_str(),
            _ => "",
        });
        assert_eq!(titles.collect::<Vec<_>>(), ["Up", "Back"]);
    }

    /// U9: what is typed goes to the line that begins with it before one that only has it, over the gray ones and in the
    /// submenu that is open.
    #[test]
    fn u9_what_is_typed_goes_to_a_line() {
        let line = |title: &str, is_available| {
            Line::Item(Item {
                is_available,
                ..Item::new(title, title)
            })
        };
        let submenu = Line::Submenu {
            name: "more".into(),
            title: "More".into(),
            lines: vec![line("Json File", true)],
        };
        let lines = [
            line("TypeScript File", true),
            line("Css (gray)", false),
            line("A Css File", true),
            line("Css File", true),
            submenu,
        ];
        let to = |typed| super::typed(&lines, &at(&[], Some(0)), typed);
        assert_eq!(to("css"), Some(at(&[], Some(3))));
        assert_eq!(to("a"), Some(at(&[], Some(2))));
        assert_eq!(to("ts"), Some(at(&[], Some(0))), "the words begin with it");
        assert_eq!(to("mo"), Some(at(&[], Some(4))));
        assert_eq!(to("json"), None, "it is in a closed submenu");
        let inside = super::typed(&lines, &at(&[4], None), "json");
        assert_eq!(inside, Some(at(&[4], Some(0))));
    }

    fn at(open: &[usize], at: Option<usize>) -> Place {
        Place {
            open: open.to_vec(),
            at,
        }
    }

    #[test]
    fn e19_the_items_of_a_theme_are_in_a_submenu() {
        assert_eq!(shown(&menu(&[])), "");
        assert_eq!(shown(&menu(&[(1, "x"), (1, "y"), (2, "z")])), "x y | z");
        // The submenu stands where its first item would, whatever the groups of the others are.
        let lines = menu(&[(1, "x"), (2, "go.a"), (2, "y"), (2, "go.b"), (4, "z")]);
        assert_eq!(shown(&lines), "x | go(go.a go.b) y | z");
        let Some(Line::Submenu { title, .. }) = lines.get(2) else {
            panic!("{lines:?}");
        };
        assert_eq!(title, "GO");
        // Two themes in one group, and one that is alone in its group.
        let lines = menu(&[
            (1, "go.a"),
            (1, "fold.a"),
            (1, "go.b"),
            (1, "fold.b"),
            (2, "x"),
        ]);
        assert_eq!(shown(&lines), "go(go.a go.b) fold(fold.a fold.b) | x");
        // One item is no menu.
        assert_eq!(shown(&menu(&[(1, "x"), (2, "fold.a")])), "x | fold.a");
    }

    /// U8: a line is between two groups of a submenu too, and the menu has none for the items that left it.
    #[test]
    fn u8_the_groups_of_a_submenu_are_apart() {
        let lines = menu(&[(1, "go.a"), (1, "x"), (2, "go.b"), (3, "y")]);
        assert_eq!(shown(&lines), "go(go.a | go.b) x | y");
    }

    #[test]
    fn e19_the_keys_go_over_what_can_be_chosen() {
        let lines = menu(&[(1, "x"), (1, "gray"), (2, "go.gray"), (2, "go.a"), (3, "z")]);
        assert_eq!(shown(&lines), "x gray | go(go.gray go.a) | z");
        let go = |place: &Place, key| goes(&lines, place, key);
        let line = Place::line;
        let inside = |item| at(&[3], item);
        let nothing = Place::default();
        assert_eq!(go(&nothing, Press::Down), line(0));
        assert_eq!(go(&nothing, Press::Up), line(5));
        // Over the gray one and the separator, and round.
        assert_eq!(go(&line(0), Press::Down), line(3));
        assert_eq!(go(&line(5), Press::Down), line(0));
        assert_eq!(go(&line(0), Press::Up), line(5));
        // Into the submenu, where the first one is gray, and back.
        assert_eq!(go(&line(3), Press::Right), inside(Some(1)));
        assert_eq!(go(&line(3), Press::Enter), inside(Some(1)));
        assert_eq!(go(&inside(Some(1)), Press::Down), inside(Some(1)));
        assert_eq!(go(&inside(Some(1)), Press::Left), line(3));
        assert_eq!(go(&inside(Some(1)), Press::Escape), line(3));
        // Without a submenu there is no way to the side.
        assert_eq!(go(&line(0), Press::Right), line(0));
        assert_eq!(go(&line(0), Press::Left), line(0));

        let chosen = |place: &Place, key| match press(&lines, place, key) {
            Does::Chooses(command) => command,
            does => panic!("{does:?}"),
        };
        assert_eq!(chosen(&line(0), Press::Enter), "x");
        assert_eq!(chosen(&inside(Some(1)), Press::Enter), "go.a");
        assert_eq!(go(&inside(None), Press::Enter), inside(None));
        assert_eq!(press(&lines, &nothing, Press::Enter), Does::Closes);
        assert_eq!(press(&lines, &line(3), Press::Escape), Does::Closes);
    }

    /// Everything is gray: the keys stay where they are, and a submenu opens to be read.
    #[test]
    fn e19_a_menu_where_nothing_can_be_chosen() {
        let lines = menu(&[(1, "gray"), (1, "also.gray")]);
        let place = Place::default();
        assert_eq!(goes(&lines, &place, Press::Down), place);
        assert_eq!(goes(&[], &place, Press::Up), place);
        let gray = Place::line(0);
        assert_eq!(goes(&lines, &gray, Press::Enter), gray);
    }

    /// U8: a submenu in a submenu opens, is chosen from and closes as the first one does.
    #[test]
    fn u8_the_keys_go_into_a_submenu_of_a_submenu() {
        let lines = nested();
        let more = goes(&lines, &Place::line(0), Press::Down);
        assert_eq!(more, Place::line(2), "past the gray one");
        let inside = goes(&lines, &more, Press::Right);
        assert_eq!(inside, at(&[2], Some(1)));
        let deep = goes(&lines, &inside, Press::Down);
        assert_eq!(deep, at(&[2], Some(3)));
        let deepest = goes(&lines, &deep, Press::Right);
        assert_eq!(deepest, at(&[2, 3], Some(0)));
        assert_eq!(
            press(&lines, &deepest, Press::Enter),
            Does::Chooses("c".into())
        );
        assert_eq!(goes(&lines, &deepest, Press::Escape), deep);
        assert_eq!(goes(&lines, &deep, Press::Left), more);
    }

    /// U8: the pointer on a line of a menu closes what was open from there on; the line of an open submenu keeps what the
    /// keys chose in it.
    #[test]
    fn u8_the_pointer_opens_and_closes_the_submenus() {
        let deepest = at(&[2, 3], Some(0));
        let highlighted: Vec<(usize, usize)> = (0..3)
            .flat_map(|level| (0..4).map(move |line| (level, line)))
            .filter(|(level, line)| deepest.is_at(*level, *line))
            .collect();
        assert_eq!(highlighted, [(0, 2), (1, 3), (2, 0)]);
        assert_eq!(deepest.pointed(0, 2, true), deepest, "its own line");
        assert_eq!(deepest.pointed(1, 1, false), at(&[2], Some(1)));
        assert_eq!(deepest.pointed(0, 0, false), Place::line(0));
        assert_eq!(Place::line(0).pointed(0, 2, true), at(&[2], None));
        assert_eq!(at(&[2], None).pointed(1, 3, true), at(&[2, 3], None));
        assert!(within(&nested(), &[0]).is_empty(), "not a submenu");
    }
}
