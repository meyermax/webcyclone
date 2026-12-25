//! What Find in Files keeps between the runs of the program (N36), in the data of the plugin `editor`: where its window
//! is, how big and whether it is pinned, the same in every project; the masks, the directory and the switches in each
//! project. What was looked for is not kept: a password may be among it.

use toml::{Table, Value};
use webcyclone_core::api::storage::{Storage as _, Store};

use super::{
    FindInFiles, Scope,
    within::{Context, FileSet},
};
use crate::{
    bell::{Inbox, answer_of},
    editor::find::session::Used,
    window::State,
};

const PLUGIN: &str = "editor";
/// The key in both stores.
const KEY: &str = "find-in-files";
const STORES: [Store; 2] = [Store::Global, Store::Project];

/// The names of the scopes in the store.
const SCOPES: [(&str, Scope); 4] = [
    ("project", Scope::Project),
    ("module", Scope::Module),
    ("directory", Scope::Directory),
    ("file-set", Scope::FileSet),
];

/// The texts of [`STORES`].
type Texts = [Option<String>; 2];

/// Whether the stores are read: nothing is written before.
#[derive(Default)]
pub(super) enum Kept {
    #[default]
    NotRead,
    Reading(Inbox<Texts>),
    /// What the stores have now, or would have.
    Read(Texts),
}

/// The start of a frame: the stores are read once the project is there. Whether the window changed.
pub(super) fn poll(s: &mut State) -> bool {
    let dialog = &mut s.find_in_files;
    match &dialog.stored {
        Kept::Read(_) => false,
        Kept::NotRead => {
            if let Some(project) = &s.project {
                let storage = project.own.storage.of(PLUGIN);
                let texts = answer_of(project, &s.bell, async move {
                    storage.read().await;
                    // A store that cannot be read says so itself.
                    STORES.map(|store| storage.get(store, KEY.into()).ok().flatten())
                });
                dialog.stored = Kept::Reading(texts);
            }
            false
        }
        Kept::Reading(texts) => {
            let Some(texts) = texts.drain().pop() else {
                return false;
            };
            dialog.read(&texts);
            dialog.stored = Kept::Read(dialog.texts());
            true
        }
    }
}

/// Keeps what changed; the core writes it to the disk.
pub(super) fn save(s: &mut State) {
    let dialog = &mut s.find_in_files;
    let texts = dialog.texts();
    let (Kept::Read(kept), Some(project)) = (&mut dialog.stored, &s.project) else {
        return;
    };
    if *kept == texts {
        return;
    }
    let storage = project.own.storage.of(PLUGIN);
    for ((store, text), kept) in STORES.into_iter().zip(&texts).zip(&*kept) {
        // A store that cannot be written says so itself.
        if text != kept {
            let _ = storage.set(store, KEY.into(), text.clone());
        }
    }
    *kept = texts;
}

impl FindInFiles {
    fn read(&mut self, texts: &Texts) {
        // What is no TOML any more is as nothing.
        let [window, settings] = [0, 1].map(|store| {
            let text = texts[store].as_deref().unwrap_or_default();
            text.parse::<Table>().unwrap_or_default()
        });
        self.place = pair(&window, "place").or(self.place);
        self.size = pair(&window, "size").or(self.size);
        self.is_pinned |= is_on(&window, "pinned");
        if let Some(height) = window.get("lines-height").and_then(number) {
            self.lines_height = height;
        }
        for (key, used) in [
            ("masks", &mut self.kept.masks),
            ("directories", &mut self.kept.directories),
        ] {
            texts_of(&settings, key).for_each(|text| used.add(text));
        }
        // The person was faster than the disk.
        if self.live.asked().is_some() {
            return;
        }
        let text = |key: &str| settings.get(key).and_then(Value::as_str);
        if let Some(mask) = text("mask") {
            self.mask = rune::TextEdit::new(mask);
        }
        if let Some(directory) = text("directory") {
            self.directory = rune::TextEdit::new(directory);
        }
        self.mask_on = is_on(&settings, "mask-on");
        if let Some((_, scope)) = SCOPES.iter().find(|(name, _)| text("scope") == Some(name)) {
            self.scope = *scope;
        }
        let set = FileSet::ALL
            .into_iter()
            .find(|it| text("file-set") == Some(it.name()));
        self.file_set = set.unwrap_or_default();
        if let Some(name) = text("named-scope") {
            (self.file_set, self.named) = (FileSet::Named, Some(name.to_owned()));
        }
        let context = Context::ALL
            .into_iter()
            .find(|it| text("context") == Some(it.name()));
        self.context = context.unwrap_or_default();
        self.is_flat = is_on(&settings, "without-subdirectories");
        self.match_case = is_on(&settings, "match-case");
        self.whole_words = is_on(&settings, "whole-words");
        self.is_regex = is_on(&settings, "regular-expression");
        self.keeps_case = is_on(&settings, "preserve-case");
        self.reuses_a_tab = is_on(&settings, "reuse-tab");
    }

