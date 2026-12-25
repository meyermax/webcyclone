//! What of the tabs comes back with the project (U27, UI-147, docs/decisions/0190): the tabs with the names a person gave
//! them, the directories of their shells and the end of their output. It is in the store of the plugin for the project
//! (PL-13), which only its owner may read: the output of a terminal may have a secret in it. The setting
//! `terminal.restore` leaves the output out, or all of it.
//!
//! A key of the store has one thing, so that the output of a tab, the big one, is written when it changed only:
//! `tabs` says which tabs there are and what is in each, `name-<id>`, `runs-<id>`, `directory-<id>` and `output-<id>` are
//! of a terminal, `tab-name-<id>` of a tab. The ids stay the same from run to run.

use std::fmt::Write as _;

use alacritty_terminal::{
    grid::{Dimensions, Row},
    index::{Column, Line},
    term::{
        Term, TermMode,
        cell::{Cell, Flags},
    },
    vte::ansi::{Color, NamedColor},
};
use webcyclone_plugin_api::{
    errors::ApiError,
    storage::{Storage, Store},
};

use crate::{blocks::Blocks, limits::MARKS_LIMIT, sessions::Runs, settings::Restore};

/// The key of the list of the tabs.
const TABS: &str = "tabs";
/// The form of the list; another one is not read.
const VERSION: &str = "1";
const NAME: &str = "name-";
const DIRECTORY: &str = "directory-";
const RUNS: &str = "runs-";
const OUTPUT: &str = "output-";
const TAB_NAME: &str = "tab-name-";

/// How many lines of the output of a terminal come back, and how many bytes with their colors at most.
pub const OUTPUT_LINES: usize = 1000;
pub const OUTPUT_LIMIT: usize = 128 * 1024;

/// The tabs of the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    /// The terminal that had the keys.
    pub active: usize,
    /// How many shells were opened: the next one has the next number.
    pub shells: usize,
    pub tabs: Vec<KeptTab>,
    pub terminals: Vec<KeptTerminal>,
}

/// A tab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptTab {
    pub id: usize,
    /// The name a person gave it.
    pub name: Option<String>,
    /// The terminal in it that has the keys.
    pub last: usize,
    /// Where its terminals are, in one line.
    pub place: String,
}

/// A terminal of a tab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptTerminal {
    pub id: usize,
    pub name: String,
    pub directory: Option<String>,
    /// What it ran, when it was not the shell of the settings (U55).
    pub runs: Runs,
}

fn get(storage: &dyn Storage, key: &str, id: usize) -> Option<String> {
    let value = storage.get(Store::Project, format!("{key}{id}"));
    value.ok().flatten()
}

/// Changes a value that is another one now: the store is written when something in it was set.
fn put(storage: &dyn Storage, key: String, value: Option<String>) {
    if storage.get(Store::Project, key.clone()).ok() != Some(value.clone()) {
        // One that does not fit is not kept.
        let _ = storage.set(Store::Project, key, value);
    }
}

impl Kept {
    /// What the store has; `None`: nothing that can be read. The error says that the store itself was not read yet.
    pub fn read(storage: &dyn Storage) -> Result<Option<Self>, ApiError> {
        let list = storage.get(Store::Project, TABS.into())?;
        Ok(list.and_then(|list| Self::of(storage, &list)))
    }

    fn of(storage: &dyn Storage, list: &str) -> Option<Self> {
        let mut lines = list.lines();
        let mut head = lines.next()?.split(' ');
        if head.next()? != VERSION {
            return None;
        }
        let active = head.next()?.parse().ok()?;
        let shells = head.next()?.parse().ok()?;
        let terminals = head.map(|id| {
            let id = id.parse().ok()?;
            Some(KeptTerminal {
                id,
                name: get(storage, NAME, id)?,
                directory: get(storage, DIRECTORY, id),
                runs: get(storage, RUNS, id)
                    .and_then(|runs| Runs::read(&runs))
                    .unwrap_or_default(),
            })
        });
        let terminals = terminals.collect::<Option<_>>()?;
        let tabs = lines.map(|line| {
            let (id, rest) = line.split_once(' ')?;
            let (last, place) = rest.split_once(' ')?;
            let id = id.parse().ok()?;
            Some(KeptTab {
                id,
                name: get(storage, TAB_NAME, id),
                last: last.parse().ok()?,
                place: place.to_owned(),
            })
        });
        Some(Self {
            active,
            shells,
            tabs: tabs.collect::<Option<_>>()?,
            terminals,
        })
    }

