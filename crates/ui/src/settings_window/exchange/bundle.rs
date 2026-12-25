//! The file with everything the person has set (U59, UI-123, docs/decisions/0192): the texts of their own files, each
//! under its name. One file of text, so it can be read, compared and kept in a repository.
//!
//! ```toml
//! webcyclone-settings = 1
//!
//! [files]
//! "settings.toml" = '''
//! [ui]
//! theme = "themes.dark"
//! '''
//! ```

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use toml::{Table, Value};
use webcyclone_core::write_whole;

use crate::{
    color_schemes::{DIRECTORY, is_a_name},
    editor::templates::file::FILE,
};

/// The key of the version in the file, and the one that is written.
const MARK: &str = "webcyclone-settings";
const VERSION: i64 = 1;
const FILES: &str = "files";
const SETTINGS: &str = "settings.toml";
const KEYMAP: &str = "keymap.toml";
/// A longer file is something else.
const LONGEST: u64 = 16 * 1024 * 1024;

/// What of the settings the person may take or leave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Settings,
    Keymap,
    ColorSchemes,
    LiveTemplates,
}

impl Part {
    /// The part a file belongs to, by its name from the directory of the settings; `None`: no file of the settings, so
    /// nothing outside of the directory is ever written.
    fn of(name: &str) -> Option<Self> {
        match name {
            SETTINGS => Some(Self::Settings),
            KEYMAP => Some(Self::Keymap),
            FILE => Some(Self::LiveTemplates),
            _ => {
                let scheme = name.strip_prefix(DIRECTORY)?.strip_prefix('/')?;
                let scheme = scheme.strip_suffix(".toml")?;
                is_a_name(scheme).then_some(Self::ColorSchemes)
            }
        }
    }
}

/// Why a file is not taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    NotRead(String),
    /// It is not a file of [`Bundle::text`].
    Another,
    /// A later version of the program wrote it.
    Newer,
}

/// The texts of the files of the person by their names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bundle(BTreeMap<String, String>);

impl Bundle {
    /// What the person has in the directory of their settings.
    pub fn of(directory: &Path) -> io::Result<Self> {
        let mut names = vec![SETTINGS.to_owned(), KEYMAP.to_owned(), FILE.to_owned()];
        let schemes = fs::read_dir(directory.join(DIRECTORY));
        names.extend(schemes.into_iter().flatten().flatten().filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some(format!("{DIRECTORY}/{name}"))
        }));
        let mut files = BTreeMap::new();
        for name in names.into_iter().filter(|name| Part::of(name).is_some()) {
            let path = directory.join(&name);
            match fs::read_to_string(&path) {
                Ok(text) => {
                    files.insert(name, text);
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    let said = format!("{}: {error}", path.display());
                    return Err(io::Error::new(error.kind(), said));
                }
            }
        }
        Ok(Self(files))
    }

    /// Reads a file of [`Bundle::text`]. A file in it that is none of the settings is left out.
    pub fn read(file: &Path) -> Result<Self, Refusal> {
        let not_read = |error: io::Error| Refusal::NotRead(error.to_string());
        if fs::metadata(file).map_err(not_read)?.len() > LONGEST {
            return Err(Refusal::Another);
        }
        let text = fs::read(file).map_err(not_read)?;
        Self::parse(&String::from_utf8(text).map_err(|_| Refusal::Another)?)
    }

    fn parse(text: &str) -> Result<Self, Refusal> {
        let table: Table = text.parse().map_err(|_| Refusal::Another)?;
        match table.get(MARK).and_then(Value::as_integer) {
            Some(VERSION) => {}
            Some(version) if version > VERSION => return Err(Refusal::Newer),
            _ => return Err(Refusal::Another),
        }
        let files = table.get(FILES).and_then(Value::as_table);
        let files = files.into_iter().flatten().filter_map(|(name, text)| {
            Part::of(name)?;
            Some((name.clone(), text.as_str()?.to_owned()))
        });
        let files: BTreeMap<_, _> = files.collect();
        match files.is_empty() {
            true => Err(Refusal::Another),
            false => Ok(Self(files)),
        }
    }

    /// The text of the file, with a word about it before everything.
    pub fn text(&self, comment: &str) -> String {
        let files = self.0.iter();
        let files = files.map(|(name, text)| (name.clone(), Value::String(text.clone())));
        let mut table = Table::new();
        table.insert(MARK.to_owned(), Value::Integer(VERSION));
        table.insert(FILES.to_owned(), Value::Table(files.collect()));
        let table = toml::to_string_pretty(&table);
        let comment = comment.lines().map(|line| format!("# {line}\n"));
        comment.collect::<String>() + &table.expect("texts under names are TOML")
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The parts it has something of, each with the number of its files.
    pub fn parts(&self) -> BTreeMap<Part, usize> {
        let mut parts = BTreeMap::new();
        for part in self.0.keys().filter_map(|name| Part::of(name)) {
            *parts.entry(part).or_default() += 1;
        }
        parts
    }

    /// The ones of these settings that its settings give a value to.
    pub fn has_of<'a>(&self, keys: impl Iterator<Item = &'a str>) -> BTreeSet<&'a str> {
        let settings = self.0.get(SETTINGS);
        let settings = settings.and_then(|text| text.parse::<Table>().ok());
        let has = |key: &str| {
            let (table, name) = key.rsplit_once('.').unwrap_or(("", key));
            let tables = table.split('.').filter(|name| !name.is_empty());
            let inner = |table: Option<&Table>, name: &str| table?.get(name)?.as_table().cloned();
            let table = tables.fold(settings.clone(), |table, name| inner(table.as_ref(), name));
            table.is_some_and(|table| table.contains_key(name))
        };
        keys.filter(|key| has(key)).collect()
    }

    fn of_parts<'a>(&'a self, parts: &[Part]) -> impl Iterator<Item = (&'a str, &'a str)> {
        let is_wanted = |name: &str| Part::of(name).is_some_and(|part| parts.contains(&part));
        let files = self.0.iter();
        files
            .filter(move |(name, _)| is_wanted(name))
            .map(|(name, text)| (name.as_str(), text.as_str()))
    }

    /// Writes the files of these parts in the place of the ones that are there. The others stay, so does a scheme
    /// under another name.
    pub fn put(&self, directory: &Path, parts: &[Part]) -> io::Result<()> {
        for (name, text) in self.of_parts(parts) {
            write(&directory.join(name), text)?;
        }
        Ok(())
    }

    /// Takes the files of these parts away.
    pub fn remove(&self, directory: &Path, parts: &[Part]) -> io::Result<()> {
        for (name, _) in self.of_parts(parts) {
            match fs::remove_file(directory.join(name)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// Writes it whole into a directory of copies under a name of its own, the next one after the ones there.
    pub fn keep(&self, copies: &Path, comment: &str) -> io::Result<PathBuf> {
        let there = fs::read_dir(copies).into_iter().flatten().flatten();
        let numbers = there.filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let number = name.strip_prefix("settings-")?.strip_suffix(".toml")?;
            number.parse::<u64>().ok()
        });
        let next = numbers.max().unwrap_or_default().saturating_add(1);
        let file = copies.join(format!("settings-{next}.toml"));
        write(&file, &self.text(comment))?;
        Ok(file)
    }
}

