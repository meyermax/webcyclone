//! Constructor, Getter and Setter of the menu Generate (N51, docs/decisions/0183): the code for the chosen fields of a class.

use std::ops::Range;

use super::class::{Class, Place, Style, removed};
use crate::editor::{
    templates::{member::Member, scan},
    typing::change::{Edit, edited, moved},
};

/// How wide a line may be before the parameters stand one under the other.
const WIDTH: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Constructor,
    Getter,
    Setter,
    GetterAndSetter,
}

/// A field of the class as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    pub signature: String,
    /// Whether it is checked before a person says anything.
    pub is_usual: bool,
}

/// The fields a person may choose of.
pub fn choices(class: &Class<'_>, what: What) -> Vec<Choice> {
    let has = |accessor: &str, name: &str| {
        let mut members = class.members.iter();
        members.any(|member| member.is(accessor) && member.name == name)
    };
    let fields = class.members.iter().filter(|member| {
        let name = without_mark(member.name);
        let (is_read, is_written) = (has("get", name), has("set", name));
        member.method.is_none()
            && !member.is("declare")
            && match what {
                What::Constructor => !member.is("static") && !member.is("abstract"),
                What::Getter => !is_read,
                What::Setter => !is_written && !member.is("readonly"),
                What::GetterAndSetter => !is_read && !is_written && !member.is("readonly"),
            }
    });
    let choices = fields.map(|member| Choice {
        name: member.name.to_owned(),
        signature: match member.type_ {
            Some(type_) => format!("{}: {type_}", member.name),
            None => member.name.to_owned(),
        },
        is_usual: what == What::Constructor && !member.has_value && !member.is_optional,
    });
    choices.collect()
}

pub fn has_a_constructor(class: &Class<'_>) -> bool {
    class
        .members
        .iter()
        .any(|member| member.name == "constructor")
}

/// The name without what says that it is private.
fn without_mark(name: &str) -> &str {
    let bare = name.trim_start_matches(['_', '#']);
    if bare.is_empty() { name } else { bare }
}

fn one_line(code: &str) -> String {
    code.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How the code is written.
#[derive(Clone, Debug)]
pub struct Writing {
    pub types: bool,
    pub unit: String,
    pub style: Style,
}

/// The constructor that takes the chosen fields; `as_parameters`: they are declared by its parameters and not as fields any
/// more. The edits and the caret after them.
pub fn constructor(
    text: &str,
    language: &str,
    at: usize,
    chosen: &[String],
    as_parameters: bool,
    writing: &Writing,
) -> Option<(Vec<Edit>, usize)> {
    let class = Class::at(text, language, at)?;
    let mut fields: Vec<&Member<'_>> = class
        .members
        .iter()
        .filter(|member| member.method.is_none() && chosen.iter().any(|name| name == member.name))
        .collect();
    // An optional parameter is not before one that has to be there.
    fields.sort_by_key(|member| member.is_optional);
    let as_parameters = as_parameters && writing.types;
    let parameters = fields.iter().map(|field| match as_parameters {
        true => declared(text, field),
        false => {
            let mark = if field.is_optional { "?" } else { "" };
            let type_ = field.type_.filter(|_| writing.types).map(one_line);
            let type_ = type_.map_or(String::new(), |type_| format!("{mark}: {type_}"));
            format!("{}{type_}", without_mark(field.name))
        }
    });
    let parameters: Vec<String> = parameters.collect();
    let (unit, end) = (&writing.unit, writing.style.end);
    let mut lines = Vec::new();
    if class.extends().is_some() {
        lines.push(format!("{unit}super(){end}"));
    }
    if !as_parameters {
        let set = |field: &&Member<'_>| {
            format!(
                "{unit}this.{} = {}{end}",
                field.name,
                without_mark(field.name)
            )
        };
        lines.extend(fields.iter().map(set));
    }
    let list = parameters.join(", ");
    let is_long = list.len() + unit.len() + "constructor() {".len() > WIDTH;
    let is_a_list = parameters.len() > 1 && (as_parameters || is_long);
    let list = match is_a_list {
        true => format!("\n{unit}{},\n", parameters.join(&format!(",\n{unit}"))),
        false => list,
    };
    let body = match lines.is_empty() {
        true => String::new(),
        false => format!("\n{}\n", lines.join("\n")),
    };
    let code = format!("constructor({list}) {{{body}}}");
    let gone: Vec<Range<usize>> = match as_parameters {
        true => fields.iter().map(|field| field.range.clone()).collect(),
        false => Vec::new(),
    };
    let mut gone = removed(text, &gone);
    gone.sort_by_key(|(range, _)| range.start);
    let moved = moved(&gone, at, true);
    let place = |class: &Class<'_>, at: usize| {
        let is_between = class.open < at
            && at <= class.close
            && !class
                .members
                .iter()
                .any(|member| member.range.contains(&at));
        let is_after_the_fields = class
            .members
            .iter()
            .all(|member| member.method.is_some() || member.range.end <= at);
        if is_between && is_after_the_fields {
            Place::Caret(at)
        } else {
            Place::AfterFields
        }
    };
    written(text, language, class.open, gone, |class| {
        let (edit, places) = class.put(&[code], unit, place(class, moved), false);
        (edit, places[0].end - 1)
    })
}

