//! The layouts with a name, and their file `tool-window-layouts.toml` in the directory of the data of the person: all the
//! projects and all the windows of the program share it, so it is read anew for every choice and changed under a lock
//! (AR-4: never on the thread that draws).
//!
//! A file that cannot be read, or one of a later version, is left as it is: the person hears of it, and nothing is lost.

use std::{
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use rust_i18n::t;
use toml::{Table, Value};
use webcyclone_core::{Paths, lock_for_writing, write_whole};

use crate::shell::places::{Layout, kept};

const FILE: &str = "tool-window-layouts.toml";
const LOCK: &str = "tool-window-layouts.lock";
const HEADER: &str =
    "# The layouts of the tool windows (Window | Layouts); the one without a name is Default.\n";
/// The version this build writes and reads.
const VERSION: i64 = 1;
/// How many layouts there are at most, and how many characters a name has.
pub const LIMIT: usize = 50;
pub const LONGEST_NAME: usize = 60;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layouts {
    /// The name of the one in use; empty: Default.
    pub current: String,
    /// In the order they were made. The one with an empty name is what the person made of Default.
    pub all: Vec<(String, Layout)>,
}

/// What a person wants of the layouts.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Only what the file says.
    Nothing,
    Use(String),
    /// The one in use becomes this.
    Save(Layout),
    /// A new one, in use from now on.
    SaveAs(String, Layout),
    /// The one in use gets another name.
    Rename(String),
    /// The one in use goes, and Default is in use.
    Delete(String),
}

/// Why it cannot be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    NotAName,
    IsTaken,
    TooMany,
    /// Another window of the program deleted it.
    IsGone,
    /// Default has no other name and does not go.
    IsDefault,
}

impl Layouts {
    pub fn get(&self, name: &str) -> Option<&Layout> {
        let mut all = self.all.iter();
        all.find(|(known, _)| known == name).map(|(_, it)| it)
    }

    /// The names a person gave.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let names = self.all.iter().map(|(name, _)| name.as_str());
        names.filter(|name| !name.is_empty())
    }

    /// A name as it is kept: names that differ in capitals only are the same for a person.
    fn checked(&self, name: &str, but: Option<&str>) -> Result<String, Wrong> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > LONGEST_NAME || name.contains(char::is_control)
        {
            return Err(Wrong::NotAName);
        }
        let is_same = |other: &str| other.to_lowercase() == name.to_lowercase();
        let mut others = self.names().filter(|other| Some(*other) != but);
        match is_same(&t!("layouts.default")) || others.any(is_same) {
            true => Err(Wrong::IsTaken),
            false => Ok(name.to_owned()),
        }
    }

    pub fn change(&mut self, change: &Change) -> Result<(), Wrong> {
        match change {
            Change::Nothing => {}
            Change::Use(name) => {
                if !name.is_empty() && self.get(name).is_none() {
                    return Err(Wrong::IsGone);
                }
                self.current.clone_from(name);
            }
            Change::Save(layout) => {
                let current = &self.current;
                match self.all.iter_mut().find(|(name, _)| name == current) {
                    Some((_, kept)) => kept.clone_from(layout),
                    None => self.all.push((current.clone(), layout.clone())),
                }
            }
            Change::SaveAs(name, layout) => {
                let name = self.checked(name, None)?;
                if self.names().count() >= LIMIT {
                    return Err(Wrong::TooMany);
                }
                self.all.push((name.clone(), layout.clone()));
                self.current = name;
            }
            Change::Rename(to) => {
                if self.current.is_empty() {
                    return Err(Wrong::IsDefault);
                }
                let to = self.checked(to, Some(&self.current))?;
                let from = std::mem::replace(&mut self.current, to.clone());
                for (name, _) in self.all.iter_mut().filter(|(name, _)| *name == from) {
                    name.clone_from(&to);
                }
            }
            Change::Delete(name) => {
                if name.is_empty() {
                    return Err(Wrong::IsDefault);
                }
                self.all.retain(|(known, _)| known != name);
                if self.current == *name {
                    self.current.clear();
                }
            }
        }
        Ok(())
    }
}

