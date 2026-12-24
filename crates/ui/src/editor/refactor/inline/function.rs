//! Inline Function and Inline Method (N48, NV-148, docs/decisions/0187): what the body does stands in the places of the
//! calls. What a call gives stands in the place of a parameter when nothing changes by that; otherwise it gets the name
//! of the parameter before.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::editor::{
    refactor::{
        code::{Code, Draft, Refused, free_of},
        expressions::without_parentheses,
        function::{always_leaves, rewritten},
        placed::{awaited, placed, says_the_same_at},
        removal::whole,
    },
    syntax::{Id, Kind, Role, names::is_written},
};

/// What a function does.
struct Callee {
    function: Id,
    parameters: Vec<Id>,
    /// The statements without the `return` at the end, and what that returns.
    items: Vec<Id>,
    result: Option<Id>,
    /// There is a `return` elsewhere too.
    returns_before: bool,
    is_async: bool,
}

impl Callee {
    fn of(code: &Code, function: Id) -> Result<Self, Refused> {
        let syntax = &code.syntax;
        let has = |word: &str| syntax.has_word(&code.text, function, word);
        let body = syntax.child(function, Role::Body);
        let body = body.ok_or(Refused::NothingToInline)?;
        if has("*") || has("get") || has("set") {
            return Err(Refused::NothingToInline);
        }
        if !syntax.is_whole(function) {
            return Err(Refused::NotUnderstood);
        }
        for id in syntax.inside(function) {
            // The method of a class keeps its `this`: only calls by `this.` are inlined.
            let is_of_it = code.of_the_function(id) == Some(true)
                && code.owner(id, true) == function
                && syntax.kind(function) == Kind::Function;
            if is_of_it || matches!(code.of(id), "arguments" | "new.target") {
                return Err(Refused::IsAnotherThere(code.of(id).to_owned()));
            }
        }
        let parameters = syntax.child(function, Role::Parameters);
        let parameters = parameters.map(|all| syntax.all(all, Role::Item).collect());
        let mut callee = Self {
            function,
            parameters: parameters.unwrap_or_default(),
            items: Vec::new(),
            result: None,
            returns_before: false,
            is_async: has("async"),
        };
        if syntax.kind(body) != Kind::Block {
            callee.result = Some(without_parentheses(code, body));
            return Ok(callee);
        }
        callee.items = syntax.all(body, Role::Item).collect();
        let is_its_return =
            |id: &Id| syntax.kind(*id) == Kind::Return && syntax.function_of(*id) == Some(function);
        let returns = syntax.inside(body).filter(is_its_return).count();
        if callee.items.last().is_some_and(is_its_return) {
            let last = callee.items.pop();
            let result = last.and_then(|last| syntax.child(last, Role::Value));
            callee.result = result.map(|result| without_parentheses(code, result));
            callee.returns_before = returns > 1;
        } else {
            callee.returns_before = returns > 0;
        }
        Ok(callee)
    }

    fn has(&self, code: &Code, id: Id) -> bool {
        code.syntax.is_in(id, self.function)
    }
}

/// The call whose function a name, or `this.name`, is.
pub fn call_of(code: &Code, usage: Id) -> Option<Id> {
    let syntax = &code.syntax;
    let call = syntax.parent(usage)?;
    let is_called = syntax.kind(call) == Kind::Call
        && syntax.role(usage) == Role::Callee
        && syntax.operator(&code.text, call) != "?.";
    is_called.then_some(call)
}

/// Whether a value is a word that says the same wherever and however often it stands.
fn is_a_word(code: &Code, id: Id) -> bool {
    let syntax = &code.syntax;
    match syntax.kind(id) {
        Kind::Name | Kind::This | Kind::Number | Kind::String | Kind::Constant => true,
        Kind::Template => syntax.children(id).is_empty(),
        Kind::Unary => {
            let value = syntax.child(id, Role::Value);
            value.is_some_and(|value| syntax.kind(value) == Kind::Number)
        }
        _ => false,
    }
}

