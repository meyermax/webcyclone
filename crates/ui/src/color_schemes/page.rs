//! The page Editor | Color Scheme of the settings window (U44, UI-110, docs/decisions/0192): under the list of the schemes
//! its buttons, the parts of the code with their colors, a piece of code in them and the colors to choose from. A color
//! is seen in every window of the project while the pointer moves, and written when it lets go.

use std::{
    borrow::Cow,
    fs,
    path::{Path, PathBuf},
};

use async_channel::{Receiver, Sender};
use rune::{
    Color, Cursor, El, FileDialogOptions, FileDialogResult, Key, KeyEvent, ScrollSpec, Span,
    TextEdit, TextStyle, Tx, TxHandler, col, el, rich, row, text, text_input,
};
use rune_kit::{
    ColorPicker, ControlSize, Hsv, Kit, Select, SelectAppearance, SelectOption, SelectState,
};
use rust_i18n::t;
use webcyclone_core::{api::themes::ColorRole, write_whole};
use webcyclone_view_api::{Look, Says as _};

use super::{
    LANGUAGES, PARTS, SETTING, Scheme, What, caret_row, chosen, disk, file, icls, line_number,
    on_code, repaint,
};
use crate::{
    editor::code,
    projects, settings_window,
    surface::{self, Face},
    window::State as Window,
};

/// The buttons of the scheme, the field of its name, and the question before it goes.
pub const DUPLICATE_ID: &str = "color-scheme-duplicate";
pub const RENAME_ID: &str = "color-scheme-rename";
pub const DELETE_ID: &str = "color-scheme-delete";
pub const IMPORT_ID: &str = "color-scheme-import";
pub const EXPORT_ID: &str = "color-scheme-export";
pub const NAME_ID: &str = "color-scheme-name";
pub const DELETE_YES_ID: &str = "color-scheme-delete-yes";
pub const DELETE_NO_ID: &str = "color-scheme-delete-no";
/// The list of the languages, the list of the parts, the code in the colors of the scheme.
pub const LANGUAGE_ID: &str = "color-scheme-language";
pub const PARTS_ID: &str = "color-scheme-parts";
pub const SAMPLE_ID: &str = "color-scheme-sample";
/// The button that gives a part the color it would have without the scheme or the language.
pub const RESET_ID: &str = "color-scheme-reset";
/// The line of a part, by its key in [`PARTS`].
pub fn part_key(part: &str) -> String {
    format!("color-scheme-part-{part}")
}

const PARTS_WIDTH: f32 = 220.;
const LINE: f32 = 24.;
const SWATCH: f32 = 14.;
const PICKER: (f32, f32) = (240., 110.);
const LANGUAGE_WIDTH: f32 = 200.;
const NAME_WIDTH: f32 = 220.;
const BODY: TextStyle = TextStyle::new(13., 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);

/// What the page keeps while the window is there.
pub struct State {
    /// The part whose color is chosen, by its number in [`PARTS`].
    part: usize,
    /// The language whose colors are chosen, by its number in [`LANGUAGES`]; `None`: every one.
    group: Option<usize>,
    languages: SelectState,
    hex: TextEdit,
    /// The color of the picker: a gray or a black one does not say which hue it was made of.
    picked: Option<Hsv>,
    /// The scheme as it was before the color that is being chosen: what is seen is not written yet.
    before: Option<Scheme>,
    asks: Asks,
    /// What was read from a file, or why a file was not read or written.
    news: (Sender<News>, Receiver<News>),
    /// Why the last import or export did not work.
    failed: Option<String>,
}

type News = Result<Scheme, String>;

/// What the page wants to know before it goes on.
#[derive(Default)]
enum Asks {
    #[default]
    Nothing,
    /// The new name of the scheme that has this one, and why the last one cannot be.
    Name(String, Box<TextEdit>, Option<String>),
    /// Whether the scheme of this name goes.
    Delete(String),
}

#[cfg(test)]
impl State {
    /// Whether the page says why an import or an export did not work.
    pub fn has_failed(&self) -> bool {
        self.failed.is_some()
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            // The background and the like are chosen less often than the words.
            part: PARTS
                .iter()
                .position(|(_, what)| *what == What::Text)
                .unwrap_or_default(),
            group: None,
            languages: SelectState::default(),
            hex: TextEdit::new(""),
            picked: None,
            before: None,
            asks: Asks::Nothing,
            news: async_channel::unbounded(),
            failed: None,
        }
    }
}

