//! Typos (L31, LG-106, LG-107, docs/decisions/0211): the words in sight that no dictionary knows have a wave, and the list
//! of ⌥⏎ has what they may be and takes them into a dictionary. The dictionaries are the ones of the system
//! (`rune::spell`: English, Russian and the other languages that the person has there), the words of the trade
//! (`webcyclone_core::spelling`), the words that the person saved for themselves and for the project, and their files.
//!
//! What a word is of the code — a name where it is declared, a comment, a string — the structure of the text says. The
//! system is asked a few words in a frame, and each word once.

use std::{
    collections::{HashMap, HashSet},
    fs,
    ops::Range,
    path::PathBuf,
};

use async_channel::Receiver;
use rune::{Color, DecorationStyle, TextDecoration};
use rust_i18n::t;
use webcyclone_core::{
    SettingsLayer, SettingsStore,
    api::{
        commands::{Argument, Command, Parameter},
        documents::DocumentEdits,
        errors::ApiError,
        manifest::Contribution,
        positions,
        settings::{Setting, Settings as _},
        text::{Range as Places, TextEdit},
        values::{Value, ValueKind},
    },
    spelling::{
        in_the_case_of, is_known, read_dictionary,
        style::{Flaw, Wrong, flaws},
        words,
    },
};

use super::{
    Editor, Tab,
    bookmarks::plugin::text_of,
    code_view::settings::is_on,
    data::markup::is_markup,
    language::RENAME,
    refactor::intentions::list::{Refactoring, Row},
    structure::{Kind, Structure},
    text::Change,
    words as sight,
};
use crate::{projects, shell::power, window::State};

/// The settings: whether the words are looked at, the saved ones, the files with more.
pub const SPELLING: &str = "editor.spelling";
/// Whether the rules of grammar and style are looked at too (L47, LG-108).
pub const GRAMMAR: &str = "editor.grammar";
pub const WORDS: &str = "editor.spelling-words";
pub const PROJECT_WORDS: &str = "editor.spelling-project-words";
pub const DICTIONARIES: &str = "editor.spelling-dictionaries";
/// Take a word into a dictionary: the one of the person, the one of the project.
pub const SAVE: &str = "editor.spelling-save";
pub const SAVE_TO_PROJECT: &str = "editor.spelling-save-to-project";
const WORD: &str = "word";

/// The color of the wave: the one of the reference on both appearances.
const WAVE: u32 = 0x65_9c_6b;
/// So many words are asked about in a frame.
const AT_ONCE: usize = 40;
/// So many of them are remembered.
const MOST: usize = 50_000;
/// The suggestions in the list.
const SUGGESTED: usize = 5;

/// Who knows the words of the languages.
pub trait Speller {
    fn knows(&self, word: &str) -> bool;
    fn suggests(&self, word: &str) -> Vec<String>;
}

/// The checker of the system, on the main thread, where it belongs.
#[cfg(not(any(test, feature = "testing")))]
struct System;

#[cfg(not(any(test, feature = "testing")))]
impl Speller for System {
    fn knows(&self, word: &str) -> bool {
        rune::spell::misspelled_at(word, 0).is_none()
    }

    fn suggests(&self, word: &str) -> Vec<String> {
        rune::spell::suggest(word)
    }
}

/// Knows every word: the tests do not depend on the dictionaries of a computer, and bring their own speller.
#[cfg(any(test, feature = "testing"))]
struct Everything;

#[cfg(any(test, feature = "testing"))]
impl Speller for Everything {
    fn knows(&self, _: &str) -> bool {
        true
    }

