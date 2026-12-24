//! The code the editor writes itself (N15, N20, N51, docs/decisions/0183): the members a class has to have, the methods it
//! overrides, its constructor and accessors, and what is made of an unknown name. The server of TypeScript cannot do it, or
//! does it for all of the members at once; so it is read from the text here. Every piece is one step of undo.

pub mod accessors;
pub mod choose;
pub mod class;
pub mod create;
pub mod parents;
pub mod usage;

use std::{ops::Range, sync::Arc};

use rust_i18n::t;

use self::{
    accessors::What,
    choose::{Choosing, Made, Offer},
    class::{Class, Place, Style},
    parents::{Inherited, Source, Which},
};
use super::{
    compose::composed,
    imports::carried::{self, File},
};
use crate::editor::{
    Editor, Tab,
    code_view::settings::is_on,
    language::tools::{self, Found},
    templates::{
        call::has_calls,
        member::{Body, Writing},
    },
    typing::{
        change::{self, Change, edited},
        commands::{self, Here},
    },
};

pub const GENERATE: &str = "editor.generate";
pub const IMPLEMENT: &str = "editor.implement-members";
pub const OVERRIDE: &str = "editor.override-methods";

/// The setting: whether an overridden method has the word `override`.
pub const SAYS_OVERRIDE: &str = "editor.generate-override-keyword";
/// The setting: whether an overridden method calls the one of the parent; it is empty otherwise.
pub const CALLS_PARENT: &str = "editor.override-calls-parent";

/// A line of the menu Generate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editor) enum Item {
    Code(What),
    Members(Which),
}

impl Item {
    const ALL: [Self; 6] = [
        Self::Code(What::Constructor),
        Self::Code(What::Getter),
        Self::Code(What::Setter),
        Self::Code(What::GetterAndSetter),
        Self::Members(Which::ToImplement),
        Self::Members(Which::ToOverride),
    ];

    fn title(self) -> String {
        let title = match self {
            Self::Code(What::Constructor) => t!("editor.source.generate.constructor"),
            Self::Code(What::Getter) => t!("editor.source.generate.getter"),
            Self::Code(What::Setter) => t!("editor.source.generate.setter"),
            Self::Code(What::GetterAndSetter) => t!("editor.source.generate.getter_and_setter"),
            Self::Members(Which::ToImplement) => t!("editor.source.commands.implement_members"),
            Self::Members(Which::ToOverride) => t!("editor.source.commands.override_methods"),
        };
        title.into_owned()
    }
}

/// The class around the caret of the document in front.
fn class_in_front(editor: &Editor) -> Option<(&Tab, Class<'_>)> {
    let tab = editor.front().filter(|tab| has_calls(&tab.language))?;
    let class = Class::at(&tab.edit.text, &tab.language, tab.edit.focus)?;
    (!class.is_interface).then_some((tab, class))
}

fn say_no_class(editor: &mut Editor, title: &str) {
    let text = tools::failed(
        title.trim_end_matches('…'),
        &t!("editor.source.generate.no_class"),
    );
    tools::say(editor, text);
}

/// Generate: the list at the caret of what may be written for the class.
pub(in crate::editor) fn menu(editor: &mut Editor) {
    let title = t!("editor.source.generate.title").into_owned();
    let Some((_, class)) = class_in_front(editor) else {
        say_no_class(editor, &title);
        return;
    };
    let is_possible = |item: &Item| match item {
        Item::Code(What::Constructor) => !accessors::has_a_constructor(&class),
        Item::Code(what) => !accessors::choices(&class, *what).is_empty(),
        Item::Members(Which::ToImplement) => !class.parents.is_empty(),
        Item::Members(Which::ToOverride) => class.extends().is_some(),
    };
    let items: Vec<Item> = Item::ALL.into_iter().filter(is_possible).collect();
    let rows = items.iter().map(|item| item.title()).collect();
    tools::list_generated(editor, title, rows, items);
}

