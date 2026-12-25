//! The calls whose promise is forgotten (N42, NV-115, docs/decisions/0184): a statement that is only a call,
//! `this.save(it);`, where the call gives a promise. TypeScript says nothing of it. The plugin reads the text for such
//! statements, without a syntax tree, and asks the server for the type of each callee; so what it misreads in the text
//! costs a question and not a wrong warning.

use crate::marks::is_word;

/// A statement that is only a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Call {
    /// Where the statement starts, in bytes: `await ` goes there.
    pub(crate) start: usize,
    /// The name of what is called last.
    pub(crate) name: (usize, usize),
    /// The function around it is `async`, or it is no function: `await` may stand there.
    pub(crate) may_wait: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Word,
    /// A string, a template, a regular expression.
    Literal,
    /// `=>` is `>` with `is_arrow`.
    Mark(char),
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
    is_arrow: bool,
    /// The first one of its line.
    is_first: bool,
}

/// What a bracket opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opens {
    /// Statements; whether `await` may stand among them.
    Statements {
        may_wait: bool,
    },
    Class,
    /// Arguments, an object, a type.
    Other,
}

struct Frame {
    opens: Opens,
    /// The first token of the statement, of the member or of the argument that is read now.
    first: usize,
    /// The statement around ends with the bracket: it is of a function that is declared, of an `if`.
    ends: bool,
}

/// Words that a statement with a call begins with and that is more than the call.
const NOT_CALLS: [&str; 27] = [
    "if", "for", "while", "do", "else", "try", "catch", "finally", "switch", "case", "default",
    "return", "throw", "await", "void", "yield", "delete", "typeof", "new", "import", "export",
    "function", "class", "const", "let", "var", "async",
];
/// Words before a block of statements that is no function.
const BLOCKS: [&str; 11] = [
    "if",
    "for",
    "while",
    "do",
    "else",
    "try",
    "catch",
    "finally",
    "switch",
    "namespace",
    "module",
];
/// Words after which a line goes on.
const GO_ON: [&str; 12] = [
    "return",
    "await",
    "typeof",
    "new",
    "void",
    "delete",
    "in",
    "of",
    "instanceof",
    "extends",
    "as",
    "else",
];

/// The calls of a text in the order of it.
pub(crate) fn calls(text: &str) -> Vec<Call> {
    let tokens = tokens(text);
    let mut reader = Reader {
        text,
        tokens: &tokens,
        pairs: vec![usize::MAX; tokens.len()],
        found: Vec::new(),
    };
    reader.read();
    reader.found
}

struct Reader<'a> {
    text: &'a str,
    tokens: &'a [Token],
    /// The closing bracket of an opening one.
    pairs: Vec<usize>,
    found: Vec<Call>,
}