/// What the text of the file says; the error is what is wrong with it.
fn parsed(text: &str) -> Result<Layouts, String> {
    let table: Table = text
        .parse()
        .map_err(|error: toml::de::Error| error.message().to_owned())?;
    let version = table.get("version").and_then(Value::as_integer);
    if version != Some(VERSION) {
        return Err(format!("its version is not {VERSION}"));
    }
    let mut layouts = Layouts::default();
    let entries = table.get("layouts").and_then(Value::as_array);
    for entry in entries.into_iter().flatten().filter_map(Value::as_table) {
        let Some(name) = entry.get("name").and_then(Value::as_str) else {
            continue;
        };
        if layouts.get(name).is_some() || layouts.all.len() > LIMIT {
            continue;
        }
        let places = entry.get("places").and_then(Value::as_array);
        let places = places.into_iter().flatten().filter_map(Value::as_table);
        let layout = Layout {
            arrangement: kept::read(entry.get("layout")),
            places: places.filter_map(kept::place).collect(),
        };
        layouts.all.push((name.to_owned(), layout));
    }
    let current = table.get("current").and_then(Value::as_str);
    let current = current.filter(|name| layouts.get(name).is_some());
    layouts.current = current.unwrap_or_default().to_owned();
    Ok(layouts)
}

fn text(layouts: &Layouts) -> io::Result<String> {
    let entries = layouts.all.iter().map(|(name, layout)| {
        let places = layout.places.iter().map(kept::place_table);
        let mut entry = Table::from_iter([
            ("name".to_owned(), Value::String(name.clone())),
            (
                "places".to_owned(),
                Value::Array(places.map(Value::Table).collect()),
            ),
        ]);
        if let Some(arrangement) = kept::written(&layout.arrangement) {
            entry.insert("layout".to_owned(), arrangement);
        }
        Value::Table(entry)
    });
    let table = Table::from_iter([
        ("version".to_owned(), Value::Integer(VERSION)),
        ("current".to_owned(), Value::String(layouts.current.clone())),
        ("layouts".to_owned(), Value::Array(entries.collect())),
    ]);
    let text = toml::to_string(&table).map_err(io::Error::other)?;
    Ok(format!("{HEADER}{text}"))
}

/// What came of a change: the layouts as they are now, and why the change was not made.
pub type Changed = (Layouts, Option<Wrong>);

/// The file cannot be read: what is wrong with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Unreadable(pub String);

#[derive(Clone, Debug)]
pub struct LayoutsFile(PathBuf);

impl LayoutsFile {
    pub fn of(paths: &Paths) -> Self {
        Self(paths.data_dir().join(FILE))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// A file that is not there is no layouts.
    pub fn read(&self) -> Result<Layouts, Unreadable> {
        match std::fs::read_to_string(&self.0) {
            Ok(text) => parsed(&text).map_err(Unreadable),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Layouts::default()),
            Err(error) => Err(Unreadable(error.to_string())),
        }
    }

    /// Changes what the file has now. A change that cannot be made, or that changes nothing, writes nothing.
    pub fn change(&self, change: &Change) -> io::Result<Result<Changed, Unreadable>> {
        let lock = lock_for_writing(&self.0.with_file_name(LOCK))?;
        let changed = match self.read() {
            Err(unreadable) => Ok(Err(unreadable)),
            Ok(before) => {
                let mut layouts = before.clone();
                match layouts.change(change) {
                    Err(wrong) => Ok(Ok((before, Some(wrong)))),
                    Ok(()) if layouts == before => Ok(Ok((before, None))),
                    Ok(()) => self.write(&layouts).map(|()| Ok((layouts, None))),
                }
            }
        };
        // The lock goes with the file handle too.
        let _ = lock.unlock();
        changed
    }