/// A line of the menu that a person chose.
pub(in crate::editor) fn choose(editor: &mut Editor, item: Item) {
    match item {
        Item::Code(what) => fields(editor, what),
        Item::Members(which) => members(editor, which),
    }
}

/// Asks for the fields of a constructor or of accessors.
fn fields(editor: &mut Editor, what: What) {
    let title = Item::Code(what).title();
    let Some((tab, class)) = class_in_front(editor) else {
        return;
    };
    let choices = accessors::choices(&class, what);
    let types = tab.language.starts_with("typescript");
    let is_property = Offer {
        key: choose::AS_PARAMETERS,
        title: t!("editor.source.generate.as_parameters").into_owned(),
        // The dependencies of a class of Nest or Angular come that way.
        is_on: class.is_decorated,
    };
    let has_options = what == What::Constructor && types && !choices.is_empty();
    let choosing = Choosing {
        tab: tab.id,
        version: tab.version,
        title: format!("{title}: {}", class.name),
        rows: choices
            .iter()
            .map(|it| (it.signature.clone(), None, it.is_usual))
            .collect(),
        current: 0,
        options: has_options.then_some(is_property).into_iter().collect(),
        made: Made::Fields(what, choices.into_iter().map(|it| it.name).collect()),
    };
    // Nothing to choose of: the constructor is empty.
    match choosing.rows.is_empty() {
        true => write(editor, choosing),
        false => choose::open(editor, choosing),
    }
}

/// Asks for the members of the parents.
pub(in crate::editor) fn members(editor: &mut Editor, which: Which) {
    let title = Item::Members(which).title();
    let title = title.trim_end_matches('…').to_owned();
    let Some((tab, class)) = class_in_front(editor) else {
        say_no_class(editor, &title);
        return;
    };
    let (record, id, version, at) = (tab.record(), tab.id, tab.version, tab.edit.focus);
    let window_title = format!("{title}: {}", class.name);
    let own = Arc::new(Source {
        path: tab.name.clone(),
        language: tab.language.clone(),
        text: tab.edit.text.clone(),
    });
    let Some(services) = tools::services(editor) else {
        return;
    };
    tools::ask(editor, move |_| async move {
        let found = parents::members(&services, &record, own, at, which).await;
        if found.is_empty() {
            let why = match which {
                Which::ToImplement => t!("editor.source.generate.nothing_to_implement"),
                Which::ToOverride => t!("editor.source.generate.nothing_to_override"),
            };
            return Found::Note {
                version: Some(version),
                text: tools::failed(&title, &why),
            };
        }
        let rows = found.iter().map(|member| {
            let is_usual = which == Which::ToImplement && member.is_required;
            (member.signature(), Some(member.origin.clone()), is_usual)
        });
        Found::ToChoose(Box::new(Choosing {
            tab: id,
            version,
            title: window_title,
            rows: rows.collect(),
            current: 0,
            options: vec![Offer {
                key: choose::WITH_DOC,
                title: t!("editor.source.generate.with_doc").into_owned(),
                is_on: false,
            }],
            made: Made::Members(which, found),
        }))
    });
}