/// The declaration of a field as a parameter of the constructor: with its decorators and modifiers, one of which has to be
/// there.
fn declared(text: &str, field: &Member<'_>) -> String {
    let code = one_line(text[field.range.clone()].trim_end_matches(';'));
    let is_a_property = ["public", "protected", "private", "readonly", "override"];
    if field
        .modifiers
        .iter()
        .any(|word| is_a_property.contains(word))
    {
        return code;
    }
    let words = one_line(&text[field.range.start..field.at]);
    let rest = one_line(text[field.at..field.range.end].trim_end_matches(';'));
    match words.is_empty() {
        true => format!("public {rest}"),
        false => format!("{words} public {rest}"),
    }
}

/// The getters and the setters of the chosen fields. A field that has the name of its accessor gets an underscore, where it
/// is declared and in the class. The edits and the caret after them.
pub fn accessors(
    text: &str,
    language: &str,
    at: usize,
    chosen: &[String],
    what: What,
    writing: &Writing,
) -> Option<(Vec<Edit>, usize)> {
    let class = Class::at(text, language, at)?;
    let fields = class.members.iter();
    let fields = fields
        .filter(|member| member.method.is_none() && chosen.iter().any(|name| name == member.name));
    let mut renamed: Vec<Edit> = Vec::new();
    let mut pieces = Vec::new();
    let (unit, end) = (&writing.unit, writing.style.end);
    for field in fields {
        let name = without_mark(field.name);
        let stored = match name == field.name {
            true => format!("_{name}"),
            false => field.name.to_owned(),
        };
        if name == field.name {
            renamed.extend(hidden(text, field, writing.types));
            renamed.push((field.at..field.at + name.len(), stored.clone()));
            renamed.extend(
                used(text, class.open, class.close, name).map(|range| (range, stored.clone())),
            );
        }
        let words = if field.is("static") { "static " } else { "" };
        let type_ = field.type_.filter(|_| writing.types).map(one_line);
        let type_ = type_.map(|type_| match field.is_optional {
            true => format!(": {type_} | undefined"),
            false => format!(": {type_}"),
        });
        let type_ = type_.unwrap_or_default();
        if what != What::Setter {
            pieces.push(format!(
                "{words}get {name}(){type_} {{\n{unit}return this.{stored}{end}\n}}"
            ));
        }
        if what != What::Getter {
            pieces.push(format!(
                "{words}set {name}(value{type_}) {{\n{unit}this.{stored} = value{end}\n}}"
            ));
        }
    }
    if pieces.is_empty() {
        return None;
    }
    renamed.sort_by_key(|(range, _)| range.start);
    let moved = moved(&renamed, at, true);
    written(text, language, class.open, renamed, |class| {
        let is_in_a_field = class
            .members
            .iter()
            .any(|member| member.method.is_none() && moved < member.range.end);
        // Not between the fields.
        let place = if is_in_a_field {
            Place::End
        } else {
            Place::Caret(moved)
        };
        let (edit, places) = class.put(&pieces, unit, place, false);
        (edit, places[0].start)
    })
}

/// A field that gets an accessor is not seen from outside.
fn hidden(text: &str, field: &Member<'_>, types: bool) -> Option<Edit> {
    if !types || field.is("private") || field.is("protected") {
        return None;
    }
    let place = |word: &str| word.as_ptr() as usize - text.as_ptr() as usize;
    let public = field.modifiers.iter().find(|word| **word == "public");
    Some(match (public, field.modifiers.first()) {
        (Some(word), _) => (place(word)..place(word) + word.len(), "private".to_owned()),
        (None, Some(first)) => (place(first)..place(first), "private ".to_owned()),
        (None, None) => (field.at..field.at, "private ".to_owned()),
    })
}

