//! The items of the program in the completion list (E46–E48, docs/decisions/0181): the postfix templates after a dot, the
//! live templates, the methods of the parents of a class. The provider knows nothing of them; they are filtered and
//! chosen as its own ones.

use std::{ops::Range, sync::Arc};

use webcyclone_core::{
    api::{
        languages::{CompletionDetails, CompletionItem, SymbolKind},
        settings::Settings as _,
        values::Value,
    },
    data_files::dotenv,
};

use super::{Put, user};
use crate::editor::{
    Editor, Tab,
    language::{completion::Item, is_on},
    packages::registry,
    templates::{
        call::has_calls,
        file::OwnPostfix,
        live::{Around, Live, is_for},
        postfix::{self, POSTFIX, Postfix},
        scan,
        stops::Kind,
        template::{Layout, Value as Variable, expand},
    },
};

/// The setting: whether the postfix templates are offered and expanded (E47).
pub const POSTFIX_COMPLETION: &str = "editor.postfix-completion";
/// The setting: the key that expands the name of a postfix template that is typed whole (E47).
pub const POSTFIX_KEY: &str = "editor.postfix-key";

/// What an item of the program puts into the text.
#[derive(Clone, Debug)]
pub enum Own {
    /// A postfix template, by its name, after the dot at the byte.
    Postfix(usize, String),
    Live(Arc<Live>),
    /// A live template around the range.
    Around(Arc<Live>, Range<usize>),
    /// The code of a method of a parent, as a template.
    Method(String),
    /// A name as it is: a variable of the environment (L24).
    Name(String),
    /// A package of the registry, with the version that comes with its name, or a version of one (R26).
    Package {
        text: String,
        version: Option<String>,
    },
}

/// The text in front and what the templates ask of it.
struct Place<'a> {
    text: &'a str,
    language: &'a str,
    /// One step of the indentation.
    unit: String,
}

impl Own {
    /// Whether it is a template: the letters typed are the beginning of its name, not letters of it here and there.
    pub fn is_template(&self) -> bool {
        !matches!(self, Self::Method(_) | Self::Name(_) | Self::Package { .. })
    }

    /// Whether it is offered among the names of the provider before anything of it is typed: after a dot.
    pub fn is_offered_at_once(&self) -> bool {
        !matches!(self, Self::Live(_) | Self::Around(..))
    }
}

impl<'a> Place<'a> {
    fn of(tab: &'a Tab) -> Self {
        Self {
            text: &tab.snapshot,
            language: &tab.language,
            unit: unit_of(tab),
        }
    }

    fn layout(&self, at: usize) -> Layout<'_> {
        Layout {
            indent: scan::indent(self.text, at),
            unit: &self.unit,
        }
    }
}

/// One step of the indentation of a document.
pub fn unit_of(tab: &Tab) -> String {
    match tab.indentation.tabs {
        true => "\t".into(),
        false => " ".repeat(tab.indentation.size as usize),
    }
}

fn item(label: &str, detail: Option<String>, code: String, own: Own) -> Item {
    // The code beside the list says what goes in.
    let details = CompletionDetails {
        detail: None,
        documentation: Some(format!("```typescript\n{code}\n```")),
        additional_edits: Vec::new(),
    };
    Item {
        item: CompletionItem {
            label: label.to_owned(),
            kind: match own {
                Own::Method(_) => SymbolKind::Method,
                Own::Name(_) => SymbolKind::Constant,
                _ => SymbolKind::Text,
            },
            detail,
            origin: None,
            filter_text: None,
            // After the ones of the provider that fit as well.
            sort_text: Some("\u{10ffff}".into()),
            edit: None,
            preselected: false,
            deprecated: false,
            data: String::new(),
        },
        insert: None,
        replace: None,
        details: Some((0, details)),
        stops: None,
        own: Some(own),
    }
}

/// What a template is in the list: its code with the names of the variables.
fn shown(template: &str) -> String {
    let plain = Layout {
        indent: "",
        unit: "  ",
    };
    let out = expand(template, plain, |name| {
        Variable::Known(match name {
            "EXPR" => "expr".into(),
            "NOT" => "!expr".into(),
            other => other.to_lowercase(),
        })
    });
    out.text
}

