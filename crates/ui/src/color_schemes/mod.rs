//! The color schemes of the code (U44, UI-110, docs/decisions/0192): the colors of the words of the code apart from the
//! theme of the window. A scheme is a file of the person, `color-schemes/<name>.toml` next to their settings, that lists
//! the colors which differ from the ones of the theme, for every language and for single ones; the setting
//! [`SETTING`] names the one that counts, and without a name the code has the colors of the theme.
//!
//! A scheme comes to everything that colors code with the look of the window: the id of a [`Look`] with a scheme ends with
//! a mark, and [`of`] finds the scheme by it. So what is built once and kept for a look, such as the lines of a
//! difference, is built again when the scheme changes, and two windows of the program have two schemes.

use std::{
    collections::BTreeMap,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use rune::Color;
use rune_kit::syntax::{Syntax, SyntaxTheme};
use webcyclone_core::{
    SettingsStore,
    api::{errors::ApiError, settings::Settings as _, values::Value},
};
use webcyclone_view_api::Look;

use crate::{
    bell::Inbox,
    editor::code::{AS_TEXT, CONSTANT, DOC_COMMENT},
    schemes, theme,
    window::State,
};

mod disk;
mod file;
pub mod page;
#[cfg(test)]
mod tests;

/// The setting: the name of a scheme, empty for the colors of the theme.
pub const SETTING: &str = "editor.color-scheme";

/// The part of a scheme that has no kind of its own: the text without any other color.
const TEXT: &str = "text";

/// What has a color in a scheme, in the order of the page, by its key in the file.
pub const PARTS: [(&str, Option<Syntax>); 18] = [
    (TEXT, None),
    ("keyword", Some(Syntax::Keyword)),
    ("string", Some(Syntax::String)),
    ("number", Some(Syntax::Number)),
    ("constant", Some(CONSTANT)),
    ("comment", Some(Syntax::Comment)),
    ("doc-comment", Some(DOC_COMMENT)),
    ("function", Some(Syntax::Function)),
    ("property", Some(Syntax::Property)),
    ("type", Some(Syntax::Type)),
    ("variable", Some(Syntax::Variable)),
    ("parameter", Some(Syntax::Parameter)),
    ("operator", Some(Syntax::Operator)),
    ("punctuation", Some(Syntax::Punctuation)),
    ("regexp", Some(Syntax::Regex)),
    ("attribute", Some(Syntax::Attribute)),
    ("heading", Some(Syntax::Heading)),
    ("link", Some(Syntax::Link)),
];

/// The languages that may have colors of their own, by their key in the file, with the languages of the contract
/// (`documents.wit`) each stands for.
pub const LANGUAGES: [(&str, &[&str]); 5] = [
    (
        "typescript",
        &[
            "typescript",
            "typescriptreact",
            "javascript",
            "javascriptreact",
        ],
    ),
    ("json", &["json", "jsonc"]),
    ("css", &["css", "scss"]),
    ("html", &["html"]),
    ("markdown", &["markdown"]),
];

/// The number of the entry of [`LANGUAGES`] a language of the contract belongs to.
pub fn group_of(language: &str) -> Option<usize> {
    LANGUAGES
        .iter()
        .position(|(_, languages)| languages.contains(&language))
}

/// Colors by the keys of [`PARTS`], `0xrrggbb`.
type Colors = BTreeMap<&'static str, u32>;

/// A scheme of the person.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Scheme {
    pub name: String,
    /// Whether it was made over a dark theme.
    pub is_dark: bool,
    /// The colors for every language.
    pub colors: Colors,
    /// The ones of single languages, by the keys of [`LANGUAGES`]: they come before the ones for every language.
    pub languages: BTreeMap<&'static str, Colors>,
}

impl Scheme {
    fn new(name: String, is_dark: bool) -> Self {
        Self {
            name,
            is_dark,
            colors: Colors::new(),
            languages: BTreeMap::new(),
        }
    }

    /// The color of a part for a language of [`LANGUAGES`], or for every language; `None`: the one of the theme.
    fn color(&self, part: &str, group: Option<usize>) -> Option<u32> {
        let own = group.and_then(|group| self.languages.get(LANGUAGES[group].0));
        let color = own.and_then(|colors| colors.get(part));
        color.or_else(|| self.colors.get(part)).copied()
    }

    /// The colors the person can change now: of a language, or of every one.
    fn colors_mut(&mut self, group: Option<usize>) -> &mut Colors {
        match group {
            Some(group) => self.languages.entry(LANGUAGES[group].0).or_default(),
            None => &mut self.colors,
        }
    }

    /// Whether the scheme itself has the color for the language, or for every one.
    fn has(&self, part: &str, group: Option<usize>) -> bool {
        let colors = match group {
            Some(group) => self.languages.get(LANGUAGES[group].0),
            None => Some(&self.colors),
        };
        colors.is_some_and(|colors| colors.contains_key(part))
    }
}

/// The colors of a theme with the ones of the scheme of the look over them.
pub fn paint(look: &Look, language: &str, mut theme: SyntaxTheme) -> SyntaxTheme {
    let Some(scheme) = of(look) else {
        return theme;
    };
    let group = group_of(language);
    if let Some(text) = scheme.color(TEXT, group) {
        for kind in AS_TEXT {
            if theme.color(kind) == look.text() {
                theme = theme.with(kind, Color::srgb(text));
            }
        }
    }
    for (part, kind) in PARTS {
        if let (Some(kind), Some(color)) = (kind, scheme.color(part, group)) {
            theme = theme.with(kind, Color::srgb(color));
        }
    }
    theme
}

