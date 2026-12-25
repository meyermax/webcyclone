//! Extract Method (N47, NV-143, docs/decisions/0187): the selected statements, or an expression, become a function: what
//! it needs from outside is its parameters, what is needed of it behind is what it returns.

use std::{collections::HashSet, ops::Range};

use super::{
    code::{Code, DECLARED, Draft, HERE, Refused, blanks},
    expressions::candidates,
    typed::{type_of_what, type_parameters},
};
use crate::editor::{
    syntax::{Id, Kind, Role, comments, names::Declares, names::is_written},
    typing::jsdoc,
};

/// What is extracted: statements that stand one behind another, or one expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    items: Vec<Id>,
    is_a_value: bool,
    /// With the comments that are selected before the first statement.
    range: Range<usize>,
}

/// Where the function goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Beside the member of a class that has the part.
    Method(Id),
    /// Into the block of a function around.
    Inside(Id),
    Module,
}

impl Part {
    pub fn of_a_value(code: &Code, value: Id) -> Self {
        Self {
            items: vec![value],
            is_a_value: true,
            range: code.syntax.range(value),
        }
    }

    fn has(&self, code: &Code, id: Id) -> bool {
        self.items.iter().any(|item| code.syntax.is_in(id, *item))
    }

    fn inside<'a>(&'a self, code: &'a Code) -> impl Iterator<Item = Id> + 'a {
        let items = self.items.iter();
        items.flat_map(|item| code.syntax.inside(*item))
    }

    /// The function around it.
    fn function(&self, code: &Code) -> Option<Id> {
        code.syntax.function_of(self.items[0])
    }
}

/// Whether a piece of the text has nothing but blanks and comments.
fn is_blank(code: &Code, gap: Range<usize>) -> bool {
    let mut at = gap.start;
    for comment in comments(&code.text, gap.clone()) {
        if !code.text[at..comment.start.max(at)].trim().is_empty() {
            return false;
        }
        at = comment.end.max(at);
    }
    code.text[at..gap.end.max(at)].trim().is_empty()
}

/// What a selection has.
pub fn selected(code: &Code, selection: Range<usize>) -> Result<Part, Refused> {
    let syntax = &code.syntax;
    let text = &code.text[selection.clone()];
    let start = selection.start + text.len() - text.trim_start().len();
    let end = start + text.trim().len();
    if start == end {
        return Err(Refused::NothingHere);
    }
    let lists = syntax
        .from(syntax.at(&(start..end)))
        .filter(|id| matches!(syntax.kind(*id), Kind::Program | Kind::Block | Kind::Case));
    for list in lists {
        let items = syntax.all(list, Role::Item).filter(|item| {
            let own = syntax.range(*item);
            own.start < end && start < own.end
        });
        let items: Vec<Id> = items.collect();
        let (Some(first), Some(last)) = (items.first(), items.last()) else {
            continue;
        };
        let (first, last) = (syntax.range(*first), syntax.range(*last));
        let is_whole = start <= first.start && last.end <= end;
        if !is_whole || !is_blank(code, start..first.start) || !is_blank(code, last.end..end) {
            continue;
        }
        if items.iter().any(|item| !syntax.is_whole(*item)) {
            return Err(Refused::NotUnderstood);
        }
        let of_the_module = |item: &Id| {
            matches!(
                syntax.kind(*item),
                Kind::Import | Kind::ImportEquals | Kind::Export | Kind::ExportValue
            ) || syntax.has_word(&code.text, *item, "export")
        };
        if items.iter().any(of_the_module) {
            return Err(Refused::NotWholeStatements);
        }
        return Ok(Part {
            items,
            is_a_value: false,
            range: start..end,
        });
    }
    match candidates(code, selection) {
        Ok(found) => Ok(Part::of_a_value(code, found[0])),
        Err(Refused::NotUnderstood) => Err(Refused::NotUnderstood),
        Err(_) => Err(Refused::NotWholeStatements),
    }
}

/// How the part leaves the function around.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leaves {
    /// It goes on behind.
    Never,
    /// Every way through it returns or throws.
    Always,
    /// Some ways return nothing, the others go on.
    Sometimes,
}

