//! An expression in the place of another one (N48, docs/decisions/0187): whether it needs parentheses there, and whether it
//! still says the same.

use super::{
    code::{Code, Refused},
    expressions::without_parentheses,
};
use crate::editor::syntax::{Id, Kind, Role, strength};

/// How strongly the parts of an expression hold together: a place that needs more puts parentheses around it.
const SEQUENCE: u8 = 0;
const ASSIGNMENT: u8 = 1;
const CONDITIONAL: u8 = 2;
/// The operators between two values are from here on, by their own strength.
const BINARY: u8 = 3;
const UNARY: u8 = 16;
const UPDATE: u8 = 17;
const CHAIN: u8 = 18;
const CREATED: u8 = 19;
const WHOLE: u8 = 20;

fn of_an_operator(operator: &str) -> u8 {
    BINARY + strength(operator).unwrap_or_default()
}

/// How strongly an expression holds together.
fn strength_of(code: &Code, id: Id) -> u8 {
    let syntax = &code.syntax;
    match syntax.kind(id) {
        Kind::Sequence => SEQUENCE,
        Kind::Assignment | Kind::Arrow | Kind::Yield => ASSIGNMENT,
        Kind::Conditional => CONDITIONAL,
        Kind::Binary => of_an_operator(syntax.operator(&code.text, id)),
        Kind::Cast => match syntax.operator(&code.text, id) {
            "" => UNARY,
            operator => of_an_operator(operator),
        },
        Kind::Unary | Kind::Await => UNARY,
        Kind::Update => UPDATE,
        Kind::Member
        | Kind::Index
        | Kind::Call
        | Kind::New
        | Kind::NonNull
        | Kind::TaggedTemplate => CHAIN,
        _ => WHOLE,
    }
}

/// How strongly what stands in a place has to hold together.
fn needed(code: &Code, place: Id) -> u8 {
    let syntax = &code.syntax;
    let Some(around) = syntax.parent(place) else {
        return SEQUENCE;
    };
    let operator = syntax.operator(&code.text, around);
    match (syntax.kind(around), syntax.role(place)) {
        (Kind::Member | Kind::Index, Role::Object)
        | (Kind::NonNull, _)
        | (Kind::Call | Kind::TaggedTemplate, Role::Callee)
        | (Kind::Class, Role::Extends) => CHAIN,
        (Kind::New, Role::Callee) => CREATED,
        (Kind::Unary | Kind::Await, _) => UNARY,
        (Kind::Update, _) => CHAIN,
        (Kind::Binary, Role::Left) if operator == "**" => UPDATE,
        (Kind::Binary, Role::Right) if operator != "**" => of_an_operator(operator) + 1,
        (Kind::Binary, _) => of_an_operator(operator),
        (Kind::Cast, Role::Value) if operator.is_empty() => UNARY,
        (Kind::Cast, Role::Value) => of_an_operator(operator),
        (Kind::Conditional, Role::Test) => BINARY,
        (Kind::Template | Kind::Parenthesized | Kind::Hole | Kind::ExpressionStatement, _)
        | (Kind::Index, _)
        | (Kind::Return | Kind::Throw | Kind::If | Kind::While | Kind::DoWhile, _)
        | (Kind::Switch | Kind::Case | Kind::For | Kind::Attribute | Kind::Sequence, _) => SEQUENCE,
        _ => ASSIGNMENT,
    }
}

/// Whether an arrow function can stand in the place of an expression without parentheses.
pub fn holds_an_arrow(code: &Code, place: Id) -> bool {
    needed(code, place) <= ASSIGNMENT
}