    fn suggests(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
}

#[cfg(any(test, feature = "testing"))]
fn speller() -> Box<dyn Speller> {
    Box::new(Everything)
}

#[cfg(not(any(test, feature = "testing")))]
fn speller() -> Box<dyn Speller> {
    Box::new(System)
}

/// What the part keeps for the window.
pub struct InWindow {
    pub speller: Box<dyn Speller>,
    /// What the speller said of a word.
    asked: HashMap<String, bool>,
    /// The words of the settings, as they are there, and of the files, in small letters.
    saved: [Vec<String>; 2],
    files: Vec<String>,
    own: HashSet<String>,
    of_the_files: HashSet<String>,
    reading: Option<Receiver<HashSet<String>>>,
    /// Grows when a dictionary is another one.
    version: u32,
    has_grammar: bool,
}

impl Default for InWindow {
    fn default() -> Self {
        Self {
            speller: speller(),
            asked: HashMap::new(),
            saved: Default::default(),
            files: Vec::new(),
            own: HashSet::new(),
            of_the_files: HashSet::new(),
            reading: None,
            version: 0,
            has_grammar: true,
        }
    }
}

/// A word that nobody knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typo {
    pub range: Range<usize>,
    /// A name of the code where it is declared: it is renamed, not only written otherwise.
    pub is_a_name: bool,
}

/// What it keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The version of the text and of the dictionaries, and the rows, that were looked at.
    of: Option<(u32, u32, Vec<Range<usize>>)>,
    pub typos: Vec<Typo>,
    /// What is wrong in the sentences.
    pub flaws: Vec<Flaw>,
}

/// What of a text is looked at.
struct Candidates {
    /// The words, with whether they are names.
    words: Vec<(Range<usize>, bool)>,
    /// The parts for people: comments, or all of a text.
    prose: Vec<Range<usize>>,
    /// The text is no code: nothing is drawn with spaces in it.
    is_free: bool,
}

pub fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            // The list of ⌥⏎ runs it: a required parameter keeps it out of Find Action.
            parameters: vec![Parameter {
                name: WORD.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        })
    };
    let setting = |key: &str, default: Value, description: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind: default.kind(),
            default,
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    let none = || Value::Texts(Vec::new());
    vec![
        setting(SPELLING, true.into(), "editor.spelling.settings.spelling"),
        setting(GRAMMAR, true.into(), "editor.spelling.settings.grammar"),
        setting(WORDS, none(), "editor.spelling.settings.words"),
        setting(
            PROJECT_WORDS,
            none(),
            "editor.spelling.settings.project_words",
        ),
        setting(
            DICTIONARIES,
            none(),
            "editor.spelling.settings.dictionaries",
        ),
        command(SAVE, "editor.spelling.commands.save"),
        command(SAVE_TO_PROJECT, "editor.spelling.commands.save_to_project"),
    ]
}

fn texts(settings: &SettingsStore, key: &str) -> Vec<String> {
    match settings.get(key.into()) {
        Ok(Value::Texts(texts)) => texts,
        _ => Vec::new(),
    }
}

impl InWindow {
    /// The dictionaries of the person as the settings have them now.
    fn follow(
        &mut self,
        settings: &SettingsStore,
        root: &std::path::Path,
        bell: &crate::bell::Bell,
    ) {
        let saved = [WORDS, PROJECT_WORDS].map(|key| texts(settings, key));
        if self.saved != saved {
            let words = saved.iter().flatten().map(|word| word.to_lowercase());
            self.own = words.collect();
            self.saved = saved;
            self.version += 1;
        }
        let files = texts(settings, DICTIONARIES);
        if self.files != files {
            let paths: Vec<PathBuf> = files.iter().map(|path| whole(root, path)).collect();
            self.files = files;
            let (says, read) = async_channel::bounded(1);
            let bell = bell.clone();
            projects::aside(move || {
                let texts = paths
                    .iter()
                    .filter_map(|path| fs::read_to_string(path).ok());
                let words = texts.flat_map(|text| read_dictionary(&text)).collect();
                let _ = says.try_send(words);
                bell.ring();
            });
            self.reading = Some(read);
        }
        if let Some(words) = self.reading.as_ref().and_then(|read| read.try_recv().ok()) {
            self.reading = None;
            self.of_the_files = words;
            self.version += 1;
        }
    }

