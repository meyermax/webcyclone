//! `.then(…)` as `await` (N45, docs/decisions/0187).

use rust_i18n::t;

use super::{Here, Offer, functions::becomes_async, offer};
use crate::editor::{
    refactor::{
        code::{Code, Draft},
        expressions::without_parentheses,
        placed::awaited,
    },
    syntax::{Id, Kind, Role},
};

/// `a.then(f).then(g).catch(h)`: the first promise, what is given to `then`, and to a `catch` at the end.
struct Chain {
    promise: Id,
    then: Vec<Id>,
    caught: Option<Id>,
}

fn chain(code: &Code, value: Id) -> Option<Chain> {
    let syntax = &code.syntax;
    let link = |id: Id| {
        let callee = syntax.child(id, Role::Callee)?;
        let name = code.of(syntax.child(callee, Role::Name)?);
        let mut arguments = syntax.all(id, Role::Argument);
        let only = arguments.next().filter(|_| arguments.next().is_none())?;
        let is_one = syntax.kind(id) == Kind::Call
            && syntax.kind(callee) == Kind::Member
            && !code.of(callee)[syntax.range(syntax.child(callee, Role::Object)?).len()..]
                .contains('?');
        let object = syntax.child(callee, Role::Object).filter(|_| is_one)?;
        Some((name, without_parentheses(code, only), object))
    };
    let (mut then, mut caught, mut at) = (Vec::new(), None, value);
    while let Some((name, given, object)) = link(at) {
        match name {
            "then" => then.push(given),
            // Another one would catch only what is before it.
            "catch" if at == value => caught = Some(given),
            "catch" | "finally" => return None,
            _ => break,
        }
        at = object;
    }
    then.reverse();
    (!then.is_empty()).then_some(Chain {
        promise: at,
        then,
        caught,
    })
}

/// What the lines do so far, and what they end with.
struct Written<'a> {
    here: &'a Here<'a>,
    /// The names that are declared by the lines.
    names: Vec<String>,
    lines: Vec<String>,
    indent: String,
}

/// What a function gives: an expression, as the text has it, or nothing.
type Given = Option<(Id, String)>;

impl Written<'_> {
    /// The statements of a function that is called with `given`. A `return` before its end cannot be done.
    fn called(&mut self, function: Id, given: &str, is_caught: bool) -> Option<Given> {
        let (code, syntax) = (self.here.code, &self.here.code.syntax);
        let end = self.here.end();
        let is_a_function = matches!(syntax.kind(function), Kind::Arrow | Kind::Function);
        let is_a_name = matches!(syntax.kind(function), Kind::Name | Kind::Member);
        if !is_a_function {
            return is_a_name.then(|| Some((function, format!("{}({given})", code.of(function)))));
        }
        let mut inside = syntax.inside(function);
        let says_this = inside
            .any(|id| code.of_the_function(id) == Some(true) && code.owner(id, true) == function);
        if says_this && syntax.kind(function) == Kind::Function {
            return None;
        }
        let parameters = syntax.child(function, Role::Parameters)?;
        let mut parameters = syntax.all(parameters, Role::Item);
        let parameter = parameters.next();
        if parameters.next().is_some() {
            return None;
        }
        match parameter {
            Some(parameter) => {
                let name = syntax.child(parameter, Role::Name)?;
                let is_plain = syntax.child(parameter, Role::Value).is_none()
                    && !syntax.has_word(&code.text, parameter, "...");
                if !is_plain {
                    return None;
                }
                if !is_caught {
                    self.declares(name, function)?;
                    self.lines
                        .push(format!("const {} = {given}{end}", code.of(name)));
                }
            }
            None if !is_caught => self.lines.push(format!("{given}{end}")),
            None => {}
        }
        let body = syntax.child(function, Role::Body)?;
        if syntax.kind(body) != Kind::Block {
            let value = without_parentheses(code, body);
            return Some(Some((
                value,
                self.here.lines(syntax.range(value), &self.indent),
            )));
        }
        let items: Vec<Id> = syntax.all(body, Role::Item).collect();
        let last = items.last().copied();
        let last = last.filter(|last| syntax.kind(*last) == Kind::Return);
        let mut returns = syntax.inside(body).filter(|id| {
            syntax.kind(*id) == Kind::Return && syntax.function_of(*id) == Some(function)
        });
        if returns.any(|id| Some(id) != last) {
            return None;
        }
        if !is_caught {
            for (_, declaration) in code.names.declarations() {
                if declaration.scope == body {
                    self.declares(declaration.name, function)?;
                }
            }
        }
        if let Some(inside) = self.here.inside_of(body) {
            let end = last.map_or(inside.end, |last| code.start_with_comments(last));
            let range = inside.start..inside.start.max(end);
            let text = code.text[range.clone()].trim_end().len();
            if text > 0 {
                let range = range.start..range.start + text;
                self.lines.push(self.here.lines(range, &self.indent));
            }
            let has_a_comment = last.is_some_and(|last| {
                self.here.has_comments(end..syntax.range(last).start)
                    || self.here.has_comments(syntax.range(last).end..inside.end)
            });
            if has_a_comment {
                return None;
            }
        }
        let value = last.and_then(|last| syntax.child(last, Role::Value));
        Some(value.map(|value| (value, self.here.lines(syntax.range(value), &self.indent))))
    }

    /// A name that comes out of its function: nothing there may have the same.
    fn declares(&mut self, name: Id, function: Id) -> Option<()> {
        let (code, syntax) = (self.here.code, &self.here.code.syntax);
        let around = syntax.parent(function)?;
        let names = syntax
            .inside(name)
            .filter(|id| syntax.kind(*id) == Kind::Binding);
        for name in names {
            let word = code.of(name);
            let is_known = code.names.known_at(syntax, around, word).is_some();
            if is_known || self.names.iter().any(|other| other == word) {
                return None;
            }
            self.names.push(word.to_owned());
        }
        Some(())
    }
}