    fn write(&self, layouts: &Layouts) -> io::Result<()> {
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let number = WRITES.fetch_add(1, Ordering::Relaxed);
        let partial = format!("toml.{}.{number}", std::process::id());
        let partial = self.0.with_extension(partial);
        write_whole(&self.0, &partial, text(layouts)?.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::tool_windows::Dock;

    use super::*;
    use crate::shell::places::{Arrangement, PlaceState, Slot};

    fn layout(window: &str) -> Layout {
        Layout {
            arrangement: Arrangement {
                orders: vec![(Slot::second(Dock::Left), vec![window.to_owned()])],
                ..Arrangement::default()
            },
            places: vec![PlaceState {
                location: Dock::Bottom,
                is_open: true,
                size: 312.5,
                front: Some(window.to_owned()),
            }],
        }
    }

    fn changed(file: &LayoutsFile, change: Change) -> Changed {
        file.change(&change).expect("written").expect("read")
    }

    /// U26, UI-30: the layouts are read as they were written, by any window of the program: a new one is in use, the one in
    /// use is saved, renamed and deleted.
    #[test]
    fn u26_the_layouts_are_read_as_they_were_written() {
        let data = tempfile::tempdir().unwrap();
        let file = LayoutsFile::of(&Paths::new(data.path()));
        assert_eq!(file.read(), Ok(Layouts::default()));
        changed(&file, Change::Nothing);
        assert!(!file.path().exists(), "nothing to write");

        changed(&file, Change::SaveAs(" Review ".into(), layout("git.log")));
        changed(&file, Change::SaveAs("Tests".into(), layout("run.tests")));
        let layouts = file.read().unwrap();
        assert_eq!(layouts.current, "Tests");
        assert_eq!(layouts.get("Review"), Some(&layout("git.log")));

        changed(&file, Change::Use("Review".into()));
        changed(&file, Change::Save(layout("todo.window")));
        changed(&file, Change::Rename("review".into()));
        let layouts = file.read().unwrap();
        assert_eq!(layouts.names().collect::<Vec<_>>(), ["review", "Tests"]);
        assert_eq!(layouts.current, "review");
        assert_eq!(layouts.get("review"), Some(&layout("todo.window")));
        assert_eq!(layouts.get("Tests"), Some(&layout("run.tests")));

        changed(&file, Change::Delete("review".into()));
        let layouts = file.read().unwrap();
        assert_eq!((layouts.current.as_str(), layouts.all.len()), ("", 1));
        // Default is saved without a name.
        changed(&file, Change::Save(layout("git.log")));
        let layouts = file.read().unwrap();
        assert_eq!(layouts.get(""), Some(&layout("git.log")));
        assert_eq!(layouts.names().collect::<Vec<_>>(), ["Tests"]);
    }

    /// U26: a name that is none, one that is taken, whatever its capitals, and what Default cannot do.
    #[test]
    fn u26_a_layout_has_a_name_of_its_own() {
        let mut layouts = Layouts::default();
        let mut wrong = |change: Change| layouts.change(&change).err();
        let new = |name: &str| Change::SaveAs(name.into(), layout("a"));
        for name in ["", "  ", "a\nb", &"x".repeat(LONGEST_NAME + 1)] {
            assert_eq!(wrong(new(name)), Some(Wrong::NotAName), "{name:?}");
        }
        assert_eq!(wrong(Change::Rename("b".into())), Some(Wrong::IsDefault));
        let nameless = Change::Delete(String::new());
        assert_eq!(wrong(nameless), Some(Wrong::IsDefault));
        assert_eq!(wrong(new(&"x".repeat(LONGEST_NAME))), None);
        assert_eq!(wrong(new("Review")), None);
        assert_eq!(wrong(new("REVIEW")), Some(Wrong::IsTaken));
        assert_eq!(wrong(new("default")), Some(Wrong::IsTaken));
        assert_eq!(wrong(Change::Rename("REVIEW".into())), None);
        assert_eq!(wrong(Change::Use("Gone".into())), Some(Wrong::IsGone));
        for number in 2..LIMIT {
            assert_eq!(wrong(new(&number.to_string())), None);
        }
        assert_eq!(wrong(new("one more")), Some(Wrong::TooMany));
    }

    /// U26: a file with a mistake in it, or one of a later version, is not written over; an entry of a wrong kind does not
    /// take the others with it.
    #[test]
    fn u26_a_file_that_cannot_be_read_stays() {
        let data = tempfile::tempdir().unwrap();
        let file = LayoutsFile::of(&Paths::new(data.path()));
        for text in [
            "version = ",
            "version = 2\ncurrent = \"a\"",
            "current = \"a\"",
        ] {
            std::fs::write(file.path(), text).unwrap();
            let changed = file.change(&Change::SaveAs("b".into(), layout("b")));
            assert!(matches!(changed, Ok(Err(Unreadable(_)))), "{text}");
            assert_eq!(std::fs::read_to_string(file.path()).unwrap(), text);
        }
        let text = r#"
            version = 1
            current = "gone"
            layouts = [5, { places = [] }, { name = "a", places = 3, layout = "none" }, { name = "a" }]
        "#;
        std::fs::write(file.path(), text).unwrap();
        let layouts = file.read().unwrap();
        assert_eq!(layouts.current, "");
        assert_eq!(layouts.all, [("a".to_owned(), Layout::default())]);
    }
}