/// Whether nothing happens when a value is made: a function that is only made does nothing.
pub fn does_nothing(code: &Code, id: Id) -> bool {
    let syntax = &code.syntax;
    match syntax.kind(id) {
        Kind::Function | Kind::Arrow | Kind::Method => true,
        Kind::Call
        | Kind::New
        | Kind::Assignment
        | Kind::Update
        | Kind::Await
        | Kind::Yield
        | Kind::TaggedTemplate
        | Kind::Element
        | Kind::Class
        | Kind::Meta => false,
        Kind::Unary if syntax.operator(&code.text, id) == "delete" => false,
        _ => syntax.children(id).iter().all(|id| does_nothing(code, *id)),
    }
}

/// Whether a value is never `undefined`.
fn is_something(code: &Code, id: Id) -> bool {
    matches!(
        code.syntax.kind(code.syntax.bare(id)),
        Kind::Number
            | Kind::String
            | Kind::Constant
            | Kind::Template
            | Kind::Object
            | Kind::Array
            | Kind::Arrow
            | Kind::Function
            | Kind::New
            | Kind::RegularExpression
    )
}

/// Whether what stands at a place inside of `around` is done once whenever `around` is, and nothing decides about it.
fn is_done_once(code: &Code, id: Id, around: Id) -> bool {
    let syntax = &code.syntax;
    let mut at = id;
    while at != around {
        let Some(outer) = syntax.parent(at) else {
            return false;
        };
        let role = syntax.role(at);
        let decides = match syntax.kind(outer) {
            Kind::Binary | Kind::Assignment => {
                let operator = syntax.operator(&code.text, outer);
                role == Role::Right
                    && matches!(operator, "&&" | "||" | "??" | "&&=" | "||=" | "??=")
            }
            Kind::Conditional | Kind::If => role != Role::Test,
            Kind::While | Kind::DoWhile | Kind::Switch | Kind::Case | Kind::Try | Kind::Catch => {
                true
            }
            Kind::For => role != Role::Start,
            Kind::ForEach => role != Role::Right,
            Kind::Parameter | Kind::PatternPart | Kind::Class | Kind::Field => true,
            Kind::Member | Kind::Index | Kind::Call => {
                syntax.operator(&code.text, outer) == "?."
                    && !matches!(role, Role::Object | Role::Callee)
            }
            kind => kind.is_a_function(),
        };
        if decides {
            return false;
        }
        at = outer;
    }
    true
}

/// What stands for the parts of the function at one call.
#[derive(Default)]
struct Bound {
    /// The places in the function with what is there after it.
    edits: Vec<(Range<usize>, String)>,
    /// The statements that go before: the values that need a name.
    before: Vec<String>,
}

/// Puts the body in the places of the calls.
pub struct Inliner<'a> {
    code: &'a Code,
    callee: Callee,
    /// All of the calls, the ones that are left as they are too.
    calls: Vec<Id>,
    /// The names that came with other calls, by the block they are in.
    came: HashSet<(Id, String)>,
    end: &'static str,
    unit: &'a str,
}

/// A function as it is at a call.
struct Laid {
    /// The declarations of its parameters, and its statements.
    lines: Vec<String>,
    /// What it returns, with a node that is as strong as the text.
    result: Option<(Id, String)>,
}

impl<'a> Inliner<'a> {
    /// `usages` are all of the places that say the function, `places` the ones that are inlined.
    pub fn new(
        code: &'a Code,
        function: Id,
        usages: &[Id],
        places: &[Id],
        unit: &'a str,
    ) -> Result<Self, Refused> {
        let callee = Callee::of(code, function)?;
        if usages.iter().any(|usage| callee.has(code, *usage)) {
            return Err(Refused::CallsItself);
        }
        let calls = places.iter().map(|usage| {
            let line = code.text[..code.syntax.range(*usage).start]
                .matches('\n')
                .count()
                + 1;
            call_of(code, *usage).ok_or(Refused::IsNotCalled(line))
        });
        Ok(Self {
            calls: calls.collect::<Result<_, _>>()?,
            code,
            callee,
            came: HashSet::new(),
            end: if code.has_semicolons() { ";" } else { "" },
            unit,
        })
    }

