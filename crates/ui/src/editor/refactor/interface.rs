//! Extract Interface of a class (N47, NV-146, docs/decisions/0187): which members it may have, what they are in it, and
//! the class that implements it.

use super::{
    code::{Code, Draft, Refused},
    server_types::{Name, Types},
    typed::{type_of, type_of_what},
};
use crate::editor::syntax::{Id, Kind, Role, Syntax};

/// The class at a place.
pub fn class_at(code: &Code, at: usize) -> Option<Id> {
    let syntax = &code.syntax;
    let mut around = syntax.from(syntax.at(&(at..at)));
    around.find(|id| syntax.kind(*id) == Kind::Class)
}

/// A name of a member: `a` in the class, or in `constructor(readonly a: string)`.
fn key(code: &Code, member: Id) -> Option<Id> {
    let syntax = &code.syntax;
    let key = match syntax.kind(member) {
        Kind::Parameter => syntax.child(member, Role::Name),
        _ => syntax.child(member, Role::Key),
    };
    key.filter(|key| {
        let is_a_name = matches!(
            syntax.kind(*key),
            Kind::Word | Kind::Binding | Kind::String | Kind::Number
        );
        is_a_name && !code.of(*key).starts_with('#')
    })
}

fn has(code: &Code, member: Id, word: &str) -> bool {
    code.syntax.has_word(&code.text, member, word)
}

/// The members that an interface of the class can have: the ones that everybody sees.
pub fn members(code: &Code, class: Id) -> Vec<Id> {
    let syntax = &code.syntax;
    let body = syntax.child(class, Role::Body);
    let all = || {
        body.into_iter()
            .flat_map(|body| syntax.all(body, Role::Item))
    };
    let name = |member: Id| key(code, member).map(|key| code.of(key));
    let mut found: Vec<Id> = Vec::new();
    for member in all() {
        let is_one = matches!(syntax.kind(member), Kind::Field | Kind::Method);
        let is_seen = !["private", "protected", "static"]
            .iter()
            .any(|word| has(code, member, word));
        let Some(name_of_it) = name(member).filter(|_| is_one) else {
            continue;
        };
        if name_of_it == "constructor" {
            let parameters = syntax.child(member, Role::Parameters);
            let parameters = parameters
                .into_iter()
                .flat_map(|of| syntax.all(of, Role::Item));
            found.extend(parameters.filter(|it| {
                let is_a_field = has(code, *it, "public") || has(code, *it, "readonly");
                let is_hidden = has(code, *it, "private") || has(code, *it, "protected");
                is_a_field && !is_hidden && key(code, *it).is_some()
            }));
            continue;
        }
        if !is_seen {
            continue;
        }
        let same: Vec<Id> = all().filter(|it| name(*it) == Some(name_of_it)).collect();
        // The signatures of an overloaded method say how it is called, its body does not; `get a` and `set a` are one.
        let is_said_already = match syntax.child(member, Role::Body) {
            Some(_) => {
                let is_of_two = has(code, member, "get") || has(code, member, "set");
                match is_of_two {
                    true => same.first() != Some(&member),
                    false => same
                        .iter()
                        .any(|it| syntax.child(*it, Role::Body).is_none()),
                }
            }
            None => false,
        };
        if !is_said_already {
            found.push(member);
        }
    }
    found
}

/// How a member is shown in the dialog.
pub fn shown(code: &Code, member: Id) -> String {
    let name = key(code, member)
        .map(|key| code.of(key))
        .unwrap_or_default();
    let is_called = code.syntax.kind(member) == Kind::Method
        && !has(code, member, "get")
        && !has(code, member, "set");
    match is_called {
        true => format!("{name}()"),
        false => name.to_owned(),
    }
}

/// Whether a method gives nothing, as its body says.
fn gives_nothing(code: &Code, member: Id) -> bool {
    let syntax = &code.syntax;
    let Some(body) = syntax.child(member, Role::Body) else {
        return false;
    };
    let mut inside = syntax.inside(body);
    !has(code, member, "async")
        && !has(code, member, "*")
        && !inside.any(|id| {
            syntax.kind(id) == Kind::Return
                && syntax.function_of(id) == Some(member)
                && syntax.child(id, Role::Value).is_some()
        })
}