fn title_of(part: &str) -> Cow<'static, str> {
    match part {
        "background" => t!("color_scheme.background"),
        "caret-row" => t!("color_scheme.caret_row"),
        "selection" => t!("color_scheme.selection"),
        "caret" => t!("color_scheme.caret"),
        "line-number" => t!("color_scheme.line_number"),
        "keyword" => t!("color_scheme.keyword"),
        "string" => t!("color_scheme.string"),
        "number" => t!("color_scheme.number"),
        "constant" => t!("color_scheme.constant"),
        "comment" => t!("color_scheme.comment"),
        "doc-comment" => t!("color_scheme.doc_comment"),
        "function" => t!("color_scheme.function"),
        "property" => t!("color_scheme.property"),
        "type" => t!("color_scheme.type"),
        "variable" => t!("color_scheme.variable"),
        "parameter" => t!("color_scheme.parameter"),
        "operator" => t!("color_scheme.operator"),
        "punctuation" => t!("color_scheme.punctuation"),
        "regexp" => t!("color_scheme.regexp"),
        "tag" => t!("color_scheme.tag"),
        "attribute" => t!("color_scheme.attribute"),
        "heading" => t!("color_scheme.heading"),
        "link" => t!("color_scheme.link"),
        _ => t!("color_scheme.text"),
    }
}

fn title_of_group(group: Option<usize>) -> Cow<'static, str> {
    match group.map(|group| LANGUAGES[group].0) {
        Some("typescript") => t!("color_scheme.typescript"),
        Some("json") => t!("color_scheme.json"),
        Some("css") => t!("color_scheme.css"),
        Some("html") => t!("color_scheme.html"),
        Some("markdown") => t!("color_scheme.markdown"),
        _ => t!("color_scheme.every_language"),
    }
}

/// The language of the sample, and the sample.
fn sample(group: Option<usize>) -> (&'static str, &'static str) {
    match group.map(|group| LANGUAGES[group].0) {
        Some("json") => (
            "json",
            "{\n  \"name\": \"sample\",\n  \"private\": true,\n  \"port\": 8080,\n  \"files\": [\"dist\"]\n}",
        ),
        Some("css") => (
            "css",
            "/* The card */\n.card:hover {\n  color: #2aacb8;\n  margin: 0 12px;\n  background: url(\"card.png\");\n}",
        ),
        Some("html") => (
            "html",
            "<!-- The card -->\n<section class=\"card\">\n  <a href=\"/next\">Next</a>\n</section>",
        ),
        Some("markdown") => (
            "markdown",
            "# The card\n\nOpens the **next** page, see [the docs](https://example.com).\n\n- `card.open()`",
        ),
        _ => (
            "typescript",
            "/** A card of the list. */\nexport class Card extends Item {\n  // How many times it was opened.\n  private opened = 0;\n\n  open(page: number, name = 'next'): string {\n    const MAX_PAGES = 12;\n    if (/^\\d+$/.test(name)) return `${page}`;\n    return this.opened++ < MAX_PAGES ? name : '';\n  }\n}",
        ),
    }
}

/// The color a part has in the window now.
fn color_of(look: &Look, part: usize, group: Option<usize>) -> Color {
    // Of the languages of an entry any one: they have the same colors.
    let language = group.map_or("", |group| LANGUAGES[group].1[0]);
    let look = &*on_code(look);
    match PARTS[part] {
        (_, What::Words(kind)) => code::syntax_theme(look, language).color(kind),
        // Of every language at once: as in the first one that has tags.
        (_, What::Tag) => {
            let language = if group.is_none() { "html" } else { language };
            code::syntax_theme(look, language).color(code::TAG)
        }
        (_, What::Text) => super::text_of(look, language).unwrap_or_else(|| look.text()),
        (_, What::Role(role)) => look.color(role),
        (super::LINE_NUMBER, _) => line_number(look),
        // It may let the ground through.
        _ => {
            let row = caret_row(look);
            look.editor_card().mix(row.alpha(1.), row.a)
        }
    }
}

fn number_of(hsv: Hsv) -> u32 {
    let [red, green, blue] = hsv.to_srgb8();
    u32::from_be_bytes([0, red, green, blue])
}

