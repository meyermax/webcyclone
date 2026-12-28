//! The type of a file that the person chose (E52, ED-154, docs/decisions/0177): Override File Type is about one file, after
//! the next start too (the set of the projects keeps it, `crate::projects::session`), Associate with File Type about the files of a name or an extension, in the setting
//! `editor.file-types`. Without either the name says the language, as the documents have it.

use std::{collections::HashMap, path::Path};

use webcyclone_core::{
    Associations, LANGUAGES, Registry, SettingsLayer,
    api::{
        languages::Language,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use super::own_types;
use crate::editor::{Editor, files};

/// `*.foo = typescript, Jakefile = javascript`.
pub const FILE_TYPES: &str = "editor.file-types";

/// The languages the person chose for files of the project, by the names of the documents.
#[derive(Debug, Default)]
pub struct Chosen(HashMap<String, String>);

impl Chosen {
    pub fn of(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// Files have other names, open or not: what the person chose for them stays. `renamed`: the new name of one of them,
    /// `None` for a file that stays where it was.
    pub fn moved(&mut self, renamed: impl Fn(&str) -> Option<String>) {
        let chosen = std::mem::take(&mut self.0).into_iter();
        let chosen = chosen.map(|(name, language)| (renamed(&name).unwrap_or(name), language));
        self.0 = chosen.collect();
    }
}

/// What the next run has to know: the files with the languages the person chose, in the order of their names.
pub(crate) fn kept(editor: &Editor) -> Vec<(String, String)> {
    let chosen = editor.parts.kinds.chosen.0.iter();
    let mut chosen: Vec<_> = chosen
        .map(|(name, language)| (name.clone(), language.clone()))
        .collect();
    chosen.sort();
    chosen
}

/// The choices of the last run, before the files open: a document has its language from the start.
pub(crate) fn put_back(editor: &mut Editor, chosen: impl IntoIterator<Item = (String, String)>) {
    editor.parts.kinds.chosen.0.extend(chosen);
}

/// The pattern of the files that are like this one: `*.foo`, or the whole name of a file without an extension.
pub fn pattern_of(name: &str) -> String {
    let path = Path::new(name);
    match path.extension() {
        Some(extension) => format!("*.{}", extension.to_string_lossy()),
        None => file_name(name).to_owned(),
    }
}

fn file_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// The pairs of the setting; what is not a pair is left out.
pub fn pairs(setting: &str) -> impl Iterator<Item = (&str, &str)> {
    let pairs = setting.split(',').filter_map(|pair| pair.split_once('='));
    let pairs = pairs.map(|(pattern, language)| (pattern.trim(), language.trim()));
    pairs.filter(|(pattern, language)| !pattern.is_empty() && !language.is_empty())
}

/// The setting with another language for a pattern; `None`: the pattern goes.
pub fn with(setting: &str, pattern: &str, language: Option<&str>) -> String {
    let others = pairs(setting).filter(|(known, _)| !known.eq_ignore_ascii_case(pattern));
    let new = language.map(|language| (pattern, language));
    let pairs = others.chain(new);
    let pairs = pairs.map(|(pattern, language)| format!("{pattern} = {language}"));
    pairs.collect::<Vec<_>>().join(", ")
}

pub fn setting(editor: &Editor) -> String {
    let link = editor.link.as_ref();
    match link.map(|link| link.settings.get(FILE_TYPES.into())) {
        Some(Ok(Value::Text(text))) => text,
        _ => String::new(),
    }
}

/// Whether the person gave the files of this name a language: in the setting, or with a type of their own.
pub(super) fn is_associated(editor: &Editor, name: &str) -> bool {
    let setting = setting(editor);
    let of_the_setting = pairs(&setting).map(|(pattern, _)| pattern);
    let own = editor.parts.kinds.own_types.types().iter();
    let of_the_file = own.flat_map(|own| own.files.iter().map(String::as_str));
    let patterns = of_the_setting.chain(of_the_file);
    let patterns = patterns.map(|pattern| (pattern.to_owned(), String::new()));
    Associations::new(patterns).language_of(name).is_some()
}

/// The language of a document: what the person chose, else what its name says.
pub(in crate::editor) fn language_of(editor: &Editor, name: &str) -> String {
    language_of_text(editor, name, "")
}

/// The same; a script and the settings of a tool say it in their text when the name does not (UI-170).
pub(in crate::editor) fn language_of_text(editor: &Editor, name: &str, text: &str) -> String {
    if let Some(chosen) = editor.parts.kinds.chosen.of(name) {
        return chosen.to_owned();
    }
    match &editor.link {
        Some(link) => link.calls.registry().language_of_text(name, text),
        None => webcyclone_core::language_of(name).to_owned(),
    }
}

/// Override File Type of the document in front; `None`: its name says it again.
pub(super) fn choose(editor: &mut Editor, language: Option<String>) {
    let Some(name) = editor.front().map(|tab| tab.name.clone()) else {
        return;
    };
    let chosen = &mut editor.parts.kinds.chosen.0;
    match language {
        Some(language) => chosen.insert(name.clone(), language),
        None => chosen.remove(&name),
    };
    show_the_languages(editor, |tab| tab == name);
}

/// Associate with File Type: every file like the one in front has the language from now on; `None`: no longer.
pub(super) fn associate(editor: &mut Editor, language: Option<String>) {
    let Some(name) = editor.front().map(|tab| tab.name.clone()) else {
        return;
    };
    let pattern = pattern_of(&name);
    let changed = with(&setting(editor), &pattern, language.as_deref());
    let Some(link) = &editor.link else {
        return;
    };
    let messages = link.messages.clone();
    // The value has an effect at once; the file is written by itself.
    match link
        .settings
        .set(SettingsLayer::User, FILE_TYPES, Value::Text(changed))
    {
        Ok(call) => link.runtime.spawn(Box::pin(async move {
            if let Err(error) = call.await {
                messages.command_failed(error);
            }
        })),
        Err(error) => messages.command_failed(error),
    }
    editor.parts.kinds.chosen.0.remove(&name);
    own_types::apply(editor);
}

/// The open documents that `is_about` names have the languages that are theirs now. For the plugins a document of
/// another language is another one: it closes and opens.
pub(in crate::editor) fn show_the_languages(editor: &mut Editor, is_about: impl Fn(&str) -> bool) {
    let about = editor.tabs.iter().filter(|tab| is_about(&tab.name));
    let changed: Vec<(u64, String)> = about
        .map(|tab| (tab.id, language_of_text(editor, &tab.name, &tab.snapshot)))
        .collect();
    let front = editor.front;
    let mut is_front = false;
    let Some(link) = &editor.link else {
        return;
    };
    for tab in &mut editor.tabs {
        let wanted = changed.iter().find(|(id, _)| *id == tab.id);
        let Some((id, language)) = wanted.filter(|(_, language)| *language != tab.language) else {
            continue;
        };
        is_front |= front == Some(*id);
        let (name, file) = (tab.name.clone(), tab.file.clone());
        files::tabs::opens_as(link, tab, name, file, language.clone());
    }
    if is_front {
        files::tabs::front_is_another(editor);
    }
    editor.dirty = true;
}

/// Every language with its name for a person, by the names: the built-in ones and the ones of plugins.
pub fn all(registry: &Registry) -> Vec<(String, String)> {
    let mut languages: Vec<(String, String)> = LANGUAGES
        .map(|id| (id.to_owned(), title(id).to_owned()))
        .into();
    for entry in registry.all::<Language>() {
        let id = &entry.value.id;
        // A language that a plugin of the person has too is one line, by the name of the one that counts.
        if languages.iter().any(|(known, _)| known == id) {
            continue;
        }
        let entry = registry.find::<Language>(id).unwrap_or(entry);
        let name = registry.text(entry.plugin.as_str(), &entry.value.name_key, "en");
        languages.push((entry.value.id.clone(), name));
    }
    languages.sort_by_key(|(_, title)| title.to_lowercase());
    languages
}

/// The name of a built-in language for a person.
pub fn title(language: &str) -> &str {
    match language {
        "typescript" => "TypeScript",
        "typescriptreact" => "TypeScript JSX",
        "javascript" => "JavaScript",
        "javascriptreact" => "JavaScript JSX",
        "json" => "JSON",
        "jsonc" => "JSON with Comments",
        "css" => "CSS",
        "scss" => "SCSS",
        "html" => "HTML",
        "markdown" => "Markdown",
        "plaintext" => "Plain Text",
        other => other,
    }
}

/// The setting of the associations, for the manifest of the plugin.
pub(super) fn contribution() -> Setting {
    Setting {
        key: FILE_TYPES.into(),
        kind: ValueKind::Text,
        default: Value::Text(String::new()),
        description_key: "editor.kinds.settings.file_types".into(),
        choices: Vec::new(),
        program: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e52_the_setting_has_the_pairs_that_can_be_read() {
        let setting = "*.foo = typescript, Jakefile=javascript, broken, = css, *.x =";
        let read: Vec<_> = pairs(setting).collect();
        assert_eq!(read, [("*.foo", "typescript"), ("Jakefile", "javascript")]);
    }

    #[test]
    fn e52_the_setting_takes_another_pair_and_gives_one_back() {
        assert_eq!(with("", "*.foo", Some("css")), "*.foo = css");
        let two = with("*.foo = css", "Jakefile", Some("javascript"));
        assert_eq!(two, "*.foo = css, Jakefile = javascript");
        assert_eq!(
            with(&two, "*.FOO", Some("json")),
            "Jakefile = javascript, *.FOO = json"
        );
        assert_eq!(with(&two, "*.foo", None), "Jakefile = javascript");
        assert_eq!(pattern_of("a/b.test.ts"), "*.ts");
        assert_eq!(pattern_of("a/Makefile"), "Makefile");
        assert_eq!(pattern_of("a/.babelrc"), ".babelrc");
    }

    #[test]
    fn e52_the_type_goes_with_the_files_of_a_directory() {
        let files = [("src/a.foo", "css"), ("b.foo", "json")];
        let files = files.map(|(name, language)| (name.to_owned(), language.to_owned()));
        let mut chosen = Chosen(files.into());
        chosen.moved(|name| Some(format!("lib/{}", name.strip_prefix("src/")?)));
        assert_eq!(chosen.of("lib/a.foo"), Some("css"));
        assert_eq!(chosen.of("src/a.foo"), None);
        assert_eq!(chosen.of("b.foo"), Some("json"), "it stays where it was");
    }

    #[test]
    fn e52_every_language_has_a_name() {
        for language in webcyclone_core::LANGUAGES {
            assert_ne!(title(language), language);
        }
    }
}