    /// Puts the tabs into the store and takes out what is of no terminal and no tab of these.
    pub fn write(&self, storage: &dyn Storage) {
        let mut list = format!("{VERSION} {} {}", self.active, self.shells);
        for terminal in &self.terminals {
            let _ = write!(list, " {}", terminal.id);
        }
        for tab in &self.tabs {
            let _ = write!(list, "\n{} {} {}", tab.id, tab.last, tab.place);
        }
        let tab_ids: Vec<usize> = self.tabs.iter().map(|tab| tab.id).collect();
        let ids: Vec<usize> = self.terminals.iter().map(|it| it.id).collect();
        for (key, ids) in [
            (NAME, &ids),
            (DIRECTORY, &ids),
            (RUNS, &ids),
            (OUTPUT, &ids),
            (TAB_NAME, &tab_ids),
        ] {
            remove(storage, key, |id| !ids.contains(&id));
        }
        for terminal in &self.terminals {
            let (id, name) = (terminal.id, terminal.name.clone());
            put(storage, format!("{NAME}{id}"), Some(name));
            put(
                storage,
                format!("{DIRECTORY}{id}"),
                terminal.directory.clone(),
            );
            put(storage, format!("{RUNS}{id}"), terminal.runs.written());
        }
        for tab in &self.tabs {
            put(storage, format!("{TAB_NAME}{}", tab.id), tab.name.clone());
        }
        let list = (!self.tabs.is_empty()).then_some(list);
        put(storage, TABS.into(), list);
    }
}

/// Takes the values out whose key is `key` with an id that `is_gone`.
fn remove(storage: &dyn Storage, key: &str, is_gone: impl Fn(usize) -> bool) {
    let keys = storage.keys(Store::Project, key.into());
    for found in keys.unwrap_or_default() {
        let id = found[key.len()..].parse().ok();
        if id.is_some_and(&is_gone) {
            put(storage, found, None);
        }
    }
}

/// The end of the output of a terminal as it was kept, to be parsed again.
pub fn output(storage: &dyn Storage, id: usize) -> Option<String> {
    get(storage, OUTPUT, id)
}

pub fn keep_output(storage: &dyn Storage, id: usize, output: Option<String>) {
    put(storage, format!("{OUTPUT}{id}"), output);
}

/// Takes out what the setting does not let the store have.
pub fn forget(storage: &dyn Storage, restore: Restore) {
    match restore {
        Restore::TabsAndOutput => {}
        Restore::Tabs => remove(storage, OUTPUT, |_| true),
        Restore::Nothing => Kept::default().write(storage),
    }
}

/// The last lines of the model with their colors, as a program would write them; the model that parses them has the same
/// text whatever its width is. `None` while a program has the second screen (an editor, a pager): the output is behind it.
///
/// An output that is folded is there whole: the next run has no commands to unfold.
pub fn output_of<T>(term: &Term<T>, blocks: &Blocks) -> Option<String> {
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return None;
    }
    let mut lines = Vec::new();
    let mut left = OUTPUT_LIMIT;
    let rows = term.topmost_line().0..=term.bottommost_line().0;
    let rows = rows.rev().map(|row| &term.grid()[Line(row)]);
    let rows = rows.flat_map(|row| {
        match blocks.folded_in(row) {
            Some(folded) => folded,
            None => std::slice::from_ref(row),
        }
        .iter()
        .rev()
    });
    for row in rows {
        let line = line_of(row);
        // The room under the last line is no output.
        if lines.is_empty() && line == "\r\n" {
            continue;
        }
        if line.len() > left || lines.len() == OUTPUT_LINES {
            break;
        }
        left -= line.len();
        lines.push(line);
    }
    lines.reverse();
    Some(lines.concat())
}