/// What the part has to do with the code around.
struct Flow {
    /// The declarations outside of it that it says, in the order of the text.
    uses: Vec<usize>,
    /// The ones made in it that are needed behind, and the ones from outside that it changes for the code behind.
    made: Vec<usize>,
    changed: Vec<usize>,
    /// The function whose `this` it says, and the word.
    this: Option<(Id, String)>,
    is_async: bool,
    leaves: Leaves,
}

/// Whether every way through the statements returns or throws.
pub fn always_leaves(code: &Code, statement: Id) -> bool {
    let syntax = &code.syntax;
    let child = |role| syntax.child(statement, role);
    let leaves = |id: Option<Id>| id.is_some_and(|id| always_leaves(code, id));
    match syntax.kind(statement) {
        Kind::Return | Kind::Throw => true,
        Kind::Block => syntax
            .all(statement, Role::Item)
            .any(|id| always_leaves(code, id)),
        Kind::If => leaves(child(Role::Then)) && leaves(child(Role::Else)),
        Kind::Try => {
            let handler = child(Role::Handler).and_then(|catch| syntax.child(catch, Role::Body));
            let of_the_body = syntax.all(statement, Role::Body).last();
            leaves(child(Role::Finally))
                || leaves(of_the_body) && (child(Role::Handler).is_none() || leaves(handler))
        }
        _ => false,
    }
}

/// Where `break` or `continue` goes.
pub fn goes_to(code: &Code, jump: Id) -> Option<Id> {
    let syntax = &code.syntax;
    let label = syntax.child(jump, Role::Label).map(|label| code.of(label));
    let around = syntax
        .around(jump)
        .take_while(|id| !syntax.kind(*id).is_a_function());
    let mut around = around.filter(|id| match (label, syntax.kind(*id)) {
        (Some(label), Kind::Labeled) => {
            let own = syntax.child(*id, Role::Label);
            own.is_some_and(|own| code.of(own) == label)
        }
        (Some(_), _) => false,
        (None, Kind::For | Kind::ForEach | Kind::While | Kind::DoWhile) => true,
        (None, Kind::Switch) => syntax.kind(jump) == Kind::Break,
        (None, _) => false,
    });
    around.next()
}

impl Flow {
    fn of(code: &Code, part: &Part) -> Result<Self, Refused> {
        let (syntax, names) = (&code.syntax, &code.names);
        let mut flow = Self {
            uses: Vec::new(),
            made: Vec::new(),
            changed: Vec::new(),
            this: None,
            is_async: false,
            leaves: Leaves::Never,
        };
        let function = part.function(code);
        let mut written = HashSet::new();
        let mut returns = Vec::new();
        let mut all: Vec<Id> = part.inside(code).collect();
        all.sort_by_key(|id| syntax.range(*id).start);
        for id in all {
            let kind = syntax.kind(id);
            if let Some(of_this) = code.of_the_function(id) {
                let owner = code.owner(id, of_this);
                if !part.has(code, owner) {
                    match (kind, of_this) {
                        (Kind::Yield, _) => return Err(inside("yield")),
                        (_, false) => flow.is_async = true,
                        (_, true) => {
                            // The word that is hardest to keep.
                            let word = code.of(id).to_owned();
                            if flow
                                .this
                                .as_ref()
                                .is_none_or(|(_, before)| before == "this")
                            {
                                flow.this = Some((owner, word));
                            }
                        }
                    }
                }
            }
            match kind {
                Kind::ForEach if syntax.has_word(&code.text, id, "await") => {
                    flow.is_async |= !part.has(code, code.owner(id, false));
                }
                Kind::Return if syntax.function_of(id) == function => returns.push(id),
                Kind::Break | Kind::Continue
                    if goes_to(code, id).is_some_and(|to| !part.has(code, to)) =>
                {
                    return Err(Refused::LeavesInTheMiddle);
                }
                Kind::Name | Kind::TypeReference => {
                    let Some(declared) = names.declared(id) else {
                        continue;
                    };
                    if part.has(code, names.declaration(declared).name) {
                        continue;
                    }
                    if !flow.uses.contains(&declared) {
                        flow.uses.push(declared);
                    }
                    if kind == Kind::Name && is_written(syntax, id) {
                        written.insert(declared);
                    }
                }
                _ => {}
            }
        }
        flow.look_behind(code, part, &written)?;
        flow.leaves = leaves(code, part, &returns)?;
        if flow.leaves == Leaves::Sometimes && !(flow.made.is_empty() && flow.changed.is_empty()) {
            return Err(Refused::LeavesInTheMiddle);
        }
        Ok(flow)
    }