impl Reader<'_> {
    fn word(&self, at: usize) -> Option<&str> {
        let token = self.tokens.get(at)?;
        (token.kind == Kind::Word).then(|| &self.text[token.start..token.end])
    }

    fn is(&self, at: usize, mark: char) -> bool {
        let token = self.tokens.get(at);
        token.is_some_and(|token| token.kind == Kind::Mark(mark) && !token.is_arrow)
    }

    fn read(&mut self) {
        let mut frames = vec![Frame {
            opens: Opens::Statements { may_wait: true },
            first: 0,
            ends: false,
        }];
        let mut open: Vec<usize> = Vec::new();
        for at in 0..self.tokens.len() {
            let Some(frame) = frames.last_mut() else {
                return;
            };
            if frame.first < at && self.starts_a_statement(frame.opens, at) {
                self.end(frame, at);
            }
            match self.tokens[at].kind {
                Kind::Mark('(' | '[') => {
                    open.push(at);
                    frames.push(Frame {
                        opens: Opens::Other,
                        first: at + 1,
                        ends: false,
                    });
                }
                Kind::Mark('{') => {
                    let around = frame.opens;
                    let (opens, ends) = self.opens(frame.first, at, around, &frames);
                    open.push(at);
                    frames.push(Frame {
                        opens,
                        first: at + 1,
                        ends,
                    });
                }
                Kind::Mark(')' | ']' | '}') => {
                    self.end(frame, at);
                    let ends = frame.ends;
                    if frames.len() == 1 {
                        // More closes than opens: the text is not whole.
                        continue;
                    }
                    frames.pop();
                    if let Some(from) = open.pop() {
                        self.pairs[from] = at;
                    }
                    if let Some(around) = frames.last_mut()
                        && ends
                    {
                        around.first = at + 1;
                    }
                }
                Kind::Mark(';') => self.end(frame, at),
                Kind::Mark(',') if !matches!(frame.opens, Opens::Statements { .. }) => {
                    frame.first = at + 1;
                }
                _ => {}
            }
        }
        if let [frame] = &mut frames[..] {
            self.end(frame, self.tokens.len());
        }
    }

    /// The end of a statement at a token that is not in it any more, or that ends it.
    fn end(&mut self, frame: &mut Frame, at: usize) {
        if let Opens::Statements { may_wait } = frame.opens {
            let call = self.call(frame.first, at, may_wait);
            self.found.extend(call);
        }
        let is_mark = matches!(self.tokens.get(at), Some(token) if matches!(token.kind, Kind::Mark(';' | ')' | ']' | '}')));
        frame.first = if is_mark { at + 1 } else { at };
    }

    /// Whether a line that begins with the token begins a statement: the one before has no semicolon.
    fn starts_a_statement(&self, opens: Opens, at: usize) -> bool {
        if !self.tokens[at].is_first || opens == Opens::Other {
            return false;
        }
        let ended = match self.tokens[at - 1].kind {
            Kind::Word => !self.word(at - 1).is_some_and(|word| GO_ON.contains(&word)),
            Kind::Literal | Kind::Mark(')' | ']' | '}') => true,
            Kind::Mark(_) => false,
        };
        let goes_on = match self.tokens[at].kind {
            Kind::Word => self.word(at).is_some_and(|word| {
                [
                    "as",
                    "in",
                    "of",
                    "instanceof",
                    "satisfies",
                    "extends",
                    "implements",
                ]
                .contains(&word)
            }),
            Kind::Literal => self.text[self.tokens[at].start..].starts_with('`'),
            // `{` on its own line opens what the line before begins.
            Kind::Mark(mark) => !matches!(mark, '}' | '@' | '#'),
        };
        ended && !goes_on
    }

    /// What `{` at `at` opens, after the tokens from `first`; whether the statement around ends with it.
    fn opens(&self, first: usize, at: usize, around: Opens, frames: &[Frame]) -> (Opens, bool) {
        let words = || (first..at).filter_map(|at| self.word(at));
        let is_async = || words().any(|word| word == "async");
        let may_wait = frames.iter().rev().find_map(|frame| match frame.opens {
            Opens::Statements { may_wait } => Some(may_wait),
            _ => None,
        });
        let may_wait = may_wait.unwrap_or(true);
        if at > first && self.tokens[at - 1].is_arrow {
            return (
                Opens::Statements {
                    may_wait: is_async(),
                },
                false,
            );
        }
        let starts = self.word(first).unwrap_or_default();
        let is_among_statements = matches!(around, Opens::Statements { .. });
        if is_among_statements && (first == at || BLOCKS.contains(&starts)) {
            return (Opens::Statements { may_wait }, true);
        }
        if is_among_statements && ["case", "default"].contains(&starts) && self.is(at - 1, ':') {
            return (Opens::Statements { may_wait }, true);
        }
        let is_named = |name: &str| {
            let mut at_words = (first..at).filter(|at| self.word(*at) == Some(name));
            at_words.any(|word| word == first || !self.is(word - 1, '.'))
        };
        if is_named("class") {
            return (
                Opens::Class,
                is_among_statements && !self.has(first, at, '='),
            );
        }
        if ["interface", "enum", "type"]
            .iter()
            .any(|word| words().take(3).any(|it| it == *word))
            && is_among_statements
        {
            return (Opens::Other, true);
        }
        // `name(…)` or `name(…): Type`.
        let has_arguments = self.has(first, at, ')');
        // `name(…): {` begins a type.
        let is_after_a_type = match self.tokens[at - 1].kind {
            Kind::Word | Kind::Literal => true,
            Kind::Mark(mark) => matches!(mark, ')' | ']' | '}' | '>'),
        };
        let is_function = is_named("function");
        let is_method = !is_among_statements && !self.has(first, at, '=');
        if has_arguments && is_after_a_type && (is_function || is_method) {
            let opens = Opens::Statements {
                may_wait: is_async(),
            };
            let is_declared = is_among_statements && !self.has(first, at, '=');
            return (opens, is_declared || around == Opens::Class);
        }
        (Opens::Other, false)
    }

    /// Whether a mark is among the tokens, outside of the brackets that are among them.
    fn has(&self, first: usize, end: usize, mark: char) -> bool {
        let mut at = first;
        while at < end {
            if self.is(at, mark) {
                return true;
            }
            let pair = self.pairs[at];
            at = match pair < end {
                // The bracket that closes is looked at.
                true => pair,
                false => at + 1,
            };
            if pair < end {
                if self.is(at, mark) {
                    return true;
                }
                at += 1;
            }
        }
        false
    }

    /// The tokens from `first` as a call: names, their members and arguments, and arguments last.
    fn call(&self, first: usize, end: usize, may_wait: bool) -> Option<Call> {
        let starts = self.word(first)?;
        if NOT_CALLS.contains(&starts) || starts == "console" {
            return None;
        }
        let (mut at, mut name, mut called) = (first, first, None);
        let mut is_handled = false;
        while at < end {
            let is_last = match self.tokens[at].kind {
                Kind::Word => {
                    // Two words are no call: `declare module`.
                    if at > first && !self.is(at - 1, '.') {
                        return None;
                    }
                    name = at;
                    false
                }
                Kind::Mark('.' | '!' | '?' | '#') => false,
                Kind::Mark('<') => {
                    // The type arguments: up to the arguments.
                    let from = (at..end).find(|at| self.is(*at, '('))?;
                    let is_types = self.is(from - 1, '>');
                    if !is_types {
                        return None;
                    }
                    at = from;
                    continue;
                }
                Kind::Mark('[') => {
                    at = self.pairs[at];
                    false
                }
                Kind::Mark('(') => {
                    let pair = self.pairs[at];
                    if pair >= end {
                        return None;
                    }
                    let of = self.word(name)?;
                    is_handled |= of == "catch" || of == "then" && self.has(at + 1, pair, ',');
                    called = Some(name);
                    at = pair;
                    at + 1 == end
                }
                _ => return None,
            };
            if is_last {
                break;
            }
            at = at.checked_add(1)?;
        }
        // Something after the last call, such as a member, is a statement of nobody.
        let called = called.filter(|_| at + 1 == end && !is_handled)?;
        let name = self.tokens[called];
        Some(Call {
            start: self.tokens[first].start,
            name: (name.start, name.end),
            may_wait,
        })
    }
}

