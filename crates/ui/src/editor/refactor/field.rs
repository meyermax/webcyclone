//! Introduce Field (N47, NV-144, docs/decisions/0187): a field of the class around, which gets its value where it is
//! declared, in the constructor, or where the expression is.

use super::{
    code::{Code, DECLARED, Draft, NAME, Refused},
    expressions::{occurrences, put_the_name, text_at, without_parentheses},
    in_place::{OF_A_FIELD, OF_A_METHOD, Words},
    typed::type_of,
    variable::put_before,
};
use crate::editor::syntax::{Id, Kind, Role};

/// Where the field gets its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Init {
    Declaration,
    /// Before the statement with the expression.
    Here,
    Constructor,
}

impl Init {
    pub const ALL: [Self; 3] = [Self::Declaration, Self::Here, Self::Constructor];
}

/// The class around a value, its braces, and the member the value is in.
struct Around {
    members: Id,
    member: Id,
    is_static: bool,
}

fn is_static(code: &Code, member: Id) -> bool {
    code.syntax.kind(member) == Kind::StaticBlock
        || code.syntax.has_word(&code.text, member, "static")
}

/// `None`: `this` is not the object of the class at the place, or there is no class.
fn around(code: &Code, value: Id) -> Option<Around> {
    let syntax = &code.syntax;
    let class = syntax.class_of(value)?;
    let members = syntax.child(class, Role::Body)?;
    let member = syntax
        .from(value)
        .find(|id| syntax.parent(*id) == Some(members))?;
    // Not in the name of the member or in a decorator, which are made with the class.
    let part = syntax
        .from(value)
        .find(|id| syntax.parent(*id) == Some(member))?;
    let is_in_it = matches!(
        syntax.role(part),
        Role::Body | Role::Value | Role::Parameters
    );
    (is_in_it && code.owner(value, true) == member).then(|| Around {
        members,
        member,
        is_static: is_static(code, member),
    })
}

/// Every place of the class where the field can stand for the value, in the order of the text.
pub fn places(code: &Code, value: Id) -> Vec<Id> {
    let Some(own) = around(code, value) else {
        return Vec::new();
    };
    let mut found = occurrences(code, value, own.members);
    found.retain(|place| {
        around(code, *place)
            .is_some_and(|it| it.members == own.members && it.is_static == own.is_static)
    });
    found
}

/// The words that may declare the field.
pub fn words(code: &Code, value: Id, init: Init) -> Words {
    let is_static = around(code, value).is_some_and(|around| around.is_static);
    match init {
        _ if !code.is_typed || is_static => &[],
        Init::Here => OF_A_METHOD,
        Init::Declaration | Init::Constructor => OF_A_FIELD,
    }
}

/// The constructor of a class that has a body.
fn constructor(code: &Code, members: Id) -> Option<Id> {
    let syntax = &code.syntax;
    syntax.all(members, Role::Item).find(|member| {
        let key = syntax.child(*member, Role::Key);
        syntax.kind(*member) == Kind::Method
            && key.is_some_and(|key| code.of(key) == "constructor")
            && syntax.child(*member, Role::Body).is_some()
    })
}

