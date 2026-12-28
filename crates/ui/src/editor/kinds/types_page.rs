//! What the page Editor | File Types of the settings has under its settings (L14, LG-002, UI-170, docs/decisions/0207):
//! every type with the names of its files, a field that gives a type one more pattern, and the button that opens the
//! file of the person's own types. The patterns are the setting `editor.file-types`.

use rune::{Cursor, El, TextEdit, TextStyle, Tx, TxHandler, col, el, row, text, text_input};
use rune_kit::{ControlSize, Kit, Select, SelectAppearance, SelectOption, SelectState};
use rust_i18n::t;
use webcyclone_core::{
    EXTENSIONS,
    api::{languages::Language, themes::ColorRole, values::Value},
};
use webcyclone_view_api::Look;

use super::{
    of_plugins, own_types,
    types::{self, FILE_TYPES},
};
use crate::{
    editor::data::own_type::is_a_name,
    icons,
    projects::welcome,
    settings_window,
    surface::{self, CONTROL_RADIUS, Face},
    window::State,
};

pub const PATTERN_ID: &str = "file-types-pattern";
pub const LANGUAGE_ID: &str = "file-types-language";
pub const ADD_ID: &str = "file-types-add";
pub const EDIT_ID: &str = "file-types-edit";

/// The line of a type.
pub fn type_key(language: &str) -> String {
    format!("file-type-{language}")
}

/// The names of the files of a type, in its line.
pub fn names_key(language: &str) -> String {
    format!("file-type-names-{language}")
}

/// The cross of a pattern of the person.
pub fn remove_key(pattern: &str) -> String {
    format!("file-types-remove-{pattern}")
}

const LINE: f32 = 24.;
const NAME_WIDTH: f32 = 160.;
const PATTERN_WIDTH: f32 = 180.;
const LANGUAGE_WIDTH: f32 = 200.;
const BODY: TextStyle = TextStyle::new(13., 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);

/// What the page keeps while the window is there.
pub struct Page {
    pattern: TextEdit,
    language: Option<String>,
    languages: SelectState,
    /// What is in the field is no pattern of a name.
    is_wrong: bool,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            pattern: TextEdit::new(""),
            language: None,
            languages: SelectState::default(),
            is_wrong: false,
        }
    }
}

#[cfg(test)]
impl Page {
    pub fn choose(&mut self, language: &str) {
        self.language = Some(language.to_owned());
    }
}

/// A type of files in the list.
#[derive(Debug, PartialEq, Eq)]
struct Line {
    id: String,
    title: String,
    /// What the type has by itself.
    names: Vec<String>,
    /// What the person gave it here.
    own: Vec<String>,
}

fn lines(s: &State) -> Vec<Line> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let registry = &project.registry;
    let setting = types::setting(&s.editor);
    let of_the_person = s.editor.parts.kinds.own_types.types();
    let extension = |extension: &str| format!("*.{extension}");
    let lines = types::all(registry).into_iter();
    let lines = lines.filter(|(id, _)| id != "plaintext");
    let lines = lines.map(|(id, title)| {
        let built_in = EXTENSIONS.iter().find(|(known, _)| *known == id);
        let mut names: Vec<String> = built_in
            .into_iter()
            .flat_map(|(_, extensions)| extensions.iter().map(|one| extension(one)))
            .collect();
        if let Some(language) = registry.find::<Language>(&id) {
            let language = &language.value;
            names.extend(language.extensions.iter().map(|one| extension(one)));
            names.extend(language.file_names.iter().cloned());
        }
        if let Some(own) = of_the_person.iter().find(|own| own.id == id) {
            names.extend(own.files.iter().cloned());
        }
        let own = types::pairs(&setting).filter(|(_, language)| *language == id);
        let own = own.map(|(pattern, _)| pattern.to_owned()).collect();
        Line {
            id,
            title,
            names,
            own,
        }
    });
    lines.collect()
}

/// The person gives the type that is chosen what is in the field.
fn add(s: &mut State) {
    let page = &mut s.editor.parts.kinds.types_page;
    let pattern = page.pattern.text.trim().to_owned();
    let Some(language) = page.language.clone().filter(|_| is_a_name(&pattern)) else {
        page.is_wrong = true;
        return;
    };
    page.is_wrong = false;
    page.pattern = TextEdit::new("");
    put(s, &pattern, Some(&language));
}

fn put(s: &mut State, pattern: &str, language: Option<&str>) {
    let setting = types::with(&types::setting(&s.editor), pattern, language);
    settings_window::change(s, FILE_TYPES, Value::Text(setting));
}

