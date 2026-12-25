//! The interface of a class where the class stood (N47, NV-146, docs/decisions/0187): a type that says the class says the
//! interface where only its members are used. What is not known for sure keeps the class, which is right too: the class
//! implements the interface.

use std::{collections::BTreeMap, ops::Range, sync::Arc};

use webcyclone_core::{
    Calls,
    api::{
        commands::{Argument, Parameter},
        documents::Documents as _,
        errors::ApiError,
        positions::Lines,
        values::{Value, ValueKind},
    },
};

use super::{
    asked::{self, PREVIEW, REFERENCES},
    code::Code,
    exports::parameters_of_a_place,
    interface::{self, Extracted, class_at},
    moving::{Services, Wanted},
    plan::{Change, Plan},
    preview::Pending,
    removal::{Declared, is_exported, out_of_a_list},
    server_types::Types,
    symbol::Rename,
};
use crate::editor::{
    files::TO,
    syntax::{Id, Kind, Role},
};

/// The change itself, which the dialog runs: `path`, `line`, `character` of the class, the name and the members of the
/// interface.
pub const EXTRACT_AN_INTERFACE: &str = "editor.extract-class-interface";
/// The members as the dialog shows them, and the types that only the server knows, each at the place of its member; an
/// empty one is not known.
pub const MEMBERS: &str = "members";
pub const TYPES: &str = "types";
/// One level of the indentation.
pub const INDENT: &str = "indent";

pub fn parameters() -> Vec<Parameter> {
    let of = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    let others = [
        of(TO, ValueKind::Text, true),
        of(MEMBERS, ValueKind::Texts, true),
        of(TYPES, ValueKind::Texts, false),
        of(INDENT, ValueKind::Text, false),
        of(REFERENCES, ValueKind::Boolean, false),
        of(PREVIEW, ValueKind::Boolean, false),
    ];
    parameters_of_a_place().into_iter().chain(others).collect()
}

/// What stands for the class.
pub struct Instead<'a> {
    pub name: &'a str,
    /// The names of its members.
    pub members: &'a [String],
    /// It has the type parameters of the class.
    pub is_generic: bool,
}

/// The edits of a text that put the interface in the place of the class. `said`: the places that say the class;
/// `module`: the ones that name its module, without their quotes. `None`: the class is in this text.
pub fn replaced(
    code: &Code,
    said: &[Range<usize>],
    module: Option<&[Range<usize>]>,
    instead: &Instead,
) -> Vec<(Range<usize>, String)> {
    let syntax = &code.syntax;
    let usages = Usages { code, instead };
    let places = said.iter().map(|range| syntax.at(range));
    let places: Vec<Id> = places.filter(|id| usages.are_enough_for(*id)).collect();
    let (places, mut edits) = match module {
        None => (places, Vec::new()),
        // Another thing has the name there.
        Some(_) if code.free_name(instead.name, syntax.root()) != instead.name => {
            return Vec::new();
        }
        Some(module) => usages.imported(places, module),
    };
    for place in places {
        let named = syntax.parent(place).filter(|_| !instead.is_generic);
        let range = syntax.range(named.unwrap_or(place));
        edits.push((range, instead.name.to_owned()));
    }
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    edits
}

struct Usages<'a> {
    code: &'a Code,
    instead: &'a Instead<'a>,
}

