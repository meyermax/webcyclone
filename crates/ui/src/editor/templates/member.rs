//! A method of a parent, whole (E46, docs/decisions/0181): in the body of a class the name of a method that a parent
//! has becomes its signature and a body that calls the parent. The server of TypeScript says the names only, so the
//! signature is read from the text where the parent is declared; the types are written as they are there, with the type
//! arguments of `extends` in the places of the parameters.

use std::ops::Range;

use super::scan;

/// The words before the name of a member.
const MODIFIERS: [&str; 10] = [
    "public",
    "protected",
    "private",
    "static",
    "abstract",
    "override",
    "readonly",
    "async",
    "declare",
    "accessor",
];

/// A class or an interface that a class extends or implements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parent {
    /// The place of its name in the text of the class: the last name of `ns.Base`.
    pub name: Range<usize>,
    /// The type arguments, as they are written.
    pub arguments: Vec<String>,
    /// Named after `implements`: the class has to have all of its members.
    pub is_implemented: bool,
}

/// The body of a class with the caret where the name of a member goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InClass {
    pub parents: Vec<Parent>,
    /// The members the class has: they are not offered.
    pub own: Vec<String>,
    /// The modifiers that are typed before the name.
    pub typed: Vec<String>,
}

/// A method of a parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    pub name: String,
    is_protected: bool,
    is_static: bool,
    /// `<T>`, or nothing.
    generics: String,
    parameters: Vec<Parameter>,
    result: Option<String>,
    /// Whether the parent has a body to call, and whether the body returns something.
    body: Option<bool>,
    pub is_abstract: bool,
    pub is_optional: bool,
}

/// A field of a parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub type_: Option<String>,
    pub is_abstract: bool,
    pub is_optional: bool,
    is_readonly: bool,
    is_protected: bool,
}

/// How the code of a member is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writing {
    /// Not in JavaScript.
    pub types: bool,
    /// One step of the indentation.
    pub unit: String,
    pub quote: char,
    /// A semicolon, or nothing.
    pub end: &'static str,
    /// The word `override` before what a class of the parent has.
    pub says_override: bool,
    /// A comment that takes the words of the parent.
    pub has_doc: bool,
    pub body: Body,
}

/// What a method does until a person writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Throws,
    /// What the parent does.
    CallsParent,
    Empty,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Parameter {
    /// `...rest` with its dots.
    name: String,
    /// What follows the name: `?: string`, ` = 1`.
    rest: String,
}

/// What a declaration has: its methods, the names of its type parameters, the names of its own parents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Declared {
    pub methods: Vec<Method>,
    pub fields: Vec<Field>,
    pub is_interface: bool,
    generics: Vec<String>,
    /// The parents with their type arguments, by the last part of the name.
    pub parents: Vec<(String, Vec<String>)>,
    /// How many of them are after `extends`: they are the first ones.
    pub extended: usize,
}

/// The parts of `code` between the commas that are in no brackets, the angle ones too.
pub fn parts(code: &str) -> Vec<&str> {
    let bytes = code.as_bytes();
    let (mut parts, mut from, mut at, mut depth) = (Vec::new(), 0, 0, 0_isize);
    while at < code.len() {
        match bytes[at] {
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b'>' if at > 0 && bytes[at - 1] == b'=' => {}
            b')' | b']' | b'}' | b'>' => depth -= 1,
            b',' if depth == 0 => {
                parts.push(&code[from..at]);
                from = at + 1;
            }
            _ => {}
        }
        at = scan::after(code, at);
    }
    parts.push(&code[from..]);
    parts.retain(|part| !part.trim().is_empty());
    parts
}

/// The end of the angle brackets that open at `at`, after the closing one; `at` when there are none.
fn after_angles(code: &str, at: usize) -> usize {
    let bytes = code.as_bytes();
    if bytes.get(at) != Some(&b'<') {
        return at;
    }
    let (mut now, mut depth) = (at, 0_usize);
    while now < code.len() {
        match bytes[now] {
            b'<' => depth += 1,
            b'>' if bytes[now - 1] != b'=' => {
                depth -= 1;
                if depth == 0 {
                    return now + 1;
                }
            }
            _ => {}
        }
        now = scan::after(code, now);
    }
    code.len()
}