    pub fn put(mut self, draft: &mut Draft) -> Result<(), Refused> {
        let syntax = &self.code.syntax;
        let calls = self.calls.clone();
        for call in &calls {
            let is_in_another = |other: &Id| other != call && syntax.is_in(*call, *other);
            if !calls.iter().any(is_in_another) {
                self.put_one(draft, *call)?;
            }
        }
        Ok(())
    }

    /// What the call is all of: `await f()` of a function that is `async`.
    fn target(&self, call: Id) -> Result<Id, Refused> {
        let syntax = &self.code.syntax;
        if !self.callee.is_async {
            return Ok(call);
        }
        let around = syntax.parent(call);
        around
            .filter(|around| syntax.kind(*around) == Kind::Await)
            .ok_or(Refused::IsNotAwaited)
    }

    fn put_one(&mut self, draft: &mut Draft, call: Id) -> Result<(), Refused> {
        let code = self.code;
        let syntax = &code.syntax;
        let target = self.target(call)?;
        let range = syntax.range(target);
        let statement = syntax.statement_of(target);
        let around = syntax.parent(target);
        let is_all_of = |kind: Kind| around.is_some_and(|around| syntax.kind(around) == kind);
        if let Some(statement) = statement.filter(|_| is_all_of(Kind::ExpressionStatement)) {
            if self.callee.returns_before {
                return Err(Refused::ReturnsInTheMiddle);
            }
            let text = self.in_place_of(statement, call, target, false)?;
            match text.is_empty() {
                true => draft.put(whole(code, statement), ""),
                false => draft.put(syntax.range(statement), text),
            }
            return Ok(());
        }
        if let Some(statement) = statement.filter(|_| is_all_of(Kind::Return)) {
            let text = self.in_place_of(statement, call, target, true)?;
            draft.put(syntax.range(statement), text);
            return Ok(());
        }
        let (before, result) = self.expression(call, target)?;
        if !before.is_empty() {
            let statement = statement.filter(|it| is_done_once(code, target, *it));
            let statement = statement.ok_or(Refused::IsInAnExpression)?;
            let start = code.start_with_comments(statement);
            let indent = code.indentation_at(start).to_owned();
            let is_alone = syntax.role(statement) != Role::Item;
            let inner = match is_alone {
                true => format!("{indent}{}", self.unit),
                false => indent.clone(),
            };
            let before = before.join(&format!("\n{inner}"));
            let start = if is_alone {
                syntax.range(statement).start
            } else {
                start
            };
            let opens = if is_alone {
                format!("{{\n{inner}")
            } else {
                String::new()
            };
            draft.put(start..start, format!("{opens}{before}\n{inner}"));
            if is_alone {
                let end = syntax.range(statement).end;
                draft.put(end..end, format!("\n{indent}}}"));
            }
        }
        draft.put(range, result);
        Ok(())
    }

    /// The text in place of a statement that is the call and nothing else, or that `returns` it. One that stands alone
    /// behind an `if` needs braces around all but a simple one.
    fn in_place_of(
        &mut self,
        statement: Id,
        call: Id,
        target: Id,
        returns: bool,
    ) -> Result<String, Refused> {
        let code = self.code;
        let start = code.syntax.range(statement).start;
        let indent = code.indentation_at(start).to_owned();
        let is_alone = code.syntax.role(statement) != Role::Item;
        let came = self.came.clone();
        let lines = self.statements(call, target, returns, &indent)?;
        if !is_alone || self.is_simple(&lines) {
            return Ok(lines.join(&format!("\n{indent}")));
        }
        if lines.is_empty() {
            return Ok("{}".to_owned());
        }
        // The same once more, a level deeper.
        self.came = came;
        let inner = format!("{indent}{}", self.unit);
        let lines = self.statements(call, target, returns, &inner)?;
        let lines = lines.join(&format!("\n{inner}"));
        Ok(format!("{{\n{inner}{lines}\n{indent}}}"))
    }

