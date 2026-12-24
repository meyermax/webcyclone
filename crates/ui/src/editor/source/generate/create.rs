//! Create from usage (N15, docs/decisions/0183): Alt+Enter on a name that nothing declares offers to declare it, behind the
//! fixes of the providers. A member of another class goes into the file of that class, which is shown then.

use std::{ops::Range as Offsets, sync::Arc};

use rune::Caret;
use rust_i18n::t;
use webcyclone_core::api::{
    documents::{Document as Record, DocumentEdits, Documents as _},
    languages::{Location, Target},
    text::{Range, TextEdit},
};

use super::{
    class::{Class, Style},
    joined,
    parents::{self, Source},
    usage::{Answered, Parameter, Typed, Usage, What, Writing, member, type_in},
};
use crate::editor::{
    Editor,
    completion::own::unit_of,
    language::tools::{self, Found, Services},
    source::imports::carried,
    templates::scan,
    text,
    typing::{
        change::{self, Change, Edit, edited},
        commands,
    },
};

/// What the server of TypeScript says of a name or a member it does not know, by the number of the message.
const UNKNOWN: [&str; 5] = ["2304", "2552", "18004", "2339", "2551"];

/// A name at the caret that nothing declares.
pub(in crate::editor) struct Unknown {
    own: Arc<Source>,
    record: Record,
    name: Offsets<usize>,
}

/// The class or the interface a member goes into.
#[derive(Clone)]
struct Owner {
    source: Arc<Source>,
    name: String,
    /// In its braces.
    at: usize,
    is_static: bool,
    /// Whether the class uses the member itself.
    is_own: bool,
}

/// One thing that may be made of the name.
pub(in crate::editor) struct Create {
    pub title: String,
    unknown: Arc<Unknown>,
    what: What,
    owner: Option<Owner>,
}

/// What was made for the text in front.
pub(in crate::editor) struct Written {
    pub version: u32,
    edits: Vec<Edit>,
    selected: Offsets<usize>,
}

/// The name at the caret, if a problem of the text in front says that nothing declares it.
pub(in crate::editor) fn unknown(editor: &Editor) -> Option<Unknown> {
    let problems = &editor.language.problems;
    let tab = editor.front()?;
    if tab.version != problems.version() {
        return None;
    }
    let caret = tab.edit.focus;
    let mut found = problems.found().iter();
    let (_, name) = found.find(|(found, range)| {
        let code = found.code.as_deref();
        code.is_some_and(|code| UNKNOWN.contains(&code))
            && range.start <= caret
            && caret <= range.end
    })?;
    Some(Unknown {
        own: Arc::new(Source {
            path: tab.name.clone(),
            language: tab.language.clone(),
            text: tab.edit.text.clone(),
        }),
        record: tab.record(),
        name: name.clone(),
    })
}

