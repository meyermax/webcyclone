//! A text as a refactoring of its code reads it (N18, docs/decisions/0187): the tree, the names, which expressions are
//! the same, and the manner the text is written in, so that what goes into it looks like what is there.

use std::{collections::HashSet, ops::Range, sync::Arc};

use crate::editor::syntax::{Id, Kind, Role, Syntax, comments, names::Names};

#[derive(Clone, Debug)]
pub struct Code {
    pub text: Arc<str>,
    pub syntax: Syntax,
    pub names: Names,
    /// TypeScript: what is declared may say its type and who sees it.
    pub is_typed: bool,
}

/// Why a refactoring is not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The caret is in nothing that the refactoring is about.
    NothingHere,
    /// The selection is not one whole expression.
    NotOneExpression,
    /// The code around has a mistake.
    NotUnderstood,
    /// The code uses a name, or `this`, `await`, that is not known where it would go.
    UsesWhatIsInside(String),
    /// A field needs a class around, a parameter a function that is called with parameters.
    NotInAClass,
    NotInAFunction,
    /// The last parameter takes the rest of what a call gives.
    TakesTheRest,
    /// The selection is neither whole statements nor an expression.
    NotWholeStatements,
    /// The selected statements leave the function, or the loop, at some of their ends only.
    LeavesInTheMiddle,
    /// There is no type at the caret, or no object type and no class.
    NotAType,
    NoMembers,
    /// Nothing is declared at the caret that could go by itself.
    NothingToDelete,
    /// The caret is in no name of a variable, a function or a method of the text (N48).
    NothingToInline,
    /// Nothing in the text says it.
    HasNoUsages(String),
    /// A name, `this` or `await` that is something else at the place it would come to.
    IsAnotherThere(String),
    /// The variable is given no value, or another one later.
    HasNoValue(String),
    IsChanged(String),
    /// A type or a tag says it, which cannot have a value.
    NeedsAName(String),
    /// The function is said in this line without a call.
    IsNotCalled(usize),
    CallsItself,
    /// The function returns before its end, and something is done with what it gives.
    ReturnsInTheMiddle,
    /// The function has statements, and the call is where none can be.
    IsInAnExpression,
    IsNotAwaited,
    /// What is given for a parameter may be `undefined`, for which its default stands.
    HasADefault(String),
    /// The caret is in no export, no import that could be written the other way.
    NotAnExport,
    NotAnImport,
    HasADefaultExport,
    IsExported(String),
    /// `export const a = 1, b = 2;`.
    ExportsSeveral,
    /// The name of a whole module stands by itself in a line.
    IsUsedAsAWhole(String, usize),
    /// The caret is in no variable whose parts the code uses.
    NothingToDestructure,
    /// The caret is in the head of no function that has a name.
    NotAFunction,
    NoParameters,
    /// A parameter is a pattern already, or declares a property of its class.
    NotPlainParameters,
    /// The function has several signatures, or no body.
    HasSignatures(String),
    /// The code asks whether the variable has a value.
    MayBeUndefined(String),
    /// The person did not change the parameters of the function in the text.
    IsAsBefore,
}