/// The type of a member that is no method, as far as the text says it.
fn type_of_a_field(code: &Code, member: Id) -> Option<String> {
    let syntax = &code.syntax;
    if syntax.kind(member) == Kind::Method {
        if let Some(returns) = syntax.child(member, Role::Returns) {
            return Some(code.of(returns).to_owned());
        }
        let parameters = syntax.child(member, Role::Parameters)?;
        let first = syntax.child(parameters, Role::Item)?;
        return syntax
            .child(first, Role::Type)
            .map(|of| code.of(of).to_owned());
    }
    match syntax.child(member, Role::Type) {
        Some(of) => Some(code.of(of).to_owned()),
        None => type_of(code, syntax.child(member, Role::Value)?),
    }
}

/// The parameters as the interface has them: without the values that the class gives them. `None`: the type of one of
/// them is not said.
fn parameters(code: &Code, member: Id) -> Option<String> {
    let (syntax, names) = (&code.syntax, &code.names);
    let list = syntax.child(member, Role::Parameters)?;
    let all: Vec<Id> = syntax.all(list, Role::Item).collect();
    let mut said = Vec::new();
    for (at, parameter) in all.iter().enumerate() {
        let Some(name) = syntax.child(*parameter, Role::Name) else {
            // `this: A`.
            said.push(code.of(*parameter).to_owned());
            continue;
        };
        let value = syntax.child(*parameter, Role::Value);
        let of = match syntax.child(*parameter, Role::Type) {
            Some(of) => code.of(of).to_owned(),
            None => {
                let mut declared = names.declarations().map(|(_, it)| it);
                type_of_what(code, declared.find(|it| it.name == name)?)?
            }
        };
        let name = match syntax.kind(name) {
            Kind::Binding => code.of(name).to_owned(),
            _ if all.len() == 1 => "options".to_owned(),
            _ => format!("options{}", at + 1),
        };
        let may_be_left_out = |id: &Id| {
            has(code, *id, "?") || has(code, *id, "...") || syntax.child(*id, Role::Value).is_some()
        };
        let is_optional = has(code, *parameter, "?") || value.is_some();
        said.push(match is_optional {
            _ if has(code, *parameter, "...") => format!("...{name}: {of}"),
            true if all[at..].iter().all(may_be_left_out) => format!("{name}?: {of}"),
            true => format!("{name}: {of} | undefined"),
            false => format!("{name}: {of}"),
        });
    }
    Some(format!("({})", said.join(", ")))
}

fn returns(code: &Code, member: Id) -> Option<String> {
    match code.syntax.child(member, Role::Returns) {
        Some(returns) => Some(code.of(returns).to_owned()),
        None => gives_nothing(code, member).then(|| "void".to_owned()),
    }
}

/// The names of the members whose types only the server knows, by their places in `members`.
pub fn untyped(code: &Code, members: &[Id]) -> Vec<Name> {
    let is_said = |member: Id| match is_a_method(code, member) {
        true => parameters(code, member).is_some() && returns(code, member).is_some(),
        false => type_of_a_field(code, member).is_some(),
    };
    let mut names = Vec::new();
    for (of, member) in members.iter().enumerate() {
        if let Some(key) = key(code, *member).filter(|_| !is_said(*member)) {
            let range = code.syntax.range(key);
            names.push(Name { of, range });
        }
    }
    names
}

fn is_a_method(code: &Code, member: Id) -> bool {
    let is_one = code.syntax.kind(member) == Kind::Method;
    is_one && !has(code, member, "get") && !has(code, member, "set")
}

/// A member as the interface has it. `said` is its type by the server.
fn signature(code: &Code, member: Id, said: Option<&String>) -> String {
    let syntax = &code.syntax;
    let Some(key) = key(code, member) else {
        return String::new();
    };
    let name = code.of(key);
    let optional = if has(code, member, "?") { "?" } else { "" };
    if !is_a_method(code, member) {
        let is_got = has(code, member, "get") && {
            let class = syntax.parent(member);
            let mut others = class.into_iter().flat_map(|of| syntax.all(of, Role::Item));
            !others.any(|it| {
                let key = syntax.child(it, Role::Key);
                has(code, it, "set") && key.is_some_and(|key| code.of(key) == name)
            })
        };
        let is_read = has(code, member, "readonly") || is_got;
        let readonly = if is_read { "readonly " } else { "" };
        let of = type_of_a_field(code, member).or_else(|| said.cloned());
        let of = of.unwrap_or_else(|| "unknown".to_owned());
        return format!("{readonly}{name}{optional}: {of}");
    }
    let given = parameters(code, member);
    let gives = returns(code, member);
    if let Some(said) = said.and_then(|said| as_a_method(said)) {
        return format!("{name}{optional}{said}");
    }
    let list = syntax.child(member, Role::Parameters);
    // `?<T>` stands between the name and the parameters.
    let between = list.map(|list| syntax.range(key).end..syntax.range(list).start);
    let between = between.map(|gap| code.text[gap].trim()).unwrap_or_default();
    let given = given.or_else(|| list.map(|list| code.of(list).to_owned()));
    let given = given.unwrap_or_else(|| "()".to_owned());
    let gives = gives.unwrap_or_else(|| "unknown".to_owned());
    format!("{name}{between}{given}: {gives}")
}