fn inside(brackets: &str) -> &str {
    let from = usize::from(!brackets.is_empty());
    &brackets[from..brackets.len().saturating_sub(1).max(from)]
}

/// The place of the word `word` in the code, outside of the angle brackets.
pub fn word(code: &str, word: &str) -> Option<usize> {
    let mut at = 0;
    while at < code.len() {
        if code.as_bytes()[at] == b'<' {
            at = after_angles(code, at);
            continue;
        }
        let end = scan::name_end(code, at);
        if &code[at..end] == word {
            return Some(at);
        }
        at = if end > at { end } else { scan::after(code, at) };
    }
    None
}

/// The parents of a declaration by its header, from after its own name to the brace.
pub fn parents(header: &str) -> Vec<Parent> {
    let mut parents = Vec::new();
    for clause in ["extends", "implements"] {
        let Some(at) = word(header, clause) else {
            continue;
        };
        let from = at + clause.len();
        let to = word(&header[from..], "implements").map_or(header.len(), |end| from + end);
        for part in parts(&header[from..to]) {
            let start = part.as_ptr() as usize - header.as_ptr() as usize;
            let bare = part.trim_start();
            let start = start + part.len() - bare.len();
            // `ns.Base`: the last name.
            let path = bare
                .find(|it: char| !(scan::is_part_of_a_name(it) || it == '.'))
                .unwrap_or(bare.len());
            let name = bare[..path].rfind('.').map_or(0, |dot| dot + 1);
            if name == path || bare[path..].starts_with('(') {
                continue; // `extends mixin(Base)`
            }
            let angles = &bare[path..after_angles(bare, path)];
            let arguments = parts(inside(angles)).into_iter();
            parents.push(Parent {
                name: start + name..start + path,
                arguments: arguments.map(|part| part.trim().to_owned()).collect(),
                is_implemented: clause == "implements",
            });
        }
    }
    parents
}

/// The class whose body has the caret where the name of a member goes; `start` is the start of the name.
pub fn class_around(text: &str, start: usize) -> Option<InClass> {
    let line = text[..start].rfind('\n').map_or(0, |feed| feed + 1);
    let (byte, open) = scan::opened(text, start)?;
    if byte != b'{' {
        return None;
    }
    // Only modifiers stand before the name on its line, or the brace of the class.
    let before = text[line.max(open + 1)..start].split_whitespace();
    let typed: Vec<String> = before.map(str::to_owned).collect();
    if !typed.iter().all(|word| MODIFIERS.contains(&word.as_str())) {
        return None;
    }
    let header = text[..open].rfind([';', '}', '{']).map_or(0, |at| at + 1);
    let class = header + word(&text[header..open], "class")? + "class".len();
    let mut parents = parents(&text[class..open]);
    for parent in &mut parents {
        parent.name = class + parent.name.start..class + parent.name.end;
    }
    let end = scan::find(text, open + 1, b"}").map_or(text.len(), |(_, end)| end);
    let own = members(text, open + 1, end);
    let own = own
        .into_iter()
        .filter(|member| member.at != start)
        .map(|member| member.name.to_owned());
    Some(InClass {
        own: own.collect(),
        parents,
        typed,
    })
}

/// A member of a body as it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member<'a> {
    /// With `#` when it is private that way.
    pub name: &'a str,
    /// Where the name is.
    pub at: usize,
    /// From its decorators and modifiers to its semicolon.
    pub range: Range<usize>,
    pub modifiers: Vec<&'a str>,
    /// After the name of a method: its type parameters, its parameters, its result and its body.
    pub method: Option<(&'a str, &'a str, Option<&'a str>, Option<&'a str>)>,
    /// Of a field: its type.
    pub type_: Option<&'a str>,
    /// Of a field: whether it has a value where it is declared.
    pub has_value: bool,
    pub is_optional: bool,
}

impl Member<'_> {
    pub fn is(&self, modifier: &str) -> bool {
        self.modifiers.contains(&modifier)
    }
}

