//! What is made of a name nobody declares (N15, docs/decisions/0183): how it is used says what it may be, what its
//! parameters are and what it gives. The types that the text does not say are asked of the provider.

use std::ops::Range;

use super::class::{Class, Place, Style};
use crate::editor::{
    structure::{Kind, ScopeKind, Separated, Structure},
    templates::{member::parts, scan},
    typing::change::{Edit, line_end},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Function,
    Variable,
    Parameter,
    Class,
    Interface,
    Method,
    Field,
}

/// The type of an expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    Known(String),
    /// What the provider says of the name there, or of what a call of it gives.
    Asked {
        at: usize,
        is_called: bool,
    },
    Unknown,
}

/// A parameter of what is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub typed: Typed,
}

/// What the place of an expression expects of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expected {
    pub typed: Typed,
    pub is_awaited: bool,
}

/// A name nobody declares, as the code uses it.
#[derive(Debug)]
pub struct Usage<'a> {
    text: &'a str,
    structure: Structure,
    pub name: &'a str,
    pub range: Range<usize>,
    /// The expression before the dot.
    pub receiver: Option<Range<usize>>,
    /// The parentheses of its call.
    call: Option<Range<usize>>,
    /// With its receiver and its call.
    whole: Range<usize>,
    is_new: bool,
    is_type: bool,
}

/// The words of a type or of a class before a name.
const BEFORE_A_TYPE: [&str; 5] = ["as", "is", "keyof", "implements", "satisfies"];

impl<'a> Usage<'a> {
    pub fn at(text: &'a str, language: &str, name: Range<usize>) -> Option<Self> {
        let is_a_name = scan::name_start(text, name.end) == name.start
            && scan::name_end(text, name.start) == name.end
            && !name.is_empty();
        if !is_a_name || !language.starts_with(['t', 'j']) {
            return None;
        }
        let structure = Structure::of(language, text);
        let before = text[..name.start].trim_end();
        let is_a_tag = language.ends_with("react")
            && (before.ends_with("</")
                || before.ends_with('<')
                    && !before[..before.len() - 1].ends_with(scan::is_part_of_a_name));
        if before.ends_with('@') || is_a_tag {
            return None; // a decorator, a component
        }
        let is_a_member = before.ends_with('.') && !before.ends_with("..");
        let receiver = is_a_member.then(|| {
            let dot = before[..before.len() - 1].trim_end_matches('?');
            scan::chain(text, dot.trim_end().len())
        });
        let receiver = match receiver {
            Some(None) => return None,
            receiver => receiver.flatten(),
        };
        // What is awaited is the whole.
        let receiver = receiver.map(|it| {
            let bare = text[it.clone()].strip_prefix("await").map(str::trim_start);
            it.end - bare.map_or(it.len(), str::len)..it.end
        });
        let open = scan::trimmed(text, name.end);
        let call = (text[open..].starts_with('(') && !text[name.end..open].contains('\n'))
            .then(|| scan::find(text, open + 1, b")"))
            .flatten()
            .map(|(_, close)| open..close + 1);
        let start = receiver.as_ref().map_or(name.start, |it| it.start);
        let word = word_before(text, start);
        let end = call.as_ref().map_or(name.end, |call| call.end);
        let mut usage = Self {
            text,
            name: &text[name.clone()],
            receiver,
            call,
            whole: start..end,
            is_new: word == "new",
            is_type: false,
            range: name,
            structure,
        };
        usage.is_type = usage.is_a_type();
        Some(usage)
    }

    fn is_a_type(&self) -> bool {
        let before = self.text[..self.range.start].trim_end();
        if self.receiver.is_some() || self.call.is_some() || self.is_new {
            return false;
        }
        let word = word_before(self.text, self.range.start);
        if BEFORE_A_TYPE.contains(&word) || word == "extends" {
            return true;
        }
        match before.chars().next_back() {
            Some('<') => true,
            Some('|') => !before.ends_with("||"),
            Some('&') => !before.ends_with("&&"),
            Some(':') => {
                let node = self.structure.around(&self.range);
                let is_an_object = node.is_some_and(|node| {
                    self.structure.nodes()[node].kind == Kind::Braces
                        && self.structure.separated(self.text, Some(node))
                            == Some(Separated::ByCommas)
                });
                let line = before.rfind(['\n', ';', '{', '}']).map_or(0, |at| at + 1);
                !is_an_object
                    && !before[line..].contains(" ? ")
                    && !before[line..].contains("case ")
            }
            _ => false,
        }
    }

    /// What may be made of it, the likely one first.
    pub fn offers(&self) -> Vec<What> {
        let is_upper = self.name.starts_with(char::is_uppercase);
        if self.receiver.is_some() {
            return match self.call {
                Some(_) => vec![What::Method],
                None => vec![What::Field, What::Method],
            };
        }
        if self.is_new || word_before(self.text, self.range.start) == "extends" {
            return vec![What::Class];
        }
        if self.is_type {
            return vec![What::Interface, What::Class];
        }
        if self.call.is_some() {
            return vec![What::Function];
        }
        let mut offers = match is_upper {
            true => vec![What::Class, What::Variable],
            false => vec![What::Variable, What::Function],
        };
        if self.is_assigned() {
            offers.truncate(1);
        }
        if self.parameters_around().is_some() {
            offers.push(What::Parameter);
        }
        offers
    }

