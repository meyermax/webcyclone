//! Smart Step Into (R22, RN-55, docs/decisions/0203): the calls of the statement where the program stands, of which the
//! person chooses the one to go into, and the functions that the statement gives to others.

use webcyclone_core::api::text::Position;

use crate::editor::{
    syntax::{Id, Kind, Role, Syntax},
    text::{offset, position},
};

/// So much of the code of a call is in its title.
const TITLE: usize = 60;

/// Where a step may go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    /// `cart.total(…)`.
    pub title: String,
    /// The name that is called, or the first statement of the function.
    pub at: Position,
    /// The end of the call; `None`: it is a function that somebody else calls, the program runs to it.
    pub end: Option<Position>,
}

/// The goals of the statement at a place, in the order of the text.
pub fn goals(language: &str, text: &str, at: Position) -> Vec<Goal> {
    let Some(syntax) = Syntax::of(language, text) else {
        return Vec::new();
    };
    // A map may lead to the line only.
    let place = offset(text, at);
    let blanks = text[place..].len() - text[place..].trim_start_matches([' ', '\t']).len();
    let place = place + blanks;
    let here = syntax.at(&(place..place));
    let function = match syntax.kind(here).is_a_function() {
        true => Some(here),
        false => syntax.function_of(here),
    };
    let Some(statement) = syntax.statement_of(here) else {
        return Vec::new();
    };
    let whole = syntax.range(statement);
    // The body of a loop has statements of its own.
    let has_a_body = syntax
        .inside(statement)
        .skip(1)
        .any(|id| syntax.is_a_statement(id) && syntax.function_of(id) == function);
    let line_end = text[place..]
        .find('\n')
        .map_or(text.len(), |end| place + end);
    let end = if has_a_body {
        line_end.min(whole.end)
    } else {
        whole.end
    };
    let nodes = syntax.inside(statement);
    let mut goals: Vec<(usize, Goal)> = nodes
        .filter(|id| syntax.function_of(*id) == function)
        .filter_map(|id| goal(&syntax, text, id))
        .filter(|(start, _)| (whole.start..end).contains(start))
        .collect();
    goals.sort_by_key(|(start, _)| *start);
    goals.into_iter().map(|(_, goal)| goal).collect()
}

/// The functions inside of a line whose first statement is in it too: a breakpoint of the line is not one of theirs (RN-40).
pub fn functions(language: &str, text: &str, line: u32) -> Vec<Goal> {
    let Some(syntax) = Syntax::of(language, text) else {
        return Vec::new();
    };
    let start = offset(text, Position::new(line, 0));
    let end = text[start..]
        .find('\n')
        .map_or(text.len(), |end| start + end);
    let nodes = syntax.inside(syntax.root());
    let nodes = nodes.filter(|id| (start..end).contains(&syntax.range(*id).start));
    let goals = nodes.filter_map(|id| goal(&syntax, text, id));
    let goals = goals.map(|(_, goal)| goal);
    goals
        .filter(|goal| goal.end.is_none() && goal.at.line == line)
        .collect()
}

fn goal(syntax: &Syntax, text: &str, id: Id) -> Option<(usize, Goal)> {
    let range = syntax.range(id);
    let title = |code: &str| {
        let code = code.split_whitespace().collect::<Vec<_>>().join(" ");
        match code.char_indices().nth(TITLE) {
            Some((end, _)) => format!("{}…", &code[..end]),
            None => code,
        }
    };
    match syntax.kind(id) {
        Kind::Call => {
            let callee = syntax.child(id, Role::Callee)?;
            let name = match syntax.kind(callee) {
                Kind::Name => callee,
                Kind::Member => syntax.child(callee, Role::Name)?,
                // What is no name has no place that the inspector and the text agree on.
                _ => return None,
            };
            let start = syntax.range(name).start;
            let goal = Goal {
                title: format!("{}(…)", title(syntax.text(text, callee))),
                at: position(text, start),
                end: Some(position(text, range.end)),
            };
            Some((start, goal))
        }
        Kind::New => {
            let callee = syntax.child(id, Role::Callee)?;
            let goal = Goal {
                title: format!("new {}(…)", title(syntax.text(text, callee))),
                at: position(text, range.start),
                end: Some(position(text, range.end)),
            };
            Some((range.start, goal))
        }
        Kind::Arrow => {
            let body = syntax.child(id, Role::Body)?;
            let first = match syntax.kind(body) {
                Kind::Block => syntax.children(body).first().copied()?,
                _ => body,
            };
            let parameters = syntax.child(id, Role::Parameters)?;
            let goal = Goal {
                title: format!("{} => …", title(syntax.text(text, parameters))),
                at: position(text, syntax.range(first).start),
                end: None,
            };
            Some((range.start, goal))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The titles of the goals at `|`, with the places that they lead to.
    fn said(code: &str) -> Vec<String> {
        let place = code.find('|').expect("a place");
        let text = code.replacen('|', "", 1);
        let goals = goals("typescript", &text, position(&text, place)).into_iter();
        goals
            .map(|goal| {
                let at = offset(&text, goal.at);
                let rest: String = text[at..].chars().take(4).collect();
                format!("{} at {rest}", goal.title)
            })
            .collect()
    }

    /// R22, RN-55: every call of the statement, from the left; the ones in a function of it are of that function.
    #[test]
    fn r22_rn55_the_calls_of_a_statement() {
        let code = "function run(o: O) {
  |const r = add(add(1, 2), o.g!.f(3)) + new K(5).q +
    list.map((x) => { deep(x); }).length;
  other();
}";
        let expected = [
            "add(…) at add(",
            "add(…) at add(",
            "o.g!.f(…) at f(3)",
            "new K(…) at new ",
            "list.map(…) at map(",
            "(x) => … at deep",
        ];
        assert_eq!(said(code), expected);
        assert_eq!(said("|a.b;\nf();"), [""; 0]);
        assert_eq!(said("return_(|);"), ["return_(…) at retu"]);
        assert_eq!(said("function f() {\n|  g();\n}"), ["g(…) at g();"]);
    }

    /// R22, RN-40: the functions that begin and are worked out within the line.
    #[test]
    fn r22_rn40_the_functions_of_a_line() {
        let code = "a.map((x) => x + 1).filter(y => { return y; });\nb.each((z) => {\n  z();\n});";
        let said = |line: u32| -> Vec<(String, u32)> {
            let all = functions("typescript", code, line).into_iter();
            all.map(|goal| (goal.title, goal.at.character)).collect()
        };
        let first = [("(x) => …".to_owned(), 13), ("y => …".to_owned(), 34)];
        assert_eq!(said(0), first);
        assert_eq!(said(1), [], "its lines have breakpoints of their own");
        assert_eq!(said(2), []);
    }

    /// The head of a loop is a line of its own, and so is the function that a library calls.
    #[test]
    fn r22_rn55_the_head_of_a_loop() {
        let code = "for (const a of |list(b())) {\n  inside(a);\n}\nafter();";
        assert_eq!(said(code), ["list(…) at list", "b(…) at b())"]);
        let code = "on('x', () => |first(second()));";
        assert_eq!(said(code), ["first(…) at firs", "second(…) at seco"]);
        assert_eq!(goals("plaintext", "f()", Position::new(0, 0)), []);
    }
}