/// The scheme that counts now, when it is one of the person.
fn current(s: &Window) -> Option<&Scheme> {
    let scheme = s.color_schemes.named(&chosen(s))?;
    Some(scheme)
}

/// The picker follows the part, the language and the scheme.
pub(crate) fn follow(s: &mut Window) {
    let page = &s.color_schemes.page;
    let color = Hsv::from_color(color_of(&s.look, page.part, page.group));
    let is_same = page.picked.map(number_of) == Some(number_of(color));
    if !is_same {
        let page = &mut s.color_schemes.page;
        page.picked = Some(color);
        ColorPicker::sync_hex(&mut page.hex, color);
    }
}

fn choose_part(s: &mut Window, part: usize, tx: &mut Tx) {
    settle(s);
    s.color_schemes.page.part = part;
    tx.scroll_into_view(part_key(PARTS[part].0));
    follow(s);
    s.bell.ring();
}

fn choose_group(s: &mut Window, choice: &str) {
    settle(s);
    let page = &mut s.color_schemes.page;
    page.group = choice.parse().ok();
    if page.group.is_some() && !PARTS[page.part].1.is_of_a_language() {
        page.part = State::default().part;
    }
    follow(s);
    s.bell.ring();
}

/// The part has another color, or the one it would have without it; [`write`] puts it into the file.
fn paint(s: &mut Window, color: Option<Hsv>) {
    let Some(mut scheme) = current(s).cloned() else {
        return;
    };
    let page = &mut s.color_schemes.page;
    let (part, group) = (PARTS[page.part].0, page.group);
    page.picked = color;
    match color {
        Some(color) => scheme.colors_mut(group).insert(part, number_of(color)),
        None => scheme.colors_mut(group).remove(part),
    };
    scheme.languages.retain(|_, colors| !colors.is_empty());
    let name = scheme.name.clone();
    s.color_schemes.put(scheme, &name);
    repaint(s);
}

fn write(s: &Window) {
    if let Some(scheme) = current(s) {
        disk::write(s, vec![(scheme.name.clone(), Some(file::text(scheme)))]);
    }
}

/// The pointer moves over the colors: they are seen, and what the files say meanwhile waits.
fn try_out(s: &mut Window, color: Hsv) {
    if s.color_schemes.page.before.is_none() {
        let before = current(s).cloned();
        if before.is_none() {
            return;
        }
        s.color_schemes.page.before = before;
        s.color_schemes.desk.begins();
    }
    paint(s, Some(color));
}

/// The color that is seen stays: the pointer let go, or the person went on.
pub(crate) fn settle(s: &mut Window) {
    if s.color_schemes.page.before.take().is_some() {
        write(s);
        s.color_schemes.desk.ends();
    }
}

/// The colors are as before the pointer went down.
fn give_back(s: &mut Window) {
    if let Some(before) = s.color_schemes.page.before.take() {
        let name = before.name.clone();
        s.color_schemes.put(before, &name);
        s.color_schemes.desk.ends();
        repaint(s);
        follow(s);
    }
}

/// The settings window closes: nothing waits for an answer.
pub(crate) fn closed(s: &mut Window) {
    settle(s);
    s.color_schemes.page.asks = Asks::Nothing;
}

/// `name`, or the first of `name 2`, `name 3` and so on that no scheme has.
fn free_name(s: &Window, name: &str) -> String {
    let numbered = (2..).map(|number| format!("{name} {number}"));
    let mut names = std::iter::once(name.to_owned()).chain(numbered);
    let is_free = |name: &String| s.color_schemes.named(name).is_none();
    names.find(is_free).unwrap_or_default()
}

/// Makes a copy of the scheme, or of the colors of the theme, chooses it and asks for its name.
fn duplicate(s: &mut Window, tx: &mut Tx) {
    let mut scheme = match current(s) {
        Some(scheme) => scheme.clone(),
        None => Scheme::new(t!("color_scheme.default").into_owned(), s.look.dark),
    };
    let copy = t!("color_scheme.copy_of", name = scheme.name).into_owned();
    scheme.name = free_name(s, &copy);
    let name = scheme.name.clone();
    disk::write(s, vec![(name.clone(), Some(file::text(&scheme)))]);
    s.color_schemes.put(scheme, "");
    settings_window::change(s, SETTING, name.clone().into());
    ask_the_name(s, name, tx);
}