    /// What the code behind needs.
    fn look_behind(
        &mut self,
        code: &Code,
        part: &Part,
        written: &HashSet<usize>,
    ) -> Result<(), Refused> {
        let (syntax, names) = (&code.syntax, &code.names);
        for (of, declaration) in names.declarations() {
            let is_made_here = part.has(code, declaration.name);
            if !is_made_here && !written.contains(&of) {
                continue;
            }
            // Around again: what a loop left is there in its next round.
            let is_in_a_round = |usage: Id| {
                let mut around = syntax
                    .around(part.items[0])
                    .take_while(|id| *id != declaration.scope);
                around.any(|around| {
                    let is_a_loop = matches!(
                        syntax.kind(around),
                        Kind::For | Kind::ForEach | Kind::While | Kind::DoWhile
                    );
                    is_a_loop && syntax.is_in(usage, around)
                })
            };
            let needs = |usage: &&Id| {
                let is_behind = syntax.range(**usage).start >= part.range.end;
                let is_elsewhere = syntax.function_of(**usage) != part.function(code);
                let is_outside = !part.has(code, **usage);
                is_outside && (is_behind || is_elsewhere) || is_in_a_round(**usage)
            };
            if !names.usages(of).iter().any(|usage| needs(&usage)) {
                continue;
            }
            let is_a_variable = matches!(
                declaration.declares,
                Declares::Constant | Declares::Variable | Declares::OldVariable
            );
            match is_made_here {
                true if !is_a_variable => return Err(inside(code.of(declaration.name))),
                true => self.made.push(of),
                false => self.changed.push(of),
            }
        }
        Ok(())
    }
}

fn inside(word: &str) -> Refused {
    Refused::UsesWhatIsInside(word.to_owned())
}

fn leaves(code: &Code, part: &Part, returns: &[Id]) -> Result<Leaves, Refused> {
    if part.is_a_value || returns.is_empty() {
        return Ok(Leaves::Never);
    }
    if part.items.iter().any(|item| always_leaves(code, *item)) {
        return Ok(Leaves::Always);
    }
    let has_a_value = |id: &Id| code.syntax.child(*id, Role::Value).is_some();
    match returns.iter().any(has_a_value) {
        true => Err(Refused::LeavesInTheMiddle),
        false => Ok(Leaves::Sometimes),
    }
}

impl Target {
    /// The node in which the function stands: what is declared around it is known there.
    fn place(self, code: &Code) -> Id {
        let syntax = &code.syntax;
        match self {
            Self::Module => syntax.root(),
            Self::Method(member) => syntax.parent(member).unwrap_or(syntax.root()),
            Self::Inside(function) => syntax.child(function, Role::Body).unwrap_or(function),
        }
    }

    fn knows(self, code: &Code, declared: usize) -> bool {
        let scope = code.names.declaration(declared).scope;
        code.syntax.is_in(self.place(code), scope)
    }
}