/// Writes a file of the person whole.
pub fn write(file: &Path, text: &str) -> io::Result<()> {
    let mut partial = file.to_owned().into_os_string();
    partial.push(".partial");
    write_whole(file, Path::new(&partial), text.as_bytes())
}

#[cfg(test)]
mod tests {
    use webcyclone_core::Paths;

    use super::*;

    fn bundle(files: &[(&str, &str)]) -> Bundle {
        let files = files.iter();
        Bundle(
            files
                .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
                .collect(),
        )
    }

    #[test]
    fn u59_ui123_the_texts_come_back_as_they_were() {
        let texts = "# ours\n[ui]\ntheme = \"a\\\\b\"\n\n'''\r\n\t\"\"\" \u{1}ы";
        let ours = bundle(&[
            (SETTINGS, texts),
            ("color-schemes/My own.toml", ""),
            (KEYMAP, "\n"),
        ]);
        let written = ours.text("one\ntwo");
        assert!(
            written.starts_with("# one\n# two\nwebcyclone-settings = 1\n"),
            "{written}"
        );
        assert_eq!(Bundle::parse(&written), Ok(ours.clone()));
        let parts = [
            (Part::Settings, 1),
            (Part::Keymap, 1),
            (Part::ColorSchemes, 1),
        ];
        assert_eq!(ours.parts(), parts.into());
    }

    #[test]
    fn u59_ui123_another_file_is_not_taken() {
        let parse = |text: &str| Bundle::parse(text);
        for text in [
            "",
            "Call me",
            "[ui]\ntheme = \"a\"\n",
            "webcyclone-settings = 0\n[files]\n\"keymap.toml\" = \"\"\n",
            "webcyclone-settings = 1\n",
            "webcyclone-settings = 1\n[files]\n\"keymap.toml\" = 1\n",
        ] {
            assert_eq!(parse(text), Err(Refusal::Another), "{text}");
        }
        let newer = "webcyclone-settings = 2\nfiles = 1\n";
        assert_eq!(parse(newer), Err(Refusal::Newer));
    }

    /// Nothing is written outside of the directory, whatever the file says.
    #[test]
    fn u59_ui123_a_file_has_only_the_files_of_the_settings() {
        let text = |name: &str| format!("webcyclone-settings = 1\n[files]\n{name:?} = \"x\"\n");
        for name in [
            "../settings.toml",
            "/etc/hosts",
            "trusted-projects.toml",
            "plugins/a/plugin.toml",
            "color-schemes/../settings.toml",
            "color-schemes/a/b.toml",
            "color-schemes/a.icls",
            "color-schemes.toml",
        ] {
            assert_eq!(Bundle::parse(&text(name)), Err(Refusal::Another), "{name}");
        }
        let scheme = "color-schemes/a.toml";
        assert_eq!(Bundle::parse(&text(scheme)), Ok(bundle(&[(scheme, "x")])));
    }

    #[test]
    fn u59_ui123_the_names_are_the_ones_of_the_core() {
        let paths = Paths::new("/config");
        assert_eq!(paths.settings(), Path::new("/config").join(SETTINGS));
        assert_eq!(paths.keymap(), Path::new("/config").join(KEYMAP));
    }

    #[test]
    fn u59_ui123_the_settings_with_a_value_are_known() {
        let ours = bundle(&[(SETTINGS, "[git]\npath = \"x\"\n[a.b]\nc = 1\n")]);
        let keys = ["git.path", "git.other", "a.b.c", "a.b", "a.c", "path"];
        let has = ours.has_of(keys.into_iter());
        assert_eq!(has, ["a.b", "a.b.c", "git.path"].into());
        assert!(Bundle::default().has_of(keys.into_iter()).is_empty());
    }
}