    /// Whether somebody knows the word; `None`: nobody was asked yet, and there was enough asking in this frame.
    fn knows(&mut self, word: &str, left: &mut usize) -> Option<bool> {
        let small = word.to_lowercase();
        if is_known(&small) || self.own.contains(&small) || self.of_the_files.contains(&small) {
            return Some(true);
        }
        if let Some(known) = self.asked.get(word) {
            return Some(*known);
        }
        *left = left.checked_sub(1)?;
        if self.asked.len() >= MOST {
            self.asked.clear();
        }
        // A name begins with a small letter in a code: `englishText`.
        let known = self.speller.knows(word) || self.speller.knows(&in_the_case_of(word, "X"));
        self.asked.insert(word.to_owned(), known);
        Some(known)
    }
}

/// Whether a field of a plugin has a text for people, whose typos Rune marks itself, with the dictionaries of the system:
/// the message of a commit. The tests see none: their words do not depend on a computer.
pub fn is_for_people(settings: &SettingsStore, key: &str) -> bool {
    const MESSAGE: &str = "commit-message";
    !cfg!(any(test, feature = "testing")) && key == MESSAGE && is_on(settings, SPELLING)
}

/// A path of the settings: from the home of the person, from the root of the project, or a whole one.
fn whole(root: &std::path::Path, path: &str) -> PathBuf {
    let home = path.strip_prefix("~/").zip(std::env::home_dir());
    home.map_or_else(|| root.join(path), |(rest, home)| home.join(rest))
}

/// The start of a frame: the words in sight are looked at. Whether something is drawn otherwise, or more words wait.
pub fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let is_wanted = power::may(&project.settings, SPELLING);
    let has_grammar = is_on(&project.settings, GRAMMAR);
    let line = s.code_font.style().line_px();
    let editor = &mut s.editor;
    if is_wanted {
        let own = &mut editor.parts.spelling;
        own.follow(&project.settings, &project.root, &s.bell);
        // Another choice is another look at the same words.
        if std::mem::replace(&mut own.has_grammar, has_grammar) != has_grammar {
            own.version += 1;
        }
    }
    let mut changed = false;
    let mut left = AT_ONCE;
    for id in editor.texts_in_sight() {
        let height = editor.height.points_of(id);
        let Some(tab) = editor.tabs.iter_mut().find(|tab| tab.id == id) else {
            continue;
        };
        if !is_wanted {
            let before = std::mem::take(&mut tab.parts.spelling);
            changed |= !before.typos.is_empty() || !before.flaws.is_empty();
            continue;
        }
        changed |= look(tab, &mut editor.parts.spelling, line, height, &mut left);
    }
    changed
}

/// Looks at the words of a tab that are in sight, if they are other ones than before.
fn look(tab: &mut Tab, own: &mut InWindow, line: f32, height: f32, left: &mut usize) -> bool {
    let rows = sight::in_sight(tab, &tab.rows(), line, height);
    let now = (tab.version, own.version, rows);
    if tab.parts.spelling.of.as_ref() == Some(&now) || *tab.edit.text != *tab.snapshot {
        return false;
    }
    let Some(candidates) = candidates(tab, &now.2) else {
        // Its structure is read soon.
        return false;
    };
    let mut typos = Vec::new();
    let mut is_whole = true;
    let found = match own.has_grammar {
        true => {
            let prose = candidates.prose.into_iter();
            let found = prose.flat_map(|part| flaws(&tab.snapshot, part, candidates.is_free));
            found.collect()
        }
        false => Vec::new(),
    };
    for (range, is_a_name) in candidates.words {
        match own.knows(&tab.snapshot[range.clone()], left) {
            Some(true) => {}
            Some(false) => typos.push(Typo { range, is_a_name }),
            None => is_whole = false,
        }
    }
    let kept = &mut tab.parts.spelling;
    kept.of = is_whole.then_some(now);
    let differs = kept.typos != typos || kept.flaws != found;
    kept.flaws = found;
    // What is known already is seen while the rest is asked about.
    kept.typos = typos;
    differs || !is_whole
}