/// The postfix templates for the language: the ones of the program and of the person.
fn postfixes<'a>(editor: &'a Editor, language: &str) -> Vec<Postfix<'a>> {
    let own = editor.parts.completion.user.templates.postfix.iter();
    let own: Vec<Postfix<'_>> = own
        .filter(|postfix| is_for(&postfix.languages, language))
        .map(OwnPostfix::as_postfix)
        .collect();
    let built_in = POSTFIX.into_iter().filter(|_| has_calls(language));
    // One of the person takes the place of the one of the program.
    let built_in = built_in.filter(|it| !own.iter().any(|mine| mine.name == it.name));
    let built_in: Vec<Postfix<'_>> = built_in.collect();
    [built_in, own].concat()
}

/// The live templates for the language: the ones of the person first, a name once.
pub fn live_templates(editor: &Editor, language: &str) -> Vec<Arc<Live>> {
    let user = &editor.parts.completion.user;
    let mut templates: Vec<Arc<Live>> = Vec::new();
    for live in user
        .live()
        .iter()
        .filter(|it| is_for(&it.languages, language))
    {
        if !templates.iter().any(|known| known.name == live.name) {
            templates.push(live.clone());
        }
    }
    templates
}

/// The items of the program for the word that starts at `start`, in a list that the provider answered.
pub(crate) fn items(editor: &Editor, start: usize) -> Vec<Item> {
    let Some(tab) = editor.front() else {
        return Vec::new();
    };
    let place = Place::of(tab);
    let Some(before) = place.text.get(..start) else {
        return Vec::new();
    };
    if before.ends_with('.') {
        let mut items = variables(editor, tab, start);
        items.extend(after_the_dot(editor, &place, start - 1));
        return items;
    }
    let live = live_templates(editor, place.language).into_iter();
    live.filter(|live| live.is_typed_at(place.text, start))
        .map(|live| {
            item(
                &live.name,
                Some(live.said()),
                shown(&live.template),
                Own::Live(live.clone()),
            )
        })
        .collect()
}

/// The variables of the files `.env` after `process.env.` (L24): their names and their files, never their values.
fn variables(editor: &Editor, tab: &Tab, start: usize) -> Vec<Item> {
    let envs = editor.parts.data.envs.as_ref();
    let envs = envs.filter(|_| dotenv::begins_at(&tab.snapshot, start));
    let names = envs
        .map(|envs| envs.names_for(&tab.name))
        .unwrap_or_default();
    let items = names.into_iter().map(|(name, files)| {
        let mut item = item(&name, Some(files), String::new(), Own::Name(name.clone()));
        item.details = None;
        item.item.sort_text = Some(String::new());
        item
    });
    items.collect()
}

fn after_the_dot(editor: &Editor, place: &Place<'_>, dot: usize) -> Vec<Item> {
    if !is_on(editor, POSTFIX_COMPLETION) {
        return Vec::new();
    }
    let Some(before) = postfix::before(place.text, dot) else {
        return Vec::new();
    };
    let offered = postfixes(editor, place.language).into_iter();
    offered
        .filter(|postfix| postfix::is_offered(*postfix, &before))
        .map(|postfix| {
            let code = shown(postfix.template);
            let first = code.lines().next().unwrap_or_default().to_owned();
            let own = Own::Postfix(dot, postfix.name.to_owned());
            item(postfix.name, Some(first), code, own)
        })
        .collect()
}

/// The live templates for the list of Cmd+J, or, with `around`, the ones that go around it.
pub(crate) fn live_items(editor: &Editor, around: Option<&Range<usize>>) -> Vec<Item> {
    let Some(tab) = editor.front() else {
        return Vec::new();
    };
    let live = live_templates(editor, &tab.language).into_iter();
    live.filter(|live| around.is_none() || live.surrounds())
        .map(|live| {
            let own = match around {
                Some(range) => Own::Around(live.clone(), range.clone()),
                None => Own::Live(live.clone()),
            };
            item(&live.name, Some(live.said()), shown(&live.template), own)
        })
        .collect()
}