fn ask_the_name(s: &mut Window, name: String, tx: &mut Tx) {
    // What is typed takes the place of the name.
    let mut edit = TextEdit::new(&name);
    edit.set_selection(0, name.len());
    s.color_schemes.page.asks = Asks::Name(name, Box::new(edit), None);
    tx.focus(NAME_ID, false);
}

/// Gives the scheme the name of the field, or says why it cannot have it.
fn rename(s: &mut Window, tx: &mut Tx) {
    let Asks::Name(before, edit, _) = &s.color_schemes.page.asks else {
        return;
    };
    let (before, name) = (before.clone(), edit.text.trim().to_owned());
    let scheme = s.color_schemes.named(&before);
    if let Some(mut scheme) = scheme.map(|scheme| Scheme::clone(scheme))
        && name != before
    {
        scheme.name.clone_from(&name);
        let other = s.color_schemes.named(&name);
        let is_taken = other.is_some_and(|other| other.name != before);
        let error = match (file::is_a_name(&name), is_taken) {
            (false, _) => Some(t!("color_scheme.not_a_name")),
            (true, true) => Some(t!("color_scheme.name_is_taken")),
            (true, false) => None,
        };
        if let Some(error) = error {
            if let Asks::Name(_, _, said) = &mut s.color_schemes.page.asks {
                *said = Some(error.into_owned());
            }
            return;
        }
        let written = Some(file::text(&scheme));
        disk::write(s, vec![(name.clone(), written), (before.clone(), None)]);
        s.color_schemes.put(scheme, &before);
        settings_window::change(s, SETTING, name.into());
    }
    leave(s, tx);
}

/// The scheme goes, and the code has the colors of the theme.
fn delete(s: &mut Window, tx: &mut Tx) {
    if let Asks::Delete(name) = std::mem::take(&mut s.color_schemes.page.asks) {
        disk::write(s, vec![(name.clone(), None)]);
        settings_window::reset(s, SETTING);
        let store = &mut s.color_schemes;
        store.schemes.retain(|scheme| scheme.name != name);
        store.is_news = true;
        repaint(s);
    }
    leave(s, tx);
}

/// Nothing is asked any more; the focus stays in the window.
fn leave(s: &mut Window, tx: &mut Tx) {
    s.color_schemes.page.asks = Asks::Nothing;
    tx.focus(DUPLICATE_ID, false);
    follow(s);
    s.bell.ring();
}

/// Asks the system for the file of a scheme, of ours or of the reference.
fn import(s: &mut Window, tx: &mut Tx) {
    settle(s);
    s.color_schemes.page.failed = None;
    let kinds = vec!["icls".to_owned(), "toml".to_owned()];
    let options = FileDialogOptions {
        title: t!("color_scheme.import").into_owned(),
        filters: vec![(t!("color_scheme.files").into_owned(), kinds)],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, |s: &mut Window, chosen, _tx| {
        with_the_file(s, chosen, |path| read(&path).map(Some));
    });
}

/// Writes the colors as the code has them now into a file the reference opens.
fn export(s: &mut Window, tx: &mut Tx) {
    settle(s);
    s.color_schemes.page.failed = None;
    let name = current(s).map(|scheme| scheme.name.clone());
    let name = name.unwrap_or_else(|| t!("color_scheme.default").into_owned());
    let options = FileDialogOptions {
        title: t!("color_scheme.export").into_owned(),
        file_name: Some(format!("{name}.icls")),
        filters: vec![(
            t!("color_scheme.files").into_owned(),
            vec!["icls".to_owned()],
        )],
        ..FileDialogOptions::default()
    };
    tx.save_file(options, move |s: &mut Window, chosen, _tx| {
        let scheme = match current(s) {
            Some(scheme) => scheme.clone(),
            None => Scheme::new(name, s.look.dark),
        };
        let seen = |part: &str, _| {
            let at = PARTS.iter().position(|(known, _)| *known == part);
            number_of(Hsv::from_color(color_of(
                &s.look,
                at.unwrap_or_default(),
                None,
            )))
        };
        let text = icls::text(&scheme, seen);
        with_the_file(s, chosen, move |path| {
            let mut partial = path.clone().into_os_string();
            partial.push(".partial");
            let written = write_whole(&path, Path::new(&partial), text.as_bytes());
            let says = |error: std::io::Error| {
                let place = path.display();
                t!("color_scheme.not_written", file = place, reason = error).into_owned()
            };
            written.map(|()| None).map_err(says)
        });
    });
}