/// What is looked at in these places of a text. `None`: its structure is not known yet.
fn candidates(tab: &Tab, places: &[Range<usize>]) -> Option<Candidates> {
    let text: &str = &tab.snapshot;
    let language = tab.language.as_str();
    let within = |range: &Range<usize>| {
        let places = places.iter();
        let parts = places.map(|place| range.start.max(place.start)..range.end.min(place.end));
        parts
            .filter(|part| part.start < part.end)
            .collect::<Vec<_>>()
    };
    let of = |range: &Range<usize>| -> Vec<(Range<usize>, bool)> {
        let parts = within(range).into_iter();
        let words = parts.flat_map(|part| words(text, on_boundaries(text, part)));
        words.map(|word| (word, false)).collect()
    };
    let is_prose = language == "markdown" || language == "plaintext" && tab.name.ends_with(".txt");
    if is_prose {
        let code = if language == "markdown" {
            codes(text)
        } else {
            Vec::new()
        };
        let words = of(&(0..text.len())).into_iter();
        let words = words.filter(|(word, _)| {
            !code
                .iter()
                .any(|code| code.start <= word.start && word.end <= code.end)
        });
        // The sentences between the pieces of code.
        let mut prose = Vec::new();
        let mut start = 0;
        for code in &code {
            prose.extend(within(&(start..code.start)));
            start = code.end;
        }
        prose.extend(within(&(start..text.len())));
        return Some(Candidates {
            words: words.collect(),
            prose: prose
                .into_iter()
                .map(|part| on_boundaries(text, part))
                .collect(),
            is_free: true,
        });
    }
    let has_names = matches!(
        language,
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact"
    );
    // The strings of data and of styles are names of somebody else.
    let has_comments =
        is_markup(language) || matches!(language, "css" | "scss" | "less" | "postcss" | "jsonc");
    if !has_names && !has_comments {
        return Some(Candidates {
            words: Vec::new(),
            prose: Vec::new(),
            is_free: false,
        });
    }
    let structure = tab.structure()?;
    let mut found = Vec::new();
    let mut prose = Vec::new();
    for (index, node) in structure.nodes().iter().enumerate() {
        match node.kind {
            kind if kind.is_comment() => {
                found.extend(of(&node.range()));
                let parts = within(&node.range()).into_iter();
                prose.extend(parts.map(|part| on_boundaries(text, part)));
            }
            Kind::String if has_names && !is_a_module(text, node.range().start) => {
                found.extend(of(&node.inside()));
            }
            Kind::Template if has_names => {
                // Without the code in it.
                let holes = structure.nodes().iter().enumerate().skip(index + 1);
                let holes = holes.take_while(|(_, hole)| hole.range().start < node.range().end);
                let holes = holes.filter(|(at, _)| structure.parent(*at) == Some(index));
                let mut start = node.inside().start;
                for (_, hole) in holes {
                    found.extend(of(&(start..hole.range().start)));
                    start = hole.range().end;
                }
                found.extend(of(&(start..node.inside().end)));
            }
            _ => {}
        }
    }
    if has_names {
        for place in places {
            found.extend(names(structure, text, on_boundaries(text, place.clone())));
        }
    }
    found.sort_by_key(|(range, _)| range.start);
    found.dedup();
    Some(Candidates {
        words: found,
        prose,
        is_free: false,
    })
}

/// The words of the names that are declared in a place.
fn names(structure: &Structure, text: &str, place: Range<usize>) -> Vec<(Range<usize>, bool)> {
    let is_of_a_name = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
    let mut found = Vec::new();
    let mut at = place.start;
    while let Some(from) = text[at..place.end].find(is_of_a_name).map(|from| at + from) {
        let length = text[from..place.end].find(|letter| !is_of_a_name(letter));
        let end = length.map_or(place.end, |length| from + length);
        at = end;
        let name = from..end;
        // Most names have only known words: they are looked at first, as it costs less.
        let words = words(text, name.clone());
        let is_strange = words.iter().any(|word| !is_known(&text[word.clone()]));
        if is_strange && structure.is_code(from) && structure.is_declared_at(text, &name) {
            found.extend(words.into_iter().map(|word| (word, true)));
        }
    }
    found
}

