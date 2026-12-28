//! The color schemes of the code (U44, UI-110, docs/decisions/0192): the colors of the words of the code apart from the
//! theme of the window. A scheme is a file of the person, `color-schemes/<name>.toml` next to their settings, that lists
//! the colors which differ from the ones of the theme, for every language and for single ones; the setting
//! [`SETTING`] names the one that counts, and without a name the code has the colors of the theme.
//!
//! A scheme comes to everything that colors code with the look of the window: the id of a [`Look`] with a scheme ends with
//! a mark, and [`of`] finds the scheme by it. So what is built once and kept for a look, such as the lines of a
//! difference, is built again when the scheme changes, and two windows of the program have two schemes.

use std::{
    borrow::Cow,
    collections::BTreeMap,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use rune::Color;
use rune_kit::{
    Hsv,
    syntax::{Syntax, SyntaxTheme},
};
use webcyclone_core::{
    SettingsStore,
    api::{
        errors::ApiError,
        settings::Settings as _,
        themes::{self, Appearance, ColorRole, Theme, ThemeColor},
        values::Value,
    },
};
use webcyclone_view_api::Look;

use crate::{
    bell::Inbox,
    editor::code::{AS_TEXT, CONSTANT, DOC_COMMENT, TAG, has_tags},
    schemes, theme,
    window::State,
};

mod disk;
mod file;
mod icls;
pub mod page;
mod roles;
#[cfg(test)]
mod tests;

pub(crate) use disk::DIRECTORY;
pub(crate) use file::is_a_name;

/// The setting: the name of a scheme, empty for the colors of the theme.
pub const SETTING: &str = "editor.color-scheme";

/// What a part of a scheme is the color of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// The text without any other color.
    Text,
    /// The words of a kind.
    Words(Syntax),
    /// The names of the tags, in the languages that have some (L16): the kind is the one of the links of the others.
    Tag,
    /// The editor around the words, the same in every language: a color the theme has too.
    Role(ColorRole),
    /// The editor around the words, a color the theme has no role for.
    Place,
}

impl What {
    /// Whether a language may have its own.
    pub fn is_of_a_language(self) -> bool {
        matches!(self, Self::Text | Self::Words(_) | Self::Tag)
    }
}

const TEXT: &str = "text";
const CARET_ROW: &str = "caret-row";
const LINE_NUMBER: &str = "line-number";
/// How much of the color of the text the row of the caret has without a scheme.
const CARET_ROW_SHARE: f32 = 0.06;

/// What has a color in a scheme, in the order of the page, by its key in the file.
pub const PARTS: [(&str, What); 24] = [
    ("background", What::Role(ColorRole::Background)),
    (CARET_ROW, What::Place),
    ("selection", What::Role(ColorRole::Selection)),
    ("caret", What::Role(ColorRole::Caret)),
    (LINE_NUMBER, What::Place),
    (TEXT, What::Text),
    ("keyword", What::Words(Syntax::Keyword)),
    ("string", What::Words(Syntax::String)),
    ("number", What::Words(Syntax::Number)),
    ("constant", What::Words(CONSTANT)),
    ("comment", What::Words(Syntax::Comment)),
    ("doc-comment", What::Words(DOC_COMMENT)),
    ("function", What::Words(Syntax::Function)),
    ("property", What::Words(Syntax::Property)),
    ("type", What::Words(Syntax::Type)),
    ("variable", What::Words(Syntax::Variable)),
    ("parameter", What::Words(Syntax::Parameter)),
    ("operator", What::Words(Syntax::Operator)),
    ("punctuation", What::Words(Syntax::Punctuation)),
    ("regexp", What::Words(Syntax::Regex)),
    ("tag", What::Tag),
    ("attribute", What::Words(Syntax::Attribute)),
    ("heading", What::Words(Syntax::Heading)),
    ("link", What::Words(Syntax::Link)),
];

/// The languages that may have colors of their own, by their key in the file, with the languages of the contract
/// (`documents.wit`) and of the files beside the code (`editor::data`) each stands for.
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
    ("css", &["css", "scss", "less", "sass", "postcss"]),
    ("html", &["html", "vue", "svelte", "astro", "xml"]),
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
    let Some(scheme) = fitting(look) else {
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
    for (part, what) in PARTS {
        let has_tags = has_tags(language);
        let kind = match what {
            What::Tag => has_tags.then_some(TAG),
            // The links of a language with tags are its tags.
            What::Words(kind) => (kind != TAG || !has_tags).then_some(kind),
            _ => None,
        };
        if let (Some(kind), Some(color)) = (kind, scheme.color(part, group)) {
            theme = theme.with(kind, Color::srgb(color));
        }
    }
    theme
}

