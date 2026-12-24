//! The menu of the text as plain data (E19, ED-40, docs/decisions/0177). The parts of the editor and the plugins add items
//! to one flat list (`Menu::Editor`); this puts the ones of a theme into a submenu, as WebStorm has them, and says where
//! the keys go in it.
//!
//! A submenu stands where the first of its items would. With one item it is that item: there is nothing to choose there.

/// An item with a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub command: String,
    pub title: String,
    /// What the item is about, beside the title: the path that is copied.
    pub detail: Option<String>,
    /// The strongest keys of the command, as Find Action shows them.
    pub keys: Option<String>,
    /// Gray and not pressed otherwise.
    pub is_available: bool,
}

/// An item as it was added, with its group.
pub struct Added {
    pub group: i32,
    pub item: Item,
}

/// The items of a theme that are in a menu of their own.
#[derive(Debug, PartialEq, Eq)]
pub struct Theme {
    /// Of the element, for the tests and the readers of the screen.
    pub name: &'static str,
    pub title_key: &'static str,
    pub commands: &'static [&'static str],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// Between two groups.
    Separator,
    Item(Item),
    Submenu {
        theme: &'static Theme,
        items: Vec<Item>,
    },
}

impl Line {
    /// Whether the keys stop at it: a submenu does when something in it can be chosen.
    fn is_available(&self) -> bool {
        match self {
            Self::Separator => false,
            Self::Item(item) => item.is_available,
            Self::Submenu { items, .. } => items.iter().any(|item| item.is_available),
        }
    }
}

/// The lines of the menu: the items in the order they are given, a separator between two groups, and the submenus.
pub fn arranged(added: Vec<Added>, themes: &'static [Theme]) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut last = None;
    for Added { group, item } in added {
        let mut of_a_theme = themes.iter();
        let theme = of_a_theme.find(|theme| theme.commands.contains(&&*item.command));
        let same = lines.iter_mut().find_map(|line| match line {
            Line::Submenu { theme: open, items } if Some(&*open) == theme.as_ref() => Some(items),
            _ => None,
        });
        if let Some(items) = same {
            items.push(item);
            continue;
        }
        if last.is_some_and(|last| last != group) {
            lines.push(Line::Separator);
        }
        last = Some(group);
        lines.push(match theme {
            Some(theme) => Line::Submenu {
                theme,
                items: vec![item],
            },
            None => Line::Item(item),
        });
    }
    for line in &mut lines {
        if let Line::Submenu { items, .. } = line
            && items.len() == 1
        {
            *line = Line::Item(items.remove(0));
        }
    }
    lines
}

/// What the keys or the pointer are at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The line of the menu.
    pub line: Option<usize>,
    /// The submenu of that line is open; the item in it.
    pub inside: Option<Option<usize>>,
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

/// The next place that can be chosen, round; from nothing, the first or the last one.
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

fn available<'a, T: 'a>(
    all: impl IntoIterator<Item = &'a T>,
    is: impl Fn(&T) -> bool,
) -> Vec<usize> {
    let all = all.into_iter().enumerate();
    all.filter(|(_, one)| is(one)).map(|(at, _)| at).collect()
}

