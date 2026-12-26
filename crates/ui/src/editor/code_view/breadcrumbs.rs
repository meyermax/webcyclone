//! The breadcrumbs (E38, ED-93, UI-79, docs/decisions/0180): the class, the method, the element, the key the caret is in, in a
//! line under the text or over it. A click goes to the beginning of one, the right button opens a menu that moves the line
//! or takes it away.
//!
//! What is around the caret says the structure of the text; while the text is read again after an edit, the last answer
//! stays.

use rune::{Cursor, El, PointerPress, TextStyle, Tx, row, text};
use rust_i18n::t;
use webcyclone_core::{SettingsStore, api::values::Value};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{
    folding::folds::Change,
    menu::{self, Act, Item, Line, Menu, Place},
    settings::{self, choice, is_among, with},
};
use crate::{
    color_schemes,
    editor::{
        Editor, Tab, follow_the_front, sight,
        splits::view::enter_tab,
        structure::{Kind, Scope, ScopeKind, Structure},
        take_focus,
    },
    icons, look,
    settings_window::pages::Page,
    window::State,
};

/// Where the line is.
pub const BREADCRUMBS: &str = "editor.breadcrumbs";
pub const BOTTOM: &str = "bottom";
pub const TOP: &str = "top";
pub const HIDDEN: &str = "hidden";
/// The languages without it.
pub const EXCEPT: &str = "editor.breadcrumbs-except";
pub const TOGGLE: &str = "editor.toggle-breadcrumbs";
pub const CONFIGURE: &str = "editor.configure-breadcrumbs";

/// The key of the line.
pub const BAR: &str = "breadcrumbs";
/// The page of the settings window with its settings.
const IN_THE_SETTINGS: Page = Page::Own("breadcrumbs");
const HEIGHT: f32 = 24.;
const SEPARATOR: f32 = 12.;
/// How many characters a name has at most.
const LONGEST: usize = 50;

/// The languages whose texts have parts with names.
const LANGUAGES: [&str; 9] = [
    "typescript",
    "typescriptreact",
    "javascript",
    "javascriptreact",
    "json",
    "jsonc",
    "css",
    "scss",
    "html",
];

/// The key of a crumb by its place, the outermost first.
pub fn crumb_key(at: usize) -> String {
    format!("{BAR}-{at}")
}

/// A part the caret is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    pub title: String,
    /// Where the caret goes: to its name, or to its beginning.
    pub at: usize,
}

/// The crumbs of a tab.
#[derive(Default)]
pub struct Crumbs {
    shown: Vec<Crumb>,
    /// The version of the text and the caret they are of.
    of: Option<(u32, usize)>,
}

impl Crumbs {
    /// The text is another version: the places go with it until it is read.
    pub fn edited(&mut self, change: &Change) {
        self.of = None;
        for crumb in &mut self.shown {
            if crumb.at >= change.replaced.end {
                crumb.at = crumb.at + change.inserted - change.replaced.len();
            }
        }
    }

    #[cfg(test)]
    pub(super) fn titles(&self) -> Vec<&str> {
        self.shown
            .iter()
            .map(|crumb| crumb.title.as_str())
            .collect()
    }
}

/// Where the line of a tab is; [`HIDDEN`] when a person or the language has none.
fn place(settings: &SettingsStore, language: &str) -> String {
    match LANGUAGES.contains(&language) && !is_among(settings, EXCEPT, language) {
        true => choice(settings, BREADCRUMBS),
        false => HIDDEN.to_owned(),
    }
}

/// Finds the parts around the caret when it is in another place than before. Whether the line looks another way.
pub(super) fn follow(tab: &mut Tab, settings: &SettingsStore) -> bool {
    if place(settings, &tab.language) == HIDDEN {
        tab.parts.code_view.crumbs = Crumbs::default();
        return false;
    }
    let of = Some((tab.version, tab.edit.focus));
    if tab.parts.code_view.crumbs.of == of {
        return false;
    }
    let Some(structure) = tab.structure() else {
        return false;
    };
    let shown = crumbs(structure, &tab.snapshot, tab.edit.focus);
    let crumbs = &mut tab.parts.code_view.crumbs;
    crumbs.of = of;
    let is_changed = crumbs.shown != shown;
    crumbs.shown = shown;
    is_changed
}

fn crumbs(structure: &Structure, content: &str, offset: usize) -> Vec<Crumb> {
    let scopes = structure.scopes_around(content, offset).into_iter();
    scopes
        .map(|scope| Crumb {
            title: title(structure, content, &scope),
            at: scope.name.start,
        })
        .collect()
}

/// A class or a function of the document in front, for the navigation bar (U38).
pub(crate) struct Part {
    pub tab: u64,
    pub title: String,
    /// Where its name begins.
    pub at: usize,
    /// How many of the others it is in.
    pub depth: usize,
}

/// How many parts are shown of a file at most.
const PARTS: usize = 2000;