/// Where the function may go, the nearest place first.
pub fn targets(code: &Code, part: &Part) -> Result<Vec<Target>, Refused> {
    let syntax = &code.syntax;
    let flow = Flow::of(code, part)?;
    let mut found = Vec::new();
    let owner = code.owner(part.items[0], true);
    let is_a_member = matches!(syntax.kind(owner), Kind::Method | Kind::Field)
        && syntax.parent(owner).is_some_and(|members| {
            syntax.kind(members) == Kind::Members
                && syntax.parent(members).map(|of| syntax.kind(of)) == Some(Kind::Class)
        });
    if is_a_member && owner != part.items[0] {
        found.push(Target::Method(owner));
    }
    let functions = syntax.around(part.items[0]).filter(|id| {
        let body = syntax.child(*id, Role::Body);
        syntax.kind(*id).is_a_function()
            && body.is_some_and(|body| syntax.kind(body) == Kind::Block)
    });
    found.extend(functions.map(Target::Inside));
    found.push(Target::Module);
    let mut why = None;
    found.retain(|target| match can_go(code, &flow, *target) {
        Ok(()) => true,
        Err(refused) => {
            why.get_or_insert(refused);
            false
        }
    });
    match (found.is_empty(), why) {
        (true, Some(why)) => Err(why),
        _ => Ok(found),
    }
}

fn can_go(code: &Code, flow: &Flow, target: Target) -> Result<(), Refused> {
    if let Some((owner, word)) = &flow.this {
        let is_kept = matches!(target, Target::Method(member) if member == *owner)
            && matches!(word.as_str(), "this" | "super");
        if !is_kept {
            return Err(inside(word));
        }
    }
    for declared in &flow.uses {
        let declaration = code.names.declaration(*declared);
        let is_a_type = matches!(
            declaration.declares,
            Declares::Interface
                | Declares::TypeAlias
                | Declares::Class
                | Declares::Enum
                | Declares::Namespace
        );
        if is_a_type && !target.knows(code, *declared) {
            return Err(inside(code.of(declaration.name)));
        }
    }
    Ok(())
}

/// The declarations whose types the function needs to say and the text does not.
pub fn untyped(code: &Code, part: &Part, target: Target) -> Vec<usize> {
    let Ok(flow) = Flow::of(code, part) else {
        return Vec::new();
    };
    let given = given(code, &flow, target).into_iter();
    given
        .filter(|of| {
            let declaration = code.names.declaration(*of);
            code.is_typed && type_of_what(code, declaration).is_none()
        })
        .collect()
}

/// The values that the function is given.
fn given(code: &Code, flow: &Flow, target: Target) -> Vec<usize> {
    let uses = flow.uses.iter().copied();
    uses.filter(|of| {
        let declares = code.names.declaration(*of).declares;
        declares != Declares::TypeParameter && !target.knows(code, *of)
    })
    .collect()
}

/// A piece of the text with edits in it, whose lines are indented by `to` in place of what they have. A line that begins
/// in one of the edits is the matter of that edit.
pub fn rewritten(
    code: &Code,
    range: Range<usize>,
    to: &str,
    mut edits: Vec<(Range<usize>, String)>,
) -> String {
    let syntax = &code.syntax;
    let from = code.indentation_at(range.start).to_owned();
    let as_they_are: Vec<Range<usize>> = syntax
        .inside(syntax.root())
        .filter(|id| matches!(syntax.kind(*id), Kind::Template | Kind::String))
        .map(|id| syntax.range(id))
        .filter(|own| own.start < range.end && range.start < own.end)
        .collect();
    let given = edits.len();
    for (feed, _) in code.text[range.clone()].match_indices('\n') {
        let start = range.start + feed + 1;
        let mut given = edits[..given].iter();
        if given.any(|(own, _)| own.start < start && start < own.end) {
            continue;
        }
        let line = code.text[start..].split('\n').next().unwrap_or_default();
        let is_text = as_they_are
            .iter()
            .any(|own| own.start < start && start < own.end);
        if !is_text && !line.trim().is_empty() && line.starts_with(from.as_str()) {
            edits.push((start..start + from.len(), to.to_owned()));
        }
    }
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let mut text = String::new();
    let mut at = range.start;
    for (own, new) in edits {
        text.push_str(&code.text[at..own.start]);
        text.push_str(&new);
        at = own.end;
    }
    text + &code.text[at..range.end]
}

/// How the function is written.
#[derive(Clone, Copy)]
pub struct Written<'a> {
    /// What declares a method: `private`.
    pub word: &'a str,
    /// One more level of the indentation.
    pub unit: &'a str,
    /// With what its parameters are and that it returns something in a comment.
    pub is_documented: bool,
}