/// What a key does in the menu when `place` is highlighted.
pub fn press(lines: &[Line], place: Place, press: Press) -> Does {
    let submenu = place.line.and_then(|line| match &lines[line] {
        Line::Submenu { items, .. } => Some(items),
        _ => None,
    });
    let in_line = |inside| {
        Does::Goes(Place {
            line: place.line,
            inside,
        })
    };
    // Into the submenu, at the first item that can be chosen.
    let into = |items: &Vec<Item>| {
        let first = available(items, |item| item.is_available);
        in_line(Some(first.first().copied()))
    };
    match (press, submenu, place.inside) {
        (Press::Up | Press::Down, Some(items), Some(at)) => {
            let items = available(items, |item| item.is_available);
            in_line(Some(next(&items, at, press == Press::Down)))
        }
        (Press::Up | Press::Down, _, _) => {
            let all = available(lines, Line::is_available);
            Does::Goes(Place {
                line: next(&all, place.line, press == Press::Down),
                inside: None,
            })
        }
        (Press::Left | Press::Escape, Some(_), Some(_)) => in_line(None),
        (Press::Escape, _, _) => Does::Closes,
        (Press::Right, Some(items), None) => into(items),
        (Press::Left | Press::Right, _, _) => Does::Goes(place),
        (Press::Enter, Some(items), Some(at)) => match at {
            Some(at) => Does::Chooses(items[at].command.clone()),
            None => Does::Goes(place),
        },
        (Press::Enter, Some(items), None) => into(items),
        (Press::Enter, None, _) => match place.line.map(|line| &lines[line]) {
            Some(Line::Item(item)) if item.is_available => Does::Chooses(item.command.clone()),
            Some(_) => Does::Goes(place),
            None => Does::Closes,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static THEMES: [Theme; 2] = [
        Theme {
            name: "go",
            title_key: "go",
            commands: &["go.a", "go.b", "go.gray"],
        },
        Theme {
            name: "fold",
            title_key: "fold",
            commands: &["fold.a", "fold.b"],
        },
    ];

    fn item(command: &str) -> Item {
        Item {
            command: command.into(),
            title: command.to_uppercase(),
            detail: None,
            keys: None,
            is_available: !command.ends_with("gray"),
        }
    }

    fn menu(added: &[(i32, &str)]) -> Vec<Line> {
        let added = added.iter().map(|(group, command)| Added {
            group: *group,
            item: item(command),
        });
        arranged(added.collect(), &THEMES)
    }

    /// `x | go(a b)`: the items by their commands, `|` between the groups.
    fn shown(lines: &[Line]) -> String {
        let lines = lines.iter().map(|line| match line {
            Line::Separator => "|".to_owned(),
            Line::Item(item) => item.command.clone(),
            Line::Submenu { theme, items } => {
                let items = items.iter().map(|item| item.command.as_str());
                let items: Vec<_> = items.collect();
                format!("{}({})", theme.name, items.join(" "))
            }
        });
        lines.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn e19_the_items_of_a_theme_are_in_a_submenu() {
        assert_eq!(shown(&menu(&[])), "");
        assert_eq!(shown(&menu(&[(1, "x"), (1, "y"), (2, "z")])), "x y | z");
        // The submenu stands where its first item would, whatever the groups of the others are.
        let lines = menu(&[(1, "x"), (2, "go.a"), (2, "y"), (3, "go.b"), (4, "z")]);
        assert_eq!(shown(&lines), "x | go(go.a go.b) y | z");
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

    #[test]
    fn e19_the_keys_go_over_what_can_be_chosen() {
        let lines = menu(&[(1, "x"), (1, "gray"), (2, "go.gray"), (2, "go.a"), (3, "z")]);
        assert_eq!(shown(&lines), "x gray | go(go.gray go.a) | z");
        let go = |place: Place, key| match press(&lines, place, key) {
            Does::Goes(place) => place,
            does => panic!("{does:?}"),
        };
        let at = |line| Place {
            line: Some(line),
            inside: None,
        };
        let inside = |item| Place {
            line: Some(3),
            inside: Some(item),
        };
        let nothing = Place::default();
        assert_eq!(go(nothing, Press::Down), at(0));
        assert_eq!(go(nothing, Press::Up), at(5));
        // Over the gray one and the separator, and round.
        assert_eq!(go(at(0), Press::Down), at(3));
        assert_eq!(go(at(5), Press::Down), at(0));
        assert_eq!(go(at(0), Press::Up), at(5));
        // Into the submenu, where the first one is gray, and back.
        assert_eq!(go(at(3), Press::Right), inside(Some(1)));
        assert_eq!(go(at(3), Press::Enter), inside(Some(1)));
        assert_eq!(go(inside(Some(1)), Press::Down), inside(Some(1)));
        assert_eq!(go(inside(Some(1)), Press::Left), at(3));
        assert_eq!(go(inside(Some(1)), Press::Escape), at(3));
        // Without a submenu there is no way to the side.
        assert_eq!(go(at(0), Press::Right), at(0));
        assert_eq!(go(at(0), Press::Left), at(0));

        let chosen = |place, key| match press(&lines, place, key) {
            Does::Chooses(command) => command,
            does => panic!("{does:?}"),
        };
        assert_eq!(chosen(at(0), Press::Enter), "x");
        assert_eq!(chosen(inside(Some(1)), Press::Enter), "go.a");
        assert_eq!(go(inside(None), Press::Enter), inside(None));
        assert_eq!(press(&lines, nothing, Press::Enter), Does::Closes);
        assert_eq!(press(&lines, at(3), Press::Escape), Does::Closes);
    }

    /// Everything is gray: the keys stay where they are, and a submenu opens to be read.
    #[test]
    fn e19_a_menu_where_nothing_can_be_chosen() {
        let lines = menu(&[(1, "gray"), (1, "also.gray")]);
        let place = Place::default();
        assert_eq!(press(&lines, place, Press::Down), Does::Goes(place));
        assert_eq!(press(&[], place, Press::Up), Does::Goes(place));
        let gray = Place {
            line: Some(0),
            inside: None,
        };
        assert_eq!(press(&lines, gray, Press::Enter), Does::Goes(gray));
    }
}