fn tokens(text: &str) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut is_first = true;
    let mut at = 0;
    while let Some(character) = text[at..].chars().next() {
        let rest = &text[at..];
        let mut end = at + character.len_utf8();
        let mut is_arrow = false;
        let kind = match character {
            '\n' => {
                is_first = true;
                at = end;
                continue;
            }
            _ if character.is_whitespace() => {
                at = end;
                continue;
            }
            '/' if rest.starts_with("//") => {
                at += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            '/' if rest.starts_with("/*") => {
                let length = rest.find("*/").map_or(rest.len(), |length| length + 2);
                is_first |= rest[..length].contains('\n');
                at += length;
                continue;
            }
            '\'' | '"' => {
                end = at + string(rest, character);
                Kind::Literal
            }
            '`' => {
                end = at + template(rest);
                Kind::Literal
            }
            '/' if begins_an_expression(text, tokens.last()) && !rest.starts_with("/>") => {
                end = at + string(rest, '/');
                Kind::Literal
            }
            '=' if rest.starts_with("=>") => {
                end += 1;
                is_arrow = true;
                Kind::Mark('>')
            }
            _ if is_word(character) => {
                end = at + rest.find(|next| !is_word(next)).unwrap_or(rest.len());
                Kind::Word
            }
            mark => Kind::Mark(mark),
        };
        tokens.push(Token {
            kind,
            start: at,
            end,
            is_arrow,
            is_first,
        });
        is_first = false;
        at = end;
    }
    tokens
}