/// What an expression comes beside.
#[derive(Clone, Copy, Debug)]
pub enum Beside {
    Operator(&'static str),
    /// `!`.
    Not,
    /// `.a`, which a number would take for its own.
    Dot,
}

/// The text of an expression beside something new, in the parentheses that it needs there.
pub fn beside(code: &Code, id: Id, what: Beside) -> String {
    let id = without_parentheses(code, id);
    let own = strength_of(code, id);
    let is_weak = match what {
        Beside::Operator(operator) => own < of_an_operator(operator),
        Beside::Not => own < UNARY,
        Beside::Dot => own < CHAIN || code.syntax.kind(id) == Kind::Number,
    };
    let text = code.of(id);
    match is_weak {
        true => format!("({text})"),
        false => text.to_owned(),
    }
}

/// Whether a place is where a `{` or a `function` would be read as something else: a block, a declaration.
fn begins_a_statement(code: &Code, place: Id) -> bool {
    let syntax = &code.syntax;
    let start = syntax.range(place).start;
    let around = syntax
        .from(place)
        .take_while(|id| syntax.range(*id).start == start);
    let mut around = around.filter_map(|id| Some((id, syntax.parent(id)?)));
    around.any(|(id, around)| {
        matches!(
            (syntax.kind(around), syntax.role(id)),
            (Kind::ExpressionStatement | Kind::ExportValue, _) | (Kind::Arrow, Role::Body)
        )
    })
}

/// `text`, which is what `value` says, as it stands in the place of an expression. Without a value it is one word.
pub fn placed(code: &Code, place: Id, value: Option<Id>, text: String) -> String {
    let syntax = &code.syntax;
    let around = syntax.parent(place);
    if around.map(|around| syntax.kind(around)) == Some(Kind::Shorthand) {
        return format!("{}: {text}", code.of(place));
    }
    let Some(value) = value else {
        return text;
    };
    let before = code.text[..syntax.range(place).start].chars().next_back();
    let first = text.chars().next();
    // `a - -1`, not `a --1`.
    let is_a_sign = first.is_some_and(|first| matches!(first, '+' | '-')) && first == before;
    let word = text.split(|letter: char| !letter.is_alphanumeric()).next();
    let opens = first == Some('{') || matches!(word, Some("function" | "class" | "async" | "let"));
    let operator = |id: Id| match syntax.kind(id) {
        Kind::Binary => syntax.operator(&code.text, id),
        _ => "",
    };
    let own = operator(value);
    let of_the_place = around.map_or("", operator);
    let is_and_or = |operator: &str| matches!(operator, "&&" | "||");
    let is_a_mix = own == "??" && is_and_or(of_the_place) || is_and_or(own) && of_the_place == "??";
    // `a && (b && c)` is the same without them.
    let goes_on = own == of_the_place && (is_and_or(own) || own == "??");
    let is_a_number = syntax.kind(value) == Kind::Number && syntax.role(place) == Role::Object;
    let is_weak = strength_of(code, value) < needed(code, place) && !goes_on;
    match is_weak
        || is_a_sign
        || is_a_mix
        || is_a_number
        || opens && begins_a_statement(code, place)
    {
        true => format!("({text})"),
        false => text,
    }
}

/// `await` before what a function that is `async` returns: it may be another promise.
pub fn awaited(code: &Code, value: Id, text: String) -> String {
    match strength_of(code, value) < UNARY {
        true => format!("await ({text})"),
        false => format!("await {text}"),
    }
}

/// Whether everything that a node says is the same at another place: no name is another one there.
pub fn says_the_same_at(code: &Code, id: Id, place: Id) -> Result<(), Refused> {
    let (syntax, names) = (&code.syntax, &code.names);
    let another = |word: &str| Err(Refused::IsAnotherThere(word.to_owned()));
    for inside in syntax.inside(id) {
        if let Some(of_this) = code.of_the_function(inside) {
            let owner = code.owner(inside, of_this);
            if !syntax.is_in(owner, id) && owner != code.owner(place, of_this) {
                return another(match syntax.kind(inside) {
                    Kind::Await => "await",
                    Kind::Yield => "yield",
                    _ => code.of(inside),
                });
            }
        }
        let name = code.of(inside);
        let there = match syntax.kind(inside) {
            Kind::Name => names.known_at(syntax, place, name),
            Kind::TypeReference => names.known_type_at(syntax, place, name),
            _ => continue,
        };
        let declared = names.declared(inside);
        let is_its_own = declared.is_some_and(|of| syntax.is_in(names.declaration(of).name, id));
        if !is_its_own && there != declared {
            return another(name);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(code: &Code, text: &str) -> std::ops::Range<usize> {
        let at = code.text.find(text).unwrap();
        at..at + text.len()
    }

    fn node(code: &Code, text: &str) -> Id {
        let innermost = code.syntax.at(&text_of(code, text));
        // The widest one with this text.
        let same = code.syntax.from(innermost);
        let same = same.take_while(|id| code.of(*id) == text);
        same.last().unwrap()
    }

    /// `x` in `around` with `value` in its place.
    fn with(value: &str, around: &str) -> String {
        let text = format!("{around};\nconst y = ({value});\n");
        let code = Code::read("typescript", text.into()).unwrap();
        let at = text_of(&code, "x");
        let (place, declared) = (code.syntax.at(&at), node(&code, value));
        let declared = code.syntax.bare(declared);
        let said = placed(&code, place, Some(declared), value.to_owned());
        around.replacen('x', &said, 1)
    }

    #[test]
    fn n48_an_expression_has_parentheses_where_it_needs_them() {
        for (value, around, expected) in [
            ("1 + 2", "x * 3", "(1 + 2) * 3"),
            ("1 * 2", "x + 3", "1 * 2 + 3"),
            ("1 - 2", "3 - x", "3 - (1 - 2)"),
            ("1 - 2", "x - 3", "1 - 2 - 3"),
            ("a && b", "c && x", "c && a && b"),
            ("a || b", "x ?? c", "(a || b) ?? c"),
            ("a ?? b", "f(x)", "f(a ?? b)"),
            ("a, b", "f(x)", "f((a, b))"),
            ("() => 1", "x()", "(() => 1)()"),
            ("() => 1", "f(x)", "f(() => 1)"),
            ("await a", "x.b", "(await a).b"),
            ("a as B", "x.b", "(a as B).b"),
            ("-1", "a -x", "a -(-1)"),
            ("-1", "x ** 2", "(-1) ** 2"),
            ("1", "x.toFixed()", "(1).toFixed()"),
            ("{ a: 1 }", "x.a", "({ a: 1 }).a"),
            ("{ a: 1 }", "f(x.a)", "f({ a: 1 }.a)"),
            ("a ? b : c", "x ? 1 : 2", "(a ? b : c) ? 1 : 2"),
            ("a ? b : c", "y = x", "y = a ? b : c"),
            ("a + b", "!x", "!(a + b)"),
            ("a.b", "f({ x })", "f({ x: a.b })"),
            ("a + b", "`${x}`", "`${a + b}`"),
        ] {
            assert_eq!(with(value, around), expected);
        }
    }

    #[test]
    fn n48_a_name_can_be_another_one_at_the_place() {
        let text = "const a = 1;\nf(a + this.b);\nfunction g(a) { x; }\ng(() => { y; });\n";
        let code = Code::read("typescript", text.into()).unwrap();
        let value = node(&code, "a + this.b");
        let at = |name: &str| says_the_same_at(&code, value, node(&code, name));
        assert_eq!(at("x"), Err(Refused::IsAnotherThere("a".into())));
        assert_eq!(at("y"), Ok(()), "an arrow function has no this of its own");
        let this = node(&code, "this.b");
        assert_eq!(
            says_the_same_at(&code, this, node(&code, "x")),
            Err(Refused::IsAnotherThere("this".into()))
        );
    }
}