    fn texts(&self) -> Texts {
        let pair = |[a, b]: [f32; 2]| Value::Array(vec![float(a), float(b)]);
        let mut window = Table::new();
        let places = [("place", self.place), ("size", self.size)];
        for (key, value) in places {
            window.extend(value.map(|value| (key.to_owned(), pair(value))));
        }
        window.insert("lines-height".into(), float(self.lines_height));
        window.insert("pinned".into(), self.is_pinned.into());

        let mut settings = Table::new();
        for (key, text) in [("mask", &self.mask), ("directory", &self.directory)] {
            settings.insert(key.into(), text.text.as_str().into());
        }
        for (key, is_on) in [
            ("mask-on", self.mask_on),
            ("without-subdirectories", self.is_flat),
            ("match-case", self.match_case),
            ("whole-words", self.whole_words),
            ("regular-expression", self.is_regex),
            ("preserve-case", self.keeps_case),
            ("reuse-tab", self.reuses_a_tab),
        ] {
            settings.insert(key.into(), is_on.into());
        }
        let scope = SCOPES.iter().find(|(_, scope)| *scope == self.scope);
        for (key, name) in [
            ("scope", scope.map_or("project", |(name, _)| *name)),
            ("file-set", self.file_set.name()),
            ("context", self.context.name()),
        ] {
            settings.insert(key.into(), name.into());
        }
        if let (FileSet::Named, Some(name)) = (self.file_set, &self.named) {
            settings.insert("named-scope".into(), name.as_str().into());
        }
        // The last one of the file is the newest: it is added last.
        let list = |used: &Used| {
            Value::Array(
                used.all()
                    .iter()
                    .rev()
                    .map(|it| it.as_str().into())
                    .collect(),
            )
        };
        settings.insert("masks".into(), list(&self.kept.masks));
        settings.insert("directories".into(), list(&self.kept.directories));
        [window, settings].map(|table| Some(table.to_string()))
    }
}

fn float(number: f32) -> Value {
    Value::Float(number.round().into())
}

fn number(value: &Value) -> Option<f32> {
    let number = value.as_float()? as f32;
    number.is_finite().then_some(number)
}

fn pair(table: &Table, key: &str) -> Option<[f32; 2]> {
    match table.get(key)?.as_array()?.as_slice() {
        [a, b] => Some([number(a)?, number(b)?]),
        _ => None,
    }
}

fn is_on(table: &Table, key: &str) -> bool {
    table.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn texts_of<'a>(table: &'a Table, key: &str) -> impl Iterator<Item = &'a str> {
    let list = table.get(key).and_then(Value::as_array);
    list.into_iter().flatten().filter_map(Value::as_str)
}

#[cfg(test)]
mod tests {
    use rune::TextEdit;

    use super::*;

    /// N36: what is written is read back; a text that is not of this window changes nothing.
    #[test]
    fn n36_the_settings_are_read_as_they_were_written() {
        let mut dialog = FindInFiles {
            place: Some([10., 20.]),
            size: Some([700., 500.]),
            is_pinned: true,
            lines_height: 180.,
            mask: TextEdit::new("*.ts, !*.test.ts"),
            mask_on: true,
            directory: TextEdit::new("src"),
            scope: Scope::FileSet,
            file_set: FileSet::Changed,
            context: Context::ExceptStrings,
            is_flat: true,
            whole_words: true,
            reuses_a_tab: true,
            ..FindInFiles::default()
        };
        for mask in ["*.a", "*.b"] {
            dialog.kept.masks.add(mask);
        }
        let written = dialog.texts();
        let mut read = FindInFiles::default();
        read.read(&written);
        assert_eq!(read.texts(), written);
        assert_eq!(read.kept.masks.all(), ["*.b", "*.a"]);
        assert_eq!((read.place, read.size), (dialog.place, dialog.size));
        assert!(read.is_pinned && read.mask_on && read.whole_words && read.reuses_a_tab);
        assert!(!read.match_case && read.is_flat);
        assert_eq!(read.scope, Scope::FileSet);
        assert_eq!(read.file_set, FileSet::Changed);
        assert_eq!(read.context, Context::ExceptStrings);

        let mut other = FindInFiles::default();
        let before = other.texts();
        for text in [
            "no TOML [",
            "place = [1.0]\nsize = \"big\"\npinned = 3\nmasks = 7",
        ] {
            other.read(&[Some(text.into()), Some(text.into())]);
            assert_eq!(other.texts(), before, "{text}");
        }
    }
}