    /// Whether the expression before the dot is the object of the class.
    pub fn is_of_this(&self) -> bool {
        let receiver = self.receiver.as_ref();
        receiver.is_some_and(|receiver| &self.text[receiver.clone()] == "this")
    }

    /// `name = value;`.
    fn is_assigned(&self) -> bool {
        let after = self.text[self.whole.end..].trim_start();
        after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>")
    }

    /// The parameters that the arguments of the call are for.
    pub fn parameters(&self) -> Vec<Parameter> {
        let Some(call) = &self.call else {
            return Vec::new();
        };
        let inside = &self.text[call.start + 1..call.end - 1];
        let mut parameters: Vec<Parameter> = Vec::new();
        for part in parts(inside) {
            let start = part.as_ptr() as usize - self.text.as_ptr() as usize;
            let start = start + part.len() - part.trim_start().len();
            let argument = start..start + part.trim().len();
            let name = name_of(&self.text[argument.clone()]);
            let is_known = |name: &str| parameters.iter().any(|known| known.name == name);
            let name = match is_known(&name) {
                false => name,
                true => (2..)
                    .map(|nth| format!("{name}{nth}"))
                    .find(|name| !is_known(name))
                    .unwrap_or(name),
            };
            parameters.push(Parameter {
                name,
                typed: type_of(self.text, argument),
            });
        }
        parameters
    }

    /// What its place expects of it.
    pub fn expected(&self) -> Expected {
        let text = self.text;
        let mut start = self.whole.start;
        let is_awaited = word_before(text, start) == "await";
        if is_awaited {
            start = text[..start].trim_end().len() - "await".len();
        }
        let expected = |typed| Expected { typed, is_awaited };
        let before = text[..start].trim_end();
        let after = text[self.whole.end..].trim_start();
        if self.is_assigned() {
            let value = self.whole.end + text[self.whole.end..].find('=').unwrap_or(0) + 1;
            let value = value + text[value..].len() - text[value..].trim_start().len();
            let end = scan::find(text, value, b";\n").map_or(text.len(), |(_, at)| at);
            return expected(type_of(text, value..end.max(value)));
        }
        if word_before(text, start) == "return" {
            let result = self.result_around();
            // What is awaited is wrapped again by who writes it.
            let bare = result.map(|result| match is_awaited {
                true => result
                    .strip_prefix("Promise<")
                    .and_then(|result| result.strip_suffix('>'))
                    .unwrap_or(result),
                false => result,
            });
            return expected(bare.map_or(Typed::Unknown, |it| Typed::Known(one_line(it))));
        }
        let boolean = || expected(Typed::Known("boolean".into()));
        if before.ends_with('!') && !after.starts_with('.') {
            return boolean();
        }
        if before.ends_with('(') && after.starts_with(')') {
            let word = word_before(text, before.len() - 1);
            if matches!(word, "if" | "while") {
                return boolean();
            }
        }
        if before.ends_with('=') && !before.ends_with("==") && is_the_end(after) {
            let target = before[..before.len() - 1].trim_end();
            let line = target.rfind(['\n', ';', '{', '}']).map_or(0, |at| at + 1);
            let declared = target[line..].find(": ").map(|at| line + at + 2);
            return expected(match declared {
                Some(at) => Typed::Known(one_line(&target[at..])),
                None if ["const", "let", "var"]
                    .contains(&target[line..].split_whitespace().next().unwrap_or_default()) =>
                {
                    Typed::Unknown
                }
                None => Typed::Asked {
                    at: scan::name_start(text, target.len()),
                    is_called: false,
                },
            });
        }
        let is_a_statement = before.is_empty()
            || before.ends_with([';', '{', '}'])
            || text[before.len()..start].contains('\n') && !before.ends_with(['=', '(', ',', ':']);
        if is_a_statement && self.call.is_some() && is_the_end(after) {
            return expected(Typed::Known("void".into()));
        }
        expected(Typed::Unknown)
    }

    /// The function around it that has a block: its node.
    fn function_around(&self) -> Option<usize> {
        let scopes = self.structure.scopes_around(self.text, self.range.start);
        let mut functions = scopes.into_iter().rev();
        functions
            .find(|scope| scope.kind == ScopeKind::Function)
            .map(|scope| scope.node)
    }

    /// The parentheses of the parameters of the function around it, and what is between them and the block.
    fn parameters_around(&self) -> Option<(Range<usize>, Range<usize>)> {
        let node = self.function_around()?;
        let parent = self.structure.parent(node);
        let open = self.structure.nodes()[node].range().start;
        let nodes = (0..node).rev();
        let mut beside = nodes.filter(|at| self.structure.parent(*at) == parent);
        beside.find_map(|at| {
            let it = &self.structure.nodes()[at];
            let behind = it.range().end..open;
            let words = self.text[behind.clone()].trim();
            let is_of_the_block = words.is_empty()
                || words == "=>"
                || words.starts_with(':')
                    && (words.ends_with("=>") || !words.contains("=>"))
                    && !words.contains(';');
            (it.kind == Kind::Parentheses && is_of_the_block).then(|| (it.range(), behind))
        })
    }