/// Works with the file the person chose, on a thread of its own (AR-4).
fn with_the_file(
    s: &mut Window,
    chosen: FileDialogResult,
    work: impl FnOnce(PathBuf) -> Result<Option<Scheme>, String> + Send + 'static,
) {
    let path = match chosen {
        Ok(Some(path)) => path,
        Ok(None) => return,
        Err(error) => {
            s.color_schemes.page.failed = Some(error.to_string());
            return;
        }
    };
    let (news, bell) = (s.color_schemes.page.news.0.clone(), s.bell.clone());
    projects::aside(move || {
        if let Some(done) = work(path).transpose()
            && news.try_send(done).is_ok()
        {
            bell.ring();
        }
    });
}

fn read(path: &Path) -> Result<Scheme, String> {
    let place = path.display().to_string();
    let not_a_scheme = || t!("color_scheme.not_a_scheme", file = place).into_owned();
    let length = fs::metadata(path).map(|metadata| metadata.len());
    let text = length.and_then(|length| match length {
        ..=icls::LONGEST => fs::read_to_string(path).map(Some),
        _ => Ok(None),
    });
    let text = text
        .map_err(|error| t!("color_scheme.not_read", file = place, reason = error).into_owned())?;
    let text = text.ok_or_else(not_a_scheme)?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut scheme = match path.extension().is_some_and(|it| it == "toml") {
        true => {
            let (scheme, errors) = file::parse(&text, &stem, &place);
            (errors.is_empty() || !scheme.colors.is_empty()).then_some(scheme)
        }
        false => icls::read(&text),
    }
    .ok_or_else(not_a_scheme)?;
    // The name of the reference may be none for a file.
    let names = [scheme.name.trim(), stem.trim()];
    let name = names.into_iter().find(|name| file::is_a_name(name));
    let name = name.map(str::to_owned);
    scheme.name = name.unwrap_or_else(|| t!("color_scheme.imported").into_owned());
    Ok(scheme)
}

/// Takes the schemes that were read from files of the person. Whether there is one more.
pub(super) fn poll(s: &mut Window) -> bool {
    let mut has_come = false;
    while let Ok(news) = s.color_schemes.page.news.1.try_recv() {
        match news {
            Ok(mut scheme) => {
                scheme.name = free_name(s, &scheme.name);
                let name = scheme.name.clone();
                disk::write(s, vec![(name.clone(), Some(file::text(&scheme)))]);
                s.color_schemes.put(scheme, "");
                settings_window::change(s, SETTING, name.into());
                has_come = true;
            }
            Err(error) => {
                s.color_schemes.page.failed = Some(error);
                // The page is drawn again.
                s.color_schemes.is_news = true;
            }
        }
    }
    has_come
}

fn button(s: &Window, key: &str, label: Cow<'_, str>, pressed: fn(&mut Window, &mut Tx)) -> El {
    let label = label.into_owned();
    surface::small(surface::button(
        key,
        label,
        Face::Plain,
        &s.look,
        TxHandler::new(pressed),
    ))
}

/// The page under the setting that names the scheme.
pub(crate) fn view(s: &Window, kit: &Kit, lists: &mut Vec<El>) -> El {
    let page = &s.color_schemes.page;
    let scheme = current(s);
    let right = col()
        .grow(1.)
        .min_w(0.)
        .gap(12.)
        .child(sample_view(s, page.group))
        .child(picker(s, scheme, kit));
    col()
        .key("color-scheme")
        .pt(8.)
        .gap(12.)
        .child(actions(s, scheme))
        .children(page.failed.as_ref().map(|error| {
            text(error.as_str())
                .role("alert")
                .wrap()
                .font(SMALL)
                .color(s.look.color(ColorRole::Error))
        }))
        .child(
            row()
                .gap(16.)
                .items_start()
                .child(
                    col()
                        .w(PARTS_WIDTH)
                        .gap(8.)
                        .child(languages(page, kit, lists))
                        .child(parts(s, scheme)),
                )
                .child(right),
        )
}