impl Unknown {
    fn usage(&self) -> Option<Usage<'_>> {
        Usage::at(&self.own.text, &self.own.language, self.name.clone())
    }

    /// What may be made of it. A member needs its class: the provider says where that is.
    pub async fn offers(self, services: &Services) -> Vec<Create> {
        let Some(usage) = self.usage() else {
            return Vec::new();
        };
        let (whats, name) = (usage.offers(), usage.name.to_owned());
        let owner = match usage.receiver.clone() {
            None => None,
            Some(_) if usage.is_of_this() => self.class_around(),
            Some(receiver) => self.class_of(services, receiver).await,
        };
        let is_a_member = usage.receiver.is_some();
        drop(usage);
        if is_a_member && owner.is_none() {
            return Vec::new();
        }
        let types = self.own.language.starts_with("typescript");
        let unknown = Arc::new(self);
        let whats = whats
            .into_iter()
            .filter(|what| types || *what != What::Interface);
        let creates = whats.map(|what| Create {
            title: title(what, &name, owner.as_ref()),
            unknown: unknown.clone(),
            what,
            owner: owner.clone(),
        });
        creates.collect()
    }

    /// The class the name is in, for `this.name`.
    fn class_around(&self) -> Option<Owner> {
        let class = Class::at(&self.own.text, &self.own.language, self.name.start)?;
        let mut members = class.members.iter();
        let around = members.find(|member| member.range.contains(&self.name.start));
        Some(Owner {
            source: self.own.clone(),
            name: class.name.to_owned(),
            at: class.open + 1,
            is_static: around.is_some_and(|member| member.is("static")),
            is_own: true,
        })
    }

    /// The class of the expression before the dot: the one it names, or the one of its type.
    async fn class_of(&self, services: &Services, receiver: Offsets<usize>) -> Option<Owner> {
        let text = &self.own.text;
        let start = scan::name_start(text, receiver.end);
        if start == receiver.end {
            return None; // a call: the provider does not say where the class of its result is
        }
        let is_upper = text[start..].starts_with(char::is_uppercase);
        let position = text::position(text, start);
        let targets = [
            is_upper.then_some(Target::Declaration),
            Some(Target::TypeDefinition),
        ];
        for target in targets.into_iter().flatten() {
            let request = services.calls.locate(&self.record, position, target);
            let Ok(request) = request else {
                continue;
            };
            let places = request.await.ok().flatten();
            for place in places.map(|places| places.value).unwrap_or_default() {
                // The files of the packages are not of the person.
                if place.path.starts_with('/') || place.path.contains("node_modules/") {
                    continue;
                }
                let source = match place.path == self.own.path {
                    true => Some(self.own.clone()),
                    false => parents::file(services, &place.path).await,
                };
                let Some(source) = source else {
                    continue;
                };
                let at = text::offset(&source.text, place.range.start);
                let Some(class) = Class::named(&source.text, &source.language, at) else {
                    continue;
                };
                let is_static = target == Target::Declaration;
                if is_static && class.is_interface {
                    continue;
                }
                let (name, at) = (class.name.to_owned(), class.open + 1);
                drop(class);
                return Some(Owner {
                    source,
                    name,
                    at,
                    is_static,
                    is_own: false,
                });
            }
        }
        None
    }

    /// The type of an expression, as the text or the provider says it.
    async fn type_of(&self, services: &Services, typed: Typed) -> Option<String> {
        let (at, is_called) = match typed {
            Typed::Known(type_) => return Some(type_),
            Typed::Unknown => return None,
            Typed::Asked { at, is_called } => (at, is_called),
        };
        let text = &self.own.text;
        let position = text::position(text, at);
        let request = services.calls.hover(&self.record, position).ok()?;
        let hover = request.await.ok().flatten()?.value;
        let name = &text[at..scan::name_end(text, at)];
        type_in(&hover.contents, name, is_called)
    }

    /// The parameters and the result with their types.
    async fn answered(&self, services: &Services, types: bool) -> Option<Answered> {
        let usage = self.usage()?;
        let (parameters, expected) = (usage.parameters(), usage.expected());
        drop(usage);
        let mut answered = Answered {
            is_awaited: expected.is_awaited,
            ..Answered::default()
        };
        for Parameter { name, typed } in parameters {
            let type_ = match types {
                true => self.type_of(services, typed).await,
                false => None,
            };
            answered.parameters.push((name, type_));
        }
        if types {
            answered.result = self.type_of(services, expected.typed).await;
        }
        Some(answered)
    }
}

fn title(what: What, name: &str, owner: Option<&Owner>) -> String {
    let of = owner.map_or("", |owner| &owner.name);
    let title = match what {
        What::Function => t!("editor.source.create.function", name = name),
        What::Variable => t!("editor.source.create.variable", name = name),
        What::Parameter => t!("editor.source.create.parameter", name = name),
        What::Class => t!("editor.source.create.class", name = name),
        What::Interface => t!("editor.source.create.interface", name = name),
        What::Method => t!("editor.source.create.method", name = name, of = of),
        What::Field => t!("editor.source.create.field", name = name, of = of),
    };
    title.into_owned()
}