impl Usages<'_> {
    /// Whether what a name of a type is about needs only the members of the interface.
    fn are_enough_for(&self, name: Id) -> bool {
        self.typed_by(name).is_some_and(|owner| {
            let syntax = &self.code.syntax;
            match syntax.kind(owner) {
                Kind::Declarator => {
                    let name = syntax.child(owner, Role::Name);
                    name.is_some_and(|name| !self.is_exported(name) && self.has_only_members(name))
                }
                Kind::Parameter => self.is_enough_for_a_parameter(owner),
                Kind::Field => {
                    let key = syntax.child(owner, Role::Key);
                    let is_seen_here =
                        |key: Id| self.has(owner, "private") || self.code.of(key).starts_with('#');
                    let is_decorated = self.is_decorated(owner);
                    key.is_some_and(|key| {
                        is_seen_here(key) && !is_decorated && self.is_a_field_with_members(key)
                    })
                }
                _ => false,
            }
        })
    }

    /// What has the type that is this name, or the name and nothing: `a: A | undefined`.
    fn typed_by(&self, name: Id) -> Option<Id> {
        let syntax = &self.code.syntax;
        let mut of = syntax
            .parent(name)
            .filter(|_| syntax.kind(name) == Kind::TypeReference)?;
        if syntax.kind(of) != Kind::TypeName || syntax.child(of, Role::Key).is_some() {
            return None;
        }
        let around = syntax.parent(of)?;
        if syntax.kind(around) == Kind::Type {
            let items: Vec<Id> = syntax.all(around, Role::Item).collect();
            let is_apart = |two: &[Id]| {
                let gap = syntax.range(two[0]).end..syntax.range(two[1]).start;
                self.code.text[gap].trim() == "|"
            };
            let is_nothing = |id: &Id| matches!(self.code.of(*id), "undefined" | "null");
            let is_a_union = items.len() > 1 && items.windows(2).all(is_apart);
            if !is_a_union || !items.iter().all(|id| *id == of || is_nothing(id)) {
                return None;
            }
            of = around;
        }
        syntax.parent(of).filter(|_| syntax.role(of) == Role::Type)
    }

    fn has(&self, id: Id, word: &str) -> bool {
        self.code.syntax.has_word(&self.code.text, id, word)
    }

    fn is_decorated(&self, id: Id) -> bool {
        self.code.syntax.child(id, Role::Decorator).is_some()
    }

    fn is_exported(&self, name: Id) -> bool {
        let of = self.code.names.declared(name);
        of.is_none_or(|of| is_exported(self.code, of))
    }

    /// A program may read the types of what is decorated while it runs: a container gives a constructor its parameters by
    /// their classes. A signature without a body does not say what is done with a parameter.
    fn is_enough_for_a_parameter(&self, parameter: Id) -> bool {
        let syntax = &self.code.syntax;
        let list = syntax.parent(parameter);
        let function = list.and_then(|list| syntax.parent(list));
        let function = function.filter(|function| syntax.child(*function, Role::Body).is_some());
        let (Some(list), Some(function), Some(name)) =
            (list, function, syntax.child(parameter, Role::Name))
        else {
            return false;
        };
        let class = syntax.class_of(function);
        let around = class
            .into_iter()
            .flat_map(|class| syntax.from(class).take(2));
        let is_decorated = syntax
            .all(list, Role::Item)
            .chain([function])
            .chain(around)
            .any(|id| self.is_decorated(id));
        let is_seen = ["public", "protected", "readonly"]
            .iter()
            .any(|word| self.has(parameter, word));
        let is_private = self.has(parameter, "private");
        !is_decorated
            && (is_private || !is_seen)
            && self.has_only_members(name)
            && (!is_private || self.is_a_field_with_members(name))
    }

    /// Whether every usage of a name, or every part that a pattern takes, is a member of the interface.
    fn has_only_members(&self, name: Id) -> bool {
        let (syntax, names) = (&self.code.syntax, &self.code.names);
        match syntax.kind(name) {
            Kind::Binding => names.declared(name).is_some_and(|of| {
                let mut usages = names.usages(of).iter();
                usages.all(|usage| self.is_a_member(*usage))
            }),
            Kind::ObjectPattern => syntax.all(name, Role::Item).all(|part| {
                let key = syntax.child(part, Role::Key);
                let key = key.or_else(|| syntax.child(part, Role::Name));
                let is_the_rest = self.code.of(part).starts_with("...");
                !is_the_rest && key.is_some_and(|key| self.is_one(key))
            }),
            _ => false,
        }
    }

    fn is_one(&self, key: Id) -> bool {
        let key = self.code.of(key);
        self.instead.members.iter().any(|member| member == key)
    }

    /// `a.b`, `a!.b`: a member of the interface is taken of the value.
    fn is_a_member(&self, value: Id) -> bool {
        let syntax = &self.code.syntax;
        let mut value = value;
        while let Some(around) = syntax.parent(value)
            && matches!(syntax.kind(around), Kind::Parenthesized | Kind::NonNull)
        {
            value = around;
        }
        let key = self.code.key_behind(value);
        key.is_some_and(|key| self.is_one(key))
    }

    /// Whether the class that has a private field takes only members of the interface of it. The field gets its values
    /// too: the class is good for the interface.
    fn is_a_field_with_members(&self, key: Id) -> bool {
        let syntax = &self.code.syntax;
        let Some(class) = syntax.class_of(key) else {
            return false;
        };
        let name = self.code.of(key);
        syntax.inside(class).all(|id| match syntax.kind(id) {
            // `const { a } = this` takes the field another way.
            Kind::This => !matches!(syntax.role(id), Role::Value | Role::Right),
            Kind::Member => {
                let own = syntax.child(id, Role::Name);
                if own.is_none_or(|own| self.code.of(own) != name) {
                    return true;
                }
                let object = syntax.child(id, Role::Object).map(|it| syntax.bare(it));
                let is_of_this = object.is_some_and(|it| syntax.kind(it) == Kind::This);
                let around = syntax.parent(id);
                let is_given = syntax.role(id) == Role::Left
                    && around.is_some_and(|around| {
                        syntax.kind(around) == Kind::Assignment
                            && syntax.operator(&self.code.text, around) == "="
                    });
                is_of_this && (is_given || self.is_a_member(id))
            }
            _ => true,
        })
    }

    /// The places whose class comes by an import of the module itself, and the edits of the imports: the interface stands
    /// beside the class, or in its place when nothing says the class any more.
    fn imported(
        &self,
        places: Vec<Id>,
        module: &[Range<usize>],
    ) -> (Vec<Id>, Vec<(Range<usize>, String)>) {
        let (syntax, names) = (&self.code.syntax, &self.code.names);
        let mut of_items: BTreeMap<usize, Vec<Id>> = BTreeMap::new();
        for place in places {
            if let Some(of) = names.declared(place) {
                of_items.entry(of).or_default().push(place);
            }
        }
        let (mut taken, mut edits) = (Vec::new(), Vec::new());
        for (of, places) in of_items {
            let item = names.declaration(of).node;
            let statement = syntax.parent(item);
            let statement = statement.filter(|id| syntax.kind(*id) == Kind::Import);
            let source = statement.and_then(|id| syntax.child(id, Role::Source));
            let (Some(statement), Some(source)) = (statement, source) else {
                continue;
            };
            let source = syntax.range(source);
            let is_of_the_module =
                |own: &Range<usize>| source.start <= own.start && own.end <= source.end;
            if !module.iter().any(is_of_the_module) {
                continue;
            }
            let is_gone = names.usages(of).len() == places.len();
            if let Some(changed) = self.import(statement, item, is_gone) {
                edits.extend(changed);
                taken.extend(places);
            }
        }
        (taken, edits)
    }

    fn import(
        &self,
        statement: Id,
        item: Id,
        is_gone: bool,
    ) -> Option<Vec<(Range<usize>, String)>> {
        let code = self.code;
        let syntax = &code.syntax;
        let name = self.instead.name;
        let own = syntax.range(item);
        let items: Vec<Id> = syntax.all(statement, Role::Item).collect();
        let named = items.iter().rfind(|id| syntax.kind(**id) == Kind::Imported);
        let end_of_the_list = named.map(|last| syntax.range(*last).end);
        let is_a_type = self.has(statement, "type");
        match syntax.kind(item) {
            Kind::Imported => {
                let word = if self.has(item, "type") { "type " } else { "" };
                Some(vec![match is_gone {
                    true => (own, format!("{word}{name}")),
                    false => (own.end..own.end, format!(", {word}{name}")),
                }])
            }
            Kind::ImportedDefault => match (end_of_the_list, items.len()) {
                (Some(end), _) => {
                    let gone = is_gone.then(|| (out_of_a_list(code, item), String::new()));
                    let new = (end..end, format!(", {name}"));
                    Some(gone.into_iter().chain([new]).collect())
                }
                (None, 1) if is_gone => Some(vec![(own, format!("{{ {name} }}"))]),
                (None, 1) => {
                    let whole = syntax.range(statement);
                    let source = code.of(syntax.child(statement, Role::Source)?);
                    let word = if is_a_type { " type" } else { "" };
                    let end = if code.of(statement).ends_with(';') {
                        ";"
                    } else {
                        ""
                    };
                    let line = format!("\nimport{word} {{ {name} }} from {source}{end}");
                    Some(vec![(whole.end..whole.end, line)])
                }
                _ => None,
            },
            _ => None,
        }
    }
}