/// A string after `from`, `import` or `require(` is the name of a module.
fn is_a_module(text: &str, start: usize) -> bool {
    let before = text[..start].trim_end();
    ["from", "import", "require(", "import("]
        .iter()
        .any(|word| before.ends_with(word))
}

/// The code in a text of Markdown: between fences, and between backquotes in a line.
fn codes(text: &str) -> Vec<Range<usize>> {
    let mut codes: Vec<Range<usize>> = Vec::new();
    let mut fence: Option<usize> = None;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let at = start;
        start += line.len();
        if line.trim_start().starts_with("```") {
            match fence.take() {
                Some(from) => codes.push(from..start),
                None => fence = Some(at),
            }
        } else if fence.is_none() {
            let marks: Vec<usize> = line.match_indices('`').map(|(mark, _)| at + mark).collect();
            let pairs = marks.as_chunks::<2>().0.iter();
            codes.extend(pairs.map(|pair| pair[0]..pair[1] + 1));
        }
    }
    codes.extend(fence.map(|from| from..text.len()));
    codes
}

/// The place on the borders of the letters.
fn on_boundaries(text: &str, place: Range<usize>) -> Range<usize> {
    let start = (0..=place.start)
        .rev()
        .find(|at| text.is_char_boundary(*at));
    let end = (0..=place.end.min(text.len()))
        .rev()
        .find(|at| text.is_char_boundary(*at));
    start.unwrap_or_default()..end.unwrap_or_default()
}

/// The text is another version: the waves behind the edit move with it until its words are looked at again.
pub fn edited(tab: &mut Tab, change: &Change) {
    let replaced = &change.replaced;
    tab.parts.spelling.typos.retain_mut(|typo| {
        if typo.range.start >= replaced.end {
            let moved = |at: usize| at + change.inserted - replaced.len();
            typo.range = moved(typo.range.start)..moved(typo.range.end);
            return true;
        }
        typo.range.end <= replaced.start
    });
    tab.parts.spelling.flaws.retain_mut(|flaw| {
        if flaw.range.start >= replaced.end {
            let moved = |at: usize| at + change.inserted - replaced.len();
            flaw.range = moved(flaw.range.start)..moved(flaw.range.end);
            return true;
        }
        flaw.range.end <= replaced.start
    });
}

pub fn decorations(_: &State, tab: &Tab) -> Vec<TextDecoration> {
    let caret = tab.edit.focus;
    let own = &tab.parts.spelling;
    let typos = own.typos.iter().map(|typo| &typo.range);
    let flaws = own.flaws.iter().map(|flaw| &flaw.range);
    // What is being typed is not wrong yet.
    let ranges = typos
        .chain(flaws)
        .filter(|range| range.end != caret && range.end <= tab.snapshot.len());
    ranges
        .map(|range| {
            TextDecoration::underline(range.clone())
                .style(DecorationStyle::Wavy)
                .color(Color::srgb(WAVE))
        })
        .collect()
}

/// What is done about a flaw, for the list.
fn words_of(flaw: &Flaw) -> String {
    match flaw.wrong {
        Wrong::Twice => t!("editor.spelling.flaws.twice", word = flaw.better),
        Wrong::SpaceBefore => t!("editor.spelling.flaws.space_before"),
        Wrong::NoSpaceAfter => t!("editor.spelling.flaws.no_space_after"),
        Wrong::Article => t!("editor.spelling.flaws.article", word = flaw.better),
        Wrong::Spaces => t!("editor.spelling.flaws.spaces"),
        Wrong::Comma => t!("editor.spelling.flaws.comma", word = flaw.better),
    }
    .into_owned()
}