    /// The type that the function around it says it returns.
    fn result_around(&self) -> Option<&'a str> {
        let (_, behind) = self.parameters_around()?;
        let result = self.text[behind].trim().strip_prefix(':')?;
        Some(result.trim_end_matches("=>").trim())
    }

    /// The statement of the innermost block it is in, or of the whole text.
    fn statement(&self, is_outermost: bool) -> Option<Range<usize>> {
        let mut nodes = vec![None];
        let mut at = self.structure.around(&self.range);
        while let Some(node) = at {
            nodes.insert(nodes.len() - 1, Some(node));
            at = self.structure.parent(node);
        }
        if is_outermost {
            nodes = vec![None];
        }
        nodes.into_iter().find_map(|node| {
            let is_a_block = node.is_none_or(|node| {
                let scope = self.structure.scope_of(self.text, node);
                let is_of_members = scope.is_some_and(|scope| scope.kind != ScopeKind::Function);
                self.structure.nodes()[node].kind == Kind::Braces && !is_of_members
            });
            let separated = self.structure.separated(self.text, node);
            if !is_a_block || separated != Some(Separated::AsStatements) {
                return None;
            }
            let statements = self.structure.parts(self.text, node).into_iter();
            let mut around = statements.filter(|statement| {
                statement.range.start <= self.range.start && self.range.end <= statement.range.end
            });
            around.next().map(|statement| match is_outermost {
                true => statement.from..statement.range.end,
                false => statement.range,
            })
        })
    }
}

/// How the code is written.
#[derive(Clone, Debug)]
pub struct Writing {
    pub types: bool,
    pub unit: String,
    pub style: Style,
}

/// What the text does not say: with the answers of the provider.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answered {
    /// The parameters with their types.
    pub parameters: Vec<(String, Option<String>)>,
    /// What it gives, or the type of its value.
    pub result: Option<String>,
    pub is_awaited: bool,
}

impl Answered {
    fn list(&self, writing: &Writing) -> String {
        let one = |(name, type_): &(String, Option<String>)| match writing.types {
            true => format!("{name}: {}", type_.as_deref().unwrap_or("unknown")),
            false => name.clone(),
        };
        self.parameters
            .iter()
            .map(one)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// `(a: string): Promise<void>`.
    fn signature(&self, writing: &Writing) -> String {
        let result = self.result.as_deref().filter(|_| writing.types);
        let result = match (result, self.is_awaited) {
            (Some(result), true) => format!(": Promise<{result}>"),
            (Some(result), false) => format!(": {result}"),
            (None, _) => String::new(),
        };
        format!("({}){result}", self.list(writing))
    }

    fn block(&self, writing: &Writing, whose: &str) -> String {
        let (unit, quote, end) = (&writing.unit, writing.style.quote, writing.style.end);
        format!(
            "{} {{\n{unit}throw new Error({quote}{whose} not implemented.{quote}){end}\n}}",
            self.signature(writing)
        )
    }
}

/// The new code: the edit and what is selected in the text after it.
pub type Made = (Edit, Range<usize>);

/// The edit with a word of it selected.
fn selecting(at: usize, new: String, word: Range<usize>) -> Made {
    ((at..at, new), at + word.start..at + word.end)
}

impl Usage<'_> {
    /// The code of a function, a variable, a parameter, a class or an interface. The members go into a class
    /// ([`member`]).
    pub fn made(&self, what: What, answered: &Answered, writing: &Writing) -> Option<Made> {
        let (name, unit, end) = (self.name, &writing.unit, writing.style.end);
        match what {
            What::Function => {
                let statement = self.statement(true)?;
                let at = behind(self.text, statement.end);
                let words = if answered.is_awaited { "async " } else { "" };
                let code = answered.block(writing, "Function");
                let code = format!("\n\n{words}function {name}{code}");
                let body = code.find("{\n")? + 2 + unit.len();
                Some(selecting(at, code, body..body))
            }
            What::Variable => {
                let statement = self.statement(false)?;
                if self.is_assigned() && statement.start == self.whole.start {
                    let ((_, new), _) = selecting(statement.start, "let ".into(), 0..0);
                    let caret = self.range.end + new.len();
                    return Some(((statement.start..statement.start, new), caret..caret));
                }
                let start = format!("const {name} = ");
                let word = start.len()..start.len() + "undefined".len();
                let indentation = scan::indent(self.text, statement.start);
                let code = format!("{start}undefined{end}\n{indentation}");
                Some(selecting(statement.start, code, word))
            }
            What::Parameter => self.parameter(answered, writing),
            What::Class | What::Interface => {
                let statement = self.statement(true)?;
                let word = if what == What::Class {
                    "class"
                } else {
                    "interface"
                };
                let head = format!("{word} {name} {{");
                let caret = head.len()..head.len();
                let body = match answered.parameters.is_empty() {
                    true => String::new(),
                    false => format!("{unit}constructor({}) {{}}\n", answered.list(writing)),
                };
                let code = format!("{head}\n{body}}}\n\n");
                Some(selecting(statement.start, code, caret))
            }
            What::Method | What::Field => None,
        }
    }