/// `return a().then((b) => b.c);` becomes `const b = await a(); return b.c;`, and a `.catch` at the end a `try`.
pub fn to_await(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    // The statement, or the body of an arrow function, that is the promise and nothing else.
    let promise = |id: Id| {
        let value = match syntax.kind(id) {
            Kind::Return => syntax.child(id, Role::Value)?,
            Kind::ExpressionStatement => {
                let value = syntax.child(id, Role::Value)?;
                let is_awaited = syntax.kind(value) == Kind::Await;
                syntax.child(value, Role::Value).filter(|_| is_awaited)?
            }
            Kind::Arrow => {
                let body = syntax.child(id, Role::Body)?;
                (syntax.kind(body) != Kind::Block).then_some(body)?
            }
            _ => return None,
        };
        chain(code, without_parentheses(code, value))
    };
    let place = here.find(|id| promise(id).is_some())?;
    let found = promise(place)?;
    let is_an_arrow = syntax.kind(place) == Kind::Arrow;
    let returns = syntax.kind(place) != Kind::ExpressionStatement;
    let function = match is_an_arrow {
        true => place,
        false => syntax.function_of(place)?,
    };
    let is_async = syntax.has_word(&code.text, function, "async");
    if !is_an_arrow && syntax.role(place) != Role::Item {
        return None;
    }
    let indent = here.indentation_of(place);
    let outer = match is_an_arrow {
        true => here.deeper(indent),
        false => indent.to_owned(),
    };
    let mut written = Written {
        here,
        names: Vec::new(),
        lines: Vec::new(),
        indent: match found.caught {
            Some(_) => here.deeper(&outer),
            None => outer.clone(),
        },
    };
    let end = here.end();
    let promise = here.lines(syntax.range(found.promise), &written.indent);
    let mut given: Given = Some((found.promise, promise));
    for function in &found.then {
        let waits = match given {
            Some((value, text)) => awaited(code, value, text),
            None => "undefined".to_owned(),
        };
        given = written.called(*function, &waits, false)?;
    }
    let is_caught = found.caught.is_some();
    let last = |given: Given, is_caught: bool| match (given, returns) {
        // Only what is awaited in the `try` is caught by it.
        (Some((value, text)), true) if is_caught => {
            Some(format!("return {}{end}", awaited(code, value, text)))
        }
        (Some((_, text)), true) => Some(format!("return {text}{end}")),
        (Some((value, text)), false) => Some(format!("{}{end}", awaited(code, value, text))),
        (None, _) => None,
    };
    let has_a_value = given.is_some();
    written.lines.extend(last(given, is_caught));
    let list = syntax.parent(place).filter(|_| !is_an_arrow);
    let is_the_end = list.is_none_or(|list| {
        syntax.role(list) == Role::Body && syntax.all(list, Role::Item).last() == Some(place)
    });
    // What is behind it was never done.
    if returns && is_caught && !is_the_end {
        return None;
    }
    if returns && !has_a_value && !is_the_end {
        written.lines.push(format!("return{end}"));
    }
    let mut lines = written.lines;
    if let Some(function) = found.caught {
        let mut handler = Written {
            here,
            names: Vec::new(),
            lines: Vec::new(),
            indent: here.deeper(&outer),
        };
        let parameter = syntax.child(function, Role::Parameters);
        let parameter = parameter.and_then(|all| syntax.child(all, Role::Item));
        let name = parameter.and_then(|parameter| syntax.child(parameter, Role::Name));
        let is_a_name = matches!(syntax.kind(function), Kind::Name | Kind::Member);
        let own = match name {
            Some(name) => code.of(name).to_owned(),
            None => code.free_name("error", function),
        };
        let given = handler.called(function, &own, true)?;
        // Nobody asks what it gives; a `return` would leave the function around.
        handler.lines.extend(match returns {
            true => last(given, false),
            false => given.map(|(_, text)| format!("{text}{end}")),
        });
        let head = match name.is_some() || is_a_name {
            true => format!("catch ({own})"),
            false => "catch".to_owned(),
        };
        let block = |lines: Vec<String>| {
            let inner = format!("\n{}", here.deeper(&outer));
            match lines.is_empty() {
                true => "{}".to_owned(),
                false => format!("{{{inner}{}\n{outer}}}", lines.join(&inner)),
            }
        };
        lines = vec![format!(
            "try {} {head} {}",
            block(lines),
            block(handler.lines)
        )];
    }
    let text = lines.join(&format!("\n{outer}"));
    let mut draft = Draft::default();
    if !is_async {
        let at = becomes_async(code, function)?;
        draft.put(at..at, "async ");
    }
    match is_an_arrow {
        true => {
            let body = syntax.child(place, Role::Body)?;
            draft.put(syntax.range(body), here.in_braces(&text, indent));
        }
        false => draft.put(syntax.range(place), text),
    }
    offer(t!("editor.refactor.intentions.to_await"), draft)
}
