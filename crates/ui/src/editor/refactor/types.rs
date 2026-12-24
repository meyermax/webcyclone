//! Extract Type Alias and Extract Interface of a type (N47, NV-146, docs/decisions/0187): a type gets a name before the
//! statement of the module that says it first, with the type parameters that it needs.

use std::ops::Range;

use super::{
    code::{Code, DECLARED, Draft, HERE, NAME, Refused, as_a_variable, of_a_call},
    expressions::text_at,
    typed::type_parameters,
    variable::before_a_statement,
};
use crate::editor::syntax::{Id, Kind, Role, names::Declares};

/// `(A | B)`: only the parentheses around another type.
fn is_in_parentheses(code: &Code, id: Id) -> bool {
    let syntax = &code.syntax;
    let is_one = syntax.kind(id) == Kind::Type && syntax.children(id).len() == 1;
    is_one && code.of(id).starts_with('(') && code.of(id).ends_with(')')
}

/// Whether a name can stand for a type at its place.
fn can_be_a_name(code: &Code, id: Id) -> bool {
    let syntax = &code.syntax;
    let is_a_type = matches!(
        syntax.kind(id),
        Kind::TypeName | Kind::ObjectType | Kind::FunctionType | Kind::Type
    );
    let Some(around) = syntax.parent(id).filter(|_| is_a_type) else {
        return false;
    };
    let role = syntax.role(id);
    // `[a: string, ...B[]]`: the element with its name is no type.
    let is_an_element = syntax.kind(around) == Kind::Type
        && role == Role::Item
        && code.of(around).starts_with('[')
        && syntax.range(id).start > syntax.range(around).start;
    // `a is string`, `asserts a`.
    let is_a_check = role == Role::Returns
        && syntax.kind(id) == Kind::Type
        && !code.of(id).starts_with("typeof")
        && (syntax.child(id, Role::Name).is_some() || syntax.child(id, Role::Modifier).is_some());
    let is_of_a_class = matches!(role, Role::Extends | Role::Implements)
        && matches!(syntax.kind(around), Kind::Class | Kind::Interface);
    let has_a_name = syntax.kind(around) == Kind::TypeAlias && role != Role::TypeParameter;
    // `infer A` belongs to the condition around it.
    let declarations = || code.names.declarations().map(|(_, it)| it);
    let has_a_part =
        declarations().any(|it| syntax.is_in(it.name, id) && !syntax.is_in(it.scope, id));
    !is_an_element
        && !is_a_check
        && !is_of_a_class
        && !has_a_name
        && !has_a_part
        && !is_in_parentheses(code, id)
        && !matches!(code.of(id), "const" | "unique symbol")
        && syntax.is_whole(id)
}

/// The types a refactoring may be about, the innermost first: the selected one, or the ones around the caret. Only the
/// types of objects can be interfaces.
pub fn candidates(
    code: &Code,
    selection: Range<usize>,
    of_an_object: bool,
) -> Result<Vec<Id>, Refused> {
    let syntax = &code.syntax;
    let fits = |id: &Id| {
        can_be_a_name(code, *id) && (!of_an_object || syntax.kind(*id) == Kind::ObjectType)
    };
    let mut found = if selection.is_empty() {
        syntax.touching(selection.start)
    } else {
        let selected = &code.text[selection.clone()];
        let start = selection.start + selected.len() - selected.trim_start().len();
        let end = start + selected.trim().trim_end_matches(';').trim_end().len();
        let innermost = syntax.at(&(start..end));
        let same = syntax.from(innermost);
        same.filter(|id| syntax.range(*id) == (start..end))
            .take(1)
            .collect()
    };
    found.retain(fits);
    match found.is_empty() {
        true if of_an_object => Err(Refused::NoMembers),
        true => Err(Refused::NotAType),
        false => Ok(found),
    }
}