    /// The parameter goes behind the ones that have to be there.
    fn parameter(&self, answered: &Answered, writing: &Writing) -> Option<Made> {
        let (list, _) = self.parameters_around()?;
        let inside = list.start + 1..list.end - 1;
        let place = |part: &str| {
            let start = part.as_ptr() as usize - self.text.as_ptr() as usize;
            let start = start + part.len() - part.trim_start().len();
            start..start + part.trim().len()
        };
        let known: Vec<Range<usize>> = parts(&self.text[inside.clone()])
            .into_iter()
            .map(place)
            .collect();
        let is_optional = |known: &&Range<usize>| {
            let code = &self.text[(*known).clone()];
            let name = code.split(':').next().unwrap_or_default();
            code.starts_with("...")
                || name.trim_end().ends_with('?')
                || scan::find(code, 0, b"=").is_some_and(|(_, at)| !code[at..].starts_with("=>"))
        };
        let type_ = answered.result.as_deref().unwrap_or("unknown");
        let (code, word) = match writing.types {
            true => (
                format!("{}: {type_}", self.name),
                self.name.len() + 2..self.name.len() + 2 + type_.len(),
            ),
            false => (self.name.to_owned(), self.name.len()..self.name.len()),
        };
        let gap = match self.text[inside.clone()].contains('\n') {
            true => {
                let first = known.first().map_or(inside.start, |first| first.start);
                format!("\n{}", scan::indent(self.text, first))
            }
            false => " ".to_owned(),
        };
        Some(match (known.iter().find(is_optional), known.last()) {
            (Some(next), _) => selecting(next.start, format!("{code},{gap}"), word),
            (None, Some(last)) => {
                let start = 1 + gap.len();
                selecting(
                    last.end,
                    format!(",{gap}{code}"),
                    word.start + start..word.end + start,
                )
            }
            (None, None) => selecting(inside.start, code, word),
        })
    }
}

/// A method or a field for a class: the edit of its text and what is selected after it. `is_own`: the class uses it itself.
pub fn member(
    class: &Class<'_>,
    name: &str,
    what: What,
    answered: &Answered,
    writing: &Writing,
    near: Option<usize>,
    is_static: bool,
) -> Made {
    let is_own = near.is_some();
    let words = [
        (is_own && writing.types && !name.starts_with('#')).then_some("private "),
        is_static.then_some("static "),
        (what == What::Method && answered.is_awaited && !class.is_interface).then_some("async "),
    ];
    let words: String = words.into_iter().flatten().collect();
    let end = writing.style.end;
    let (code, word) = match what {
        What::Method if class.is_interface => {
            let code = format!("{name}{}{end}", answered.signature(writing));
            let caret = code.len();
            (code, caret..caret)
        }
        What::Method => {
            let code = format!("{words}{name}{}", answered.block(writing, "Method"));
            let body = code
                .find("{\n")
                .map_or(code.len(), |at| at + 2 + writing.unit.len());
            (code, body..body)
        }
        _ if writing.types => {
            let type_ = answered.result.as_deref().unwrap_or("unknown");
            let start = words.len() + name.len() + 2;
            (
                format!("{words}{name}: {type_}{end}"),
                start..start + type_.len(),
            )
        }
        _ => {
            let code = format!("{words}{name}{end}");
            let caret = words.len() + name.len();
            (code, caret..caret)
        }
    };
    let is_a_method = what == What::Method;
    let place = match near {
        _ if !is_a_method => Place::AfterFields,
        Some(at) => Place::Caret(at),
        None => Place::End,
    };
    // The lines of an interface stand one under the other.
    let is_tight = !is_a_method || class.is_interface;
    let (edit, places) = class.put(std::slice::from_ref(&code), &writing.unit, place, is_tight);
    // Each line of the member has the indentation of the class more.
    let line = places[0].len() - code.len();
    let feeds = code.matches('\n').count();
    let inner = line.checked_div(feeds).unwrap_or(0);
    let moved = |at: usize| places[0].start + at + inner * code[..at].matches('\n').count();
    (edit, moved(word.start)..moved(word.end))
}

/// The end of a statement with the comment behind it.
fn behind(text: &str, end: usize) -> usize {
    let line = line_end(text, end);
    if text[end..line].trim_start().starts_with("//") {
        line
    } else {
        end
    }
}

/// The word right before a place.
fn word_before(text: &str, at: usize) -> &str {
    let before = text[..at].trim_end();
    if before.len() == at {
        return "";
    }
    &before[scan::name_start(before, before.len())..]
}

/// Whether nothing of the expression comes after it.
fn is_the_end(after: &str) -> bool {
    after.is_empty()
        || !after.starts_with([
            '.', '?', '[', '(', '+', '-', '*', '/', '%', '&', '|', '<', '>', '=', '!', ',',
        ])
}