    /// Whether the lines are one statement that can stand behind an `if`: a declaration cannot, and an `else` behind it
    /// would go with another `if`.
    fn is_simple(&self, lines: &[String]) -> bool {
        let syntax = &self.code.syntax;
        let is_simple = |item: &Id| {
            matches!(
                syntax.kind(*item),
                Kind::ExpressionStatement | Kind::Return | Kind::Throw
            )
        };
        let [line] = lines else {
            return false;
        };
        let begins = |word: &&str| line.starts_with(*word);
        self.callee.items.len() < 2
            && self.callee.items.iter().all(is_simple)
            && !["const ", "let ", "/"].iter().any(begins)
    }

    /// The statements of the function at a call that is a statement, with what it returns behind them.
    fn statements(
        &mut self,
        call: Id,
        target: Id,
        returns: bool,
        indent: &str,
    ) -> Result<Vec<String>, Refused> {
        let code = self.code;
        let Laid { mut lines, result } = self.lines(call, target, indent)?;
        let leaves = |item: &Id| always_leaves(code, *item);
        match result {
            Some((_, text)) if returns => lines.push(format!("return {text}{}", self.end)),
            Some((value, _)) if does_nothing(code, value) => {}
            Some((_, text)) => lines.push(text + self.end),
            None if !returns || self.callee.items.iter().any(leaves) => {}
            None => lines.push(format!("return{}", self.end)),
        }
        Ok(lines)
    }

    /// The call in an expression: the statements that go before, and what it gives as it stands there.
    fn expression(&mut self, call: Id, target: Id) -> Result<(Vec<String>, String), Refused> {
        if self.callee.returns_before {
            return Err(Refused::ReturnsInTheMiddle);
        }
        let start = self.code.syntax.range(target).start;
        let indent = self.code.indentation_at(start).to_owned();
        let Laid { lines, result } = self.lines(call, target, &indent)?;
        let result = match result {
            Some((value, text)) => placed(self.code, target, Some(value), text),
            None => placed(self.code, target, None, "undefined".to_owned()),
        };
        Ok((lines, result))
    }

    fn lines(&mut self, call: Id, target: Id, indent: &str) -> Result<Laid, Refused> {
        self.means_the_same_at(target)?;
        let bound = self.bind(call, target, indent)?;
        let code = self.code;
        let mut lines = bound.before;
        let text = |range: Range<usize>| {
            let edits = bound.edits.iter();
            let inside = edits.filter(|(own, _)| range.start <= own.start && own.end <= range.end);
            rewritten(code, range.clone(), indent, inside.cloned().collect())
        };
        if let (Some(first), Some(last)) = (self.callee.items.first(), self.callee.items.last()) {
            lines.push(text(code.start_with_comments(*first)..code.behind(*last)));
        }
        let result = self.callee.result.map(|result| {
            let said = text(code.syntax.range(result));
            let may_wait = !is_something(code, result) && code.syntax.kind(result) != Kind::Await;
            match self.callee.is_async && may_wait {
                true => (target, awaited(code, result, said)),
                false => (result, said),
            }
        });
        Ok(Laid { lines, result })
    }

    /// Whether the names from outside of the function are the same at the call.
    fn means_the_same_at(&self, place: Id) -> Result<(), Refused> {
        let (syntax, names) = (&self.code.syntax, &self.code.names);
        let parts = self.callee.items.iter().copied().chain(self.callee.result);
        for part in parts {
            for id in syntax.inside(part) {
                let name = self.code.of(id);
                let there = match syntax.kind(id) {
                    Kind::Name => names.known_at(syntax, place, name),
                    Kind::TypeReference => names.known_type_at(syntax, place, name),
                    _ => continue,
                };
                let declared = names.declared(id);
                let own = declared.map(|of| names.declaration(of));
                let is_a_type_of_it = own.is_some_and(|own| {
                    syntax.kind(own.node) == Kind::TypeParameter
                        && own.scope == self.callee.function
                });
                let is_its_own = own.is_some_and(|own| self.callee.has(self.code, own.name));
                if is_a_type_of_it || !is_its_own && there != declared {
                    return Err(Refused::IsAnotherThere(name.to_owned()));
                }
            }
        }
        // The `this` of an arrow function is the one around it.
        let this = syntax.inside(self.callee.function).find(|id| {
            let owner =
                (self.code.of_the_function(*id) == Some(true)).then(|| self.code.owner(*id, true));
            owner.is_some_and(|owner| {
                !self.callee.has(self.code, owner) && owner != self.code.owner(place, true)
            })
        });
        match this {
            Some(this) => Err(Refused::IsAnotherThere(self.code.of(this).to_owned())),
            None => Ok(()),
        }
    }