pub fn view(s: &State, kit: &Kit, lists: &mut Vec<El>) -> El {
    let look = &s.look;
    let lines = lines(s);
    let edit = welcome::small_button(
        s,
        EDIT_ID,
        t!("editor.kinds.page.edit").into_owned(),
        Face::Plain,
        |s, tx| {
            // The file opens under this window.
            settings_window::close(s, tx);
            if let Err(error) = own_types::edit(s)
                && let Some(project) = &s.project
            {
                project.messages.command_failed(error);
            }
        },
    );
    col()
        .key("file-types")
        .pt(8.)
        .gap(12.)
        .child(field(s, &lines, kit, lists))
        .child(row().child(edit))
        .children(of_plugins::on_the_page(s))
        .child(
            col()
                .key("file-types-list")
                .role("list")
                .label(t!("editor.kinds.page.types").into_owned())
                .children(lines.iter().map(|line| line_view(s, line))),
        )
        .child(
            text(t!("editor.kinds.page.text_says").into_owned())
                .wrap()
                .font(SMALL)
                .color(look.muted()),
        )
}

/// The pattern, its type and Add.
fn field(s: &State, lines: &[Line], kit: &Kit, lists: &mut Vec<El>) -> El {
    let (look, page) = (&s.look, &s.editor.parts.kinds.types_page);
    let input = text_input(&page.pattern, BODY)
        .key(PATTERN_ID)
        .label(t!("editor.kinds.page.pattern").into_owned())
        .placeholder("*.foo", look.muted())
        .single_line()
        .grow(1.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit(|s: &mut State| &mut s.editor.parts.kinds.types_page.pattern)
        .on_submit(|s: &mut State, _: &mut Tx| add(s));
    let input = surface::field_box(page.is_wrong, look)
        .h(LINE)
        .px(8.)
        .w(PATTERN_WIDTH)
        .child(input);
    let options = lines
        .iter()
        .map(|line| SelectOption::new(line.id.clone(), line.title.clone()));
    let languages = Select::options(LANGUAGE_ID, options)
        .current(page.language.as_deref())
        .label(t!("editor.kinds.page.type").into_owned())
        .placeholder(t!("editor.kinds.page.type").into_owned())
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::Regular)
        .width(LANGUAGE_WIDTH)
        .press_on_return(true)
        .open_state(&page.languages, |s: &mut State| {
            &mut s.editor.parts.kinds.types_page.languages
        })
        .on_choose(|s: &mut State, choice, _: &mut Tx| {
            s.editor.parts.kinds.types_page.language = Some(choice.to_string());
        })
        .build(kit, lists);
    let title = t!("editor.kinds.page.add").into_owned();
    let button = welcome::small_button(s, ADD_ID, title, Face::Plain, |s, _| add(s));
    row()
        .gap(8.)
        .center_y()
        .child(input)
        .child(languages)
        .child(button)
}

fn line_view(s: &State, line: &Line) -> El {
    let look = &s.look;
    let names = line.names.join(", ");
    let words = row()
        .grow(1.)
        .min_w(0.)
        .gap(6.)
        .flex_wrap()
        .center_y()
        .children(line.own.iter().map(|pattern| chip(pattern, look)))
        .child(
            text(names.clone())
                .key(names_key(&line.id))
                .wrap()
                .max_w_full()
                .shrink()
                .font(SMALL)
                .color(look.muted()),
        );
    row()
        .key(type_key(&line.id))
        .role("listitem")
        .label(line.title.clone())
        .description(names)
        .min_h(LINE)
        .py(3.)
        .gap(12.)
        .items_start()
        .child(
            text(line.title.clone())
                .w(NAME_WIDTH)
                .font(BODY)
                .color(look.text()),
        )
        .child(words)
}

/// A pattern of the person with the cross that takes it back.
fn chip(pattern: &str, look: &Look) -> El {
    let key = remove_key(pattern);
    let label = t!("editor.kinds.page.remove", pattern = pattern).into_owned();
    let own = pattern.to_owned();
    let pressed = move |s: &mut State, _: &mut Tx| put(s, &own, None);
    let cross = el()
        .key(key)
        .size(16., 16.)
        .center()
        .radius(CONTROL_RADIUS / 2.)
        .hover(look.button_hover())
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .on_press(TxHandler::new(pressed))
        .child(
            icons::close()
                .element(look.dark, 12., Some(look.muted()))
                .a11y_hidden(),
        );
    row()
        .center_y()
        .gap(2.)
        .pl(6.)
        .pr(2.)
        .radius(CONTROL_RADIUS / 2.)
        .fill(look.selected_row())
        .child(
            text(pattern.to_owned())
                .font(SMALL)
                .color(look.popup_text()),
        )
        .child(cross)
}
