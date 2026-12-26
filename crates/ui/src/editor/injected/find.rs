//! Which strings of a text are written in another language (L45, LG-085, LG-087): a comment before the string says it, or a
//! rule of the person by what stands around it — the tag of a template, the function that gets the string, the name
//! that gets its value — or by the string itself, when it is a query (L28).

use std::ops::Range;

use super::{languages::Embedded, queries::is_query};
use crate::editor::{
    structure::{Kind, Structure},
    styles::sheet,
};

/// Why a string has a language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum By {
    /// The comment, all of it.
    Comment(Range<usize>),
    Rule,
}

/// A string in another language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Injection {
    /// With the quotes.
    pub range: Range<usize>,
    pub inside: Range<usize>,
    /// The code of `${…}` in it, with its marks.
    pub holes: Vec<Range<usize>>,
    pub language: &'static Embedded,
    /// What the text is read between: `prefix="a {"`.
    pub prefix: String,
    pub suffix: String,
    pub by: By,
}

/// What a rule looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Around {
    /// The tag of a template: ``sql`…` ``, ``styled()`…` `` for `styled(Button)`.
    Tag,
    /// The function whose argument the string is, with the number of the argument from 1; 0: any.
    Call(usize),
    /// The variable, the property or the parameter that gets the string.
    Name,
    /// Nothing: the string reads as a query of the language.
    Text,
}

/// A rule of the person: `tag sql: SQL`, `call db.query 1: SQL`, `name *Html: HTML`, `text query: SQL`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    around: Around,
    /// With `*` for any letters.
    name: String,
    language: &'static Embedded,
}

impl Rule {
    /// `None`: it is no rule.
    pub fn read(written: &str) -> Option<Self> {
        let (rule, language) = written.rsplit_once(':')?;
        let language = Embedded::of(language.trim())?;
        let mut words = rule.split_whitespace();
        let (kind, name) = (words.next()?, words.next()?);
        let number = words.next().map(str::parse::<usize>);
        let around = match (kind, number) {
            ("tag", None) => Around::Tag,
            ("name", None) => Around::Name,
            ("text", None) if name == "query" => Around::Text,
            ("call", None) => Around::Call(0),
            ("call", Some(Ok(number @ 1..))) => Around::Call(number),
            _ => return None,
        };
        words.next().is_none().then(|| Self {
            around,
            name: name.to_owned(),
            language,
        })
    }

    /// Whether the name in the code is the one of the rule: all of `db.query` and of `styled()`, or its last word when the
    /// rule has one.
    fn fits(&self, path: &str) -> bool {
        let name = match self.name.contains(['.', '(']) {
            true => path,
            false => path.rsplit('.').next().unwrap_or(path),
        };
        is_like(&self.name, name)
    }
}

/// Whether a name is the pattern, where `*` stands for any letters.
fn is_like(pattern: &str, name: &str) -> bool {
    let Some((start, rest)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(mut name) = name.strip_prefix(start) else {
        return false;
    };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let last = parts.pop().unwrap_or_default();
    for part in parts {
        let Some(at) = name.find(part) else {
            return false;
        };
        name = &name[at + part.len()..];
    }
    name.ends_with(last)
}

/// What a comment says of the string behind it.
#[derive(Debug, PartialEq, Eq)]
struct Said {
    language: &'static Embedded,
    prefix: String,
    suffix: String,
}

/// `language=SQL prefix="…" suffix="…"`; a comment between marks may be the name alone, as other tools have it: `/* HTML */`.
fn said_in(comment: &str, is_between_marks: bool) -> Option<Said> {
    let comment = comment.trim();
    let Some(said) = comment.strip_prefix("language=") else {
        let language = Embedded::of(comment).filter(|_| is_between_marks)?;
        return Some(Said {
            language,
            prefix: String::new(),
            suffix: String::new(),
        });
    };
    let more = ["prefix=", "suffix="].map(|key| said.find(key));
    let end = more.into_iter().flatten().min().unwrap_or(said.len());
    let quoted = |at: Option<usize>| {
        let value = at.and_then(|at| said[at..].split_once('=')?.1.strip_prefix('"'));
        value
            .and_then(|value| value.split_once('"'))
            .map(|(value, _)| value.to_owned())
            .unwrap_or_default()
    };
    Some(Said {
        language: Embedded::of(said[..end].trim())?,
        prefix: quoted(more[0]),
        suffix: quoted(more[1]),
    })
}

/// Whether a string may have a language at all: the name of a module and the value of an attribute may not.
fn may_have_one(structure: &Structure, text: &str, node: usize) -> bool {
    let is_in_a_tag = structure
        .parent(node)
        .is_some_and(|parent| structure.nodes()[parent].kind == Kind::Tag);
    let before = text[..structure.nodes()[node].range().start].trim_end();
    let is_a_module = ["from", "import", "require(", "import("]
        .iter()
        .any(|word| before.ends_with(word));
    !is_in_a_tag && !is_a_module
}

/// The nearest comment before a string that says something of it: between the two there is no other string and no end of a
/// statement, and the string begins on the next line at the latest.
fn comment_before(structure: &Structure, text: &str, node: usize) -> Option<(Range<usize>, Said)> {
    let nodes = structure.nodes();
    let start = nodes[node].range().start;
    let before = nodes[..node].iter().rev();
    let mut before = before.filter(|other| other.range().end <= start);
    let comment = before.find(|other| {
        let is_a_string = matches!(other.kind, Kind::String | Kind::Template);
        is_a_string || other.kind.is_comment()
    })?;
    if !comment.kind.is_comment() {
        return None;
    }
    let between = &text[comment.range().end..start];
    if between.contains([';', ')', '}']) || between.matches('\n').count() > 1 {
        return None;
    }
    let is_between_marks = comment.kind == Kind::BlockComment;
    let said = said_in(&text[comment.inside()], is_between_marks)?;
    Some((comment.range(), said))
}

fn is_of_a_path(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '$' | '.')
}