    /// A value of a call as it is written there, with the calls of the function in it done too.
    fn given(&mut self, id: Id, indent: &str, before: &mut Vec<String>) -> Result<String, Refused> {
        let syntax = &self.code.syntax;
        let inside = |call: &Id| syntax.is_in(*call, id);
        let calls: Vec<Id> = self.calls.iter().copied().filter(inside).collect();
        let mut edits = Vec::new();
        for call in &calls {
            let is_in_another = |other: &Id| other != call && syntax.is_in(*call, *other);
            if calls.iter().any(is_in_another) {
                continue;
            }
            let target = self.target(*call)?;
            let (lines, result) = self.expression(*call, target)?;
            if !lines.is_empty() && !is_done_once(self.code, target, id) {
                return Err(Refused::IsInAnExpression);
            }
            before.extend(lines);
            edits.push((syntax.range(target), result));
        }
        Ok(rewritten(self.code, syntax.range(id), indent, edits))
    }

    /// What the call gives for each parameter, and other names for what is declared twice then.
    fn bind(&mut self, call: Id, target: Id, indent: &str) -> Result<Bound, Refused> {
        let code = self.code;
        let (syntax, names) = (&code.syntax, &code.names);
        let given: Vec<Id> = syntax.all(call, Role::Argument).collect();
        if given.iter().any(|id| syntax.kind(*id) == Kind::Spread) {
            return Err(Refused::TakesTheRest);
        }
        let mut bound = Bound::default();
        let mut stands: HashMap<usize, (Option<Id>, String)> = HashMap::new();
        let mut declared: Vec<(Id, String, Vec<Id>)> = Vec::new();
        let own = self.callee.parameters.clone();
        // `this: T` is no parameter.
        let own = own
            .into_iter()
            .filter(|it| syntax.child(*it, Role::Name).is_some());
        let own: Vec<Id> = own.collect();
        let does_something = given.iter().filter(|id| !does_nothing(code, **id)).count();
        for (at, parameter) in own.iter().enumerate() {
            let Some(name) = syntax.child(*parameter, Role::Name) else {
                continue;
            };
            let default = syntax.child(*parameter, Role::Value);
            let rest = syntax.has_word(&code.text, *parameter, "...");
            let given_here = given.get(at).map(|id| without_parentheses(code, *id));
            let (value, text) = match given_here {
                _ if rest => {
                    let mut all = Vec::new();
                    for id in given.iter().skip(at) {
                        all.push(self.given(*id, indent, &mut bound.before)?);
                    }
                    (None, format!("[{}]", all.join(", ")))
                }
                Some(id) if default.is_some() && !is_something(code, id) => {
                    return Err(Refused::HasADefault(code.of(name).to_owned()));
                }
                Some(id) => (Some(id), self.given(id, indent, &mut bound.before)?),
                None => match default {
                    Some(default) => {
                        says_the_same_at(code, default, target)?;
                        let range = syntax.range(default);
                        (Some(default), rewritten(code, range, indent, Vec::new()))
                    }
                    None => (None, "undefined".to_owned()),
                },
            };
            let of = names
                .declared(name)
                .filter(|_| syntax.kind(name) == Kind::Binding);
            let Some(of) = of else {
                // `{ a, b }`: the pattern takes the value apart as before.
                says_the_same_at(code, name, target)?;
                declared.push((name, text, Vec::new()));
                continue;
            };
            let usages = names.usages(of);
            let is_changed = usages.iter().any(|usage| is_written(syntax, *usage));
            let is_a_word = value.is_none_or(|value| is_a_word(code, value));
            let is_steady = value.is_none_or(|value| self.is_steady(value));
            let is_quiet = value.is_none_or(|value| does_nothing(code, value));
            let is_once = |usage: &Id| {
                let part = self.callee.items.iter().copied().chain(self.callee.result);
                let mut part = part.filter(|part| syntax.is_in(*usage, *part));
                part.next()
                    .is_some_and(|part| is_done_once(code, *usage, part))
            };
            let stands_there = match (usages, is_quiet) {
                _ if is_changed || rest => false,
                ([], quiet) => quiet,
                (_, true) if is_a_word => is_steady || usages.iter().all(is_once),
                ([_], true) => usages.iter().all(is_once),
                // What a call does is done at the same time only when nothing else is done before.
                ([usage], false) => {
                    self.callee.items.is_empty() && does_something == 1 && is_once(usage)
                }
                _ => false,
            };
            let stays = !usages.iter().any(|usage| {
                value.is_some_and(|value| self.is_caught(value, *usage) || self.is_touched(value))
            });
            match stands_there && stays {
                true => {
                    stands.insert(of, (value, text));
                }
                false => declared.push((name, text, usages.to_vec())),
            }
        }
        let others = self.renamed(target, &stands);
        for (name, text, usages) in declared {
            let is_changed = usages.iter().any(|usage| is_written(syntax, *usage));
            let word = if is_changed { "let" } else { "const" };
            let pattern = with_names(code, name, &others);
            bound
                .before
                .push(format!("{word} {pattern} = {text}{}", self.end));
        }
        bound.edits.extend(self.stand_ins(&stands, &others));
        Ok(bound)
    }

