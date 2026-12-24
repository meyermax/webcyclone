//! The syntax tree of a script (stage N, docs/decisions/0187): TypeScript and JavaScript with JSX, for the refactorings.
//! [`Structure`](crate::editor::structure::Structure) knows brackets and statements and is kept for each keystroke; this
//! tree knows `a + b * c`, patterns, types and members, and is made when a command asks for it.
//!
//! What cannot be read is a node [`Kind::Broken`] in place of its statement or its member: the rest of the text is read
//! all the same. A refactoring looks with [`Syntax::is_whole`] whether what it changes was read.

mod expressions;
mod jsx;
mod lex;
mod members;
pub mod names;
mod parse;
mod statements;
mod types;

#[cfg(test)]
mod tests;

use std::ops::Range;

/// How strong an operator between two values is, by a number: a stronger one takes its values first.
pub use expressions::strength;
/// Whether a word is one of the language and no name of a variable.
pub use statements::is_reserved;

/// The comments in a part of a text that has nothing else but blanks.
pub fn comments(text: &str, range: Range<usize>) -> Vec<Range<usize>> {
    lex::comments(text, range)
}

/// What a node is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The whole text.
    Program,
    /// A statement or a member that was not understood.
    Broken,

    // Statements.
    Block,
    /// `const a = 1, b = 2;`: a [`Role::Modifier`] says which word, each [`Role::Item`] is a [`Kind::Declarator`].
    Variables,
    /// [`Role::Name`], [`Role::Type`], [`Role::Value`].
    Declarator,
    /// `function name() {}`, also in an expression.
    Function,
    Class,
    Interface,
    TypeAlias,
    Enum,
    EnumMember,
    Namespace,
    Import,
    /// A name of `import { a as b }`: [`Role::Key`] is the name in the module when it has another one here.
    Imported,
    /// `import a`.
    ImportedDefault,
    /// `import * as a`.
    ImportedAll,
    /// `import a = require('a')`.
    ImportEquals,
    /// `export { a }`, `export * from 'a'`; a declaration that is exported has the word as its [`Role::Modifier`].
    Export,
    /// `a as b` in an export: [`Role::Value`] is what is exported, [`Role::Name`] the name it gets.
    Exported,
    /// `export default a;`, `export = a;`.
    ExportValue,
    If,
    For,
    /// `for (const a of b)` and `for (const a in b)`.
    ForEach,
    While,
    DoWhile,
    Return,
    Throw,
    Try,
    Catch,
    Switch,
    Case,
    Break,
    Continue,
    Labeled,
    /// An expression that is a statement: [`Role::Value`].
    ExpressionStatement,
    Empty,

    // Members of a class, of an object, of a type.
    /// The braces of a class or of an enum with what is in them.
    Members,
    Field,
    /// A method, a constructor, `get` and `set`.
    Method,
    StaticBlock,
    /// `[a]` in place of the name of a member.
    Computed,
    /// `[key: string]: T`, `[K in T]: U`.
    IndexSignature,
    /// `(a: string): void` and `new (…): T` in a type.
    CallSignature,

    // The parts of functions and the patterns.
    /// The parentheses of the parameters, or the only name of an arrow function.
    Parameters,
    Parameter,
    TypeParameter,
    /// A name that is declared at the place.
    Binding,
    ObjectPattern,
    ArrayPattern,
    /// A part of a pattern: [`Role::Key`], [`Role::Name`], [`Role::Value`] is what stands for `undefined`.
    PatternPart,
    Decorator,

    // Expressions.
    /// A name of a value that is declared elsewhere.
    Name,
    This,
    Super,
    Number,
    String,
    RegularExpression,
    /// `true`, `false`, `null`.
    Constant,
    /// Its [`Role::Item`]s are the expressions in it.
    Template,
    TaggedTemplate,
    Array,
    Object,
    /// `key: value`.
    Property,
    /// `{ a }` in an object: [`Role::Value`] is the name, [`Role::Default`] the value in a pattern that assigns.
    Shorthand,
    /// `...a`.
    Spread,
    Arrow,
    Unary,
    Update,
    Binary,
    Assignment,
    Conditional,
    Call,
    New,
    /// `a.b`, `a?.b`.
    Member,
    /// `a[b]`.
    Index,
    Sequence,
    Parenthesized,
    /// `a as T`, `a satisfies T`, `<T>a`.
    Cast,
    /// `a!`.
    NonNull,
    Await,
    Yield,
    /// `import.meta`, `new.target`, `import` in `import('a')`.
    Meta,

    // JSX.
    Element,
    Attribute,
    /// The text between tags.
    Text,
    /// `{…}` in an element, with a [`Role::Value`] unless there is only a comment in it.
    Hole,

    // Types.
    /// `a.b.C<D>`: [`Role::Name`] is the first name, a [`Kind::TypeReference`], each other one a [`Role::Key`].
    TypeName,
    /// A name of a type or of a namespace that is declared elsewhere.
    TypeReference,
    ObjectType,
    FunctionType,
    /// Any other type.
    Type,

    /// A word that names nothing by itself: `const`, `async`, an operator, a key, the name after a `.`, a label.
    Word,
}

