//! What the parents of a class have, for Implement Members and Override Methods (N20, docs/decisions/0183). The provider
//! says where a parent of the class is declared; the parents of a parent are found by the imports of its file. The members
//! are read from the text, with their types as they are written there.

use std::{collections::HashSet, sync::Arc};

use webcyclone_core::api::{
    documents::{Document as Record, Documents as _},
    languages::Target,
};

use super::class::Class;
use crate::editor::{
    language::tools::Services,
    source::imports::carried::{self, File},
    templates::member::{self, Declared, Field, Method, Writing},
    text,
};

/// How many parents are read: a chain that goes round ends.
const MOST: usize = 24;

/// A file a parent is declared in.
#[derive(Debug, PartialEq, Eq)]
pub struct Source {
    pub path: String,
    pub language: String,
    pub text: String,
}

impl Source {
    pub fn file(&self) -> File<'_> {
        File {
            path: &self.path,
            language: &self.language,
            text: &self.text,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    Method(Method),
    Field(Field),
}

/// A member a class may get from a parent.
#[derive(Clone, Debug)]
pub struct Inherited {
    pub code: Code,
    /// The name of the parent.
    pub origin: String,
    pub source: Arc<Source>,
    /// Whether the class is not whole without it.
    pub is_required: bool,
    /// Whether a class of the parents has it: `override` stands before it.
    pub is_of_a_class: bool,
}

impl Inherited {
    pub fn name(&self) -> &str {
        match &self.code {
            Code::Method(method) => &method.name,
            Code::Field(field) => &field.name,
        }
    }

    /// The name with the types, as the list shows it.
    pub fn signature(&self) -> String {
        let signature = match &self.code {
            Code::Method(method) => format!("{}{}", method.name, method.signature()),
            Code::Field(field) => field.signature(),
        };
        signature.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn written(&self, writing: &Writing) -> String {
        let writing = Writing {
            says_override: writing.says_override && self.is_of_a_class,
            ..writing.clone()
        };
        match &self.code {
            Code::Method(method) => method.code(&writing),
            Code::Field(field) => field.code(&writing),
        }
    }
}

/// What is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// What the class has to have: of its interfaces and the abstract members of its parents.
    ToImplement,
    /// The methods of its parents with a body.
    ToOverride,
}

/// A parent with the file that names it.
struct Named {
    name: String,
    arguments: Vec<String>,
    from: Arc<Source>,
    /// An interface, or a class after `implements`: all of its members are to be there.
    is_implemented: bool,
}

/// The members of the parents that a class does not have, the ones of the nearest parent first.
pub(in crate::editor) async fn members(
    services: &Services,
    record: &Record,
    own: Arc<Source>,
    at: usize,
    which: Which,
) -> Vec<Inherited> {
    let Some(class) = Class::at(&own.text, &own.language, at) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    // What the class has already, and what its parents have a body or a value for.
    let mut known: HashSet<String> = class
        .members
        .iter()
        .map(|member| member.name.to_owned())
        .chain(class.parameters().into_iter().map(str::to_owned))
        .collect();
    let mut left = MOST;
    // The chain of the classes first: what they have the interfaces do not ask for.
    for is_implemented in [false, true] {
        let mut next: Vec<Named> = Vec::new();
        let parents = class.parents.iter();
        for parent in parents.filter(|parent| parent.is_implemented == is_implemented) {
            let name = own.text[parent.name.clone()].to_owned();
            let declared = located(services, record, &own, parent.name.start).await;
            let declared = match declared {
                Some(declared) => Some(declared),
                None => nearby(services, &own, &name).await,
            };
            let Some((source, declared)) = declared else {
                continue;
            };
            let declared = declared.with_arguments(&parent.arguments);
            take(
                &mut found,
                &mut known,
                &mut next,
                &name,
                source,
                declared,
                is_implemented,
                which,
            );
        }
        while let Some(parent) = (!next.is_empty()).then(|| next.remove(0)) {
            left = left.saturating_sub(1);
            if left == 0 {
                break;
            }
            if let Some((source, declared)) = nearby(services, &parent.from, &parent.name).await {
                let declared = declared.with_arguments(&parent.arguments);
                let is_implemented = parent.is_implemented;
                take(
                    &mut found,
                    &mut known,
                    &mut next,
                    &parent.name,
                    source,
                    declared,
                    is_implemented,
                    which,
                );
            }
        }
    }
    found
}

#[expect(
    clippy::too_many_arguments,
    reason = "the state of the one walk over the parents"
)]
fn take(
    found: &mut Vec<Inherited>,
    known: &mut HashSet<String>,
    next: &mut Vec<Named>,
    origin: &str,
    source: Arc<Source>,
    declared: Declared,
    is_implemented: bool,
    which: Which,
) {
    let is_a_class = !declared.is_interface && !is_implemented;
    let mut add = |code: Code, is_there: bool, is_optional: bool| {
        let name = match &code {
            Code::Method(method) => &method.name,
            Code::Field(field) => &field.name,
        };
        if !known.insert(name.clone()) {
            return;
        }
        let is_wanted = match which {
            Which::ToImplement => !is_there,
            Which::ToOverride => is_there && matches!(code, Code::Method(_)),
        };
        if is_wanted {
            found.push(Inherited {
                code,
                origin: origin.to_owned(),
                source: source.clone(),
                is_required: !is_optional,
                is_of_a_class: is_a_class,
            });
        }
    };
    for field in declared.fields {
        let is_there = is_a_class && !field.is_abstract;
        let is_optional = field.is_optional;
        add(Code::Field(field), is_there, is_optional);
    }
    for method in declared.methods {
        // Nobody asks for one, and a call of it names its class.
        if method.is_static() {
            continue;
        }
        // The declarations of a package have no bodies.
        let is_there = is_a_class && !method.is_abstract;
        let is_optional = method.is_optional;
        add(Code::Method(method), is_there, is_optional);
    }
    // A class that is a parent has the members of its own interfaces already.
    let parents = declared.parents.into_iter().enumerate();
    let parents = parents.filter(|(nth, _)| declared.is_interface || *nth < declared.extended);
    next.extend(parents.map(|(_, (name, arguments))| Named {
        name,
        arguments,
        from: source.clone(),
        is_implemented: is_implemented || declared.is_interface,
    }));
}