/// The indentation that a line of the text begins with.
pub fn blanks(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

impl Code {
    /// `None`: the language is not one that is refactored here.
    pub fn read(language: &str, text: Arc<str>) -> Option<Self> {
        let syntax = Syntax::of(language, &text)?;
        let names = Names::of(&syntax, &text);
        Some(Self {
            text,
            syntax,
            names,
            is_typed: language.starts_with("typescript"),
        })
    }

    pub fn of(&self, id: Id) -> &str {
        self.syntax.text(&self.text, id)
    }

    /// The number of the line a node begins in, as a person counts them.
    pub fn line_of(&self, id: Id) -> usize {
        self.text[..self.syntax.range(id).start]
            .matches('\n')
            .count()
            + 1
    }

    /// The word right behind a name that has others in it: `b` of `a.b`, in a value and in a type.
    pub fn key_behind(&self, name: Id) -> Option<Id> {
        let syntax = &self.syntax;
        let around = syntax.parent(name)?;
        match (syntax.kind(around), syntax.role(name)) {
            (Kind::Member, Role::Object) => syntax.child(around, Role::Name),
            (Kind::TypeName | Kind::Type, Role::Name) => syntax.child(around, Role::Key),
            _ => None,
        }
    }

    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |feed| feed + 1)
    }

    /// The indentation of the line a place is in.
    pub fn indentation_at(&self, at: usize) -> &str {
        let line = &self.text[self.line_start(at)..];
        blanks(line.split('\n').next().unwrap_or(line))
    }

    /// Whether only blanks stand before a place in its line.
    pub fn begins_its_line(&self, at: usize) -> bool {
        self.text[self.line_start(at)..at].trim().is_empty()
    }

    /// Whether the statements of the text end with a `;`: as most of them do.
    pub fn has_semicolons(&self) -> bool {
        let (mut with, mut without) = (0, 0);
        for id in self.syntax.inside(self.syntax.root()) {
            let ends = matches!(
                self.syntax.kind(id),
                Kind::Variables
                    | Kind::ExpressionStatement
                    | Kind::Import
                    | Kind::Return
                    | Kind::Throw
            );
            if ends && self.syntax.is_a_statement(id) {
                match self.of(id).ends_with(';') {
                    true => with += 1,
                    false => without += 1,
                }
            }
        }
        with >= without
    }

    /// Where the comments right above a statement begin; its own start without them.
    pub fn start_with_comments(&self, id: Id) -> usize {
        let start = self.syntax.range(id).start;
        let Some(around) = self.syntax.parent(id) else {
            return start;
        };
        let before = self.syntax.children(around).iter();
        let before = before.map(|id| self.syntax.range(*id).end);
        let before = before.filter(|end| *end <= start).max();
        let from = before.unwrap_or(self.syntax.range(around).start);
        let mut at = start;
        for comment in comments(&self.text, from..start).into_iter().rev() {
            let feeds = self.text[comment.end..at].matches('\n').count();
            if feeds > 1 || !self.begins_its_line(comment.start) {
                break;
            }
            at = comment.start;
        }
        at
    }

    /// Where a new line may go behind a statement or a member of a class: behind its `;` and a comment in the same line.
    pub fn behind(&self, id: Id) -> usize {
        let mut end = self.syntax.range(id).end;
        // The `;` is not of the member.
        if self.text[end..]
            .trim_start_matches([' ', '\t'])
            .starts_with(';')
        {
            end += self.text[end..].find(';').map_or(0, |at| at + 1);
        }
        let line = self.text[end..].split('\n').next().unwrap_or_default();
        let rest = line.trim();
        let is_a_comment = rest.starts_with("//") || rest.starts_with("/*") && rest.ends_with("*/");
        match is_a_comment {
            true => end + line.trim_end().len(),
            false => end,
        }
    }

    // The names.

    /// A name that nothing says yet in a node and around it: `wanted`, or `wanted` with a number.
    pub fn free_name(&self, wanted: &str, scope: Id) -> String {
        let taken = self.names.taken(&self.syntax, &self.text, scope);
        free_of(wanted, &taken)
    }

    /// A name that no member of a class has: the one around `id`.
    pub fn free_member(&self, wanted: &str, id: Id) -> String {
        let syntax = &self.syntax;
        let class = syntax.from(id).find(|at| syntax.kind(*at) == Kind::Class);
        let members = class.and_then(|class| syntax.child(class, Role::Body));
        let members = members
            .into_iter()
            .flat_map(|of| syntax.all(of, Role::Item));
        let keys = members.filter_map(|member| syntax.child(member, Role::Key));
        let taken: HashSet<String> = keys.map(|key| self.of(key).to_owned()).collect();
        free_of(wanted, &taken)
    }

    /// The name of a function, a method or a class, its own or the one of what it is the value of.
    pub fn name_of_what(&self, id: Id) -> Option<&str> {
        let syntax = &self.syntax;
        let own = |id: Id| {
            let name = syntax.child(id, Role::Name);
            name.or_else(|| syntax.child(id, Role::Key))
        };
        let around = || {
            let around = syntax
                .parent(id)
                .filter(|_| syntax.role(id) == Role::Value)?;
            let is_named = matches!(
                syntax.kind(around),
                Kind::Declarator | Kind::Field | Kind::Property
            );
            own(around).filter(|_| is_named)
        };
        own(id).or_else(around).map(|name| self.of(name))
    }

    /// The function whose `this`, or whose `await`, a node says: the first one around that has its own.
    pub fn owner(&self, id: Id, of_this: bool) -> Id {
        let owner = self.syntax.around(id).find(|around| {
            let kind = self.syntax.kind(*around);
            match of_this {
                true => matches!(
                    kind,
                    Kind::Function | Kind::Method | Kind::Field | Kind::StaticBlock | Kind::Class
                ),
                false => kind.is_a_function() || kind == Kind::StaticBlock,
            }
        });
        owner.unwrap_or(self.syntax.root())
    }

    /// What a node says that is of the function around it: `this`, `super`, `arguments`, `await`, `yield`.
    pub fn of_the_function(&self, id: Id) -> Option<bool> {
        match self.syntax.kind(id) {
            Kind::This | Kind::Super => Some(true),
            Kind::Name if self.of(id) == "arguments" => Some(true),
            Kind::Meta if self.of(id) == "new.target" => Some(true),
            Kind::Await | Kind::Yield => Some(false),
            _ => None,
        }
    }

    /// Whether the code of a node can stand right before `place`, or where `place` begins: nothing it says may be
    /// declared in there.
    pub fn can_stand_before(&self, id: Id, place: Id) -> Result<(), Refused> {
        self.can_stand_out_of(id, place, false)
    }

    /// The same where `this` is still what it is in `place`: in another member of the class.
    pub fn can_stand_out_of(&self, id: Id, place: Id, keeps_this: bool) -> Result<(), Refused> {
        for inside in self.syntax.inside(id) {
            let is_out_of_it = |of: Id| self.syntax.is_in(of, place) && !self.syntax.is_in(of, id);
            let declared = match self.syntax.kind(inside) {
                Kind::Name | Kind::TypeReference => self.names.declared(inside),
                _ => None,
            };
            let declared = declared.map(|of| self.names.declaration(of).name);
            let owner = self.of_the_function(inside);
            let owner = owner
                .map(|of_this| self.owner(inside, of_this))
                .filter(|owner| !(keeps_this && *owner == place && self.of(inside) == "this"));
            if declared.into_iter().chain(owner).any(is_out_of_it) {
                let word = match self.syntax.kind(inside) {
                    Kind::Await => "await",
                    Kind::Yield => "yield",
                    _ => self.of(inside),
                };
                return Err(Refused::UsesWhatIsInside(word.to_owned()));
            }
        }
        Ok(())
    }

    // The same code.

    /// Whether two nodes say the same: the same words with the same names, whatever the blanks between them are.
    pub fn is_same(&self, one: Id, other: Id) -> bool {
        let mut pairs = vec![(one, other)];
        while let Some((one, other)) = pairs.pop() {
            let kind = self.syntax.kind(one);
            let (inside, others) = (self.syntax.children(one), self.syntax.children(other));
            if kind != self.syntax.kind(other)
                || inside.len() != others.len()
                || self.words_between(one) != self.words_between(other)
            {
                return false;
            }
            let is_a_name = matches!(kind, Kind::Name | Kind::TypeReference);
            if is_a_name && self.names.declared(one) != self.names.declared(other) {
                return false;
            }
            let is_another_owner = self
                .of_the_function(one)
                .is_some_and(|of_this| self.owner(one, of_this) != self.owner(other, of_this));
            if is_another_owner {
                return false;
            }
            pairs.extend(inside.iter().copied().zip(others.iter().copied()));
        }
        true
    }

    /// What a node has itself, without the nodes in it: the brackets, the words of a template. The blanks count only
    /// where they are text.
    fn words_between(&self, id: Id) -> String {
        let range = self.syntax.range(id);
        let is_text = matches!(
            self.syntax.kind(id),
            Kind::Template | Kind::String | Kind::RegularExpression | Kind::Text
        );
        let mut words = String::new();
        let mut at = range.start;
        let mut take = |gap: Range<usize>| {
            let gap = &self.text[gap];
            match is_text {
                true => words.push_str(gap),
                false => words.extend(gap.split_whitespace()),
            }
            words.push('\n');
        };
        for child in self.syntax.children(id) {
            let child = self.syntax.range(*child);
            take(at..child.start.max(at));
            at = child.end;
        }
        take(at..range.end.max(at));
        words
    }
}