/// Whether `/` after the token begins a regular expression and does not divide.
fn begins_an_expression(text: &str, before: Option<&Token>) -> bool {
    match before {
        None => true,
        Some(token) => match token.kind {
            Kind::Word => ["return", "typeof", "case"].contains(&&text[token.start..token.end]),
            Kind::Literal => false,
            Kind::Mark(mark) => !matches!(mark, ')' | ']' | '}' | '<'),
        },
    }
}

/// The length of a string or of a regular expression with its quotes; one that is not closed ends with its line.
fn string(rest: &str, quote: char) -> usize {
    let (mut is_escaped, mut is_in_a_class) = (false, false);
    for (at, character) in rest.char_indices().skip(1) {
        match character {
            '\n' => return at,
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '[' if quote == '/' => is_in_a_class = true,
            ']' if quote == '/' => is_in_a_class = false,
            _ if character == quote && !is_in_a_class => return at + 1,
            _ => {}
        }
    }
    rest.len()
}

/// The length of a template with what is in its `${…}`, templates too.
fn template(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    // The braces that are open in each `${…}` around.
    let mut open: Vec<usize> = Vec::new();
    let mut at = 1;
    let mut is_in_text = true;
    while at < bytes.len() {
        match (is_in_text, bytes[at]) {
            (true, b'\\') => at += 1,
            (true, b'`') if open.is_empty() => return at + 1,
            (true, b'`') => is_in_text = false,
            (true, b'$') if bytes.get(at + 1) == Some(&b'{') => {
                open.push(0);
                is_in_text = false;
                at += 1;
            }
            (false, b'`') => is_in_text = true,
            (false, b'{') => *open.last_mut().unwrap_or(&mut 0) += 1,
            (false, b'}') => match open.last_mut() {
                Some(0) | None => {
                    open.pop();
                    is_in_text = true;
                }
                Some(depth) => *depth -= 1,
            },
            _ => {}
        }
        at += 1;
    }
    rest.len()
}

/// Whether what the server says about a name (`textDocument/hover`) is a function that gives a promise.
pub(crate) fn gives_a_promise(said: &str) -> bool {
    // The declaration is in the first block of code, the documentation after it.
    let code = match said.split_once("```") {
        Some((_, code)) => {
            let code = code.split_once('\n').map_or("", |(_, code)| code);
            code.split_once("```").map_or(code, |(code, _)| code)
        }
        None => said,
    };
    let is_promise = |one: &str| {
        let one = one.trim_start();
        one.starts_with("Promise<") || one.starts_with("PromiseLike<")
    };
    let given = given(code);
    // The first type of a union, or one after a `|` that is not in brackets.
    let mut depth = 0_i32;
    let mut starts = vec![0];
    for (at, character) in given.char_indices() {
        match character {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth -= 1,
            '|' if depth == 0 => starts.push(at + 1),
            _ => {}
        }
    }
    starts.into_iter().any(|start| is_promise(&given[start..]))
}