/// The text without the types it ends with: `sql` of `sql<User>`.
fn without_types(text: &str) -> &str {
    let text = text.trim_end();
    if !text.ends_with('>') || text.ends_with("=>") {
        return text;
    }
    let mut depth = 0_i32;
    let open = text.char_indices().rev().find(|(_, letter)| {
        depth += i32::from(*letter == '>') - i32::from(*letter == '<');
        depth == 0
    });
    open.map_or("", |(open, _)| &text[..open])
}

/// The name with dots that a text ends with; types between it and the end are left out: `sql<User>`.
fn path_before(text: &str) -> &str {
    let text = without_types(text);
    let start = text.trim_end_matches(is_of_a_path).len();
    &text[start..]
}

/// The tag of the template at a node: its name with dots, and `()` for each call in it, whatever its arguments are:
/// `styled().attrs()` for `styled(Button).attrs({ … })`. Empty: it has none.
fn tag_before(structure: &Structure, text: &str, node: usize) -> String {
    let nodes = structure.nodes();
    let mut before = &text[..nodes[node].range().start];
    let mut tag = String::new();
    if before.ends_with(char::is_whitespace) {
        return tag;
    }
    loop {
        before = without_types(before);
        if before.ends_with(')') {
            let is_it = |range: Range<usize>| range.end == before.len();
            let mut calls = nodes[..node].iter().rev();
            let call = calls.find(|it| it.kind == Kind::Parentheses && is_it(it.range()));
            let Some(call) = call else {
                return String::new();
            };
            tag.insert_str(0, "()");
            before = &text[..call.range().start];
            continue;
        }
        let path = path_before(before);
        if path.is_empty() {
            // The brackets of `(a)` are no call.
            return String::new();
        }
        tag.insert_str(0, path);
        before = &before[..before.len() - path.len()];
        // `.attrs` of `styled(Button).attrs`, on the next line maybe.
        if !path.starts_with('.') {
            return tag;
        }
        before = before.trim_end();
        if !before.ends_with([')', '>']) {
            return tag;
        }
    }
}

/// What a string in the language of a rule is read between. The style of an element is declarations without the braces that
/// go around them in a sheet: without them their names would be read as selectors.
fn frame(
    language: &Embedded,
    text: &str,
    inside: &Range<usize>,
    holes: &[Range<usize>],
) -> [&'static str; 2] {
    if !matches!(language.name, "CSS" | "SCSS") {
        return [""; 2];
    }
    let mut read = String::with_capacity(inside.len());
    let mut at = inside.start;
    for hole in holes {
        read.push_str(&text[at..hole.start]);
        read.push('x');
        at = hole.end;
    }
    read.push_str(&text[at..inside.end]);
    let sheet = sheet::read(&read, true);
    // A variable stands outside of the braces in a sheet too.
    let is_bare = sheet.declarations.iter().any(|it| {
        let name = &read[it.name.clone()];
        it.block.is_none() && !name.starts_with(['$', '-'])
    });
    if is_bare { ["a {", "}"] } else { [""; 2] }
}

/// The function and the number of its argument that a string is.
fn call_around<'a>(structure: &Structure, text: &'a str, node: usize) -> Option<(&'a str, usize)> {
    let nodes = structure.nodes();
    let parent = structure.parent(node)?;
    let brackets = &nodes[parent];
    if brackets.kind != Kind::Parentheses {
        return None;
    }
    let path = path_before(&text[..brackets.range().start]);
    // The commas right in the brackets.
    let start = nodes[node].range().start;
    let own = nodes.iter().enumerate().skip(parent + 1);
    let own = own.take_while(|(_, other)| other.range().start < start);
    let inside = own.filter(|(at, _)| structure.parent(*at) == Some(parent));
    let (mut at, mut commas) = (brackets.inside().start, 0);
    for (_, other) in inside {
        commas += text[at..other.range().start].matches(',').count();
        at = other.range().end;
    }
    commas += text[at..start].matches(',').count();
    (!path.is_empty()).then_some((path, commas + 1))
}