/// What a node is for the one around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// A statement of a block, a member, an element of a list, a declarator, a parameter.
    Item,
    Modifier,
    Decorator,
    Name,
    /// The name in the module or in the object, when there is another one here.
    Key,
    Value,
    Default,
    Type,
    TypeParameter,
    TypeArgument,
    Parameters,
    /// The type of what a function returns.
    Returns,
    Body,
    Extends,
    Implements,
    /// The name of the module of an import.
    Source,
    Test,
    Then,
    Else,
    Start,
    Update,
    Handler,
    Finally,
    Label,
    Left,
    Right,
    Operator,
    Object,
    Callee,
    Argument,
    Index,
    Tag,
    /// The name in the closing tag.
    ClosingTag,
    Attribute,
}

/// A node of a [`Syntax`]. The nodes that something was made of are kept: a number is enough to find one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(u32);

#[derive(Clone, Debug)]
struct Node {
    kind: Kind,
    role: Role,
    range: Range<usize>,
    parent: Option<Id>,
    children: Vec<Id>,
}

/// The tree of a text.
#[derive(Clone, Debug)]
pub struct Syntax {
    nodes: Vec<Node>,
    root: Id,
}

impl Syntax {
    /// Reads a text of a language of the contract; `None`: it is no script.
    pub fn of(language: &str, text: &str) -> Option<Self> {
        let dialect = match language {
            "typescript" => lex::Dialect { elements: false },
            "typescriptreact" | "javascript" | "javascriptreact" => lex::Dialect { elements: true },
            _ => return None,
        };
        Some(parse::program(text, dialect))
    }

    fn node(&self, id: Id) -> &Node {
        &self.nodes[id.0 as usize]
    }

    pub fn root(&self) -> Id {
        self.root
    }

    pub fn kind(&self, id: Id) -> Kind {
        self.node(id).kind
    }

    pub fn role(&self, id: Id) -> Role {
        self.node(id).role
    }

    pub fn range(&self, id: Id) -> Range<usize> {
        self.node(id).range.clone()
    }