/// The type after the parameters: `a(b: C): D` and `a: (b: C) => D` give `D`.
fn given(code: &str) -> &str {
    let mut depth = 0_i32;
    let mut after = None;
    let mut before = ' ';
    for (at, character) in code.char_indices() {
        match character {
            '(' | '[' | '{' | '<' => depth += 1,
            // `=>` closes nothing.
            '>' if before == '=' => {
                if depth == 0 {
                    after = Some(at + 1);
                }
            }
            ')' | ']' | '}' | '>' => depth -= 1,
            ':' if depth == 0 && before == ')' => after = Some(at + 1),
            _ => {}
        }
        before = character;
    }
    after.map_or("", |after| &code[after..])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The calls of a text as they are written, `!` after the ones that may wait.
    fn found(text: &str) -> Vec<String> {
        let calls = calls(text).into_iter();
        let said = calls.map(|call| {
            let line = text[call.start..].lines().next().unwrap_or_default();
            let name = &text[call.name.0..call.name.1];
            let start: String = line.chars().take(12).collect();
            format!("{start}|{name}{}", if call.may_wait { "!" } else { "" })
        });
        said.collect()
    }

    /// N42: the statements that are only a call, with a semicolon and without; whether `await` may stand there.
    #[test]
    fn n42_the_statements_that_are_only_a_call() {
        let text = r#"
import { a } from './a';
const b = load();
start();
@Module({ imports: [forRoot()] })
export class Service {
  private readonly it = make();
  constructor(private a: A) { this.a.init(); }
  async save(id: string, { deep = 1 }: Options = {}): Promise<{ a: string }> {
    this.repository.save(id)
    await this.first();
    if (id) {
      this.cache.del<string>(`a${id ? `b${id}` : "}"}`);
    } else this.other();
    return this.last();
  }
  plain() {
    items.forEach(async (item) => {
      send(item);
    });
    void ignored();
    x = given();
    first().then(a).catch(b);
    first().then(a, b);
    first().then(a);
    /re(g/.test(a);
    "text(";
    console.log(a);
  }
}
function declared() {
  inner();
}
const arrow = async () => {
  deep()
    .chained();
  queue[0]?.run!();
};
"#;
        let expected = [
            "start();|start!",
            "this.a.init(|init",
            "this.reposit|save!",
            "this.cache.d|del!",
            "send(item);|send!",
            "items.forEac|forEach",
            "first().then|then",
            "inner();|inner",
            "deep()|chained!",
            "queue[0]?.ru|run!",
        ];
        assert_eq!(found(text), expected);
    }

    /// N42: a text that is not whole, or is no code at all, ends the reading and not the plugin.
    #[test]
    fn n42_a_text_that_is_not_whole() {
        for text in [
            "", "}", "a(", ")]}a();", "`${", "'", "/", "a<b", "a[", "a.b(`${`", "class {", "x\n(",
            "é()",
        ] {
            let _ = calls(text);
        }
        assert_eq!(found(")]}a();"), ["a();|a!"]);
    }

    #[test]
    fn n42_what_a_function_gives() {
        let of = |code: &str| {
            gives_a_promise(&format!("```typescript\n{code}\n```\nGives a Promise<x>."))
        };
        assert!(of(
            "(method) A.save(id: string, b: () => void): Promise<void>"
        ));
        assert!(of("function a<T>(b: T): void | Promise<T>"));
        assert!(of("const a: (b: string) => Promise<void>"));
        assert!(of(
            "(property) A.b: (c: { d: e }) => PromiseLike<void> (+1 overload)"
        ));
        assert!(!of("function a(b: Promise<void>): void"));
        assert!(!of(
            "(method) Map<string, Promise<void>>.set(key: string): Map<string, Promise<void>>"
        ));
        assert!(!of("const a: Promise<void>"));
        assert!(!of("const a: (b: (c: string) => Promise<void>) => void"));
        assert!(!of("function a(): Map<string, null | Promise<void>>"));
        assert!(!of("function a(): { b: () => Promise<void> }"));
        assert!(!gives_a_promise(""));
    }
}