/// The parts of the document in front that have names, in the order of the text; `None` while it is not read.
pub(crate) fn parts(editor: &Editor) -> Option<Vec<Part>> {
    let tab = editor.front()?;
    let structure = tab.structure()?;
    let content: &str = &tab.snapshot;
    let scopes = structure.scopes_in(content, 0..content.len() + 1);
    let named = scopes.filter(|scope| {
        let is_a_part = !matches!(scope.kind, ScopeKind::Object | ScopeKind::Element);
        is_a_part && scope.is_named
    });
    // Where the parts end that the next one may be in.
    let mut around: Vec<usize> = Vec::new();
    let parts = named.take(PARTS).map(|scope| {
        around.retain(|end| *end >= scope.range.end);
        let depth = around.len();
        around.push(scope.range.end);
        Part {
            tab: tab.id,
            title: title(structure, content, &scope),
            at: scope.name.start,
            depth,
        }
    });
    Some(parts.collect())
}

/// How a part is called: `Animal`, `speak()`, `each() callback`, `div#main.wide`.
pub(in crate::editor) fn title(structure: &Structure, content: &str, scope: &Scope) -> String {
    let name = &content[scope.name.clone()];
    let title = match scope.kind {
        ScopeKind::Function if scope.is_named => format!("{name}()"),
        ScopeKind::Function => match called_with(structure, content, scope.node) {
            Some(called) => t!("editor.code_view.breadcrumbs.callback", name = called).into_owned(),
            None => t!("editor.code_view.breadcrumbs.function").into_owned(),
        },
        ScopeKind::Element => format!("{name}{}", attributes(structure, content, scope.node)),
        _ if !scope.is_named => t!("editor.code_view.breadcrumbs.class").into_owned(),
        _ => name.split_whitespace().collect::<Vec<_>>().join(" "),
    };
    match title.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &title[..end]),
        None => title,
    }
}

/// The function that is called with the one a node is the body of.
fn called_with<'a>(structure: &Structure, content: &'a str, node: usize) -> Option<&'a str> {
    let call = &structure.nodes()[structure.parent(node)?];
    if call.kind != Kind::Parentheses {
        return None;
    }
    let before = content[..call.range().start].trim_end();
    let is_of_a_name = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let name = before.rfind(|c| !is_of_a_name(c)).map_or(0, |at| {
        at + before[at..].chars().next().map_or(1, char::len_utf8)
    });
    Some(&before[name..]).filter(|name| !name.is_empty())
}

/// The id and the classes of an element of HTML, as a style would call it.
fn attributes(structure: &Structure, content: &str, node: usize) -> String {
    let tag = node + 1;
    let nodes = structure.nodes();
    let Some(end) = nodes.get(tag).map(|tag| tag.range().end) else {
        return String::new();
    };
    let values = nodes[tag + 1..]
        .iter()
        .take_while(|value| value.range().start < end);
    let values = values.filter(|value| value.kind == Kind::String);
    let (mut id, mut classes) = (String::new(), String::new());
    for value in values {
        let before = content[..value.range().start].trim_end();
        let words = || content[value.inside()].split_whitespace();
        let is = |name: &str| {
            let before = before.strip_suffix('=').map(str::trim_end);
            let before = before.and_then(|before| before.strip_suffix(name));
            before.is_some_and(|before| before.ends_with(char::is_whitespace))
        };
        if is("id") {
            id.extend(words().take(1).map(|word| format!("#{word}")));
        } else if is("class") {
            classes.extend(words().map(|word| format!(".{word}")));
        }
    }
    id + &classes
}

/// The line of a tab at `side` of its text, if it is there.
pub(in crate::editor) fn view(s: &State, tab: &Tab, side: &str) -> Option<El> {
    let settings = &s.editor.link.as_ref()?.settings;
    if place(settings, &tab.language) != side {
        return None;
    }
    let look = &color_schemes::on_code(&s.look);
    let crumbs = &tab.parts.code_view.crumbs.shown;
    let last = crumbs.len().saturating_sub(1);
    let id = tab.id;
    let mut line = row()
        .key(BAR)
        .role("navigation")
        .label(t!("editor.code_view.breadcrumbs.title").into_owned())
        .w_full()
        .h(HEIGHT)
        .px(look::PADDING)
        .center_y()
        .clip_x()
        .fill(look.editor_card())
        .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
            open_menu(s, id, at)
        });
    for (at, crumb) in crumbs.iter().enumerate() {
        if at > 0 {
            line = line.child(icons::chevron(false).element(look.dark, SEPARATOR, None));
        }
        line = line.child(one(look, id, at, crumb, at == last));
    }
    Some(line)
}

fn one(look: &Look, id: u64, at: usize, crumb: &Crumb, is_last: bool) -> El {
    let color = if is_last { look.text() } else { look.muted() };
    let to = crumb.at;
    row()
        .key(crumb_key(at))
        .role("button")
        .label(crumb.title.clone())
        .px(4.)
        .h(HEIGHT - 6.)
        .center_y()
        .shrink()
        .min_w(0.)
        .radius(4.)
        .hover(look.hover())
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, _: &mut Tx| go(&mut s.editor, id, to))
        .child(
            text(crumb.title.clone())
                .font(TextStyle::new(UI_TEXT_SIZE - 1., 400.))
                .color(color)
                .truncate(),
        )
}