/// `wanted`, or `wanted` with the first number that makes it another name than all of `taken`.
pub fn free_of(wanted: &str, taken: &HashSet<String>) -> String {
    let is_free = |name: &str| !taken.contains(name) && !crate::editor::syntax::is_reserved(name);
    if is_free(wanted) {
        return wanted.to_owned();
    }
    let numbered = (1..).map(|number| format!("{wanted}{number}"));
    let mut free = numbered.filter(|name| is_free(name));
    free.next().unwrap_or_default()
}

/// The name of a value that has none, by what the value is: `user` for `getUser()`, `length` for `a.length`.
pub fn name_of(code: &Code, value: Id) -> String {
    let own = own_name(code, value);
    let name = own.or_else(|| name_around(code, value));
    let name = name.map(|name| as_a_variable(&name));
    name.filter(|name| !name.is_empty())
        .unwrap_or_else(|| by_its_kind(code, value).to_owned())
}

fn own_name(code: &Code, value: Id) -> Option<String> {
    let syntax = &code.syntax;
    let child = |role| syntax.child(value, role);
    match syntax.kind(value) {
        Kind::Name => Some(code.of(value).to_owned()),
        Kind::Member => Some(code.of(child(Role::Name)?).to_owned()),
        Kind::Index => {
            let index = child(Role::Index)?;
            match syntax.kind(index) {
                Kind::String => {
                    let key = code.of(index).trim_matches(['\'', '"']);
                    let is_a_name = key
                        .chars()
                        .all(|letter| letter.is_alphanumeric() || letter == '_');
                    is_a_name.then(|| key.to_owned())
                }
                _ => own_name(code, child(Role::Object)?).map(|name| one_of_many(&name)),
            }
        }
        Kind::Call | Kind::New | Kind::TaggedTemplate => {
            own_name(code, child(Role::Callee)?).map(|name| of_a_call(&name).to_owned())
        }
        Kind::Await | Kind::NonNull | Kind::Cast | Kind::Parenthesized => {
            own_name(code, child(Role::Value)?)
        }
        _ => None,
    }
}