/// A row of the grid; one that goes on in the next row has no end of the line.
fn line_of(row: &Row<Cell>) -> String {
    let columns = row.len();
    let goes_on = row[Column(columns - 1)].flags.contains(Flags::WRAPLINE);
    let is_blank =
        |cell: &Cell| cell.c == ' ' && cell.zerowidth().is_none() && style(cell).is_empty();
    let shown = match goes_on {
        true => columns,
        false => (0..columns)
            .rev()
            .find(|&column| !is_blank(&row[Column(column)]))
            .map_or(0, |last| last + 1),
    };
    let mut text = String::new();
    let mut now = String::new();
    for column in 0..shown {
        let cell = &row[Column(column)];
        // The second half of a wide character and the room before one that went to the next row.
        if (cell.flags).intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let style = style(cell);
        if style != now {
            let _ = write!(text, "\x1b[0{style}m");
            now = style;
        }
        // The model has a tab in the cell where it began; the cells after it are blank.
        text.push(match cell.c.is_control() {
            true => ' ',
            false => cell.c,
        });
        text.extend(cell.zerowidth().into_iter().flatten().take(MARKS_LIMIT));
    }
    if !now.is_empty() {
        text.push_str("\x1b[0m");
    }
    if !goes_on {
        text.push_str("\r\n");
    }
    text
}