/// The edits that make a function of a part; `type_of` says the types that the text does not.
pub fn extracted(
    code: &Code,
    part: &Part,
    target: Target,
    written: Written,
    type_of: &dyn Fn(usize) -> Option<String>,
) -> Result<Draft, Refused> {
    let Written {
        word,
        unit,
        is_documented,
    } = written;
    let (syntax, names) = (&code.syntax, &code.names);
    let flow = Flow::of(code, part)?;
    can_go(code, &flow, target)?;
    let end = if code.has_semicolons() { ";" } else { "" };
    let given = given(code, &flow, target);
    let name = |of: usize| code.of(names.declaration(of).name);

    // How it is called.
    let arguments = given.iter().map(|of| name(*of)).collect::<Vec<_>>();
    let object = if matches!(target, Target::Method(_)) {
        "this."
    } else {
        ""
    };
    let waits = if flow.is_async { "await " } else { "" };
    let call = format!("{waits}{object}{HERE}({})", arguments.join(", "));
    let changed = flow.changed.iter().copied();
    let changed: Vec<usize> = changed.filter(|of| !target.knows(code, *of)).collect();
    let mut edits = Vec::new();
    let mut last_line = None;
    let called = match (part.is_a_value, flow.leaves) {
        (true, _) => in_place_of_a_value(code, part.items[0], &call, flow.is_async),
        (_, Leaves::Always) => format!("return {call}{end}"),
        (_, Leaves::Sometimes) => {
            for id in part.inside(code) {
                if syntax.kind(id) == Kind::Return && syntax.function_of(id) == part.function(code)
                {
                    edits.push((syntax.range(id), format!("return true{end}")));
                }
            }
            last_line = Some(format!("return false{end}"));
            format!("if ({call}) return{end}")
        }
        (_, Leaves::Never) => {
            let came = Came {
                made: &flow.made,
                changed: &changed,
            };
            let (called, back) = came.taken(code, part, &call, end, &mut edits);
            last_line = back;
            called
        }
    };

    // What it is.
    let place = placed(code, part, target);
    let indent = place.indent.as_str();
    let inner = format!("{indent}{unit}");
    let mut body = rewritten(code, part.range.clone(), &inner, edits);
    if part.is_a_value {
        body = format!("return {body}{end}");
    } else if end == ";" && !body.ends_with([';', '}']) && !body.contains("//") {
        // The selection was without the last `;`.
        body.push(';');
    }
    let gives_a_value = |id: Id| {
        syntax.kind(id) == Kind::Return
            && syntax.function_of(id) == part.function(code)
            && syntax.child(id, Role::Value).is_some()
    };
    let returns = part.is_a_value
        || !(flow.made.is_empty() && changed.is_empty())
        || last_line.is_some()
        || part.inside(code).any(gives_a_value);
    if let Some(line) = last_line {
        body = format!("{body}\n{inner}{line}");
    }
    let language = if code.is_typed {
        "typescript"
    } else {
        "javascript"
    };
    let names_of_them = || given.iter().map(|of| name(*of).to_owned()).collect();
    let documentation = is_documented
        .then(|| jsdoc::written(names_of_them(), returns, language, indent))
        .flatten()
        .map_or_else(String::new, |lines| format!("{lines}\n{indent}"));
    let parameters = given.iter().map(|of| {
        let known = || type_of_what(code, names.declaration(*of));
        let of_it = code
            .is_typed
            .then(|| known().or_else(|| type_of(*of)))
            .flatten();
        match of_it {
            Some(of_it) => format!("{}: {of_it}", name(*of)),
            None => name(*of).to_owned(),
        }
    });
    let parameters = parameters.collect::<Vec<_>>().join(", ");
    let generics = generics(code, &flow, target, &given);
    let words = match target {
        Target::Method(member) => {
            let is_static = syntax.has_word(&code.text, member, "static");
            let mut words = match code.is_typed {
                true => format!("{word} "),
                false => String::new(),
            };
            words += if is_static { "static " } else { "" };
            words + if flow.is_async { "async " } else { "" }
        }
        _ if flow.is_async => "async function ".to_owned(),
        _ => "function ".to_owned(),
    };
    let declared = format!(
        "{documentation}{words}{DECLARED}{generics}({parameters}) {{\n{inner}{body}\n{indent}}}"
    );
    let mut draft = Draft::default();
    draft.put(
        place.at..place.at,
        format!("{}{declared}{}", place.before, place.behind),
    );
    draft.put(part.range.clone(), called);
    Ok(draft)
}