/// The name that the place of a value gives it: `timeout` in `{ timeout: 1000 }` and in `<A timeout={1000}>`.
fn name_around(code: &Code, value: Id) -> Option<String> {
    let syntax = &code.syntax;
    let mut around = syntax.parent(value)?;
    if syntax.kind(around) == Kind::Hole {
        around = syntax.parent(around)?;
    }
    let is_named = matches!(
        syntax.kind(around),
        Kind::Property | Kind::Attribute | Kind::Field
    );
    let key = syntax.child(around, Role::Key).filter(|_| is_named)?;
    (syntax.kind(key) == Kind::Word).then(|| code.of(key).to_owned())
}

fn by_its_kind(code: &Code, value: Id) -> &'static str {
    match code.syntax.kind(value) {
        Kind::String | Kind::Template => "text",
        Kind::RegularExpression => "pattern",
        Kind::Array => "items",
        Kind::Object => "options",
        Kind::Arrow | Kind::Function => "callback",
        Kind::Element => "element",
        Kind::Binary => match code.syntax.operator(&code.text, value) {
            "==" | "===" | "!=" | "!==" | "<" | ">" | "<=" | ">=" | "in" | "instanceof" => {
                "condition"
            }
            _ => "value",
        },
        Kind::Unary if code.of(value).starts_with('!') => "condition",
        _ => "value",
    }
}

/// `user` of `getUser` and `createUser`; a verb alone stays.
pub fn of_a_call(name: &str) -> &str {
    let verbs = [
        "get",
        "find",
        "fetch",
        "load",
        "create",
        "make",
        "build",
        "read",
        "parse",
        "resolve",
        "query",
        "select",
        "compute",
        "calculate",
    ];
    let rest = verbs.iter().find_map(|verb| name.strip_prefix(verb));
    rest.filter(|rest| rest.starts_with(|first: char| first.is_uppercase()))
        .unwrap_or(name)
}