/// A row that writes something else in a place of the text in front.
fn writes(tab: &Tab, range: &Range<usize>, new_text: String, title: String) -> Row {
    let place = |at: usize| positions::position(&tab.snapshot, at);
    let record = tab.record();
    let range = Places::new(place(range.start), place(range.end));
    Row::Edits {
        title,
        edits: vec![DocumentEdits {
            path: record.path,
            version: Some(record.version),
            edits: vec![TextEdit { range, new_text }],
        }],
    }
}

/// What the list of ⌥⏎ has about the flaw of a sentence at the caret.
fn of_a_flaw(tab: &Tab, caret: usize) -> Vec<Row> {
    let flaws = tab.parts.spelling.flaws.iter();
    let here = flaws.filter(|flaw| flaw.range.start <= caret && caret <= flaw.range.end);
    here.map(|flaw| writes(tab, &flaw.range, flaw.better.clone(), words_of(flaw)))
        .collect()
}

/// What the list of ⌥⏎ has about the typo at the caret.
pub(super) fn rows(editor: &Editor) -> Vec<Row> {
    let Some(tab) = editor.front() else {
        return Vec::new();
    };
    if *tab.edit.text != *tab.snapshot {
        return Vec::new();
    }
    let caret = tab.edit.focus;
    let mut rows = of_a_flaw(tab, caret);
    let mut typos = tab.parts.spelling.typos.iter();
    let typo = typos.find(|typo| typo.range.start <= caret && caret <= typo.range.end);
    let Some(typo) = typo else {
        return rows;
    };
    let word = &tab.snapshot[typo.range.clone()];
    if typo.is_a_name {
        let title = t!("editor.spelling.rename").into_owned();
        rows.push(Row::Command(Refactoring::new(title, RENAME, Vec::new())));
    } else {
        let suggested = editor.parts.spelling.speller.suggests(word).into_iter();
        rows.extend(suggested.take(SUGGESTED).map(|suggested| {
            let better = in_the_case_of(&suggested, word);
            let title = t!("editor.spelling.change_to", word = better).into_owned();
            writes(tab, &typo.range, better, title)
        }));
    }
    let saved = [
        (SAVE, t!("editor.spelling.save", word = word)),
        (
            SAVE_TO_PROJECT,
            t!("editor.spelling.save_to_project", word = word),
        ),
    ];
    rows.extend(saved.map(|(command, title)| {
        let args = vec![Argument::new(WORD, word)];
        Row::Command(Refactoring::new(title.into_owned(), command, args))
    }));
    rows
}

/// Does a command of the part; `None`: it is not one.
pub fn run(s: &mut State, command: &str, args: &[Argument]) -> Option<Result<(), ApiError>> {
    let (key, layer) = match command {
        SAVE => (WORDS, SettingsLayer::User),
        SAVE_TO_PROJECT => (PROJECT_WORDS, SettingsLayer::Project),
        _ => return None,
    };
    let (Some(project), Some(word)) = (&s.project, text_of(args, WORD)) else {
        return Some(Ok(()));
    };
    let mut words = texts(&project.settings, key);
    let word = word.to_lowercase();
    if !words.contains(&word) {
        words.push(word);
        words.sort();
    }
    let written = project.settings.set(layer, key, Value::Texts(words));
    Some(written.map(|call| call.detach()))
}

#[cfg(test)]
mod tests {
    use rune::Runtime;

    use super::*;
    use crate::{
        editor::tests::{front_text, open, run as run_command, typed, window},
        testing::{TestProject, settle, wait_until},
    };