/// The attributes of a cell for SGR, each after a semicolon; nothing for a cell without any.
fn style(cell: &Cell) -> String {
    const FLAGS: [(Flags, &str); 11] = [
        (Flags::BOLD, ";1"),
        (Flags::DIM, ";2"),
        (Flags::ITALIC, ";3"),
        (Flags::UNDERLINE, ";4"),
        (Flags::DOUBLE_UNDERLINE, ";4:2"),
        (Flags::UNDERCURL, ";4:3"),
        (Flags::DOTTED_UNDERLINE, ";4:4"),
        (Flags::DASHED_UNDERLINE, ";4:5"),
        (Flags::INVERSE, ";7"),
        (Flags::HIDDEN, ";8"),
        (Flags::STRIKEOUT, ";9"),
    ];
    let mut style = String::new();
    for (flag, code) in FLAGS {
        if cell.flags.contains(flag) {
            style.push_str(code);
        }
    }
    for (color, first, bright, other) in [(cell.fg, 30, 90, 38), (cell.bg, 40, 100, 48)] {
        let _ = match color {
            Color::Named(NamedColor::Foreground | NamedColor::Background) => Ok(()),
            Color::Named(name) => match name as usize {
                color @ 0..8 => write!(style, ";{}", first + color),
                color @ 8..16 => write!(style, ";{}", bright + color - 8),
                _ => Ok(()),
            },
            Color::Indexed(color) => write!(style, ";{other};5;{color}"),
            Color::Spec(rgb) => write!(style, ";{other};2;{};{};{}", rgb.r, rgb.g, rgb.b),
        };
    }
    style
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, sync::Mutex};

    use alacritty_terminal::{
        event::VoidListener,
        term::Config,
        vte::ansi::{Processor, StdSyncHandler},
    };
    use webcyclone_plugin_api::BoxFuture;

    use super::*;
    use crate::session::GridSize;

    /// The store in memory, with the number of the values that were set.
    #[derive(Default)]
    struct Memory(Mutex<(BTreeMap<String, String>, usize)>);

    impl Storage for Memory {
        fn get(&self, _store: Store, key: String) -> Result<Option<String>, ApiError> {
            Ok(self.0.lock().unwrap().0.get(&key).cloned())
        }
        fn keys(&self, _store: Store, prefix: String) -> Result<Vec<String>, ApiError> {
            let kept = self.0.lock().unwrap();
            let keys = kept.0.keys().filter(|key| key.starts_with(&prefix));
            Ok(keys.cloned().collect())
        }
        fn set(&self, _store: Store, key: String, value: Option<String>) -> Result<(), ApiError> {
            let mut kept = self.0.lock().unwrap();
            kept.1 += 1;
            match value {
                Some(value) => kept.0.insert(key, value),
                None => kept.0.remove(&key),
            };
            Ok(())
        }
        fn flush(&self, _store: Store) -> BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(async { Ok(()) })
        }
    }

    impl Memory {
        fn keys(&self) -> Vec<String> {
            self.0.lock().unwrap().0.keys().cloned().collect()
        }
        fn sets(&self) -> usize {
            self.0.lock().unwrap().1
        }
    }

    fn parsed(columns: usize, lines: usize, text: &str) -> Term<VoidListener> {
        let config = Config {
            scrolling_history: 5000,
            ..Config::default()
        };
        let mut term = Term::new(config, &GridSize { columns, lines }, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, text.as_bytes());
        term
    }

    fn terminal(id: usize, name: &str, directory: Option<&str>) -> KeptTerminal {
        KeptTerminal {
            id,
            name: name.into(),
            directory: directory.map(str::to_owned),
            runs: Runs::Shell,
        }
    }

    fn two_tabs() -> Kept {
        Kept {
            active: 4,
            shells: 5,
            tabs: vec![
                KeptTab {
                    id: 1,
                    name: Some("the \"server\"\nof me".into()),
                    last: 4,
                    place: "row 0.5 1 4".into(),
                },
                KeptTab {
                    id: 3,
                    name: None,
                    last: 3,
                    place: "3".into(),
                },
            ],
            terminals: vec![
                terminal(1, "Local", Some("/work/a b")),
                KeptTerminal {
                    runs: Runs::Server("me@build:22".into()),
                    ..terminal(4, "Local (4)", None)
                },
                terminal(3, "Local (3)", Some("/work")),
            ],
        }
    }

    /// UI-147: the tabs are read as they were written, and what did not change is not set again: the store is written
    /// whole for every change.
    #[test]
    fn u27_ui147_the_tabs_are_kept() {
        let memory = Memory::default();
        assert_eq!(Kept::read(&memory), Ok(None));
        let mut kept = two_tabs();
        kept.write(&memory);
        assert_eq!(Kept::read(&memory), Ok(Some(kept.clone())));
        keep_output(&memory, 3, Some("made".into()));
        keep_output(&memory, 4, Some("tested".into()));
        let before = memory.sets();
        kept.write(&memory);
        keep_output(&memory, 4, Some("tested".into()));
        assert_eq!(memory.sets(), before);

        // A tab that is gone takes what was kept of its terminals with it.
        kept.tabs.remove(0);
        kept.terminals.drain(..2);
        kept.active = 3;
        kept.write(&memory);
        assert_eq!(Kept::read(&memory), Ok(Some(kept)));
        assert_eq!(memory.keys(), ["directory-3", "name-3", "output-3", "tabs"]);
        assert_eq!(output(&memory, 3).as_deref(), Some("made"));
    }

    /// A list of another version of the program, or one that somebody changed, is no list.
    #[test]
    fn u27_a_list_that_does_not_read_is_none() {
        let memory = Memory::default();
        two_tabs().write(&memory);
        let list = memory.get(Store::Project, TABS.into()).unwrap().unwrap();
        assert_eq!(list, "1 4 5 1 4 3\n1 4 row 0.5 1 4\n3 3 3");
        for other in [
            "",
            "2 4 5 1 4 3\n1 4 row 0.5 1 4\n3 3 3",
            "1 4",
            "1 4 5 x\n3 3 3",
            "1 4 5 7\n7 7 7",
            "1 4 5 3\n3",
            "1 4 5 3\n3 x 3",
        ] {
            memory
                .set(Store::Project, TABS.into(), Some(other.into()))
                .unwrap();
            assert_eq!(Kept::read(&memory), Ok(None), "{other:?}");
        }
    }

    /// U55: what a terminal ran and this version does not know is a shell.
    #[test]
    fn u55_what_is_not_known_is_a_shell() {
        let memory = Memory::default();
        two_tabs().write(&memory);
        let written = memory.get(Store::Project, "runs-4".into()).unwrap();
        assert_eq!(written.as_deref(), Some("ssh me@build:22"));
        let other = Some("container build".into());
        memory.set(Store::Project, "runs-4".into(), other).unwrap();
        let kept = Kept::read(&memory).unwrap().unwrap();
        assert!(kept.terminals.iter().all(|it| it.runs == Runs::Shell));
        assert_eq!(kept.terminals.len(), 3);
    }

    /// The setting `terminal.restore`: what it does not let the store have goes at once.
    #[test]
    fn u27_what_is_not_to_be_kept_goes() {
        let memory = Memory::default();
        two_tabs().write(&memory);
        keep_output(&memory, 3, Some("a secret".into()));
        forget(&memory, Restore::TabsAndOutput);
        assert!(output(&memory, 3).is_some());
        forget(&memory, Restore::Tabs);
        assert_eq!(output(&memory, 3), None);
        assert_eq!(Kept::read(&memory), Ok(Some(two_tabs())));
        keep_output(&memory, 3, Some("a secret".into()));
        forget(&memory, Restore::Nothing);
        assert!(memory.keys().is_empty(), "{:?}", memory.keys());
    }

    /// UI-147: the output comes back with its colors, its wide characters and its long lines, also into a window of
    /// another width; the empty room under it does not.
    #[test]
    fn u27_ui147_the_output_is_written_as_it_was() {
        let text = "plain \x1b[1;31mred\x1b[0m and \x1b[38;5;208;4:3mcurly\x1b[0m\r\n\
                    \x1b[2;3;7;9;48;2;1;2;3mall of it\x1b[0m\ttab \x1b[95;104mbright\x1b[0m\r\n\
                    \r\n\
                    a room of its own                    goes on\r\n\
                    漢字 and e\u{301} go on and on and on and on and on to the next row\r\n\
                    $ ";
        let first = parsed(30, 10, text);
        let kept = output_of(&first, &Blocks::default()).unwrap();
        assert!(kept.ends_with("$\r\n"), "{kept:?}");
        for columns in [30, 80] {
            let (one, other) = (parsed(columns, 10, text), parsed(columns, 10, &kept));
            for line in 0..10 {
                for column in 0..columns {
                    let at = |term: &Term<VoidListener>| {
                        let mut cell = term.grid()[Line(line)][Column(column)].clone();
                        // A tab is the blank room it left.
                        cell.c = if cell.c == '\t' { ' ' } else { cell.c };
                        cell
                    };
                    assert_eq!(at(&one), at(&other), "{columns}: {line}:{column}");
                }
            }
        }
        assert_eq!(
            output_of(&parsed(30, 10, ""), &Blocks::default()).as_deref(),
            Some("")
        );
    }

    /// U27: the end of a long output is kept, whole lines of it, not more than the limits; behind the second screen there
    /// is nothing to take.
    #[test]
    fn u27_the_output_has_its_limits() {
        let lines: String = (0..3000).map(|line| format!("line {line}\r\n")).collect();
        let kept = output_of(&parsed(80, 24, &lines), &Blocks::default()).unwrap();
        assert_eq!(kept.lines().count(), OUTPUT_LINES);
        assert!(kept.starts_with("line 2000\r\n"), "{:?}", &kept[..20]);
        assert!(kept.ends_with("line 2999\r\n"));

        let wide = format!("{}\r\n", "x".repeat(400));
        let kept = output_of(&parsed(400, 24, &wide.repeat(900)), &Blocks::default()).unwrap();
        assert_eq!(kept.len(), OUTPUT_LIMIT / wide.len() * wide.len());

        assert_eq!(
            output_of(
                &parsed(80, 24, "before\r\n\x1b[?1049hvim"),
                &Blocks::default()
            ),
            None
        );
    }
}