/// The end of the type that starts at `at`: before a body, a semicolon, a comma or the end of the line.
fn type_end(text: &str, at: usize) -> usize {
    let bytes = text.as_bytes();
    let mut now = at;
    // Whether a type is expected: a brace here is a type of an object, not a body.
    let mut expects = true;
    while now < text.len() {
        match bytes[now] {
            b'{' if !expects => return now,
            b'{' | b'(' | b'[' => {
                let close = scan::find(text, now + 1, b")]}").map_or(text.len(), |(_, at)| at);
                now = (close + 1).min(text.len());
                expects = false;
                continue;
            }
            b'<' => {
                now = after_angles(text, now);
                expects = false;
                continue;
            }
            b';' | b',' | b'}' => return now,
            b'\n' if !expects => return now,
            // The value of a field.
            b'=' if !expects && bytes.get(now + 1) != Some(&b'>') => return now,
            b'|' | b'&' => expects = true,
            b'=' if bytes.get(now + 1) == Some(&b'>') => {
                now += 2;
                expects = true;
                continue;
            }
            byte if !byte.is_ascii_whitespace() => expects = false,
            _ => {}
        }
        now = scan::after(text, now);
    }
    text.len()
}

/// The members of a class or of an interface with this body.
pub fn members(text: &str, from: usize, end: usize) -> Vec<Member<'_>> {
    let text = &text[..end];
    let bytes = text.as_bytes();
    let mut members = Vec::new();
    let mut at = from;
    // Where the decorators of the next one start.
    let mut decorated = None;
    loop {
        at = scan::trimmed(text, at);
        if at >= end {
            return members;
        }
        if matches!(bytes[at], b';' | b',' | b'*') {
            at += 1;
            continue;
        }
        if bytes[at] == b'@' {
            // A decorator with its arguments.
            decorated = decorated.or(Some(at));
            at += 1;
            while at < end && (bytes[at] == b'.' || scan::name_end(text, at) > at) {
                at = scan::name_end(text, at).max(at + usize::from(bytes[at] == b'.'));
            }
            if bytes.get(at) == Some(&b'(') {
                at = scan::find(text, at + 1, b")").map_or(end, |(_, close)| close + 1);
            }
            continue;
        }
        let mut modifiers = Vec::new();
        let first = decorated.take().unwrap_or(at);
        let (mut start, mut after) = (at, scan::name_end(text, at));
        loop {
            let next = scan::trimmed(text, after);
            let is_a_word = MODIFIERS.contains(&&text[start..after])
                || matches!(&text[start..after], "get" | "set");
            let goes_on = bytes.get(next).is_some_and(|byte| {
                !matches!(
                    byte,
                    b'(' | b':' | b'=' | b';' | b'?' | b'!' | b'<' | b',' | b'}'
                )
            });
            if !is_a_word || !goes_on {
                break;
            }
            modifiers.push(&text[start..after]);
            start = next + usize::from(bytes[next] == b'*');
            after = scan::name_end(text, start);
        }
        if bytes.get(start) == Some(&b'#') {
            after = scan::name_end(text, start + 1);
        }
        if after == start {
            // `"name"`, `[name]`, a block of `static`: nothing to override by its name.
            at = match bytes[start] {
                b'[' | b'{' | b'(' => {
                    scan::find(text, start + 1, b"]})").map_or(end, |(_, at)| at + 1)
                }
                _ => scan::after(text, start),
            };
            if bytes[start] == b'{' {
                continue;
            }
            after = scan::name_end(text, at);
        }
        let mark = usize::from(bytes.get(start) == Some(&b'#'));
        let name = &text[start..scan::name_end(text, (start + mark).min(end))];
        let place = start;
        let is_optional = bytes.get(after) == Some(&b'?');
        let (mut type_, mut has_value) = (None, false);
        let mark = after + usize::from(bytes.get(after) == Some(&b'?'));
        let angles = after_angles(text, mark);
        let mut method = None;
        if bytes.get(angles) == Some(&b'(') {
            let close = scan::find(text, angles + 1, b")").map_or(end, |(_, at)| at);
            let parameters = text.get(angles + 1..close).unwrap_or_default();
            // What follows it may be a comment of the next member.
            let mut stop = (close + 1).min(end);
            let mut now = scan::trimmed(text, stop);
            // The result is on the line of the parameters: what is on the next one is another member.
            let mut result = None;
            if bytes.get(now) == Some(&b':') {
                let to = type_end(text, now + 1);
                result = Some(text[now + 1..to].trim());
                stop = to;
                now = scan::trimmed(text, to);
            }
            let mut body = None;
            if bytes.get(now) == Some(&b'{') {
                let close = scan::find(text, now + 1, b"}").map_or(end, |(_, at)| at);
                body = Some(&text[now + 1..close]);
                stop = (close + 1).min(end);
            }
            method = Some((&text[mark..angles], parameters, result, body));
            at = stop;
        } else {
            let sign = after + usize::from(matches!(bytes.get(after), Some(b'?' | b'!')));
            let mut now = after;
            let colon = scan::trimmed(text, sign.min(end));
            if bytes.get(colon) == Some(&b':') {
                now = type_end(text, colon + 1);
                type_ = Some(text[colon + 1..now].trim());
            }
            let value = scan::trimmed(text, now.min(end));
            has_value = bytes.get(value) == Some(&b'=');
            if has_value || type_.is_none() {
                now = scan::find(text, now, b";\n").map_or(end, |(_, at)| at);
            }
            at = now;
        }
        at += usize::from(bytes.get(at) == Some(&b';'));
        if !name.is_empty() {
            members.push(Member {
                name,
                at: place,
                range: first..place + text[place..at.max(place)].trim_end().len(),
                modifiers,
                method,
                type_,
                has_value,
                is_optional,
            });
        }
    }
}