fn one_line(code: &str) -> String {
    code.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name of the parameter that an argument is for.
fn name_of(argument: &str) -> String {
    let bare = argument.trim_start_matches("...");
    let bare = bare.strip_prefix("await ").unwrap_or(bare);
    let is_new = bare.starts_with("new ");
    let bare = bare.strip_prefix("new ").unwrap_or(bare);
    // Without the call at its end.
    let head = match bare.strip_suffix(')') {
        Some(_) => scan::find(bare, 0, b"(").map_or("", |(_, open)| &bare[..open]),
        None => bare.trim_end_matches('!'),
    };
    let start = scan::name_start(head, head.len());
    let name = &head[start..];
    let is_a_path = head
        .chars()
        .all(|it| scan::is_part_of_a_name(it) || matches!(it, '.' | '?' | '#'));
    if name.is_empty() || !is_a_path || name.starts_with(|first: char| first.is_ascii_digit()) {
        return "value".into();
    }
    let is_called = head.len() < bare.len() && !is_new;
    // `getUser()` gives a `user`.
    let verbs = [
        "get", "find", "load", "fetch", "create", "make", "read", "to",
    ];
    let noun = verbs.iter().find_map(|verb| {
        let noun = name.strip_prefix(verb).filter(|_| is_called)?;
        noun.starts_with(char::is_uppercase).then_some(noun)
    });
    let name = noun.unwrap_or(name).trim_start_matches(['_', '#']);
    let mut letters = name.chars();
    let name = match letters.next() {
        Some(first) => first.to_lowercase().chain(letters).collect::<String>(),
        None => return "value".into(),
    };
    let is_taken = [
        "this",
        "true",
        "false",
        "null",
        "undefined",
        "new",
        "function",
        "class",
        "default",
    ];
    if is_taken.contains(&name.as_str()) {
        "value".into()
    } else {
        name
    }
}

/// The type of an expression by its text, or the name to ask the provider about.
fn type_of(text: &str, range: Range<usize>) -> Typed {
    let code = &text[range.clone()];
    let known = |type_: &str| Typed::Known(type_.into());
    let Some(first) = code.chars().next() else {
        return Typed::Unknown;
    };
    // One literal, not a part of a sum.
    let is_whole = scan::after(text, range.start) >= range.end;
    match first {
        '\'' | '"' | '`' if is_whole => return known("string"),
        '0'..='9'
            if code
                .chars()
                .all(|it| it.is_ascii_alphanumeric() || it == '.' || it == '_') =>
        {
            return known(if code.ends_with('n') {
                "bigint"
            } else {
                "number"
            });
        }
        '!' => return known("boolean"),
        '[' if code == "[]" => return known("unknown[]"),
        _ => {}
    }
    if matches!(code, "true" | "false") {
        return known("boolean");
    }
    if let Some(new) = code.strip_prefix("new ") {
        let name = &new[..scan::name_end(new, 0)];
        let is_only_that = scan::find(new, 0, b"(").is_none_or(|(_, open)| {
            open == name.len()
                && scan::find(new, open + 1, b")").map(|(_, at)| at + 1) == Some(new.len())
        });
        return match is_only_that && !name.is_empty() {
            true => known(name),
            false => Typed::Unknown,
        };
    }
    let is_called = code.ends_with(')');
    let end = match is_called {
        true => match scan::find(code, 0, b"(") {
            Some((_, open))
                if scan::find(code, open + 1, b")").map(|(_, at)| at + 1) == Some(code.len()) =>
            {
                range.start + open
            }
            _ => return Typed::Unknown,
        },
        false => range.end,
    };
    let chain = &text[range.start..end];
    let is_a_path = chain
        .chars()
        .all(|it| scan::is_part_of_a_name(it) || matches!(it, '.' | '?' | '#'));
    if !is_a_path || matches!(chain, "" | "null" | "undefined" | "this") {
        return Typed::Unknown;
    }
    Typed::Asked {
        at: scan::name_start(text, end),
        is_called,
    }
}

/// The type of a name, or of what its call gives, in the words of the provider: `const user: User`,
/// `(method) Shop.load(id: string): Promise<User>`.
pub fn type_in(hover: &str, name: &str, is_called: bool) -> Option<String> {
    let mut lines = hover.lines().skip_while(|line| !line.starts_with("```"));
    lines.next()?;
    let code: Vec<&str> = lines.take_while(|line| !line.starts_with("```")).collect();
    let code = code.join("\n");
    let code = code.split("\nimport ").next().unwrap_or_default();
    // The name with what is a type behind it.
    let mut places = code.match_indices(name).map(|(at, _)| at);
    let behind = places.find_map(|at| {
        let end = at + name.len();
        let is_whole = scan::name_end(code, at) == end && scan::name_start(code, end) == at;
        let rest = code[end..].trim_start_matches('?');
        (is_whole && rest.starts_with([':', '(', '<'])).then_some(rest)
    })?;
    let type_ = match behind.strip_prefix(':') {
        Some(type_) if !is_called => type_.trim().to_owned(),
        // A value that is a function.
        Some(type_) => {
            let type_ = type_.trim();
            let open = type_.starts_with('(').then_some(1)?;
            let (_, close) = scan::find(type_, open, b")")?;
            type_[close + 1..]
                .trim_start()
                .strip_prefix("=>")?
                .trim()
                .to_owned()
        }
        None => {
            let (_, open) = scan::find(behind, 0, b"(")?;
            let (_, close) = scan::find(behind, open + 1, b")")?;
            let result = behind[close + 1..].trim_start().strip_prefix(':')?;
            let result = result.split(" (+").next()?.trim();
            match is_called {
                true => result.to_owned(),
                false => format!("{} => {result}", &behind[open..=close]),
            }
        }
    };
    let type_ = one_line(&type_);
    let is_a_number = type_.parse::<f64>().is_ok();
    let type_ = match type_.as_str() {
        "true" | "false" => "boolean".to_owned(),
        _ if is_a_number => "number".to_owned(),
        _ if type_.starts_with('"') && scan::after(&type_, 0) == type_.len() => "string".to_owned(),
        _ => type_,
    };
    // The provider cuts long types.
    let is_whole =
        !type_.is_empty() && type_.len() < 200 && !type_.contains(" ... ") && type_ != "any";
    is_whole.then_some(type_)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::typing::change::edited;

    fn usage<'a>(text: &'a str, name: &str) -> Usage<'a> {
        let at = text.rfind(name).expect(name);
        Usage::at(text, "typescript", at..at + name.len()).expect(name)
    }

    fn known(type_: &str) -> Typed {
        Typed::Known(type_.into())
    }

    fn writing() -> Writing {
        Writing {
            types: true,
            unit: "  ".into(),
            style: Style {
                quote: '\'',
                end: ";",
            },
        }
    }

    fn answered(parameters: &[(&str, &str)], result: Option<&str>) -> Answered {
        let parameters = parameters.iter();
        Answered {
            parameters: parameters
                .map(|(name, type_)| ((*name).into(), Some((*type_).into())))
                .collect(),
            result: result.map(str::to_owned),
            is_awaited: false,
        }
    }

    /// The text after it with the selection in `«»`.
    fn after(text: &str, (edit, selected): Made) -> String {
        let mut after = edited(text, &[edit]);
        after.insert(selected.end, '»');
        after.insert(selected.start, '«');
        after
    }

    #[test]
    fn n15_the_use_of_a_name_says_what_it_may_be() {
        let offers = |text: &str| usage(text, "Nov").offers();
        for (text, expected) in [
            ("a(Nov(1));", vec![What::Function]),
            ("a = new Nov(1);", vec![What::Class]),
            ("class A extends Nov {}", vec![What::Class]),
            ("let a: Nov;", vec![What::Interface, What::Class]),
            ("let a: B<Nov>;", vec![What::Interface, What::Class]),
            ("let a: B | Nov;", vec![What::Interface, What::Class]),
            (
                "class A implements Nov {}",
                vec![What::Interface, What::Class],
            ),
            ("a = { b: Nov };", vec![What::Class, What::Variable]),
            ("a = b ? c : Nov;", vec![What::Class, What::Variable]),
            ("a = b || Nov;", vec![What::Class, What::Variable]),
            ("a.Nov(1);", vec![What::Method]),
            ("a?.Nov;", vec![What::Field, What::Method]),
            (
                "function a() { b(Nov); }",
                vec![What::Class, What::Variable, What::Parameter],
            ),
        ] {
            assert_eq!(offers(text), expected, "{text}");
        }
        let lower = |text: &str| usage(text, "nov").offers();
        assert_eq!(lower("a(nov);"), [What::Variable, What::Function]);
        assert_eq!(lower("nov = 1;"), [What::Variable]);
        assert_eq!(
            lower("(b) => { a(nov); }"),
            [What::Variable, What::Function, What::Parameter]
        );
        assert_eq!(lower("a = { b: nov(1) };"), [What::Function]);
        assert!(usage("this.nov();", "nov").is_of_this());
        assert!(!usage("b.nov();", "nov").is_of_this());
        assert!(!usage("nov();", "nov").is_of_this());
        assert_eq!(
            lower("function a(b): nov { return b; }"),
            [What::Interface, What::Class]
        );
        let of = |text: &str, language: &str| {
            let at = text.find("Nov").unwrap();
            Usage::at(text, language, at..at + 3).is_some()
        };
        assert!(!of("a = <Nov b />;", "typescriptreact"), "a component");
        assert!(of("a = b<Nov>();", "typescriptreact"));
        assert!(!of("@Nov() class A {}", "typescript"), "a decorator");
        assert!(!of("Nov", "css"));
    }

    #[test]
    fn n15_the_arguments_say_the_parameters() {
        let of = |arguments: &str| -> Vec<(String, Typed)> {
            let text = format!("nov({arguments});");
            let parameters = usage(&text, "nov").parameters().into_iter();
            parameters.map(|it| (it.name, it.typed)).collect()
        };
        let asked = |at, is_called| Typed::Asked { at, is_called };
        let pairs = |pairs: &[(&str, Typed)]| -> Vec<(String, Typed)> {
            let pairs = pairs.iter();
            pairs
                .map(|(name, typed)| ((*name).to_owned(), typed.clone()))
                .collect()
        };
        let expected = [
            ("value", known("string")),
            ("value2", known("number")),
            ("value3", known("boolean")),
        ];
        assert_eq!(of("'a', 1.5, !b"), pairs(&expected));
        let expected = [
            ("id", asked(9, false)),
            ("user", asked(13, true)),
            ("bank", known("Bank")),
        ];
        assert_eq!(of("user.id, getUser(1), new Bank(2)"), pairs(&expected));
        let expected = [("id", asked(4, false)), ("id2", asked(10, false))];
        assert_eq!(of("id, a.id"), pairs(&expected));
        let expected = [("value", Typed::Unknown), ("value2", Typed::Unknown)];
        assert_eq!(of("a + b, () => 1"), pairs(&expected));
        let expected = [
            ("value", known("boolean")),
            ("value2", known("unknown[]")),
            ("value3", Typed::Unknown),
            ("value4", known("bigint")),
        ];
        assert_eq!(of("false, [], [1], 2n"), pairs(&expected));
        assert_eq!(of("new Bank(2).open()")[0].1, Typed::Unknown);
        assert!(of("").is_empty());
    }

    #[test]
    fn n15_the_place_says_what_is_given() {
        let of = |text: &str| {
            let expected = usage(text, "nov").expected();
            (expected.typed, expected.is_awaited)
        };
        for (text, typed, is_awaited) in [
            ("a();\nnov();", known("void"), false),
            ("await nov();", known("void"), true),
            ("const a: Map<B, C> = nov();", known("Map<B, C>"), false),
            ("const a: B = await this.nov();", known("B"), true),
            ("const a = nov();", Typed::Unknown, false),
            ("if (nov()) {}", known("boolean"), false),
            ("a = !this.nov();", known("boolean"), false),
            ("function a(): B { return nov(); }", known("B"), false),
            (
                "async function a(): Promise<B> { return await nov(); }",
                known("B"),
                true,
            ),
            ("const a = (b): C => { return nov(); }", known("C"), false),
            ("function a() { return nov(); }", Typed::Unknown, false),
            ("b(c); { return nov(); }", Typed::Unknown, false),
            ("await this.nov();", known("void"), true),
            ("this.nov = 'a';", known("string"), false),
            (
                "b.a = nov();",
                Typed::Asked {
                    at: 2,
                    is_called: false,
                },
                false,
            ),
            ("nov().a;", Typed::Unknown, false),
            ("a(nov);", Typed::Unknown, false),
        ] {
            assert_eq!(of(text), (typed, is_awaited), "{text}");
        }
    }

    #[test]
    fn n15_a_function_goes_behind_its_statement() {
        let text = "export class A {\n  go() {\n    nov(1);\n  }\n} // a\n\nb();\n";
        let of_it = answered(&[("value", "number")], Some("void"));
        let made = usage(text, "nov")
            .made(What::Function, &of_it, &writing())
            .unwrap();
        let function = "function nov(value: number): void {\n  «»throw new Error('Function not implemented.');\n}";
        assert_eq!(
            after(text, made),
            text.replace("// a\n", &format!("// a\n\n{function}\n"))
        );
        let awaited = Answered {
            is_awaited: true,
            ..of_it
        };
        let made = usage(text, "nov")
            .made(What::Function, &awaited, &writing())
            .unwrap();
        assert!(after(text, made).contains("async function nov(value: number): Promise<void> {"));
        let plain = Writing {
            types: false,
            ..writing()
        };
        let made = usage(text, "nov")
            .made(What::Function, &awaited, &plain)
            .unwrap();
        assert!(after(text, made).contains("async function nov(value) {"));
    }

    #[test]
    fn n15_a_variable_goes_before_its_statement() {
        let make = |text: &str| {
            let made = usage(text, "nov").made(What::Variable, &Answered::default(), &writing());
            after(text, made.unwrap())
        };
        let text = "class A {\n  go() {\n    a();\n    b({ c: [nov] });\n  }\n}";
        let expected = text.replace("    b(", "    const nov = «undefined»;\n    b(");
        assert_eq!(make(text), expected);
        assert_eq!(make("nov = 1;"), "let nov«» = 1;");
        let text = "class A {\n  a = nov;\n}";
        assert_eq!(make(text), format!("const nov = «undefined»;\n{text}"));
    }

    #[test]
    fn n15_a_parameter_goes_behind_the_required_ones() {
        let make = |text: &str, type_: Option<&str>| {
            let made = usage(text, "nov").made(What::Parameter, &answered(&[], type_), &writing());
            after(text, made.unwrap())
        };
        for (text, expected) in [
            (
                "function a() { b(nov); }",
                "function a(nov: «unknown») { b(nov); }",
            ),
            (
                "function a(b: B) { b(nov); }",
                "function a(b: B, nov: «unknown») { b(nov); }",
            ),
            (
                "function a(b: B, c?: C) { b(nov); }",
                "function a(b: B, nov: «unknown», c?: C) { b(nov); }",
            ),
            (
                "function a(b = 1) { b(nov); }",
                "function a(nov: «unknown», b = 1) { b(nov); }",
            ),
            (
                "a((...b) => { b(nov); })",
                "a((nov: «unknown», ...b) => { b(nov); })",
            ),
            (
                "function a(\n  b: () => B,\n): C { b(nov); }",
                "function a(\n  b: () => B,\n  nov: «unknown»,\n): C { b(nov); }",
            ),
        ] {
            assert_eq!(make(text, None), expected);
        }
        let text = "function a() { const b: B = nov; }";
        assert_eq!(
            make(text, Some("B")),
            "function a(nov: «B») { const b: B = nov; }"
        );
    }

    #[test]
    fn n15_a_class_goes_before_its_statement() {
        let text = "import a;\n\n// b\nconst b = new Nov(1);\n";
        let of_it = answered(&[("value", "number")], None);
        let make = |what, of_it| {
            after(
                text,
                usage(text, "Nov").made(what, of_it, &writing()).unwrap(),
            )
        };
        let class = "class Nov {«»\n  constructor(value: number) {}\n}\n\n";
        assert_eq!(
            make(What::Class, &of_it),
            text.replace("// b", &format!("{class}// b"))
        );
        let expected = text.replace("// b", "interface Nov {«»\n}\n\n// b");
        assert_eq!(make(What::Interface, &Answered::default()), expected);
    }

    #[test]
    fn n15_a_member_goes_into_the_class() {
        let text = "class A {\n  b: B;\n\n  go() {\n    this.nov(1);\n  }\n\n  stop() {}\n}\n\ninterface C {\n  d: D;\n}\n";
        let make = |name: &str, what, near: Option<usize>, is_static| {
            let at = text.find(name).unwrap() + 1;
            let class = Class::at(text, "typescript", at).unwrap();
            let of_it = answered(&[("value", "number")], Some("E"));
            after(
                text,
                member(&class, "nov", what, &of_it, &writing(), near, is_static),
            )
        };
        let near = text.find("this.nov");
        let body =
            "nov(value: number): E {\n    «»throw new Error('Method not implemented.');\n  }";
        let expected = text.replace("  stop", &format!("  private {body}\n\n  stop"));
        assert_eq!(make("A {", What::Method, near, false), expected);
        let expected = text.replace("  stop() {}", &format!("  stop() {{}}\n\n  static {body}"));
        assert_eq!(make("A {", What::Method, None, true), expected);
        let expected = text.replace("  b: B;", "  b: B;\n  private nov: «E»;");
        assert_eq!(make("A {", What::Field, near, false), expected);
        let expected = text.replace("  d: D;", "  d: D;\n  nov(value: number): E;«»");
        assert_eq!(make("C {", What::Method, None, false), expected);
        let interface = Class::at(text, "typescript", text.find("C {").unwrap()).unwrap();
        let awaited = Answered {
            is_awaited: true,
            ..answered(&[], Some("E"))
        };
        let made = member(
            &interface,
            "nov",
            What::Method,
            &awaited,
            &writing(),
            None,
            false,
        );
        let expected = text.replace("  d: D;", "  d: D;\n  nov(): Promise<E>;«»");
        assert_eq!(after(text, made), expected);
        let expected = text.replace("  d: D;", "  d: D;\n  nov: «E»;");
        assert_eq!(make("C {", What::Field, None, false), expected);
    }

    #[test]
    fn n15_the_provider_says_the_types() {
        let of = |code: &str, name: &str, is_called| {
            type_in(
                &format!("```typescript\n{code}\n```\nSome words: b"),
                name,
                is_called,
            )
        };
        for (code, name, is_called, expected) in [
            ("const user: User", "user", false, Some("User")),
            (
                "(property) Shop.user?: User | undefined",
                "user",
                false,
                Some("User | undefined"),
            ),
            (
                "(method) Shop.load(id: string): Promise<User>",
                "load",
                true,
                Some("Promise<User>"),
            ),
            (
                "(method) Shop.load(id: string): void (+1 overload)",
                "load",
                true,
                Some("void"),
            ),
            ("function load<T>(id: T): T[]", "load", true, Some("T[]")),
            (
                "const load: (id: string) => User",
                "load",
                true,
                Some("User"),
            ),
            (
                "function load(id: string): User",
                "load",
                false,
                Some("(id: string) => User"),
            ),
            ("const size: 12", "size", false, Some("number")),
            ("const name: \"a\"", "name", false, Some("string")),
            (
                "(alias) const user: User\nimport user",
                "user",
                false,
                Some("User"),
            ),
            (
                "const at: {\n    a: string;\n}",
                "at",
                false,
                Some("{ a: string; }"),
            ),
            ("let a: any", "a", false, None),
            ("class Shop", "Shop", false, None),
            // The name is a part of another one, and the first whole one is not declared there.
            ("(property) Users.user: User", "user", false, Some("User")),
            ("const user2: B, user: C", "user", false, Some("C")),
        ] {
            assert_eq!(of(code, name, is_called).as_deref(), expected, "{code}");
        }
        assert_eq!(type_in("words", "words", false), None);
    }
}