/// The edits that make a field of `value` for all of `places`. `word` declares it.
pub fn introduced(
    code: &Code,
    value: Id,
    places: &[Id],
    init: Init,
    word: &str,
    unit: &str,
) -> Result<Draft, Refused> {
    let syntax = &code.syntax;
    let Around {
        members,
        member,
        is_static,
    } = around(code, value).ok_or(Refused::NotInAClass)?;
    let end = if code.has_semicolons() { ";" } else { "" };
    let bare = without_parentheses(code, value);
    let mut draft = Draft::default();
    let word = match (is_static, code.is_typed) {
        (true, true) => "private static readonly",
        (true, false) => "static",
        (false, _) => word,
    };
    let word = match word {
        "" => String::new(),
        word => format!("{word} "),
    };
    if init != Init::Here {
        code.can_stand_out_of(value, member, true)?;
    }
    let declared = |indent: &str| match init {
        Init::Declaration => {
            format!("{word}{DECLARED} = {}{end}", text_at(code, bare, indent))
        }
        Init::Constructor => format!("{word}{DECLARED}{end}"),
        Init::Here => {
            let of = type_of(code, bare).filter(|_| code.is_typed);
            let of = of.map(|of| format!(": {of}")).unwrap_or_default();
            format!("{word}{DECLARED}{of}{end}")
        }
    };
    put_the_field(code, &mut draft, members, places, declared);
    match init {
        Init::Declaration => {}
        Init::Here if is_static || syntax.kind(member) != Kind::Method => {
            return Err(Refused::NotInAFunction);
        }
        Init::Here => {
            let said = |value: &str| format!("this.{NAME} = {value}{end}");
            return put_before(code, &mut draft, value, places, "this.", unit, said)
                .map(|()| draft);
        }
        Init::Constructor => {
            let constructor = constructor(code, members).ok_or(Refused::NothingHere)?;
            // The fields get their values before the constructor runs, its own code before the end of it.
            let is_late = |place: &Id| {
                let mut around = syntax.from(*place);
                let member = around.find(|id| syntax.parent(*id) == Some(members));
                member == Some(constructor)
                    || member.is_some_and(|member| syntax.kind(member) == Kind::Field)
            };
            if is_static || places.iter().any(is_late) {
                return Err(Refused::NothingHere);
            }
            let body = syntax.child(constructor, Role::Body);
            put_at_the_end(
                code,
                &mut draft,
                body.ok_or(Refused::NothingHere)?,
                unit,
                |indent| format!("this.{NAME} = {}{end}", text_at(code, bare, indent)),
            );
        }
    }
    for place in places {
        put_the_name(&mut draft, code, *place, "this.", *place == value);
    }
    Ok(draft)
}

/// The declaration goes behind the last field, before the first member that is none or that has one of the places.
fn put_the_field(
    code: &Code,
    draft: &mut Draft,
    members: Id,
    places: &[Id],
    declared: impl Fn(&str) -> String,
) {
    let syntax = &code.syntax;
    let mut before: Option<Id> = None;
    for member in syntax.all(members, Role::Item) {
        let has_a_place = places.iter().any(|place| syntax.is_in(*place, member));
        if has_a_place || syntax.kind(member) != Kind::Field {
            let start = code.start_with_comments(member);
            let indent = code.indentation_at(start);
            if let Some(field) = before {
                let end = code.behind(field);
                draft.put(end..end, format!("\n{indent}{}", declared(indent)));
                return;
            }
            let behind = match (code.begins_its_line(start), syntax.kind(member)) {
                (true, Kind::Field) => format!("\n{indent}"),
                (true, _) => format!("\n\n{indent}"),
                (false, _) => " ".to_owned(),
            };
            draft.put(start..start, declared(indent) + &behind);
            return;
        }
        before = Some(member);
    }
}

/// Puts a statement at the end of a block.
pub fn put_at_the_end(
    code: &Code,
    draft: &mut Draft,
    block: Id,
    unit: &str,
    said: impl Fn(&str) -> String,
) {
    let syntax = &code.syntax;
    let range = syntax.range(block);
    match syntax.all(block, Role::Item).last() {
        Some(last) => {
            let (start, end) = (syntax.range(last).start, code.behind(last));
            // The lines of the block have their indentation; `{ a(); }` is one line.
            let indent = code.indentation_at(start);
            let said = match code.begins_its_line(start) {
                true => format!("\n{indent}{}", said(indent)),
                false => format!(" {}", said(indent)),
            };
            draft.put(end..end, said);
        }
        None => {
            let outer = code.indentation_at(range.start).to_owned();
            let inner = format!("{outer}{unit}");
            // A comment in it stays above.
            let close = range.end - 1;
            let within = code.text[range.start + 1..close].trim_end().len() + range.start + 1;
            draft.put(within..close, format!("\n{inner}{}\n{outer}", said(&inner)));
        }
    }
}