/// What the arguments of [`EXTRACT_AN_INTERFACE`] say besides the place and the name.
#[derive(Default)]
struct Said {
    members: Vec<String>,
    types: Vec<String>,
    indent: Option<String>,
}

impl Said {
    fn of(args: &[Argument]) -> Self {
        let mut said = Self::default();
        for argument in args {
            match (argument.name.as_str(), &argument.value) {
                (MEMBERS, Value::Texts(all)) => said.members.clone_from(all),
                (TYPES, Value::Texts(all)) => said.types.clone_from(all),
                (INDENT, Value::Text(indent)) => said.indent = Some(indent.clone()),
                _ => {}
            }
        }
        said
    }
}

fn changes(edits: Vec<(Range<usize>, String)>) -> Vec<Change> {
    let edits = edits.into_iter();
    let mut changes: Vec<Change> = edits.map(|(range, new)| Change::code(range, new)).collect();
    changes.sort_by_key(|change| (change.range.start, change.range.end));
    changes
}

impl Services {
    /// The changes of [`EXTRACT_AN_INTERFACE`] by its arguments; `None`: the class is another one by now.
    pub async fn extracting_an_interface(
        &self,
        calls: &Calls,
        args: &[Argument],
    ) -> Result<Option<Pending>, ApiError> {
        // The place and the name are said as the ones of a rename are.
        let Rename {
            path,
            position,
            new: name,
            ..
        } = Rename::of(args);
        let said = Said::of(args);
        let text: Arc<str> = self.documents.read(path.clone()).await?.into();
        let language = self.documents.language_of(path.clone());
        let Some(code) = Code::read(&language, text.clone()) else {
            return Ok(None);
        };
        let at = Lines::new(&text).offset(&text, position);
        let Some(class) = class_at(&code, at) else {
            return Ok(None);
        };
        let (mut members, mut types) = (Vec::new(), Types::new());
        for member in interface::members(&code, class) {
            let shown = interface::shown(&code, member);
            let Some(place) = said.members.iter().position(|it| *it == shown) else {
                continue;
            };
            let of = said.types.get(place).filter(|of| !of.is_empty());
            types.extend(of.map(|of| (members.len(), of.clone())));
            members.push(member);
        }
        let unit = said.indent.as_deref().unwrap_or("  ");
        let made = interface::extracted(&code, class, &members, &name, unit, &types);
        let Some(made) = made.ok().filter(|_| !members.is_empty()) else {
            return Ok(None);
        };
        let Extracted {
            draft,
            is_generic,
            is_exported,
        } = made;
        let own_name = code.syntax.child(class, Role::Name);
        let from = own_name.map_or("", |name| code.of(name)).to_owned();
        let mut edits = draft.named("").edits;
        let mut others = Plan::default();
        let wants_usages = asked::said(args, REFERENCES) == Some(true);
        if let Some(own_name) = own_name.filter(|_| wants_usages) {
            let names = said.members.iter().map(|it| it.trim_end_matches("()"));
            let names: Vec<String> = names.map(str::to_owned).collect();
            let instead = Instead {
                name: &name,
                members: &names,
                is_generic,
            };
            let declared = Declared {
                name: own_name,
                of: code.names.declared(own_name),
                parts: Vec::new(),
            };
            let mut found = self.said(calls, &path, &code, &declared).await?;
            if let Some((_, ranges)) = found.remove(&path) {
                edits.extend(replaced(&code, &ranges, None, &instead));
            }
            if is_exported && !found.is_empty() {
                let wanted = Wanted {
                    references: true,
                    mentions: false,
                };
                for document in self.naming(&path, false, wanted).await?.documents {
                    let Some((text, ranges)) = found.remove(&document.name) else {
                        continue;
                    };
                    let language = self.documents.language_of(document.name.clone());
                    let code = Code::read(&language, text.clone());
                    let Some(code) = code.filter(|_| text == document.text) else {
                        continue;
                    };
                    let module: Vec<Range<usize>> =
                        document.changes.into_iter().map(|it| it.range).collect();
                    let edits = replaced(&code, &ranges, Some(&module), &instead);
                    others.add(document.name, text, changes(edits));
                }
            }
        }
        let mut plan = Plan::default();
        plan.add(path, text, changes(edits));
        plan.join(others);
        Ok(Some(Pending {
            from,
            to: name,
            change: None,
            plan,
            conflicts: Vec::new(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use rune::Runtime;
    use webcyclone_core::api::languages::{Location, Target};

    use super::*;
    use crate::{
        editor::{
            language::{
                sample::Answers,
                tests::{put_caret, window_of},
            },
            refactor::{
                code::Draft,
                extract::EVERYWHERE,
                form_view::{CONFIRM_ID, PREVIEW_ID},
                introduce::{Becomes, introduce},
                preview,
            },
            text::position,
        },
        testing::{TestProject, click, settle, wait_until},
        window::State,
    };

    /// Where `A` is said as a word.
    fn said(text: &str) -> Vec<Range<usize>> {
        let word = regex::Regex::new(r"\bA\b").unwrap();
        word.find_iter(text).map(|found| found.range()).collect()
    }

    /// The text after the interface `I` with the members `b` and `c` took the places of the class `A`.
    fn after(text: &str, module: Option<&str>, is_generic: bool) -> String {
        let code = Code::read("typescript", text.into()).unwrap();
        let module = module.map(|module| {
            let start = text.find(module).expect("the module");
            start..start + module.len()
        });
        let instead = Instead {
            name: "I",
            members: &["b".to_owned(), "c".to_owned()],
            is_generic,
        };
        let module = module.as_ref().map(std::slice::from_ref);
        let mut draft = Draft::default();
        for (range, new) in replaced(&code, &said(text), module, &instead) {
            draft.put(range, new);
        }
        let after = draft.applied(text);
        let read = Code::read("typescript", after.as_str().into()).unwrap();
        assert!(read.syntax.is_whole(read.syntax.root()), "{after}");
        after
    }

    #[test]
    fn n47_nv146_the_interface_is_enough_where_its_members_are_used() {
        for (text, expected) in [
            (
                "function f(a: A) { a.b(a.c); }",
                "function f(a: I) { a.b(a.c); }",
            ),
            (
                "const f = (a?: A | null) => a?.b;",
                "const f = (a?: I | null) => a?.b;",
            ),
            (
                "function f(a: A) { a!.b; (a).c; }",
                "function f(a: I) { a!.b; (a).c; }",
            ),
            (
                "function f({ b, c: d }: A) {}",
                "function f({ b, c: d }: I) {}",
            ),
            ("let a: A = g(); a.b;", "let a: I = g(); a.b;"),
            (
                "class D { constructor(private a: A) {} e() { this.a.b(); } }",
                "class D { constructor(private a: I) {} e() { this.a.b(); } }",
            ),
            (
                "class D { private a: A; #c: A; e(x) { this.a = x; this.a.b; this.#c.c; } }",
                "class D { private a: I; #c: I; e(x) { this.a = x; this.a.b; this.#c.c; } }",
            ),
        ] {
            assert_eq!(after(text, None, false), expected);
        }
        let generic = "function f(a: A<string>) { a.b; }";
        assert_eq!(after(generic, None, true), generic.replace('A', "I"));
        assert_eq!(after(generic, None, false), "function f(a: I) { a.b; }");
    }

    #[test]
    fn n47_nv146_the_class_stays_where_it_may_be_needed() {
        for text in [
            "function f(a: A) { a.b; a.d; }",
            "function f(a: A) { g(a); }",
            "function f(a: A) { a[b]; }",
            "function f({ b, ...rest }: A) {}",
            "function f({ d }: A) {}",
            "function f(a: A[]) { a.b; }",
            "function f(a: A & B) { a.b; }",
            "function f(a: A | B) { a.b; }",
            "function f(a: n.A) { a.b; }",
            "function f(): A { return g(); }",
            "function f(a: A): void;",
            "interface D { e(a: A): void }",
            "type D = (a: A) => void;",
            "export const a: A = g();",
            "new A().b;",
            "class D { a: A; }",
            "class D { constructor(public a: A) {} }",
            "class D { constructor(private a: A) {} e() { this.a.d; } }",
            "class D { private a: A; e() { const { a } = this; } }",
            "class D { private a: A; e(o: D) { o.a; } }",
            "@Injectable() class D { constructor(private a: A) { a.b; } }",
            "class D { constructor(@Inject(E) private a: A) { a.b; } }",
            "class D { @Get() e(a: A) { a.b; } }",
            "class D { @Input() private a: A; }",
        ] {
            assert_eq!(after(text, None, false), text);
        }
    }

    #[test]
    fn n47_nv146_the_interface_is_imported_beside_the_class() {
        let usage = "\nfunction f(a: A) { a.b; }\n";
        let other = "new A();\n";
        for (import, alone, beside) in [
            (
                "import { A } from './a';",
                "import { I } from './a';",
                "import { A, I } from './a';",
            ),
            (
                "import { type A, x } from './a';",
                "import { type I, x } from './a';",
                "import { type A, type I, x } from './a';",
            ),
            (
                "import A from './a';",
                "import { I } from './a';",
                "import A from './a';\nimport { I } from './a';",
            ),
            (
                "import A, { x } from './a';",
                "import { x, I } from './a';",
                "import A, { x, I } from './a';",
            ),
            (
                "import type A from \"./a\"",
                "import type { I } from \"./a\"",
                "import type A from \"./a\"\nimport type { I } from \"./a\"",
            ),
        ] {
            let usage_after = usage.replace('A', "I");
            let gone = after(&format!("{import}{usage}"), Some("./a"), false);
            assert_eq!(gone, format!("{alone}{usage_after}"));
            let stays = after(&format!("{import}{usage}{other}"), Some("./a"), false);
            assert_eq!(stays, format!("{beside}{usage_after}{other}"));
        }
        for text in [
            // Of another module, which gives the class to others.
            format!("import {{ A }} from './index'; './a';{usage}"),
            format!("import A, * as x from './a';{usage}"),
            format!("import {{ A }} from './a';{usage}const I = 1;\n"),
        ] {
            assert_eq!(after(&text, Some("./a"), false), text);
        }
    }

    const CLASS: &str =
        "export class A {\n  b(): void {}\n  c = 1;\n}\n\nfunction f(a: A) {\n  a.b();\n}\n";
    const OTHER: &str = "import { A } from './a';\n\nexport const g = (a: A) => a.c;\nexport const h = (a: A) => f(a);\n";

    /// The dialog about the class, whose usages the server says.
    fn asked() -> (TestProject, Runtime<State>) {
        let project = TestProject::new()
            .settings("[editor]\nautosave = false\n")
            .file("src/b.ts", OTHER);
        let places = [("src/a.ts", CLASS), ("src/b.ts", OTHER)];
        let places = places.into_iter().flat_map(|(path, text)| {
            said(text).into_iter().map(move |range| Location {
                path: path.into(),
                range: webcyclone_core::api::text::Range::new(
                    position(text, range.start),
                    position(text, range.end),
                ),
            })
        });
        let answers = Answers {
            places: vec![(Target::Usages, places.collect())],
            ..Answers::default()
        };
        let (project, mut rt, _language) = window_of(project, CLASS, answers);
        put_caret(&mut rt, CLASS.find("A {").unwrap());
        rt.update(|s, _| {
            introduce(s, Becomes::Interface).unwrap();
        });
        wait_until(&mut rt, "the dialog", |s| {
            s.editor.parts.refactor.form.is_some()
        });
        settle(&mut rt, 2);
        (project, rt)
    }

    const MADE: &str =
        "export interface IA {\n  b(): void;\n  c: number;\n}\n\nexport class A implements IA {\n";

    /// NV-146: with the check box the class gives way in the other files too.
    #[test]
    fn n47_nv146_the_check_box_changes_the_project() {
        let (project, mut rt) = asked();
        click(&mut rt, EVERYWHERE);
        settle(&mut rt, 1);
        click(&mut rt, CONFIRM_ID);
        wait_until(&mut rt, "the interface", |s| {
            let tab = s.editor.front().expect("a tab");
            tab.edit.text.contains("implements IA")
        });
        let text = rt.state.editor.front().unwrap().edit.text.to_string();
        assert!(text.starts_with(MADE), "{text}");
        assert!(
            text.ends_with("function f(a: IA) {\n  a.b();\n}\n"),
            "{text}"
        );
        let other = || std::fs::read_to_string(project.root().join("src/b.ts")).unwrap();
        wait_until(&mut rt, "the other file", |_| other() != OTHER);
        assert_eq!(
            other(),
            "import { A, IA } from './a';\n\nexport const g = (a: IA) => a.c;\nexport const h = (a: A) => f(a);\n"
        );
    }

    /// NV-146: the preview of the same shows the extraction alone without the check box.
    #[test]
    fn n47_nv146_the_dialog_has_a_preview() {
        let (_project, mut rt) = asked();
        click(&mut rt, PREVIEW_ID);
        wait_until(&mut rt, "the preview", preview::is_shown);
        let text = rt.state.editor.front().unwrap().edit.text.to_string();
        assert_eq!(text, CLASS, "nothing changed yet");
    }
}