/// The class or the interface whose name is at `name` in the text that declares it.
pub fn declared(text: &str, name: usize) -> Option<Declared> {
    let after = scan::name_end(text, name);
    let generics = after_angles(text, after);
    let mut open = generics;
    loop {
        match text.as_bytes().get(open)? {
            b'{' => break,
            b';' => return None,
            b'<' => open = after_angles(text, open),
            _ => open = scan::after(text, open),
        }
    }
    let end = scan::find(text, open + 1, b"}")?.1;
    let header = &text[generics..open];
    let mut methods: Vec<Method> = Vec::new();
    let mut fields = Vec::new();
    for member in members(text, open + 1, end) {
        let has = |word: &str| member.is(word);
        let is_hidden = has("private") || member.name.starts_with('#');
        let Some((angles, parameters, result, body)) = member.method else {
            if !is_hidden && !has("static") {
                fields.push(Field {
                    name: member.name.to_owned(),
                    type_: member.type_.map(str::to_owned),
                    is_abstract: has("abstract"),
                    is_optional: member.is_optional,
                    is_readonly: has("readonly"),
                    is_protected: has("protected"),
                });
            }
            continue;
        };
        let is_out = is_hidden || has("get") || has("set") || member.name == "constructor";
        // Of several signatures the first one: the last is the one of the body, for every one of them.
        let known = methods.iter_mut().find(|known| known.name == member.name);
        let returns = |body: &str| body.contains("return ");
        match known {
            _ if is_out => {}
            Some(known) => known.body = known.body.or(body.map(returns)),
            None => methods.push(Method {
                name: member.name.to_owned(),
                is_protected: has("protected"),
                is_static: has("static"),
                generics: angles.to_owned(),
                parameters: parts(parameters).into_iter().map(parameter).collect(),
                result: result.map(str::to_owned),
                body: body.map(returns),
                is_abstract: has("abstract"),
                is_optional: member.is_optional,
            }),
        }
    }
    let parameters = parts(inside(&text[after..generics])).into_iter();
    let parameters = parameters.map(|part| {
        let part = part.trim_start();
        part[..scan::name_end(part, 0)].to_owned()
    });
    let of_name = |parent: Parent| (header[parent.name].to_owned(), parent.arguments);
    let parents = parents(header);
    let extended = parents.iter().filter(|parent| !parent.is_implemented);
    let extended = extended.count();
    let before = text[..name].trim_end();
    Some(Declared {
        methods,
        fields,
        is_interface: before.ends_with("interface"),
        generics: parameters.collect(),
        parents: parents.into_iter().map(of_name).collect(),
        extended,
    })
}