/// The places of `name` in `this.name` of a class.
fn used<'a>(
    text: &'a str,
    open: usize,
    close: usize,
    name: &'a str,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let found = text[open..close]
        .match_indices("this.")
        .map(move |(at, word)| open + at + word.len());
    found.filter_map(move |at| {
        let end = scan::name_end(text, at);
        (&text[at..end] == name && !scan::is_in_words(text, at)).then_some(at..end)
    })
}

/// The one edit that makes a text of another.
pub(super) fn difference(before: &str, after: &str) -> Edit {
    let same = |(a, b): &(char, char)| a == b;
    let start = before.chars().zip(after.chars()).take_while(same);
    let start: usize = start.map(|(one, _)| one.len_utf8()).sum();
    let (old, new) = (&before[start..], &after[start..]);
    let end = old.chars().rev().zip(new.chars().rev()).take_while(same);
    let end: usize = end.map(|(one, _)| one.len_utf8()).sum();
    let edit = new[..new.len() - end].to_owned();
    (start..before.len() - end, edit)
}

/// Edits of a class and the new members in the text after them, as edits of the text before.
fn written(
    text: &str,
    language: &str,
    open: usize,
    first: Vec<Edit>,
    put: impl FnOnce(&Class<'_>) -> (Edit, usize),
) -> Option<(Vec<Edit>, usize)> {
    let after = edited(text, &first);
    // Everything before the body is as it was.
    let class = Class::at(&after, language, open + 1)?;
    let (edit, caret) = put(&class);
    let after = edited(&after, &[edit]);
    Some((vec![difference(text, &after)], caret))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The text after it, with the caret as `|`; the caret before it is at `|` too.
    fn made(marked: &str, make: impl FnOnce(&str, usize) -> Option<(Vec<Edit>, usize)>) -> String {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let (edits, caret) = make(&text, at).expect("the code");
        let mut after = edited(&text, &edits);
        after.insert(caret, '|');
        after
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn constructed(marked: &str, chosen: &[&str], as_parameters: bool) -> String {
        made(marked, |text, at| {
            constructor(
                text,
                "typescript",
                at,
                &names(chosen),
                as_parameters,
                &writing(),
            )
        })
    }

    #[test]
    fn n51_the_fields_that_may_be_chosen() {
        let text = "class A {\n  a: string;\n  b? = 1;\n  static c: number;\n  readonly d: D;\n  private _e: E;\n  get e() { return this._e; }\n  go() {}\n}";
        let class = Class::at(text, "typescript", 12).unwrap();
        let of = |what| {
            let choices = choices(&class, what).into_iter();
            choices
                .map(|it| (it.signature, it.is_usual))
                .collect::<Vec<_>>()
        };
        let all = |expected: &[(&str, bool)]| {
            let expected = expected.iter();
            expected
                .map(|(name, on)| ((*name).to_owned(), *on))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            of(What::Constructor),
            all(&[
                ("a: string", true),
                ("b", false),
                ("d: D", true),
                ("_e: E", true)
            ])
        );
        assert_eq!(
            of(What::Getter),
            all(&[
                ("a: string", false),
                ("b", false),
                ("c: number", false),
                ("d: D", false)
            ])
        );
        assert_eq!(
            of(What::Setter),
            all(&[
                ("a: string", false),
                ("b", false),
                ("c: number", false),
                ("_e: E", false)
            ])
        );
        assert_eq!(
            of(What::GetterAndSetter),
            all(&[("a: string", false), ("b", false), ("c: number", false)])
        );
        assert!(!has_a_constructor(&class));
    }

    #[test]
    fn n51_a_constructor_sets_the_chosen_fields() {
        let after = constructed(
            "class A extends B {\n  a?: string;|\n  private _b: Map<C, D>;\n\n  go() {}\n}",
            &["a", "_b"],
            false,
        );
        let expected = "class A extends B {\n  a?: string;\n  private _b: Map<C, D>;\n\n  constructor(b: Map<C, D>, a?: string) {\n    super();\n    this._b = b;\n    this.a = a;\n  |}\n\n  go() {}\n}";
        assert_eq!(after, expected);
        let after = constructed("class A {|}", &[], false);
        assert_eq!(after, "class A {\n  constructor() {|}\n}");
        // At the caret when it is between the members, after the fields.
        let after = constructed("class A {\n  a: string;\n\n  go() {}\n|\n}", &["a"], false);
        assert_eq!(
            after,
            "class A {\n  a: string;\n\n  go() {}\n\n  constructor(a: string) {\n    this.a = a;\n  |}\n}"
        );
    }

    /// Many parameters stand one under the other.
    #[test]
    fn n51_a_long_constructor_is_a_list() {
        let fields = ["accounts", "customers", "receipts", "transactions"];
        let lines = fields.map(|name| format!("  {name}: Repository<{name}>;"));
        let marked = format!("class A {{\n{}|\n}}", lines.join("\n"));
        let after = constructed(&marked, &fields, false);
        let list = fields.map(|name| format!("    {name}: Repository<{name}>,\n"));
        let head = format!("  constructor(\n{}  ) {{\n", list.concat());
        assert!(after.contains(&head), "{after}");
        let after = constructed(&marked, &fields[..1], false);
        assert!(after.contains("  constructor(accounts: Repository<accounts>) {\n"));
    }

    #[test]
    fn n51_the_parameters_of_a_constructor_declare_the_fields() {
        let after = constructed(
            "@Injectable()\nexport class A {\n  private readonly b: B;|\n  @Inject(C)\n  private readonly c: C;\n  d: number;\n  e = 1;\n}",
            &["b", "c", "d"],
            true,
        );
        let expected = "@Injectable()\nexport class A {\n  e = 1;\n\n  constructor(\n    private readonly b: B,\n    @Inject(C) private readonly c: C,\n    public d: number,\n  ) {|}\n}";
        assert_eq!(after, expected);
        let after = constructed(
            "class A {\n  private readonly b: B;|\n\n  go() {}\n}",
            &["b"],
            true,
        );
        assert_eq!(
            after,
            "class A {\n  constructor(private readonly b: B) {|}\n\n  go() {}\n}"
        );
    }

    #[test]
    fn n51_the_accessors_of_a_field() {
        let access = |marked: &str, chosen: &[&str], what| {
            made(marked, |text, at| {
                accessors(text, "typescript", at, &names(chosen), what, &writing())
            })
        };
        let after = access(
            "class A {\n  private _a: string;|\n  static readonly #b: B;\n}",
            &["_a", "#b"],
            What::Getter,
        );
        let expected = "class A {\n  private _a: string;\n  static readonly #b: B;\n\n  |get a(): string {\n    return this._a;\n  }\n\n  static get b(): B {\n    return this.#b;\n  }\n}";
        assert_eq!(after, expected);
        // The field makes room for its accessors.
        let before = "class A {\n  public a?: string;\n\n  go() {\n    this.a = this.ab + 'this.a';|\n  }\n\n  stop() {}\n}";
        let after = access(before, &["a"], What::GetterAndSetter);
        let expected = "class A {\n  private _a?: string;\n\n  go() {\n    this._a = this.ab + 'this.a';\n  }\n\n  |get a(): string | undefined {\n    return this._a;\n  }\n\n  set a(value: string | undefined) {\n    this._a = value;\n  }\n\n  stop() {}\n}";
        assert_eq!(after, expected);
        let after = access(
            "class A {\n  protected _a = 1;\n  b = 2;|\n}",
            &["_a"],
            What::Getter,
        );
        assert_eq!(
            after,
            "class A {\n  protected _a = 1;\n  b = 2;\n\n  |get a() {\n    return this._a;\n  }\n}"
        );
        // A caret in the text of a field: the accessor does not come between the fields.
        let after = access(
            "class A {\n  private _a = |1;\n  b = 2;\n\n  go() {}\n}",
            &["_a"],
            What::Getter,
        );
        assert_eq!(
            after,
            "class A {\n  private _a = 1;\n  b = 2;\n\n  go() {}\n\n  |get a() {\n    return this._a;\n  }\n}"
        );
        let after = access("class A {\n  readonly a = 1;|\n}", &["a"], What::Getter);
        assert_eq!(
            after,
            "class A {\n  private readonly _a = 1;\n\n  |get a() {\n    return this._a;\n  }\n}"
        );
    }
}