/// The scheme of a look, when its colors can be read on the grounds of the look: a dark one is not for the lists of a light
/// window. The editor has the look of the scheme ([`on_code`]), so every scheme fits it.
fn fitting(look: &Look) -> Option<Arc<Scheme>> {
    of(look).filter(|scheme| scheme.is_dark == look.dark)
}

/// The look of the editor: the one of the window with the ground, the text, the caret and the selection of the scheme. Under
/// a scheme made over the other appearance it is the standard look of that appearance, as the reference has a dark editor
/// in a light window.
pub fn on_code(look: &Look) -> Cow<'_, Look> {
    let Some(scheme) = of(look) else {
        return Cow::Borrowed(look);
    };
    let own = |(part, what): &(&str, What)| match what {
        What::Role(role) => Some((*role, scheme.color(part, None)?)),
        What::Text => Some((ColorRole::Foreground, scheme.color(part, None)?)),
        What::Words(_) | What::Tag | What::Place => None,
    };
    let own: Vec<(ColorRole, u32)> = PARTS.iter().filter_map(own).collect();
    let is_of_the_window = scheme.is_dark == look.dark;
    if is_of_the_window && own.is_empty() {
        return Cow::Borrowed(look);
    }
    let base = match is_of_the_window {
        true => Cow::Borrowed(look),
        false => Cow::Owned(Look::standard(scheme.is_dark)),
    };
    let colors = roles::ALL.iter().map(|role| {
        let own = own.iter().find(|(known, _)| known == role);
        let color = own.map_or_else(|| base.color(*role), |(_, color)| Color::srgb(*color));
        let color = theme_color(color);
        ThemeColor { role: *role, color }
    });
    let theme = Theme {
        id: look.id.clone(),
        name_key: String::new(),
        appearance: match scheme.is_dark {
            true => Appearance::Dark,
            false => Appearance::Light,
        },
        colors: colors.collect(),
    };
    let mut of_the_scheme = Look::of(&theme);
    of_the_scheme.code_family.clone_from(&look.code_family);
    of_the_scheme.code_size = look.code_size;
    of_the_scheme.code_line = look.code_line;
    Cow::Owned(of_the_scheme)
}

fn theme_color(color: Color) -> themes::Color {
    let [red, green, blue] = Hsv::from_color(color).to_srgb8();
    let alpha = (color.a.clamp(0., 1.) * 255.).round() as u8;
    themes::Color {
        red,
        green,
        blue,
        alpha,
    }
}

/// The ground of the row of the caret over the one of the editor; `look` is the one of [`on_code`].
pub fn caret_row(look: &Look) -> Color {
    let own = fitting(look).and_then(|scheme| scheme.color(CARET_ROW, None));
    own.map_or_else(|| look.text().alpha(CARET_ROW_SHARE), Color::srgb)
}

/// The number of a line; `look` is the one of [`on_code`].
pub fn line_number(look: &Look) -> Color {
    let own = fitting(look).and_then(|scheme| scheme.color(LINE_NUMBER, None));
    own.map_or_else(|| look.muted(), Color::srgb)
}

/// The color the scheme of the look gives the text without any other color; `None`: the one of the theme.
pub fn text_of(look: &Look, language: &str) -> Option<Color> {
    let color = fitting(look)?.color(TEXT, group_of(language));
    color.map(Color::srgb)
}

/// The schemes the looks of the windows are marked with. A window owns its schemes: one that is gone is not found.
static MARKED: Mutex<Vec<(u64, Weak<Scheme>)>> = Mutex::new(Vec::new());

/// What stands between the id of a theme and the mark of the scheme.
const MARK: char = '#';

/// The id of the theme in the id of a look, with a scheme on it or without.
pub(crate) fn theme_of(look: &str) -> &str {
    look.split(MARK).next().unwrap_or_default()
}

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

/// Where a scheme is in the list, by its name: the same for the files and for what the window puts between them.
fn place_of(name: &str) -> String {
    name.to_lowercase()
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
            .sort_by_cached_key(|scheme| place_of(&scheme.name));
        self.is_news = true;
    }

    /// Whether the schemes are others than when it was asked last: for the settings window.
    pub(crate) fn take_news(&mut self) -> bool {
        std::mem::take(&mut self.is_news)
    }
}

/// Reads the schemes as soon as the window has a project, and again when their files change. Whether there are others now.
pub(crate) fn poll(s: &mut State) -> bool {
    let has_come = page::poll(s);
    read_the_files(s) || has_come
}

fn read_the_files(s: &mut State) -> bool {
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