/// The place of the name in `class Name` or `interface Name` of the text.
pub fn declaration_of(text: &str, name: &str) -> Option<usize> {
    let mut places = text.match_indices(name).map(|(at, _)| at);
    places.find(|at| is_declared_at(text, name, *at))
}

/// Whether the text declares a class or an interface of this name at the place.
fn is_declared_at(text: &str, name: &str, at: usize) -> bool {
    let before = text[..at].trim_end_matches(' ');
    let word = &before[scan::name_start(before, before.len())..];
    before.len() < at
        && matches!(word, "class" | "interface")
        && text.get(at..scan::name_end(text, at)) == Some(name)
}

/// How many parents of a type are looked for, the ones of the parents too: a chain that goes round ends.
const ANCESTORS: usize = 24;

/// The parents of the class or the interface that the text declares at the place, as a type is written, with the parents
/// of the ones that are declared in the same text.
pub fn ancestors(text: &str, name: &str, at: usize, arguments: Vec<String>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let mut left = match is_declared_at(text, name, at) {
        true => vec![(at, arguments)],
        false => Vec::new(),
    };
    while let Some((at, arguments)) = left.pop() {
        let Some(declared) = declared(text, at) else {
            continue;
        };
        for (parent, arguments) in declared.with_arguments(&arguments).parents {
            let written = match arguments.is_empty() {
                true => parent.clone(),
                false => format!("{parent}<{}>", arguments.join(", ")),
            };
            if all.contains(&written) || all.len() == ANCESTORS {
                continue;
            }
            all.push(written);
            left.extend(declaration_of(text, &parent).map(|at| (at, arguments)));
        }
    }
    all
}

fn parameter(code: &str) -> Parameter {
    let mut code = code.trim();
    // `private readonly name` of a constructor is not here; `this: Type` is a parameter of the types only.
    let dots = if code.starts_with("...") { 3 } else { 0 };
    let end = scan::name_end(code, dots);
    if end > dots {
        return Parameter {
            name: code[..end].to_owned(),
            rest: code[end..].to_owned(),
        };
    }
    // A pattern: the override takes the whole value.
    if let Some((_, close)) = scan::find(code, 1.min(code.len()), b"}]") {
        code = &code[close + 1..];
    }
    Parameter {
        name: "value".into(),
        rest: code.to_owned(),
    }
}

impl Declared {
    /// The type parameters become the arguments that a child gives.
    pub fn with_arguments(mut self, arguments: &[String]) -> Self {
        let pairs: Vec<(&String, &String)> = self.generics.iter().zip(arguments).collect();
        let replaced = |code: &str| {
            let (mut out, mut at) = (String::with_capacity(code.len()), 0);
            while at < code.len() {
                let end = scan::name_end(code, at).max(scan::after(code, at).min(code.len()));
                let piece = &code[at..end];
                let pair = pairs.iter().find(|(name, _)| *name == piece);
                out.push_str(pair.map_or(piece, |(_, argument)| argument));
                at = end;
            }
            out
        };
        for method in &mut self.methods {
            for parameter in &mut method.parameters {
                parameter.rest = replaced(&parameter.rest);
            }
            method.result = method.result.as_deref().map(replaced);
        }
        for field in &mut self.fields {
            field.type_ = field.type_.as_deref().map(replaced);
        }
        for (_, of_parent) in &mut self.parents {
            for argument in of_parent {
                *argument = replaced(argument);
            }
        }
        self
    }
}

impl Method {
    /// The parameters and the result as the list shows them.
    pub fn signature(&self) -> String {
        let parameters = self.parameters.iter();
        let parameters: Vec<String> = parameters
            .map(|parameter| format!("{}{}", parameter.name, parameter.rest))
            .collect();
        let result = self.result.iter().map(|result| format!(": {result}"));
        let result: String = result.collect();
        format!("{}({}){result}", self.generics, parameters.join(", "))
    }

    /// Whether it is offered after these modifiers.
    pub fn is_after(&self, typed: &[String]) -> bool {
        self.is_static == typed.iter().any(|word| word == "static")
    }