/// The declaration of the name at a place of the document, as the provider says.
async fn located(
    services: &Services,
    record: &Record,
    own: &Source,
    at: usize,
) -> Option<(Arc<Source>, Declared)> {
    let position = text::position(&own.text, at);
    let request = services
        .calls
        .locate(record, position, Target::Declaration)
        .ok()?;
    let places = request.await.ok().flatten()?.value;
    // The declaration of an interface may be in several places: the first one that is read.
    for place in places {
        let Some(source) = file(services, &place.path).await else {
            continue;
        };
        let at = text::offset(&source.text, place.range.start);
        if let Some(declared) = member::declared(&source.text, at) {
            return Some((source, declared));
        }
    }
    None
}

/// The declaration of a name in the file that uses it, or in the one it is imported from.
async fn nearby(
    services: &Services,
    from: &Arc<Source>,
    name: &str,
) -> Option<(Arc<Source>, Declared)> {
    let of = |source: &Arc<Source>, name: &str| {
        let at = member::declaration_of(&source.text, name)?;
        Some((source.clone(), member::declared(&source.text, at)?))
    };
    if let Some(found) = of(from, name) {
        return Some(found);
    }
    let (paths, name) = carried::origin_of(&from.file(), name)?;
    for path in paths {
        if let Some(source) = file(services, &path).await {
            return of(&source, &name);
        }
    }
    None
}

pub(super) async fn file(services: &Services, path: &str) -> Option<Arc<Source>> {
    Some(Arc::new(Source {
        path: path.to_owned(),
        language: language_of(path).to_owned(),
        text: services.shared.documents.read(path.to_owned()).await.ok()?,
    }))
}

/// The language of a file of TypeScript or JavaScript by its name.
fn language_of(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("tsx") => "typescriptreact",
        Some("jsx") => "javascriptreact",
        Some("js" | "mjs" | "cjs") => "javascript",
        _ => "typescript",
    }
}