    /// Whether a name of a value would say something of the function at a place in it.
    fn is_caught(&self, value: Id, place: Id) -> bool {
        let (syntax, names) = (&self.code.syntax, &self.code.names);
        syntax.inside(value).any(|id| {
            let there = match syntax.kind(id) {
                Kind::Name => names.known_at(syntax, place, self.code.of(id)),
                Kind::TypeReference => names.known_type_at(syntax, place, self.code.of(id)),
                Kind::This => {
                    let owner = self.code.owner(place, true);
                    let is_nested = self.callee.has(self.code, owner);
                    return owner != self.callee.function
                        && (is_nested || owner != self.code.owner(id, true));
                }
                _ => None,
            };
            there.is_some_and(|of| self.callee.has(self.code, names.declaration(of).name))
        })
    }

    /// Whether nothing gives the variables of a value another one, ever.
    fn is_steady(&self, value: Id) -> bool {
        let (syntax, names) = (&self.code.syntax, &self.code.names);
        let mut said = syntax.inside(value).filter_map(|id| names.declared(id));
        !said.any(|of| {
            names
                .usages(of)
                .iter()
                .any(|usage| is_written(syntax, *usage))
        })
    }

    /// Whether the function changes a variable that a value says.
    fn is_touched(&self, value: Id) -> bool {
        let (syntax, names) = (&self.code.syntax, &self.code.names);
        let mut said = syntax.inside(value).filter_map(|id| names.declared(id));
        said.any(|of| {
            let mut usages = names.usages(of).iter();
            usages.any(|usage| self.callee.has(self.code, *usage) && is_written(syntax, *usage))
        })
    }