    pub fn text<'a>(&self, text: &'a str, id: Id) -> &'a str {
        &text[self.range(id)]
    }

    pub fn parent(&self, id: Id) -> Option<Id> {
        self.node(id).parent
    }

    /// The nodes around one, the innermost first.
    pub fn around(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        std::iter::successors(self.parent(id), |id| self.parent(*id))
    }

    /// A node and the ones around it, the innermost first.
    pub fn from(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        std::iter::successors(Some(id), |id| self.parent(*id))
    }

    /// The nodes right inside of one, in the order of the text.
    pub fn children(&self, id: Id) -> &[Id] {
        &self.node(id).children
    }

    pub fn child(&self, id: Id, role: Role) -> Option<Id> {
        self.all(id, role).next()
    }

    /// The nodes right inside of one that have a role.
    pub fn all(&self, id: Id, role: Role) -> impl Iterator<Item = Id> + '_ {
        let children = self.children(id).iter().copied();
        children.filter(move |child| self.role(*child) == role)
    }

    /// A node and all that are inside of it, each before the ones inside of it.
    pub fn inside(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        let mut waiting = vec![id];
        std::iter::from_fn(move || {
            let next = waiting.pop()?;
            waiting.extend(self.children(next).iter().rev());
            Some(next)
        })
    }

    /// Whether `id` is `of` or is inside of it.
    pub fn is_in(&self, id: Id, of: Id) -> bool {
        self.from(id).any(|around| around == of)
    }

    /// The innermost node that has all of a range; for a caret at the border of two nodes the one behind it.
    pub fn at(&self, range: &Range<usize>) -> Id {
        let mut at = self.root;
        loop {
            let has = |id: &&Id| {
                let own = self.range(**id);
                own.start <= range.start && range.end <= own.end
            };
            // The last one: of two that touch the caret it is the one that begins there.
            let Some(next) = self.children(at).iter().rev().find(has) else {
                return at;
            };
            at = *next;
        }
    }

    /// The nodes around a caret, the innermost first; at the border of two nodes the ones of both.
    pub fn touching(&self, caret: usize) -> Vec<Id> {
        let mut found: Vec<Id> = Vec::new();
        let mut waiting = vec![self.root];
        while let Some(id) = waiting.pop() {
            found.push(id);
            let children = self.children(id).iter().copied();
            waiting.extend(children.filter(|child| {
                let own = self.range(*child);
                own.start <= caret && caret <= own.end
            }));
        }
        found.sort_by_key(|id| self.range(*id).len());
        found
    }

    /// Whether a node has a word among its modifiers or its operators.
    pub fn has_word(&self, text: &str, id: Id, word: &str) -> bool {
        let words = self.children(id).iter().copied();
        let mut words = words.filter(|child| self.kind(*child) == Kind::Word);
        words.any(|child| {
            matches!(self.role(child), Role::Modifier | Role::Operator)
                && self.text(text, child) == word
        })
    }

    /// The operator of a node.
    pub fn operator<'a>(&self, text: &'a str, id: Id) -> &'a str {
        self.child(id, Role::Operator)
            .map_or("", |word| self.text(text, word))
    }

    /// Whether all of a node was understood.
    pub fn is_whole(&self, id: Id) -> bool {
        self.inside(id).all(|id| self.kind(id) != Kind::Broken)
    }

    /// Whether a node stands in a block by itself, or alone in place of a block: `if (a) b();`.
    pub fn is_a_statement(&self, id: Id) -> bool {
        let Some(around) = self.parent(id) else {
            return false;
        };
        match self.role(id) {
            Role::Item => matches!(self.kind(around), Kind::Program | Kind::Block | Kind::Case),
            Role::Then | Role::Else | Role::Body => matches!(
                self.kind(around),
                Kind::If | Kind::For | Kind::ForEach | Kind::While | Kind::DoWhile | Kind::Labeled
            ),
            _ => false,
        }
    }

    /// The statement a node is in, or the node itself when it is one.
    pub fn statement_of(&self, id: Id) -> Option<Id> {
        self.from(id).find(|id| self.is_a_statement(*id))
    }

    /// The function, the method or the arrow function around a node; `None`: it is not in one.
    pub fn function_of(&self, id: Id) -> Option<Id> {
        self.around(id).find(|id| self.kind(*id).is_a_function())
    }

    /// The class around a node.
    pub fn class_of(&self, id: Id) -> Option<Id> {
        self.around(id).find(|id| self.kind(*id) == Kind::Class)
    }

    /// Without the parentheses around an expression.
    pub fn bare(&self, id: Id) -> Id {
        let mut id = id;
        while self.kind(id) == Kind::Parenthesized
            && let Some(inside) = self.child(id, Role::Value)
        {
            id = inside;
        }
        id
    }
}

impl Kind {
    pub fn is_an_expression(self) -> bool {
        matches!(
            self,
            Self::Name
                | Self::This
                | Self::Number
                | Self::String
                | Self::RegularExpression
                | Self::Constant
                | Self::Template
                | Self::TaggedTemplate
                | Self::Array
                | Self::Object
                | Self::Arrow
                | Self::Unary
                | Self::Update
                | Self::Binary
                | Self::Assignment
                | Self::Conditional
                | Self::Call
                | Self::New
                | Self::Member
                | Self::Index
                | Self::Sequence
                | Self::Parenthesized
                | Self::Cast
                | Self::NonNull
                | Self::Await
                | Self::Yield
                | Self::Element
        )
    }

    pub fn is_a_function(self) -> bool {
        matches!(self, Self::Function | Self::Method | Self::Arrow)
    }

    /// A type at a place where one is expected.
    pub fn is_a_type(self) -> bool {
        matches!(
            self,
            Self::TypeName | Self::ObjectType | Self::FunctionType | Self::Type
        )
    }
}