/// The name that gets the string: `const a = '…'`, `a: '…'`, `a: string = '…'`.
fn name_before(text: &str) -> Option<&str> {
    let before = text.trim_end();
    let before = before
        .strip_suffix('=')
        .or_else(|| before.strip_suffix(':'))?;
    // Not `==`, not `=>`, not `a ? b : '…'`.
    if before.ends_with(['=', '!', '<', '>']) {
        return None;
    }
    let line = &before[before
        .rfind(['\n', ';', ',', '{', '('])
        .map_or(0, |at| at + 1)..];
    if line.contains('?') && !line.contains("?:") {
        return None;
    }
    // What stands before the type.
    let name = line.split(": ").next().unwrap_or(line).trim_end();
    let name = name.trim_end_matches('?').trim_matches(['\'', '"']);
    let name = path_before(name);
    (!name.is_empty()).then_some(name)
}

/// The strings of the places of a text that are in another language, in their order.
pub fn injections(
    structure: &Structure,
    text: &str,
    places: &[Range<usize>],
    rules: &[Rule],
) -> Vec<Injection> {
    let nodes = structure.nodes();
    let is_in_sight = |range: &Range<usize>| {
        let mut places = places.iter();
        places.any(|place| range.start < place.end && place.start < range.end)
    };
    let strings = nodes.iter().enumerate().filter(|(_, node)| {
        matches!(node.kind, Kind::String | Kind::Template) && is_in_sight(&node.range())
    });
    let found = strings.filter_map(|(at, node)| {
        if !may_have_one(structure, text, at) {
            return None;
        }
        let before = &text[..node.range().start];
        let holes = nodes.iter().enumerate().skip(at + 1);
        let holes = holes.take_while(|(_, hole)| hole.range().start < node.range().end);
        let holes = holes.filter(|(hole, _)| structure.parent(*hole) == Some(at));
        let holes: Vec<Range<usize>> = holes.map(|(_, hole)| hole.range()).collect();
        let by_a_comment = comment_before(structure, text, at);
        let (by, said) = match by_a_comment {
            Some((comment, said)) => (By::Comment(comment), said),
            None => {
                let mut tag = None;
                let rule = rules.iter().find(|rule| match rule.around {
                    Around::Tag => {
                        let tag = tag.get_or_insert_with(|| match node.kind {
                            Kind::Template => tag_before(structure, text, at),
                            _ => String::new(),
                        });
                        !tag.is_empty() && rule.fits(tag)
                    }
                    Around::Call(number) => {
                        call_around(structure, text, at).is_some_and(|(path, own)| {
                            (number == 0 || number == own) && rule.fits(path)
                        })
                    }
                    Around::Name => name_before(before).is_some_and(|name| rule.fits(name)),
                    Around::Text => is_query(rule.language, &text[node.inside()]),
                })?;
                let [prefix, suffix] = frame(rule.language, text, &node.inside(), &holes);
                let said = Said {
                    language: rule.language,
                    prefix: prefix.to_owned(),
                    suffix: suffix.to_owned(),
                };
                (By::Rule, said)
            }
        };
        Some(Injection {
            range: node.range(),
            inside: node.inside(),
            holes,
            language: said.language,
            prefix: said.prefix,
            suffix: said.suffix,
            by,
        })
    });
    found.collect()
}

/// The string around a caret that may have a language: its place, and where a comment before it goes — before the tag of a
/// template.
pub fn string_at(structure: &Structure, text: &str, caret: usize) -> Option<(Range<usize>, usize)> {
    let nodes = structure.nodes().iter().enumerate();
    let mut here = nodes.filter(|(_, node)| {
        let inside = node.inside();
        inside.start <= caret && caret <= inside.end
    });
    // The innermost node: the code of `${…}` is no string.
    let (at, node) = here.next_back()?;
    if !matches!(node.kind, Kind::String | Kind::Template) || !may_have_one(structure, text, at) {
        return None;
    }
    let start = node.range().start;
    let tag = match node.kind {
        Kind::Template if !text[..start].ends_with(char::is_whitespace) => {
            let before = &text[..start];
            let path = path_before(before);
            match path.is_empty() {
                true => start,
                // `path` is a part of the text before the string.
                false => path.as_ptr() as usize - text.as_ptr() as usize,
            }
        }
        _ => start,
    };
    Some((node.range(), tag))
}
