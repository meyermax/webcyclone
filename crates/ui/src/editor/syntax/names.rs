//! Which declaration a name of the text is of: the scopes of a [`Syntax`], what is declared in each of them and the names
//! that say it. Only one text is looked at; what is imported is declared by its import.

use std::collections::{HashMap, HashSet};

use super::{Id, Kind, Role, Syntax};

/// What a declaration makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Declares {
    Constant,
    /// `let`.
    Variable,
    /// `var`: of the whole function.
    OldVariable,
    Parameter,
    /// The error of a `catch`.
    Caught,
    Function,
    Class,
    Enum,
    Namespace,
    Import,
    Interface,
    TypeAlias,
    TypeParameter,
}

impl Declares {
    fn is_a_value(self) -> bool {
        !matches!(
            self,
            Self::Interface | Self::TypeAlias | Self::TypeParameter
        )
    }

    fn is_a_type(self) -> bool {
        matches!(
            self,
            Self::Class
                | Self::Enum
                | Self::Namespace
                | Self::Import
                | Self::Interface
                | Self::TypeAlias
                | Self::TypeParameter
        )
    }
}

/// A name that the text declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub declares: Declares,
    /// The [`Kind::Binding`].
    pub name: Id,
    /// The node that declares it: the declarator, the parameter, the function, the class, the part of an import.
    pub node: Id,
    /// The node all of whose inside knows the name.
    pub scope: Id,
}

/// The names of a text.
#[derive(Clone, Debug, Default)]
pub struct Names {
    declarations: Vec<Declaration>,
    /// What each scope declares, by the name.
    scopes: HashMap<Id, HashMap<String, Vec<usize>>>,
    /// The declaration of each name and of each binding.
    known: HashMap<Id, usize>,
    /// The names of each declaration in the order of the text, without the bindings.
    usages: Vec<Vec<Id>>,
}

/// Whether names that are declared inside of a node are not known outside of it.
fn is_a_scope(kind: Kind) -> bool {
    kind.is_a_function()
        || matches!(
            kind,
            Kind::Program
                | Kind::Block
                | Kind::Class
                | Kind::For
                | Kind::ForEach
                | Kind::Catch
                | Kind::Switch
                | Kind::Namespace
                | Kind::StaticBlock
                | Kind::Interface
                | Kind::TypeAlias
                | Kind::FunctionType
                | Kind::CallSignature
                | Kind::IndexSignature
        )
}

fn scope_around(syntax: &Syntax, id: Id) -> Id {
    let scope = syntax.around(id).find(|id| is_a_scope(syntax.kind(*id)));
    scope.unwrap_or(syntax.root())
}

impl Names {
    pub fn of(syntax: &Syntax, text: &str) -> Self {
        let mut names = Self::default();
        let mut all: Vec<Id> = syntax.inside(syntax.root()).collect();
        all.sort_by_key(|id| syntax.range(*id).start);
        for id in &all {
            if syntax.kind(*id) == Kind::Binding
                && let Some(declaration) = declaration(syntax, text, *id)
            {
                names.declare(declaration, syntax.text(text, *id));
            }
        }
        names.usages = vec![Vec::new(); names.declarations.len()];
        for id in all {
            let Some(own) = names.looked_up(syntax, text, id) else {
                continue;
            };
            names.known.insert(id, own);
            names.usages[own].push(id);
        }
        names
    }

    fn declare(&mut self, declaration: Declaration, name: &str) {
        let index = self.declarations.len();
        self.declarations.push(declaration);
        let scope = self.scopes.entry(declaration.scope).or_default();
        let same = scope.entry(name.to_owned()).or_default();
        // The overloads of a function, an interface that is declared in parts: the first one stands for all.
        let first = same.iter().copied().find(|other| {
            let other = self.declarations[*other].declares;
            other.is_a_value() && declaration.declares.is_a_value()
                || other.is_a_type() && declaration.declares.is_a_type()
        });
        same.push(index);
        self.known.insert(declaration.name, first.unwrap_or(index));
    }

    /// The declaration of a name that is one; `None` also for a name of another file or of the language.
    fn looked_up(&self, syntax: &Syntax, text: &str, id: Id) -> Option<usize> {
        let name = || syntax.text(text, id);
        match syntax.kind(id) {
            Kind::Name => {
                let of_an_export = syntax.parent(id).is_some_and(|of| {
                    matches!(syntax.kind(of), Kind::Exported | Kind::ExportValue)
                });
                let value = self.find(syntax, id, name(), Declares::is_a_value);
                value.or_else(|| {
                    of_an_export
                        .then(|| self.find(syntax, id, name(), Declares::is_a_type))
                        .flatten()
                })
            }
            Kind::TypeReference => self.find(syntax, id, name(), Declares::is_a_type),
            _ => None,
        }
    }

    fn find(
        &self,
        syntax: &Syntax,
        at: Id,
        name: &str,
        is_one: fn(Declares) -> bool,
    ) -> Option<usize> {
        syntax.from(at).find_map(|scope| {
            let same = self.scopes.get(&scope)?.get(name)?;
            let mut same = same.iter().copied();
            same.find(|of| is_one(self.declarations[*of].declares))
        })
    }