/// The buttons of the scheme, or what the page asks.
fn actions(s: &Window, scheme: Option<&Scheme>) -> El {
    let look = &s.look;
    let line = row().gap(8.).center_y().min_h(LINE);
    match &s.color_schemes.page.asks {
        Asks::Name(_, edit, error) => {
            let field = text_input(edit, BODY)
                .key(NAME_ID)
                .label(t!("color_scheme.name").into_owned())
                .single_line()
                .grow(1.)
                .caret_color(look.color(ColorRole::Caret))
                .color(look.text())
                .on_edit_opt(|s: &mut Window| match &mut s.color_schemes.page.asks {
                    Asks::Name(_, edit, _) => Some(&mut **edit),
                    _ => None,
                })
                .on_submit(|s: &mut Window, tx: &mut Tx| rename(s, tx))
                // Escape leaves the name as it is, not the window.
                .on_input_key(|s: &mut Window, event: &KeyEvent, tx: &mut Tx| {
                    let is_escape = event.key == Key::Escape;
                    if is_escape {
                        leave(s, tx);
                    }
                    is_escape
                });
            let field = surface::field_box(error.is_some(), look)
                .h(LINE)
                .px(8.)
                .w(NAME_WIDTH)
                .child(field);
            let error = error.as_ref().map(|error| {
                text(error.as_str())
                    .role("alert")
                    .font(SMALL)
                    .color(look.color(ColorRole::Error))
            });
            line.child(field).children(error)
        }
        Asks::Delete(name) => line
            .child(
                text(t!("color_scheme.delete_question", name = name).into_owned())
                    .role("alert")
                    .font(BODY)
                    .color(look.text())
                    .truncate()
                    .shrink(),
            )
            .child(button(s, DELETE_YES_ID, t!("color_scheme.delete"), delete))
            .child(button(s, DELETE_NO_ID, t!("color_scheme.keep"), |s, tx| {
                leave(s, tx)
            })),
        Asks::Nothing => {
            let line = line
                .child(button(
                    s,
                    DUPLICATE_ID,
                    t!("color_scheme.duplicate"),
                    duplicate,
                ))
                .child(button(s, IMPORT_ID, t!("color_scheme.import_dots"), import))
                .child(button(s, EXPORT_ID, t!("color_scheme.export_dots"), export));
            if scheme.is_none() {
                return line.child(
                    text(t!("color_scheme.of_the_theme").into_owned())
                        .wrap()
                        .shrink()
                        .font(SMALL)
                        .color(look.muted()),
                );
            }
            line.child(button(s, RENAME_ID, t!("color_scheme.rename"), |s, tx| {
                settle(s);
                if let Some(name) = current(s).map(|scheme| scheme.name.clone()) {
                    ask_the_name(s, name, tx);
                }
            }))
            .child(button(
                s,
                DELETE_ID,
                t!("color_scheme.delete_dots"),
                |s, tx| {
                    settle(s);
                    if let Some(name) = current(s).map(|scheme| scheme.name.clone()) {
                        s.color_schemes.page.asks = Asks::Delete(name);
                        tx.focus(DELETE_NO_ID, false);
                    }
                },
            ))
        }
    }
}

/// Whose colors are chosen: of every language or of one.
fn languages(page: &State, kit: &Kit, lists: &mut Vec<El>) -> El {
    let every = std::iter::once(None).chain((0..LANGUAGES.len()).map(Some));
    let id = |group: Option<usize>| group.map_or("every".into(), |group| group.to_string());
    let options = every.map(|group| SelectOption::new(id(group), title_of_group(group)));
    Select::options(LANGUAGE_ID, options)
        .current(Some(&id(page.group)))
        .label(t!("color_scheme.languages").into_owned())
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::Regular)
        .width(LANGUAGE_WIDTH)
        .press_on_return(true)
        .open_state(&page.languages, |s: &mut Window| {
            &mut s.color_schemes.page.languages
        })
        .on_choose(|s: &mut Window, choice, _tx: &mut Tx| choose_group(s, choice))
        .build(kit, lists)
}