/// A method of a parent as an item: `origin` is the parent.
pub(crate) fn method(name: &str, signature: String, template: String, origin: &str) -> Item {
    let mut item = item(
        name,
        Some(signature),
        shown(&template),
        Own::Method(template),
    );
    item.item.origin = Some(origin.to_owned());
    item.item.sort_text = Some(String::new());
    item
}

/// What an item of the program puts, and in the place of what: the word from `start` to the caret, and for a postfix
/// template its expression too.
pub fn put_of(
    editor: &Editor,
    own: &Own,
    start: usize,
    caret: usize,
) -> Option<(Range<usize>, Put)> {
    let tab = editor.front()?;
    let place = Place::of(tab);
    let (range, out) = match own {
        Own::Postfix(dot, name) => {
            let postfixes = postfixes(editor, place.language);
            let postfix = postfixes.into_iter().find(|it| it.name == name)?;
            postfix::expanded(place.text, *dot, caret, postfix, &place.unit)?
        }
        Own::Live(live) => {
            let out = live.expanded(place.layout(start), "", &around(tab));
            (start..caret, out)
        }
        Own::Around(live, range) => {
            // The lines of the selection have the indentation of the template: their own is not doubled.
            let selected = place.text.get(range.clone())?;
            let out = live.expanded(place.layout(range.start), selected, &around(tab));
            (range.clone(), out)
        }
        Own::Name(name) => return Some((start..caret, Put::Text(name.clone()))),
        Own::Package { text, version } => {
            let put = registry::put(place.text, start, caret, text, version.as_deref());
            return put.map(|(range, text)| (range, Put::Text(text)));
        }
        Own::Method(template) => {
            let nothing = |_: &str| Variable::Asked(String::new());
            (start..caret, expand(template, place.layout(start), nothing))
        }
    };
    Some((range, Put::Places(Kind::Template, out)))
}

/// What the functions of the variables know: the time, the person, the file.
fn around(tab: &Tab) -> Around {
    Around {
        now: user::now(),
        user: user::name(),
        file: tab.title().to_owned(),
    }
}

/// Whether the key expands the postfix templates, by the setting.
pub fn is_the_key(editor: &Editor, key: &str) -> bool {
    let link = editor.link.as_ref();
    let value = link.map(|link| link.settings.get(POSTFIX_KEY.into()));
    matches!(value, Some(Ok(Value::Text(value))) if value == key)
}

/// Tab after a name that is typed whole, without a list: the postfix template after a dot, or the live template (E47,
/// E48). `None`: it is no template.
pub fn typed(editor: &Editor, by: &str) -> Option<(Range<usize>, Put)> {
    let tab = editor.front()?;
    let caret = tab.edit.focus;
    if tab.edit.has_extra_carets() || tab.edit.anchor != caret || tab.is_composing() {
        return None;
    }
    let place = Place::of(tab);
    let text = place.text;
    if text[caret..].starts_with(scan::is_part_of_a_name) {
        return None; // the middle of a longer name
    }
    let start = scan::name_start(text, caret);
    let name = &text[start..caret];
    if !name.is_empty() && text[..start].ends_with('.') {
        if !is_the_key(editor, by) || !is_on(editor, POSTFIX_COMPLETION) {
            return None;
        }
        return put_of(
            editor,
            &Own::Postfix(start - 1, name.to_owned()),
            start,
            caret,
        );
    }
    if by != "tab" {
        return None;
    }
    // A name of the person may have dots and hyphens: the longest one that ends at the caret.
    let templates = live_templates(editor, place.language).into_iter();
    let fits = templates.filter(|live| {
        let start = caret.checked_sub(live.name.len());
        start.is_some_and(|start| {
            text.get(start..caret) == Some(&*live.name)
                && !text[..start].ends_with(scan::is_part_of_a_name)
                && live.is_typed_at(text, start)
        })
    });
    let live = fits.max_by_key(|live| live.name.len())?;
    let start = caret - live.name.len();
    put_of(editor, &Own::Live(live), start, caret)
}