/// `<T>(a: A): B` of the type `<T>(a: A) => B`.
fn as_a_method(said: &str) -> Option<String> {
    let before = "type A = ";
    let text = format!("{before}{said};");
    let syntax = Syntax::of("typescript", &text)?;
    let mut inside = syntax.inside(syntax.root());
    let of = inside.find(|id| syntax.kind(*id) == Kind::FunctionType)?;
    let (whole, parameters) = (syntax.range(of), syntax.child(of, Role::Parameters)?);
    let is_all = whole == (before.len()..text.len() - 1);
    let gives = syntax.range(syntax.child(of, Role::Returns)?);
    let given = whole.start..syntax.range(parameters).end;
    is_all.then(|| format!("{}: {}", &text[given], &text[gives]))
}

/// The name that the interface gets at first.
pub fn name_for(code: &Code, class: Id) -> String {
    let wanted = match code.name_of_what(class) {
        Some(name) => format!("I{name}"),
        None => "NewInterface".to_owned(),
    };
    code.free_name(&wanted, code.syntax.root())
}

/// The interface of a class before its name is known.
pub struct Extracted {
    /// Puts it before the class and makes the class implement it, in the order of the text.
    pub draft: Draft,
    /// It has the type parameters of the class.
    pub is_generic: bool,
    pub is_exported: bool,
}

pub fn extracted(
    code: &Code,
    class: Id,
    members: &[Id],
    name: &str,
    unit: &str,
    types: &Types,
) -> Result<Extracted, Refused> {
    let syntax = &code.syntax;
    let body = syntax.child(class, Role::Body).ok_or(Refused::NoMembers)?;
    let statement = syntax.from(class).find(|id| {
        let around = syntax.parent(*id).map(|around| syntax.kind(around));
        matches!(around, Some(Kind::Program | Kind::Block | Kind::Case))
    });
    let statement = statement.ok_or(Refused::NoMembers)?;
    let start = code.start_with_comments(statement);
    let indent = code.indentation_at(start);
    let end = if code.has_semicolons() { ";" } else { "" };
    let lines = members.iter().enumerate().map(|(at, member)| {
        let said = signature(code, *member, types.get(&at));
        format!("{indent}{unit}{said}{end}\n")
    });
    let lines: String = lines.collect();
    let said_there = |word: &str| {
        let is_of_a_word = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
        lines
            .split(|letter| !is_of_a_word(letter))
            .any(|own| own == word)
    };
    let own: Vec<Id> = syntax.all(class, Role::TypeParameter).collect();
    let own_name = |id: &Id| syntax.child(*id, Role::Name).map(|name| code.of(name));
    let is_generic = own.iter().filter_map(own_name).any(said_there);
    let (declared, given) = match is_generic {
        true => {
            let declared: Vec<&str> = own.iter().map(|id| code.of(*id)).collect();
            let given: Vec<&str> = own.iter().filter_map(own_name).collect();
            (
                format!("<{}>", declared.join(", ")),
                format!("<{}>", given.join(", ")),
            )
        }
        false => Default::default(),
    };
    let is_exported = has(code, class, "export") || syntax.kind(statement) != Kind::Class;
    let export = if is_exported { "export " } else { "" };
    let mut draft = Draft::default();
    let behind = match code.begins_its_line(start) {
        true => format!("\n\n{indent}"),
        false => " ".to_owned(),
    };
    draft.put(
        start..start,
        format!("{export}interface {name}{declared} {{\n{lines}{indent}}}{behind}"),
    );
    let brace = syntax.range(body).start;
    let head = code.text[..brace].trim_end().len();
    let words = match syntax.child(class, Role::Implements) {
        Some(_) => ", ",
        None => " implements ",
    };
    draft.put(head..head, format!("{words}{name}{given}"));
    Ok(Extracted {
        draft,
        is_generic,
        is_exported,
    })
}