/// The parts with their colors.
fn parts(s: &Window, scheme: Option<&Scheme>) -> El {
    let (look, page) = (&s.look, &s.color_schemes.page);
    let lines = PARTS.iter().enumerate();
    let lines = lines.filter(|(_, (_, what))| page.group.is_none() || what.is_of_a_language());
    let lines = lines.map(|(at, (part, _))| {
        let is_on = at == page.part;
        let has = scheme.is_some_and(|scheme| scheme.has(part, page.group));
        let color = color_of(look, at, page.group);
        let title = title_of(part);
        let hex = format!("#{:06x}", number_of(Hsv::from_color(color)));
        row()
            .key(part_key(part))
            .role("option")
            .label(title.clone().into_owned())
            .description(hex)
            .says_selected(is_on)
            .h(LINE)
            .px(8.)
            .gap(8.)
            .center_y()
            .radius(surface::ROW_RADIUS)
            .fill(surface::row_ground(is_on, look))
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut Window, tx: &mut Tx| choose_part(s, at, tx))
            .child(
                el().size(SWATCH, SWATCH)
                    .radius(3.)
                    .fill(color)
                    .border(1., look.border()),
            )
            .child(
                text(title.into_owned())
                    .truncate()
                    .shrink()
                    .font(BODY)
                    .color(look.text())
                    .a11y_hidden(),
            )
            .child(el().grow(1.))
            // A color of the scheme itself, not of the theme or of every language.
            .children(has.then(|| {
                el().size(6., 6.)
                    .radius(3.)
                    .fill(look.accent())
                    .a11y_hidden()
            }))
    });
    col()
        .key(PARTS_ID)
        .role("listbox")
        .label(t!("color_scheme.parts").into_owned())
        .focusable(true)
        .on_key(|s: &mut Window, event: &KeyEvent, tx: &mut Tx| {
            let page = &s.color_schemes.page;
            // The ones of the editor are above the ones of the words.
            let first = match page.group {
                Some(_) => State::default().part,
                None => 0,
            };
            let (part, last) = (page.part, PARTS.len() - 1);
            let next = match event.key {
                Key::Up => first.max(part.saturating_sub(1)),
                Key::Down => last.min(part + 1),
                Key::Home => first,
                Key::End => last,
                _ => return false,
            };
            choose_part(s, next, tx);
            true
        })
        .children(lines)
}

/// A piece of code in the colors of the scheme.
fn sample_view(s: &Window, group: Option<usize>) -> El {
    let look = &*on_code(&s.look);
    let (language, sample) = sample(group);
    let spans: Vec<Span> = code::spans_of(language, sample, look);
    let color = super::text_of(look, language).unwrap_or_else(|| look.text());
    col()
        .key(SAMPLE_ID)
        .role("group")
        .label(t!("color_scheme.sample").into_owned())
        .w_full()
        .padding(8.)
        .radius(surface::CONTROL_RADIUS)
        .border(1., s.look.border())
        .fill(look.editor_card())
        .scroll(ScrollSpec::default())
        .child(
            rich(sample, spans)
                .font(s.code_font.style())
                .color(color)
                .nowrap(),
        )
}

/// The colors to choose from; the ones of the theme stay as they are.
fn picker(s: &Window, scheme: Option<&Scheme>, kit: &Kit) -> El {
    let page = &s.color_schemes.page;
    let color = Hsv::from_color(color_of(&s.look, page.part, page.group));
    // The hue of a gray stays where the pointer left it.
    let color = page
        .picked
        .filter(|picked| number_of(*picked) == number_of(color))
        .unwrap_or(color);
    let part = PARTS[page.part].0;
    let has = scheme.is_some_and(|scheme| scheme.has(part, page.group));
    let picker = ColorPicker::new(color)
        .label(title_of(part))
        .size(PICKER.0, PICKER.1)
        .disabled(scheme.is_none())
        .on_change(|s: &mut Window, color, _tx: &mut Tx| try_out(s, color))
        .on_commit(|s: &mut Window, _, _tx: &mut Tx| settle(s))
        .on_cancel(|s: &mut Window, _, _tx: &mut Tx| give_back(s))
        .hex_field(&page.hex, |s: &mut Window| &mut s.color_schemes.page.hex)
        .build(kit);
    let inherited = match page.group {
        Some(_) => t!("color_scheme.reset_to_every_language"),
        None => t!("color_scheme.reset_to_the_theme"),
    };
    let reset = has.then(|| {
        button(s, RESET_ID, inherited, |s, _tx| {
            settle(s);
            paint(s, None);
            write(s);
            follow(s);
        })
    });
    col().gap(8.).items_start().child(picker).children(reset)
}