/// Makes what a person chose.
pub(in crate::editor) fn create(editor: &mut Editor, create: Create) {
    let (Some(services), Some(tab)) = (tools::services(editor), editor.front()) else {
        return;
    };
    let unit = unit_of(tab);
    tools::ask(editor, move |_| async move {
        let title = create.title.clone();
        match made(&services, create, unit).await {
            Some(found) => found,
            None => Found::Note {
                version: None,
                text: tools::failed(&title, &t!("editor.tools.action_stale")),
            },
        }
    });
}

async fn made(services: &Services, create: Create, unit: String) -> Option<Found> {
    let Create {
        title,
        unknown,
        what,
        owner,
    } = create;
    let version = unknown.record.version;
    let source = owner.as_ref().map_or(&unknown.own, |owner| &owner.source);
    let types = source.language.starts_with("typescript");
    let answered = unknown.answered(services, types).await?;
    let writing = Writing {
        types,
        unit,
        style: Style::of(&source.text),
    };
    let Some(owner) = &owner else {
        let (edit, selected) = unknown.usage()?.made(what, &answered, &writing)?;
        return Some(Found::Written(Written {
            version,
            edits: vec![edit],
            selected,
        }));
    };
    let class = Class::at(&source.text, &source.language, owner.at)?;
    let writing = Writing {
        unit: class.unit().unwrap_or(writing.unit),
        ..writing
    };
    let name = &unknown.own.text[unknown.name.clone()];
    let near = owner.is_own.then_some(unknown.name.start);
    let (edit, selected) = member(
        &class,
        name,
        what,
        &answered,
        &writing,
        near,
        owner.is_static,
    );
    if source.path == unknown.own.path {
        return Some(Found::Written(Written {
            version,
            edits: vec![edit],
            selected,
        }));
    }
    let piece = edit.0.start..edit.0.start + edit.1.len();
    let after = edited(&source.text, std::slice::from_ref(&edit));
    // The types it names are known where it is used.
    let to = carried::File {
        text: &after,
        ..source.file()
    };
    let imports = carried::imports_of(&unknown.own.file(), &to, &[piece]);
    let moved = |at| change::moved(&imports, at, true);
    let selected = moved(selected.start)..moved(selected.end);
    let edits = joined(&source.text, vec![edit], &imports);
    let after = edited(&source.text, &edits);
    let place = |text: &str, range: &Offsets<usize>| {
        Range::new(
            text::position(text, range.start),
            text::position(text, range.end),
        )
    };
    let file = into_the_file(services, source, &edits, place)?;
    if let Err(error) = services.shared.documents.apply(vec![file]).await {
        return Some(Found::Note {
            version: None,
            text: tools::failed(&title, &error.message),
        });
    }
    Some(Found::Places {
        version,
        title: String::new(),
        places: vec![Location {
            path: source.path.clone(),
            range: place(&after, &selected),
        }],
        rows: Vec::new(),
    })
}

/// The edits of a file; `None` when its open document has another text by now.
fn into_the_file(
    services: &Services,
    source: &Source,
    edits: &[Edit],
    place: impl Fn(&str, &Offsets<usize>) -> Range,
) -> Option<DocumentEdits> {
    let open = services.shared.documents.text(source.path.clone());
    if open.as_ref().is_some_and(|open| open.text != source.text) {
        return None;
    }
    let edits = edits.iter().map(|(range, new)| TextEdit {
        range: place(&source.text, range),
        new_text: new.clone(),
    });
    Some(DocumentEdits {
        path: source.path.clone(),
        version: open.map(|open| open.version),
        edits: edits.collect(),
    })
}

/// Puts what was made into the text in front, in one step of undo.
pub(in crate::editor) fn write(editor: &mut Editor, written: Written) {
    let Some(id) = editor.front().map(|tab| tab.id) else {
        return;
    };
    let caret = change::selected(written.selected, &Caret::caret(0));
    let change = Change::new(written.edits, Some(vec![caret]));
    commands::make(editor, id, &change);
}