    /// Knows the words of a list, a name with its capital only, and one better word.
    struct Few(&'static [&'static str]);

    impl Speller for Few {
        fn knows(&self, word: &str) -> bool {
            self.0.contains(&word) || self.0.contains(&word.to_lowercase().as_str())
        }

        fn suggests(&self, word: &str) -> Vec<String> {
            let is_it = word.eq_ignore_ascii_case("recieve");
            is_it.then(|| "receive".to_owned()).into_iter().collect()
        }
    }

    const KNOWN: &[&str] = &[
        "user",
        "name",
        "words",
        "receive",
        "text",
        "plain",
        "read",
        "привет",
        "English",
    ];

    fn started(path: &str, text: &str, settings: &str) -> (TestProject, Runtime<State>) {
        let project = TestProject::new().file(path, text).settings(settings);
        let mut rt = window(&project);
        rt.state.editor.parts.spelling.speller = Box::new(Few(KNOWN));
        open(&mut rt, path);
        settle(&mut rt, 4);
        (project, rt)
    }

    fn typos(s: &State) -> Vec<&str> {
        let tab = s.editor.front().unwrap();
        let typos = tab.parts.spelling.typos.iter();
        typos
            .map(|typo| &tab.snapshot[typo.range.clone()])
            .collect()
    }

    /// L31, LG-106: the names where they are declared, the comments and the strings; not the names that are used, the
    /// modules, the words of the trade, nor a word that a dictionary has with a capital.
    #[test]
    fn l31_lg106_the_typos_of_a_code() {
        let text = "\
import { lodahs } from 'lodahs';
// The wrods of a tsconfig
const userNmae = 'plain txet';
const englishText = 1;
function read(wrodd: Middleware) { return userNmae.strnage + `text ${wrodd} endd`; }
";
        let (_project, mut rt) = started("a.ts", text, "");
        let expected = ["wrods", "Nmae", "txet", "wrodd", "endd"];
        wait_until(&mut rt, "the typos", |s| {
            let typos = typos(s);
            typos
                .iter()
                .filter(|typo| **typo != "lodahs")
                .eq(expected.iter())
        });
        let names: Vec<bool> = {
            let tab = rt.state.editor.front().unwrap();
            let typos = tab.parts.spelling.typos.iter();
            typos.map(|typo| typo.is_a_name).collect()
        };
        assert!(names.contains(&true) && names.contains(&false));
    }

    /// L31, LG-106: in Markdown every word but the code; the word that is being typed has no wave yet, and an edit moves
    /// the other ones.
    #[test]
    fn l31_lg106_the_typos_of_a_text() {
        let text = "\nПривет, wrods `cdoe` text\n\n```\ncdoe\n```\nendd\n";
        let (_project, mut rt) = started("a.md", text, "");
        wait_until(&mut rt, "the typos", |s| typos(s) == ["wrods", "endd"]);
        typed(&mut rt, "nwei");
        wait_until(&mut rt, "the text is read", |s| {
            typos(s) == ["nwei", "wrods", "endd"]
        });
        let tab = rt.state.editor.front().unwrap();
        assert_eq!(tab.edit.focus, 4);
        assert_eq!(decorations(&rt.state, tab).len(), 2);
    }

    /// L31, LG-107: the list of a typo has a better word and the two dictionaries; a saved word is no typo any more, and the
    /// settings keep it.
    #[test]
    fn l31_lg107_a_word_goes_into_a_dictionary() {
        let (_project, mut rt) = started("a.md", "Recieve words\n", "");
        wait_until(&mut rt, "the typo", |s| typos(s) == ["Recieve"]);
        let titles: Vec<String> = rows(&rt.state.editor)
            .into_iter()
            .map(|row| match row {
                Row::Edits { title, edits } => {
                    assert_eq!(edits[0].edits[0].new_text, "Receive");
                    title
                }
                Row::Command(command) => command.title,
            })
            .collect();
        let expected = [
            "Typo: Change to Receive",
            "Save Recieve to Dictionary",
            "Save Recieve to Dictionary of the Project",
        ];
        assert_eq!(titles, expected);
        let args = vec![Argument::new(WORD, "Recieve")];
        run_command(&rt, SAVE, args);
        wait_until(&mut rt, "the word is known", |s| typos(s).is_empty());
        let settings = &rt.state.project.as_ref().unwrap().settings;
        assert_eq!(texts(settings, WORDS), ["recieve"]);
        assert_eq!(front_text(&rt), "Recieve words\n");
    }

    /// L31, LG-107: a file of a dictionary, and the switch.
    #[test]
    fn l31_lg107_the_files_and_the_switch() {
        let project = TestProject::new()
            .file("a.md", "wrods endd\n")
            .file("words.dic", "1\nwrods/S\n");
        let mut rt = window(&project);
        rt.state.editor.parts.spelling.speller = Box::new(Few(KNOWN));
        open(&mut rt, "a.md");
        wait_until(&mut rt, "the typos", |s| typos(s) == ["wrods", "endd"]);
        // The text was looked at before: it is once more when the file is read.
        let settings = &rt.state.project.as_ref().unwrap().settings;
        let files = Value::Texts(vec!["words.dic".to_owned()]);
        let set = settings.set(SettingsLayer::User, DICTIONARIES, files);
        set.unwrap().detach();
        wait_until(&mut rt, "the words of the file", |s| typos(s) == ["endd"]);
        let settings = &rt.state.project.as_ref().unwrap().settings;
        let off = settings.set(SettingsLayer::User, SPELLING, false).unwrap();
        off.detach();
        // The window is built again when the waves go, and not after that.
        let mut has_changed = false;
        for _ in 0..2_000 {
            has_changed |= poll(&mut rt.state);
            if typos(&rt.state).is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(typos(&rt.state).is_empty() && has_changed);
        assert!(!poll(&mut rt.state));
    }

    /// L47, LG-108: the code in a text of Markdown is no sentence: what stands twice in it is not wrong, and the sentences
    /// around it are looked through.
    #[test]
    fn l47_lg108_the_code_between_the_sentences() {
        let text = "Call the `run go go now` twice. Then open the the file.\n";
        let (_project, mut rt) = started("a.md", text, "");
        let flaws = |s: &State| -> Vec<Range<usize>> {
            let flaws = s.editor.front().unwrap().parts.spelling.flaws.iter();
            flaws.map(|flaw| flaw.range.clone()).collect()
        };
        wait_until(&mut rt, "the flaw", |s| !flaws(s).is_empty());
        let at = text.find("the the").unwrap();
        let flaws = flaws(&rt.state);
        assert_eq!((flaws.len(), &flaws[0]), (1, &(at..at + 7)));
    }

    /// L47, LG-108: what is wrong in a sentence has a wave and a row that puts it right; a code has none, and the switch
    /// takes only these ones away.
    #[test]
    fn l47_lg108_the_sentences_of_a_text() {
        let text = "// Opens the the file\nconst a = 'user user';\n";
        let (_project, mut rt) = started("a.ts", text, "");
        let flaws = |s: &State| -> Vec<Range<usize>> {
            let tab = s.editor.front().unwrap();
            tab.parts
                .spelling
                .flaws
                .iter()
                .map(|flaw| flaw.range.clone())
                .collect()
        };
        wait_until(&mut rt, "the flaw", |s| flaws(s).first() == Some(&(9..16)));
        rt.update(|s, _| {
            let id = s.editor.front.unwrap();
            s.editor.tab_mut(id).unwrap().edit.set_caret(11);
            s.editor.touched();
        });
        settle(&mut rt, 2);
        let rows = rows(&rt.state.editor);
        let Some(Row::Edits { title, edits }) = rows.first() else {
            panic!("{rows:?}");
        };
        assert_eq!(title, "Style: Write the once");
        assert_eq!(edits[0].edits[0].new_text, "the");
        let settings = &rt.state.project.as_ref().unwrap().settings;
        settings
            .set(SettingsLayer::User, GRAMMAR, false)
            .unwrap()
            .detach();
        wait_until(&mut rt, "it is switched off", |s| flaws(s).is_empty());
    }
}