    pub fn declaration(&self, of: usize) -> Declaration {
        self.declarations[of]
    }

    /// All that is declared, in the order of the text.
    pub fn declarations(&self) -> impl Iterator<Item = (usize, Declaration)> + '_ {
        self.declarations.iter().copied().enumerate()
    }

    /// The declaration of a name or of a binding.
    pub fn declared(&self, name: Id) -> Option<usize> {
        self.known.get(&name).copied()
    }

    /// The names that say a declaration, in the order of the text, without the binding.
    pub fn usages(&self, of: usize) -> &[Id] {
        &self.usages[of]
    }

    /// The declaration of a value that a name would say at a place.
    pub fn known_at(&self, syntax: &Syntax, at: Id, name: &str) -> Option<usize> {
        self.find(syntax, at, name, Declares::is_a_value)
    }

    /// The declaration of a type that a name would say at a place.
    pub fn known_type_at(&self, syntax: &Syntax, at: Id, name: &str) -> Option<usize> {
        self.find(syntax, at, name, Declares::is_a_type)
    }

    /// The names a new one inside of `scope` must not be: what is known there, and what anything inside says or declares.
    pub fn taken(&self, syntax: &Syntax, text: &str, scope: Id) -> HashSet<String> {
        let mut taken: HashSet<String> = HashSet::new();
        for around in syntax.from(scope) {
            if let Some(declared) = self.scopes.get(&around) {
                taken.extend(declared.keys().cloned());
            }
        }
        let inside = syntax.inside(scope).filter(|id| {
            matches!(
                syntax.kind(*id),
                Kind::Binding | Kind::Name | Kind::TypeReference
            )
        });
        taken.extend(inside.map(|id| syntax.text(text, id).to_owned()));
        taken
    }
}

/// What a binding is declared by.
fn declaration(syntax: &Syntax, text: &str, name: Id) -> Option<Declaration> {
    // Out of the patterns: `const { a: [b] } = c`.
    let node = syntax.around(name).find(|id| {
        !matches!(
            syntax.kind(*id),
            Kind::ObjectPattern | Kind::ArrayPattern | Kind::PatternPart
        )
    })?;
    let around = scope_around(syntax, node);
    // An expression knows its own name, a declaration is known where it stands.
    let of_a_statement = |node: Id| match syntax.is_a_statement(node) {
        true => around,
        false => node,
    };
    let (declares, scope) = match syntax.kind(node) {
        Kind::Declarator => {
            let variables = syntax.parent(node)?;
            if syntax.has_word(text, variables, "var") {
                let whole = syntax.around(node).find(|id| {
                    let kind = syntax.kind(*id);
                    kind.is_a_function()
                        || matches!(kind, Kind::Program | Kind::Namespace | Kind::StaticBlock)
                });
                (Declares::OldVariable, whole.unwrap_or(around))
            } else if syntax.has_word(text, variables, "let") {
                (Declares::Variable, around)
            } else {
                (Declares::Constant, around)
            }
        }
        Kind::Parameter | Kind::IndexSignature => {
            let scope = match syntax.kind(node) {
                Kind::IndexSignature => node,
                _ => around,
            };
            (Declares::Parameter, scope)
        }
        Kind::Catch => (Declares::Caught, node),
        Kind::Function => (Declares::Function, of_a_statement(node)),
        Kind::Class => (Declares::Class, of_a_statement(node)),
        Kind::Enum => (Declares::Enum, around),
        Kind::Namespace => (Declares::Namespace, around),
        Kind::Interface => (Declares::Interface, around),
        Kind::TypeAlias => (Declares::TypeAlias, around),
        Kind::TypeParameter => (Declares::TypeParameter, around),
        Kind::Imported | Kind::ImportedDefault | Kind::ImportedAll | Kind::ImportEquals => {
            (Declares::Import, around)
        }
        _ => return None,
    };
    // `[K in T]` declares a type.
    let is_mapped = syntax.kind(node) == Kind::IndexSignature
        && syntax
            .parent(node)
            .is_some_and(|of| syntax.kind(of) == Kind::Type);
    Some(Declaration {
        declares: match is_mapped {
            true => Declares::TypeParameter,
            false => declares,
        },
        name,
        node,
        scope,
    })
}

/// Whether a name gets a value at its place: `a = 1`, `a++`, `[a] = b`, `for (a of b)`.
pub fn is_written(syntax: &Syntax, name: Id) -> bool {
    let mut at = name;
    while let Some(around) = syntax.parent(at) {
        let role = syntax.role(at);
        match syntax.kind(around) {
            Kind::Assignment | Kind::ForEach => return role == Role::Left,
            Kind::Update => return true,
            Kind::Parenthesized
            | Kind::NonNull
            | Kind::Cast
            | Kind::Array
            | Kind::Object
            | Kind::Spread => {}
            Kind::Property | Kind::Shorthand if role == Role::Value => {}
            _ => return false,
        }
        at = around;
    }
    false
}