/// `item` of `items`, `entry` of `entries`.
fn one_of_many(name: &str) -> String {
    if let Some(stem) = name.strip_suffix("ies") {
        return format!("{stem}y");
    }
    match name.strip_suffix('s') {
        Some(stem) if !stem.is_empty() && !stem.ends_with('s') => stem.to_owned(),
        _ => name.to_owned(),
    }
}

/// A name as variables are written: `userId` of `UserId`, `#userId` and `USER_ID`.
pub fn as_a_variable(name: &str) -> String {
    let name = name.trim_start_matches(['#', '_', '$']);
    let is_shouted = name.contains('_') && !name.contains(|letter: char| letter.is_lowercase());
    if is_shouted {
        let mut words = name.split('_').filter(|word| !word.is_empty());
        let first = words.next().unwrap_or_default().to_lowercase();
        return words.fold(first, |mut all, word| {
            let mut letters = word.chars();
            all.extend(letters.next());
            all.push_str(&letters.as_str().to_lowercase());
            all
        });
    }
    // `URLParser` begins with a word of capitals: `urlParser`.
    let letters: Vec<char> = name.chars().collect();
    let capitals = letters.iter().take_while(|it| it.is_uppercase()).count();
    let lower = match capitals {
        0 | 1 => capitals,
        all if all == letters.len() => all,
        // The last capital begins the next word, unless a digit follows.
        more => more - usize::from(letters[more].is_lowercase()),
    };
    let first = letters[..lower].iter().flat_map(|it| it.to_lowercase());
    first.chain(letters[lower..].iter().copied()).collect()
}

/// What stands for the new name in the texts of a [`Draft`].
pub const NAME: char = '\0';
/// The same where the name is declared.
pub const DECLARED: char = '\u{1}';
/// The same where the person is: the caret goes behind it when the name is typed.
pub const HERE: char = '\u{2}';

/// The edits of a refactoring that gives something a name, before the name is known: each [`NAME`], [`DECLARED`] and
/// [`HERE`] in them is one of its places.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    edits: Vec<(Range<usize>, String)>,
}

/// Edits with a name in them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// In the order of the text, apart.
    pub edits: Vec<(Range<usize>, String)>,
    /// Where the name is in the text after them, in its order.
    pub names: Vec<Range<usize>>,
    /// Which of them declares it, and which one the caret goes behind.
    pub declared: usize,
    pub ends_at: usize,
}

impl Named {
    /// The text after the edits.
    pub fn applied(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (range, new) in self.edits.iter().rev() {
            text.replace_range(range.clone(), new);
        }
        text
    }
}

impl Draft {
    pub fn put(&mut self, range: Range<usize>, text: impl Into<String>) {
        self.edits.push((range, text.into()));
    }

    /// The text after the edits.
    #[cfg(test)]
    pub fn applied(self, text: &str) -> String {
        let mut text = text.to_owned();
        let mut last = usize::MAX;
        for (range, new) in self.named("").edits.iter().rev() {
            assert!(range.end <= last, "the edits are apart: {text}");
            last = range.start;
            text.replace_range(range.clone(), new);
        }
        text
    }