/// The color the scheme of the look gives the text without any other color; `None`: the one of the theme.
pub fn text_of(look: &Look, language: &str) -> Option<Color> {
    let color = of(look)?.color(TEXT, group_of(language));
    color.map(Color::srgb)
}

/// The schemes the looks of the windows are marked with. A window owns its schemes: one that is gone is not found.
static MARKED: Mutex<Vec<(u64, Weak<Scheme>)>> = Mutex::new(Vec::new());

/// What stands between the id of a theme and the mark of the scheme.
const MARK: char = '#';

fn marked() -> MutexGuard<'static, Vec<(u64, Weak<Scheme>)>> {
    MARKED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The scheme a look was marked with.
pub fn of(look: &Look) -> Option<Arc<Scheme>> {
    let (_, mark) = look.id.rsplit_once(MARK)?;
    let mark = u64::from_str_radix(mark, 16).ok()?;
    let marked = marked();
    let mut found = marked.iter().filter(|(known, _)| *known == mark);
    found.find_map(|(_, scheme)| scheme.upgrade())
}

/// Marks the look with the scheme of this name; the look stays as it is when the person has none of this name.
pub(crate) fn put_on(s: &State, mut look: Look, name: &str) -> Look {
    let Some(scheme) = s.color_schemes.named(name) else {
        return look;
    };
    let mut hasher = DefaultHasher::new();
    scheme.hash(&mut hasher);
    let mark = hasher.finish();
    let mut marked = marked();
    marked.retain(|(_, scheme)| scheme.strong_count() > 0);
    let is_it = |known: &Weak<Scheme>| std::ptr::eq(known.as_ptr(), Arc::as_ptr(scheme));
    if !marked.iter().any(|(_, known)| is_it(known)) {
        marked.push((mark, Arc::downgrade(scheme)));
    }
    look.id = format!("{}{MARK}{mark:016x}", look.id);
    look
}

/// The name the settings of the window have, whether there is such a scheme or not.
pub(crate) fn chosen(s: &State) -> String {
    let of = |settings: &SettingsStore| match settings.get(SETTING.into()) {
        Ok(Value::Text(name)) => name,
        _ => String::new(),
    };
    match (&s.project, s.projects.of_the_person()) {
        (Some(project), _) => of(&project.settings),
        (None, Some((_, settings))) => of(settings),
        (None, None) => String::new(),
    }
}

/// The schemes of the person as the window knows them.
#[derive(Default)]
pub struct ColorSchemes {
    /// By their names.
    schemes: Vec<Arc<Scheme>>,
    errors: Vec<ApiError>,
    read: Option<Inbox<disk::Read>>,
    desk: Arc<disk::Desk>,
    /// The settings window has not heard yet that there are other schemes.
    is_news: bool,
    pub page: page::State,
}

impl ColorSchemes {
    pub fn names(&self) -> Vec<String> {
        let names = self.schemes.iter().map(|scheme| scheme.name.clone());
        names.collect()
    }

    /// The scheme of a name; names that differ in capitals only are one file on most disks.
    fn named(&self, name: &str) -> Option<&Arc<Scheme>> {
        let same = |scheme: &&Arc<Scheme>| scheme.name.eq_ignore_ascii_case(name);
        self.schemes.iter().find(same)
    }

    /// Puts a scheme in its place, instead of the one named `instead_of`.
    fn put(&mut self, scheme: Scheme, instead_of: &str) {
        self.schemes.retain(|known| known.name != instead_of);
        self.schemes.push(Arc::new(scheme));
        self.schemes
            .sort_by_cached_key(|scheme| scheme.name.to_lowercase());
        self.is_news = true;
    }

    /// Whether the schemes are others than when it was asked last: for the settings window.
    pub(crate) fn take_news(&mut self) -> bool {
        std::mem::take(&mut self.is_news)
    }
}

/// Reads the schemes as soon as the window has a project, and again when their files change. Whether there are others now.
pub(crate) fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let store = &mut s.color_schemes;
    if store.read.is_none()
        && let Some(paths) = &project.user
    {
        let directory = paths.config_dir().join(disk::DIRECTORY);
        let read = disk::watch(directory, &store.desk, &project.runtime, &s.bell);
        store.read = Some(read);
    }
    let read = store.read.as_ref().map(Inbox::drain);
    let Some(read) = read.and_then(|mut read| read.pop()) else {
        return false;
    };
    // What the files said before the last change of this window: they are read once more after it.
    if !store.desk.is_after_all(&read) {
        return false;
    }
    let messages = &project.messages;
    messages.withdraw(std::mem::take(&mut store.errors));
    messages.not_used(read.errors.clone());
    store.errors = read.errors;
    store.schemes = read.schemes.into_iter().map(Arc::new).collect();
    store.is_news = true;
    true
}

/// The window has the colors of its scheme as they are now.
fn repaint(s: &mut State) {
    let look = theme::of_window(s);
    schemes::put(s, look);
    s.bell.ring();
}