/// Writes what was chosen into the text it was chosen for.
pub(in crate::editor) fn write(editor: &mut Editor, choosing: Choosing) {
    let id = choosing.tab;
    let current = editor.tab(id).filter(|tab| tab.version == choosing.version);
    let (Some(tab), Some(here), Some(link)) = (current, Here::of(editor, id), &editor.link) else {
        return;
    };
    let (text, language, at) = (&tab.edit.text, &tab.language, tab.edit.focus);
    let types = language.starts_with("typescript");
    let (style, unit) = (Style::of(text), here.unit);
    let is_chosen = |key: &str| {
        let mut options = choosing.options.iter();
        options.any(|option| option.key == key && option.is_on)
    };
    let chosen = choosing.rows.iter().map(|(_, _, is_on)| *is_on);
    let made = match &choosing.made {
        Made::Fields(what, names) => {
            let names = names.iter().zip(chosen).filter(|(_, is_on)| *is_on);
            let names: Vec<String> = names.map(|(name, _)| name.clone()).collect();
            let writing = accessors::Writing { types, unit, style };
            match what {
                What::Constructor => {
                    let as_parameters = is_chosen(choose::AS_PARAMETERS);
                    accessors::constructor(text, language, at, &names, as_parameters, &writing)
                }
                _ => accessors::accessors(text, language, at, &names, *what, &writing),
            }
        }
        Made::Members(which, found) => {
            let found = found.iter().zip(chosen).filter(|(_, is_on)| *is_on);
            let found: Vec<&Inherited> = found.map(|(member, _)| member).collect();
            let writing = Writing {
                types,
                unit,
                quote: style.quote,
                end: style.end,
                says_override: is_on(&link.settings, SAYS_OVERRIDE),
                has_doc: is_chosen(choose::WITH_DOC),
                body: match which {
                    Which::ToImplement => Body::Throws,
                    Which::ToOverride if is_on(&link.settings, CALLS_PARENT) => Body::CallsParent,
                    Which::ToOverride => Body::Empty,
                },
            };
            let to = File {
                path: &tab.name,
                language,
                text,
            };
            inherited(&to, at, &found, &writing)
        }
    };
    if let Some((edits, caret)) = made {
        let caret = rune::Caret::caret(caret);
        commands::make(editor, id, &Change::new(edits, Some(vec![caret])));
    }
}

/// The code of the chosen members with the imports of the types they name. The edit and the caret in the first of them.
fn inherited(
    to: &File<'_>,
    at: usize,
    found: &[&Inherited],
    writing: &Writing,
) -> Option<(Vec<change::Edit>, usize)> {
    let class = Class::at(to.text, to.language, at)?;
    let pieces: Vec<String> = found.iter().map(|member| member.written(writing)).collect();
    if pieces.is_empty() {
        return None;
    }
    let (edit, mut places) = class.put(&pieces, &writing.unit, Place::Caret(at), false);
    let mut edits = vec![edit];
    let mut after = edited(to.text, &edits);
    let mut sources: Vec<&Arc<Source>> = Vec::new();
    for member in found {
        if member.source.path != to.path && !sources.contains(&&member.source) {
            sources.push(&member.source);
        }
    }
    for source in sources {
        let of_it = found.iter().zip(&places);
        let of_it = of_it.filter(|(member, _)| member.source == *source);
        let pieces: Vec<Range<usize>> = of_it.map(|(_, place)| place.clone()).collect();
        let now = File {
            text: &after,
            ..*to
        };
        let imports = carried::imports_of(&source.file(), &now, &pieces);
        for place in &mut places {
            *place = change::moved(&imports, place.start, true)
                ..change::moved(&imports, place.end, true);
        }
        edits = joined(to.text, edits, &imports);
        after = edited(to.text, &edits);
    }
    // In the first body, else behind the first field.
    let body =
        |place: &Range<usize>| Some(place.start + first_word_of_the_body(&after[place.clone()])?);
    let caret = places.iter().find_map(body).unwrap_or(places[0].end);
    Some((edits, caret))
}

/// Edits of a text and the ones of the text after them, made at once.
fn joined(text: &str, first: Vec<change::Edit>, second: &[change::Edit]) -> Vec<change::Edit> {
    composed(&first, second).unwrap_or_else(|| {
        let after = edited(&edited(text, &first), second);
        vec![accessors::difference(text, &after)]
    })
}

/// Where a person goes on in a method: at the first line of its body.
fn first_word_of_the_body(code: &str) -> Option<usize> {
    let body = code.find("{\n")? + 2;
    Some(body + change::indentation(&code[body..]).len())
}