    /// The template of the method for the child: what is typed before the name stays. Without `types`, for JavaScript,
    /// the names alone.
    pub fn template(&self, typed: &[String], types: bool) -> String {
        let needs_protected =
            self.is_protected && types && !typed.iter().any(|it| it == "protected");
        let before = if needs_protected { "protected " } else { "" };
        let names: Vec<&str> = self.parameters.iter().map(|it| it.name.as_str()).collect();
        let head = match types {
            true => self.signature(),
            false => format!("({})", names.join(", ")),
        };
        let body = match self.body {
            None => "$END$".to_owned(),
            Some(returns) => {
                let is_void = |result: &String| matches!(result.as_str(), "void" | "Promise<void>");
                let gives = self
                    .result
                    .as_ref()
                    .map_or(returns, |result| !is_void(result));
                let call = format!("super.{}({});", self.name, names.join(", "));
                let call = call.replace('$', "$$");
                match gives {
                    true => format!("return {call}$END$"),
                    false => format!("{call}$END$"),
                }
            }
        };
        let head = format!("{before}{}{head}", self.name).replace('$', "$$");
        // The lines of a long signature are the ones of the parent: here it is one line.
        let head = head.split_whitespace().collect::<Vec<_>>().join(" ");
        format!("{head} {{\n\t{body}\n}}")
    }

    pub fn is_static(&self) -> bool {
        self.is_static
    }

    /// Whether the parent has a body of it.
    pub fn has_body(&self) -> bool {
        self.body.is_some()
    }

    /// The code of the method of a child, without the indentation of its place.
    pub fn code(&self, writing: &Writing) -> String {
        let Writing {
            types, unit, end, ..
        } = writing;
        let names: Vec<&str> = self.parameters.iter().map(|it| it.name.as_str()).collect();
        let names = names.join(", ");
        let head = match types {
            true => self.signature(),
            false => format!("({names})"),
        };
        let words = [
            (self.is_protected && *types).then_some("protected "),
            self.is_static.then_some("static "),
            (writing.says_override && *types).then_some("override "),
        ];
        let words: String = words.into_iter().flatten().collect();
        let head = format!("{words}{}{head}", self.name);
        let head = head.split_whitespace().collect::<Vec<_>>().join(" ");
        let quote = writing.quote;
        let body = match writing.body {
            Body::Throws => {
                format!("{unit}throw new Error({quote}Method not implemented.{quote}){end}\n")
            }
            Body::CallsParent => {
                let is_void = |result: &String| matches!(result.as_str(), "void" | "Promise<void>");
                let result = self.result.as_ref();
                let gives = result.map_or(self.body == Some(true), |result| !is_void(result));
                let gives = if gives { "return " } else { "" };
                format!("{unit}{gives}super.{}({names}){end}\n", self.name)
            }
            Body::Empty => String::new(),
        };
        format!("{}{head} {{\n{body}}}", doc(writing))
    }
}

/// The comment above a member of a child.
fn doc(writing: &Writing) -> &'static str {
    if writing.has_doc {
        "/** @inheritDoc */\n"
    } else {
        ""
    }
}

impl Field {
    /// The name with its type, as the list shows it.
    pub fn signature(&self) -> String {
        let type_ = self.type_.iter().map(|type_| format!(": {type_}"));
        format!("{}{}", self.name, type_.collect::<String>())
    }