    /// The names of the function that stand beside the call then and are taken there: the new ones.
    fn renamed(
        &mut self,
        target: Id,
        stands: &HashMap<usize, (Option<Id>, String)>,
    ) -> HashMap<usize, String> {
        let code = self.code;
        let (syntax, names) = (&code.syntax, &code.names);
        let body = syntax.child(self.callee.function, Role::Body);
        let block = syntax
            .around(target)
            .find(|id| matches!(syntax.kind(*id), Kind::Program | Kind::Block | Kind::Case));
        let block = block.unwrap_or(syntax.root());
        let is_a_name = |id: &Id| {
            matches!(
                syntax.kind(*id),
                Kind::Binding | Kind::Name | Kind::TypeReference
            )
        };
        let outside = syntax.inside(block).filter(is_a_name);
        let outside = outside.filter(|id| !self.callee.has(code, *id));
        let mut taken: HashSet<String> = outside.map(|id| code.of(id).to_owned()).collect();
        let came = self.came.iter().filter(|(of, _)| *of == block);
        taken.extend(came.map(|(_, name)| name.clone()));
        let mut others = HashMap::new();
        for (of, declaration) in names.declarations() {
            let is_beside =
                declaration.scope == self.callee.function || Some(declaration.scope) == body;
            let is_its_name =
                syntax.child(self.callee.function, Role::Name) == Some(declaration.name);
            let is_inside = self.callee.has(code, declaration.name) && !is_its_name;
            if !is_beside || !is_inside || stands.contains_key(&of) {
                continue;
            }
            let own = code.of(declaration.name);
            let mut taken = taken.clone();
            if names.known_at(syntax, block, own).is_some() {
                taken.insert(own.to_owned());
            }
            let new = free_of(own, &taken);
            self.came.insert((block, new.clone()));
            if new != own {
                others.insert(of, new);
            }
        }
        others
    }

    /// The edits in the function: what stands for the parameters, and the new names.
    fn stand_ins(
        &self,
        stands: &HashMap<usize, (Option<Id>, String)>,
        others: &HashMap<usize, String>,
    ) -> Vec<(Range<usize>, String)> {
        let code = self.code;
        let (syntax, names) = (&code.syntax, &code.names);
        let mut edits = Vec::new();
        for (of, (value, text)) in stands {
            for usage in names.usages(*of) {
                // The lines of the value are indented for the call, the ones of the place more.
                let deeper = code.indentation_at(syntax.range(*usage).start);
                let base = self.callee.items.first().map_or(deeper, |first| {
                    code.indentation_at(syntax.range(*first).start)
                });
                let deeper = deeper.strip_prefix(base).unwrap_or_default();
                // The lines of a template are text.
                let text = match text.contains('`') {
                    true => text.clone(),
                    false => text.replace('\n', &format!("\n{deeper}")),
                };
                edits.push((syntax.range(*usage), placed(code, *usage, *value, text)));
            }
        }
        for (of, new) in others {
            for usage in names.usages(*of) {
                edits.push((
                    syntax.range(*usage),
                    placed(code, *usage, None, new.clone()),
                ));
            }
            let name = names.declaration(*of).name;
            edits.push((syntax.range(name), as_declared(code, name, new)));
        }
        edits
    }
}

/// A new name where one is declared: `{ a }` becomes `{ a: b }`.
fn as_declared(code: &Code, name: Id, new: &str) -> String {
    let syntax = &code.syntax;
    let part = syntax
        .parent(name)
        .filter(|part| syntax.kind(*part) == Kind::PatternPart);
    let is_short = part.is_some_and(|part| {
        let list = syntax.parent(part).map(|list| syntax.kind(list));
        list == Some(Kind::ObjectPattern)
            && syntax.child(part, Role::Key).is_none()
            && !syntax.has_word(&code.text, part, "...")
    });
    match is_short {
        true => format!("{}: {new}", code.of(name)),
        false => new.to_owned(),
    }
}

/// A name or a pattern with other names in it.
fn with_names(code: &Code, pattern: Id, others: &HashMap<usize, String>) -> String {
    let (syntax, names) = (&code.syntax, &code.names);
    let inside = syntax.inside(pattern).filter_map(|id| {
        let of = names.declared(id)?;
        let new = others.get(&of)?;
        let text = match syntax.kind(id) {
            Kind::Binding => as_declared(code, id, new),
            _ => placed(code, id, None, new.clone()),
        };
        Some((syntax.range(id), text))
    });
    let range = syntax.range(pattern);
    let indent = code.indentation_at(range.start).to_owned();
    rewritten(code, range, &indent, inside.collect())
}