/// A click: the caret goes to the beginning of the part, which comes into sight.
pub(crate) fn go(editor: &mut Editor, id: u64, at: usize) {
    enter_tab(editor, id);
    take_focus(editor);
    if editor.dirty {
        follow_the_front(editor);
    }
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let at = at.min(tab.edit.text.len());
    if !tab.edit.text.is_char_boundary(at) {
        return;
    }
    tab.select(at, at);
    editor.touched();
    sight::want(editor, id);
}

/// The menu of the right button over the line.
fn open_menu(s: &mut State, id: u64, at: PointerPress) {
    enter_tab(&mut s.editor, id);
    let link = s.editor.link.as_ref();
    let (Some(settings), Some(tab)) = (link.map(|link| &link.settings), s.editor.front()) else {
        return;
    };
    let language = tab.language.clone();
    let lines = vec![
        menu::command(
            t!("editor.code_view.commands.configure_breadcrumbs").into_owned(),
            CONFIGURE,
        ),
        Line::Separator,
        menu::choice(
            s,
            t!("editor.code_view.choices.bottom").into_owned(),
            BREADCRUMBS,
            BOTTOM,
        ),
        menu::choice(
            s,
            t!("editor.code_view.choices.top").into_owned(),
            BREADCRUMBS,
            TOP,
        ),
        menu::choice(
            s,
            t!("editor.code_view.choices.not_shown").into_owned(),
            BREADCRUMBS,
            HIDDEN,
        ),
        Line::Separator,
        Line::Item(Item {
            title: t!(
                "editor.code_view.breadcrumbs.disable_for",
                language = language
            )
            .into_owned(),
            is_checked: false,
            act: Act::Set(EXCEPT, with(settings, EXCEPT, &language)),
        }),
    ];
    s.editor.parts.code_view.menu = Some(Menu::new(Place::At(at.x, at.y), lines));
}

/// What the line is when a person shows it or takes it away.
pub(super) fn toggled(settings: &SettingsStore) -> &'static str {
    match choice(settings, BREADCRUMBS).as_str() {
        HIDDEN => BOTTOM,
        _ => HIDDEN,
    }
}

/// Does a command of the breadcrumbs; `false`: it is not one of them.
pub fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    match command {
        TOGGLE => {
            let Some(link) = &s.editor.link else {
                return false;
            };
            let next = Value::Text(toggled(&link.settings).to_owned());
            settings::set(s, BREADCRUMBS, next);
        }
        CONFIGURE => crate::settings_window::open_at(s, IN_THE_SETTINGS, tx),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(language: &str, sample: &str) -> Vec<String> {
        let at = sample.find('|').expect("a caret");
        let content = sample.replacen('|', "", 1);
        let structure = Structure::of(language, &content);
        let found = crumbs(&structure, &content, at).into_iter();
        found.map(|crumb| crumb.title).collect()
    }

    /// E38, ED-93: a class by its name, a function with brackets, a function given to a call by the call.
    #[test]
    fn e38_ed93_the_parts_of_a_script_have_their_names() {
        let of = |sample: &str| titles("typescript", sample);
        assert_eq!(
            of("class A { b(): void { c.each((d) => { | }); } }"),
            ["A", "b()", "each() callback"]
        );
        assert_eq!(of("(function () { | })();"), ["function"]);
        assert_eq!(of("f(class { | });"), ["class"]);
        assert_eq!(of("const a = { b: { | } };"), ["a", "b"]);
        let long = format!("class {} {{ | }}", "Ж".repeat(60));
        assert_eq!(of(&long), [format!("{}…", "Ж".repeat(LONGEST))]);
    }

    /// E38: an element is called as a style calls it, a rule by its selectors, a key of JSON by itself.
    #[test]
    fn e38_the_parts_of_the_other_languages() {
        assert_eq!(
            titles(
                "html",
                "<div id=\"main\" class='a  b' data-id=\"c\"><p title=\"d\">|</p></div>"
            ),
            ["div#main.a.b", "p"]
        );
        assert_eq!(titles("css", ".a,\n.b > c { | }"), [".a, .b > c"]);
        assert_eq!(titles("json", "{\"a\": {\"b\": [|]}}"), ["a", "b"]);
    }

    /// E38: an edit before a part moves the place a click leads to.
    #[test]
    fn e38_the_places_go_with_an_edit() {
        let crumb = |at| Crumb {
            title: "a".into(),
            at,
        };
        let mut crumbs = Crumbs {
            shown: vec![crumb(3), crumb(10)],
            of: Some((1, 12)),
        };
        crumbs.edited(&Change {
            replaced: 5..6,
            inserted: 4,
            lines: 0,
        });
        let places: Vec<usize> = crumbs.shown.iter().map(|crumb| crumb.at).collect();
        assert_eq!((places, crumbs.of), (vec![3, 13], None));
    }
}