    /// The code of the field of a child.
    pub fn code(&self, writing: &Writing) -> String {
        let doc = doc(writing);
        if !writing.types {
            return format!("{doc}{}{}", self.name, writing.end);
        }
        let words = [
            self.is_protected.then_some("protected "),
            writing.says_override.then_some("override "),
            self.is_readonly.then_some("readonly "),
        ];
        let words: String = words.into_iter().flatten().collect();
        let mark = if self.is_optional { "?" } else { "" };
        let type_ = self.type_.iter().map(|type_| format!(": {type_}"));
        let type_ = type_.collect::<String>();
        let type_ = type_.split_whitespace().collect::<Vec<_>>().join(" ");
        format!("{doc}{words}{}{mark}{type_}{}", self.name, writing.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARENT: &str = r#"
abstract class Other { no(): void {} }
export abstract class Base<T, K extends string = "a;b"> extends lib.Root<T[]> implements Named {
  static of(): Base<never> { return null!; }
  #hidden(): void {}
  private secret() { return 1; }
  readonly handler = (a: string) => { return a; };
  count = 1
  constructor(private readonly a: string) { super(); }
  get size(): number { return 1; }
  @log({ level: "}" })
  protected area(scale = 1, ...rest: T[]): Promise<{ a: T }> {
    // return }
    return load(scale);
  }
  abstract name(): string;
  find(key: K): T;
  find(key: string, by?: (item: T) => boolean): T | undefined {
    return undefined;
  }
  stop({ now }: { now: boolean }): void {
    this.x();
  }
  async *all<U>(
    first: U,
    second: Map<K, T>,
  ) { yield 1; }
}
"#;

    fn base() -> Declared {
        let name = declaration_of(PARENT, "Base").expect("the class");
        declared(PARENT, name).expect("its body")
    }

    fn method(declared: &Declared, name: &str) -> Method {
        let found = declared.methods.iter().find(|method| method.name == name);
        found.unwrap_or_else(|| panic!("no {name}")).clone()
    }

    /// E46: the methods of a class that a child can have, with their signatures; what is private, an accessor, a field or
    /// the constructor is none.
    #[test]
    fn e46_the_methods_of_a_parent_are_read_from_its_text() {
        let base = base();
        let all: Vec<String> = base
            .methods
            .iter()
            .map(|method| format!("{}{}", method.name, method.signature()))
            .collect();
        assert_eq!(
            all,
            [
                "of(): Base<never>",
                "area(scale = 1, ...rest: T[]): Promise<{ a: T }>",
                "name(): string",
                "find(key: K): T",
                "stop(value: { now: boolean }): void",
                "all<U>(first: U, second: Map<K, T>)",
            ]
        );
        assert_eq!(base.generics, ["T", "K"]);
        let parents = [
            ("Root".to_owned(), vec!["T[]".to_owned()]),
            ("Named".to_owned(), vec![]),
        ];
        assert_eq!(base.parents, parents);
        assert_eq!(declaration_of(PARENT, "Bas"), None);
        assert_eq!(declaration_of("classBase; class Base {}", "Base"), Some(17));
        assert_eq!(declaration_of(PARENT, "Named"), None, "only named there");
    }

    /// E46: the template calls the parent when it has a body, gives its value back when there is one, and takes the type
    /// arguments of the child.
    #[test]
    fn e46_the_method_calls_the_parent() {
        let base = base().with_arguments(&["number".into(), "\"x\"".into()]);
        let of = |name, typed: &[String]| method(&base, name).template(typed, true);
        assert_eq!(
            of("area", &[]),
            "protected area(scale = 1, ...rest: number[]): Promise<{ a: number }> {\n\treturn super.area(scale, \
             ...rest);$END$\n}"
        );
        assert!(of("area", &["protected".into()]).starts_with("area("));
        assert_eq!(of("name", &[]), "name(): string {\n\t$END$\n}");
        assert!(
            of("find", &[]).contains("return super.find(key);"),
            "{}",
            of("find", &[])
        );
        assert!(of("stop", &[]).ends_with("{\n\tsuper.stop(value);$END$\n}"));
        assert_eq!(
            method(&base, "area").template(&[], false),
            "area(scale, ...rest) {\n\treturn super.area(scale, ...rest);$END$\n}"
        );
        assert_eq!(base.parents[0].1, ["number[]"]);
        assert!(method(&base, "of").is_after(&["static".into()]));
        assert!(!method(&base, "of").is_after(&[]));
    }

    /// E46: the class is known by its header where the name of a member goes, with the members it has.
    #[test]
    fn e46_the_name_of_a_member_goes_into_the_body_of_a_class() {
        let class = |code: &str| {
            let at = code.find('|').expect("a caret");
            let text = code.replace('|', "");
            let class = class_around(&text, scan::name_start(&text, at))?;
            let parents = class.parents.iter();
            let names =
                parents.map(|it| format!("{}<{}>", &text[it.name.clone()], it.arguments.join(";")));
            Some((names.collect::<Vec<_>>(), class.own, class.typed))
        };
        let of = |names: &[&str]| names.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
        let code = "import a;\nexport class A<T extends B> extends ns.Base<T, Map<a, b>> implements C, D {\n  x = 1;\n  \
                    go() { a(); }\n  protected ar|\n  last(): void {}\n}";
        let (parents, own, typed) = class(code).expect("a class");
        assert_eq!(parents, ["Base<T;Map<a, b>>", "C<>", "D<>"]);
        assert_eq!(own, ["x", "go", "last"]);
        assert_eq!(typed, of(&["protected"]));
        assert!(class("class A extends B { ar| }").is_some());
        for code in [
            "class A extends B { go() { ar| } }",
            "class A extends B { x = ar| }",
            "const a = { ar| }",
            "class A extends B {}\nar|",
            "interface A extends B { ar| }",
        ] {
            assert_eq!(class(code), None, "{code}");
        }
        assert_eq!(
            class("class A extends mixin(B) { ar| }").unwrap().0,
            of(&[])
        );
    }

    /// E46: a method of an interface has no body to call.
    #[test]
    fn e46_a_method_of_an_interface_has_an_empty_body() {
        let text = "interface Shape {\n  name: string\n  area(): number\n  move?(by: { x: number }): void;\n}";
        let shape = declared(text, 10).unwrap();
        let of = |name| method(&shape, name).template(&[], true);
        assert_eq!(of("area"), "area(): number {\n\t$END$\n}");
        assert_eq!(of("move"), "move(by: { x: number }): void {\n\t$END$\n}");
        assert_eq!(shape.methods.len(), 2);
    }

    /// E46: what stands between the methods is no reason to lose one: decorators with and without arguments, names in
    /// brackets and quotes, fields without a semicolon, types that are objects or functions.
    #[test]
    fn e46_what_is_between_the_methods_is_passed() {
        let text = r#"class A {
  @Input() first(): { a: 1 } { return x; }
  @lib.bound second<F extends () => void>(run: F): () => void { return run; }
  [Symbol.iterator]() { return 1; }
  "quoted"() {
    return 2;
  }
  field: { now: string }
  third(): void {}
  list = [1, 2]
  fourth() { return 4; }
  fifth(): () => { a: A } { return 5; }
  sixth(): A | { b: B } { return 6; }
}"#;
        let found = declared(text, "class ".len()).expect("its body");
        let all: Vec<String> = found
            .methods
            .iter()
            .map(|method| format!("{}{}", method.name, method.signature()))
            .collect();
        assert_eq!(
            all,
            [
                "first(): { a: 1 }",
                "second<F extends () => void>(run: F): () => void",
                "third(): void",
                "fourth()",
                "fifth(): () => { a: A }",
                "sixth(): A | { b: B }",
            ]
        );
        assert!(
            method(&found, "fourth")
                .template(&[], true)
                .contains("return super.fourth()")
        );
        assert!(
            !method(&found, "third")
                .template(&[], true)
                .contains("return")
        );
    }

    /// E44: a type has the parents of its parents too, with the arguments that the children give; a chain that goes round
    /// ends, and what is no declaration has none.
    #[test]
    fn e44_the_parents_of_a_type() {
        let code = "interface Keeps<T> extends Holds<T[]> {}\ninterface Holds<T> { it: T }\n\
                    class Pet<T> extends Animal implements Keeps<T>, ns.Named {}\n\
                    class Dog extends Pet<string> {}\nclass Loop extends Loop {}\ntype Id = { a: Dog };";
        let of = |name: &str, arguments: Vec<String>| {
            let at = code.find(&format!(" {name}")).expect("the name") + 1;
            let mut all = ancestors(code, name, at, arguments);
            all.sort_unstable();
            all
        };
        let all = [
            "Animal",
            "Holds<string[]>",
            "Keeps<string>",
            "Named",
            "Pet<string>",
        ];
        assert_eq!(of("Dog", Vec::new()), all);
        assert_eq!(of("Keeps", vec!["User".into()]), ["Holds<User[]>"]);
        assert_eq!(of("Loop", Vec::new()), ["Loop"]);
        assert_eq!(of("Id", Vec::new()), [""; 0]);
        assert_eq!(ancestors(code, "Dog", 0, Vec::new()), [""; 0]);
    }
}