/// Every place that says the same type, in the order of the text.
pub fn occurrences(code: &Code, value: Id) -> Vec<Id> {
    let syntax = &code.syntax;
    let kind = syntax.kind(value);
    let is_same = |id: &Id| {
        *id == value
            || syntax.kind(*id) == kind && code.is_same(value, *id) && can_be_a_name(code, *id)
    };
    let mut found: Vec<Id> = syntax.inside(syntax.root()).filter(is_same).collect();
    found.sort_by_key(|id| syntax.range(*id).start);
    found
}

/// The name that the type gets at first, by what has it: `User` of `user: {…}`.
pub fn name_for(code: &Code, value: Id) -> String {
    let syntax = &code.syntax;
    let of_it = syntax.around(value).find_map(|around| {
        let has_a_type = match syntax.kind(around) {
            Kind::Declarator | Kind::Parameter | Kind::Field | Kind::Property => true,
            Kind::Method | Kind::Function => {
                let returns = syntax.child(around, Role::Returns);
                returns.is_some_and(|returns| syntax.is_in(value, returns))
            }
            _ => false,
        };
        let name = syntax.child(around, Role::Name);
        let name = name.or_else(|| syntax.child(around, Role::Key));
        let name = name.filter(|_| has_a_type)?;
        matches!(syntax.kind(name), Kind::Binding | Kind::Word).then(|| of_a_call(code.of(name)))
    });
    let name = of_it.map(as_a_variable).unwrap_or_default();
    let mut letters = name.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => "NewType".to_owned(),
    }
}

/// The edits that give a type a name in all of `places`; they are in the order of the text.
pub fn introduced(
    code: &Code,
    value: Id,
    places: &[Id],
    is_an_interface: bool,
) -> Result<Draft, Refused> {
    let (syntax, names) = (&code.syntax, &code.names);
    let root = syntax.root();
    let first = *places.first().ok_or(Refused::NotAType)?;
    let mut around = syntax.from(first);
    let statement = around.find(|id| syntax.parent(*id) == Some(root));
    let statement = statement.ok_or(Refused::NotAType)?;
    let is_known = |of: usize| names.declaration(of).scope == root;
    let mut uses = Vec::new();
    for id in syntax.inside(value) {
        if syntax.kind(id) == Kind::This || code.of(id) == "this" {
            return Err(Refused::UsesWhatIsInside("this".to_owned()));
        }
        let declared = names.declared(id);
        let declared = declared
            .filter(|of| !syntax.is_in(names.declaration(*of).name, value) && !is_known(*of));
        if let Some(of) = declared {
            if names.declaration(of).declares != Declares::TypeParameter {
                return Err(Refused::UsesWhatIsInside(code.of(id).to_owned()));
            }
            uses.push(of);
        }
    }
    let needed = type_parameters(code, uses.into_iter(), Vec::new(), is_known);
    let listed = |said: Vec<&str>| match said.is_empty() {
        true => String::new(),
        false => format!("<{}>", said.join(", ")),
    };
    let nodes = needed.iter().map(|of| code.of(names.declaration(*of).node));
    let declared = listed(nodes.collect());
    let given = needed.iter().map(|of| code.of(names.declaration(*of).name));
    let given = listed(given.collect());
    let end = if code.has_semicolons() { ";" } else { "" };
    let mut draft = Draft::default();
    let is_apart = is_an_interface || code.of(statement).contains('\n');
    before_a_statement(
        code,
        &mut draft,
        statement,
        &mut Vec::new(),
        is_apart,
        |indent| {
            let text = text_at(code, value, indent);
            match is_an_interface {
                true => format!("interface {DECLARED}{declared} {text}"),
                false => format!("type {DECLARED}{declared} = {text}{end}"),
            }
        },
    );
    for place in places {
        let mut whole = *place;
        while let Some(around) = syntax
            .parent(whole)
            .filter(|it| is_in_parentheses(code, *it))
        {
            whole = around;
        }
        let name = if *place == value { HERE } else { NAME };
        draft.put(syntax.range(whole), format!("{name}{given}"));
    }
    Ok(draft)
}