/// Whether the word that declares the method can be changed: nothing stands between it and the name.
pub fn has_a_word(code: &Code, part: &Part, target: Target) -> bool {
    let is_async = Flow::of(code, part).is_ok_and(|flow| flow.is_async);
    match target {
        Target::Method(member) => {
            code.is_typed && !is_async && !code.syntax.has_word(&code.text, member, "static")
        }
        _ => false,
    }
}

/// The type parameters of the functions around that the function says itself.
fn generics(code: &Code, flow: &Flow, target: Target, given: &[usize]) -> String {
    let (syntax, names) = (&code.syntax, &code.names);
    let types = given
        .iter()
        .filter_map(|of| syntax.child(names.declaration(*of).node, Role::Type));
    let uses = flow.uses.iter().copied();
    let needed = type_parameters(code, uses, types.collect(), |of| target.knows(code, of));
    match needed.is_empty() {
        true => String::new(),
        false => {
            let needed = needed.iter();
            let said = needed.map(|of| code.of(names.declaration(*of).node));
            format!("<{}>", said.collect::<Vec<_>>().join(", "))
        }
    }
}

/// `await f()` needs parentheses where the value is a part of a tighter expression.
fn in_place_of_a_value(code: &Code, value: Id, call: &str, is_async: bool) -> String {
    let syntax = &code.syntax;
    let is_tight = matches!(
        syntax.role(value),
        Role::Object | Role::Callee | Role::Tag | Role::Left | Role::Right
    );
    let around = syntax.parent(value).map(|around| syntax.kind(around));
    let is_jsx = matches!(
        (around, syntax.role(value)),
        (Some(Kind::Element), Role::Item) | (Some(Kind::Attribute), Role::Value)
    );
    match (is_async && is_tight, is_jsx) {
        _ if around == Some(Kind::Shorthand) => format!("{}: {call}", code.of(value)),
        (true, _) => format!("({call})"),
        (_, true) => format!("{{{call}}}"),
        _ => call.to_owned(),
    }
}

/// What comes out of the function for the code behind.
struct Came<'a> {
    made: &'a [usize],
    changed: &'a [usize],
}