    /// The edits with the name. Two that begin at one place are one: first what goes in there, in the order it was put.
    pub fn named(mut self, name: &str) -> Named {
        self.edits
            .sort_by_key(|(range, _)| (range.start, range.end));
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for (range, text) in self.edits {
            match edits.last_mut() {
                Some((last, before)) if last.start == range.start && last.end == range.start => {
                    last.end = range.end;
                    before.push_str(&text);
                }
                _ => edits.push((range, text)),
            }
        }
        let mut names = Vec::new();
        let (mut declared, mut here) = (None, None);
        let (mut gone, mut came) = (0, 0);
        for (range, text) in &mut edits {
            let mut new = String::with_capacity(text.len());
            let start = range.start + came - gone;
            for letter in text.chars() {
                if matches!(letter, NAME | DECLARED | HERE) {
                    match letter {
                        DECLARED => declared = Some(names.len()),
                        HERE => here = Some(names.len()),
                        _ => {}
                    }
                    let at = start + new.len();
                    names.push(at..at + name.len());
                    new.push_str(name);
                } else {
                    new.push(letter);
                }
            }
            *text = new;
            gone += range.len();
            came += text.len();
        }
        let declared = declared.unwrap_or_default();
        Named {
            edits,
            names,
            declared,
            // Nothing is left of the place when it became the declaration.
            ends_at: here.unwrap_or(declared),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Code {
        Code::read("typescript", text.into()).unwrap()
    }

    /// The first node with a text.
    fn node(code: &Code, text: &str) -> Id {
        let mut all = code.syntax.inside(code.syntax.root());
        all.find(|id| code.of(*id) == text).expect(text)
    }

    #[test]
    fn n18_the_same_code_has_other_blanks_and_the_same_names() {
        let code = read(
            "f(a . b[ 1 ], a.b[1], a.b[2]); { let a; a.b[1]; } `x y`; `x  y`; this.c; function g() { this.c }",
        );
        let first = node(&code, "a . b[ 1 ]");
        let all = code.syntax.inside(code.syntax.root());
        let same: Vec<usize> = all
            .filter(|id| code.is_same(first, *id))
            .map(|id| code.syntax.range(id).start)
            .collect();
        assert_eq!(same, [2, 14], "neither another number nor another `a`");
        assert!(!code.is_same(node(&code, "`x y`"), node(&code, "`x  y`")));
        let mut these = code.syntax.inside(code.syntax.root());
        let first = these.find(|id| code.of(*id) == "this.c").unwrap();
        let other = these.filter(|id| code.of(*id) == "this.c").last().unwrap();
        assert!(!code.is_same(first, other), "of another function");
    }

    #[test]
    fn n18_names_of_values() {
        for (value, expected) in [
            ("user.getProfile()", "profile"),
            ("await this.repo.findUserById(id)", "userById"),
            ("a.b.length", "length"),
            ("items[0]", "item"),
            ("entries[i]!", "entry"),
            ("env['API_URL']", "apiUrl"),
            ("new URLParser(a)", "urlParser"),
            ("process.env.NODE_ENV as string", "nodeEnv"),
            ("get()", "get"),
            ("'a b'", "text"),
            ("a > b", "condition"),
            ("!a", "condition"),
            ("a + b", "value"),
            ("[1]", "items"),
            ("() => 1", "callback"),
        ] {
            let text = format!("({value});");
            let code = read(&text);
            assert_eq!(name_of(&code, node(&code, value)), expected, "{value}");
        }
        let code = read("({ timeout: 1000 });");
        assert_eq!(name_of(&code, node(&code, "1000")), "timeout");
    }

    #[test]
    fn n18_a_name_that_is_free() {
        let taken = ["a".to_owned(), "a1".to_owned()].into();
        assert_eq!(free_of("a", &taken), "a2");
        assert_eq!(free_of("b", &taken), "b");
        assert_eq!(free_of("default", &taken), "default1");
    }

    #[test]
    fn n18_the_edits_of_a_name() {
        let mut draft = Draft::default();
        draft.put(8..9, "\0");
        draft.put(2..4, "\0");
        draft.put(2..2, "const \0 = 1;\n");
        let named = draft.named("ab");
        assert_eq!(
            named.edits,
            [
                (2..4, "const ab = 1;\nab".to_owned()),
                (8..9, "ab".to_owned())
            ]
        );
        assert_eq!(named.names, [8..10, 16..18, 22..24]);
    }

    #[test]
    fn n18_the_comments_above_a_statement() {
        let text = "a(); // of a\n\n// apart\n\n/** b */\n// c\nd();\n";
        let code = read(text);
        let last = *code.syntax.children(code.syntax.root()).last().unwrap();
        let start = code.start_with_comments(last);
        assert!(text[start..].starts_with("/** b */"));
        assert!(code.has_semicolons());
        assert!(!read("a()\nb()\nc();\n").has_semicolons());
    }
}