impl Came<'_> {
    /// How the call takes it, and the last line of the function that gives it; `edits` change the part.
    fn taken(
        &self,
        code: &Code,
        part: &Part,
        call: &str,
        end: &str,
        edits: &mut Vec<(Range<usize>, String)>,
    ) -> (String, Option<String>) {
        let names = &code.names;
        let name = |of: &usize| code.of(names.declaration(*of).name).to_owned();
        let is_written_behind = |of: &usize| {
            let mut usages = names.usages(*of).iter();
            usages.any(|usage| !part.has(code, *usage) && is_written(&code.syntax, *usage))
        };
        let word = match self.made.iter().any(is_written_behind) {
            true => "let",
            false => "const",
        };
        match (self.made, self.changed) {
            ([], []) => (format!("{call}{end}"), None),
            ([only], []) => match last_value(code, part, *only) {
                // `const a = b;` at the end is what it returns.
                Some((before, value)) => {
                    let said = match before.split_once(char::is_whitespace) {
                        Some((_, rest)) => format!("{word} {}", rest.trim_start()),
                        None => before,
                    };
                    edits.push((value, "return ".to_owned()));
                    (format!("{said}{call}{end}"), None)
                }
                None => {
                    let name = name(only);
                    let said = format!("{word} {name} = {call}{end}");
                    (said, Some(format!("return {name}{end}")))
                }
            },
            ([], [only]) => {
                let name = name(only);
                let said = format!("{name} = {call}{end}");
                (said, Some(format!("return {name}{end}")))
            }
            (made, changed) => {
                let all: Vec<String> = made.iter().chain(changed).map(name).collect();
                let back = format!("return {{ {} }}{end}", all.join(", "));
                if made.is_empty() {
                    let said = format!("({{ {} }} = {call}){end}", all.join(", "));
                    return (said, Some(back));
                }
                // The new ones are declared, the others get their values from names beside them.
                let scope = code.syntax.root();
                let mut taken: Vec<String> = made.iter().map(name).collect();
                let mut given = Vec::new();
                for of in changed {
                    let name = name(of);
                    let mut letters = name.chars();
                    let first = letters.next().map(|it| it.to_uppercase().to_string());
                    let wanted = format!("new{}{}", first.unwrap_or_default(), letters.as_str());
                    let new = code.free_name(&wanted, scope);
                    taken.push(format!("{name}: {new}"));
                    given.push(format!("{name} = {new}{end}"));
                }
                let indent = blanks(code.indentation_at(part.range.start));
                let said = format!("{word} {{ {} }} = {call}{end}", taken.join(", "));
                let given = given.iter().map(|line| format!("\n{indent}{line}"));
                (said + &given.collect::<String>(), Some(back))
            }
        }
    }
}

/// When the last statement only declares `of`: what stands before its value, and that place in the text.
fn last_value(code: &Code, part: &Part, of: usize) -> Option<(String, Range<usize>)> {
    let syntax = &code.syntax;
    let last = *part.items.last()?;
    let declarators: Vec<Id> = syntax.all(last, Role::Item).collect();
    let [only] = declarators[..] else {
        return None;
    };
    let declaration = code.names.declaration(of);
    let is_it = syntax.kind(last) == Kind::Variables && declaration.node == only;
    let name = syntax.child(only, Role::Name).filter(|_| is_it)?;
    let value = syntax
        .child(only, Role::Value)
        .filter(|_| name == declaration.name)?;
    let before = syntax.range(last).start..syntax.range(value).start;
    Some((code.text[before.clone()].to_owned(), before))
}

/// Where the text of the function goes, with what is around it.
struct Placed {
    at: usize,
    indent: String,
    before: String,
    behind: String,
}

fn placed(code: &Code, part: &Part, target: Target) -> Placed {
    let syntax = &code.syntax;
    let place = target.place(code);
    let item = syntax
        .from(part.items[0])
        .find(|id| syntax.parent(*id) == Some(place));
    let item = item.unwrap_or(part.items[0]);
    let is_the_part = part.items.contains(&item);
    // A function is known in all of its block: one of the module goes behind the statement, as a method does.
    let goes_before = matches!(target, Target::Inside(_)) || is_the_part;
    let start = match is_the_part {
        true => part.range.start,
        false => code.start_with_comments(item),
    };
    let indent = code.indentation_at(start).to_owned();
    match goes_before {
        true => Placed {
            at: start,
            before: String::new(),
            behind: match code.begins_its_line(start) {
                true => format!("\n\n{indent}"),
                false => " ".to_owned(),
            },
            indent,
        },
        false => Placed {
            at: code.behind(item),
            before: format!("\n\n{indent}"),
            behind: String::new(),
            indent,
        },
    }
}

/// The name that the function gets at first.
pub fn name_for(code: &Code, part: &Part) -> String {
    let of_a_value = |name: String| {
        let mut letters = name.chars();
        let first = letters.next().map(|it| it.to_uppercase().to_string());
        format!("get{}{}", first.unwrap_or_default(), letters.as_str())
    };
    if part.is_a_value {
        return of_a_value(super::code::name_of(code, part.items[0]));
    }
    let flow = Flow::of(code, part).ok();
    match flow.map(|flow| flow.made).as_deref() {
        Some([only]) => {
            let name = code.of(code.names.declaration(*only).name);
            of_a_value(name.to_owned())
        }
        _ => "extracted".to_owned(),
    }
}
