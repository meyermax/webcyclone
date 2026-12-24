//! Live templates (E48, docs/decisions/0181): an abbreviation and Tab, or a choice from the list, puts a piece of code
//! with places to fill in. The ones of the program are here, the ones of the person come from their file (`file.rs`).

use super::{
    scan,
    template::{Expansion, Layout, Value, expand, variables},
};

/// The text the template goes around.
pub const SELECTION: &str = "SELECTION";

const SCRIPTS: &[&str] = &["javascript", "typescript"];
const TYPESCRIPT: &[&str] = &["typescript"];
const REACT: &[&str] = &["javascriptreact", "typescriptreact"];
const MARKUP: &[&str] = &["html", "javascriptreact", "typescriptreact"];

/// A live template.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub name: String,
    /// What the list says of it; without it the start of its code.
    pub description: Option<String>,
    /// The ids of the languages; none: every one. The language with JSX is a part of its own one.
    pub languages: Vec<String>,
    pub template: String,
    /// The variables with what they are at first: a text to change, or one of [`FUNCTIONS`].
    pub variables: Vec<(String, String)>,
    /// Whether the person wrote it.
    pub is_own: bool,
}

/// One of the program: its name, its languages, its code, its variables.
type BuiltIn = (
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The live templates of the program.
const BUILT_IN: &[BuiltIn] = &[
    (
        "fori",
        SCRIPTS,
        "for (let $INDEX$ = 0; $INDEX$ < $LIMIT$; $INDEX$++) {\n\t$END$\n}",
        &[("INDEX", "i"), ("LIMIT", "count")],
    ),
    (
        "iter",
        SCRIPTS,
        "for (const $ITEM$ of $ITEMS$) {\n\t$END$\n}",
        &[("ITEMS", "items"), ("ITEM", "item")],
    ),
    (
        "itar",
        SCRIPTS,
        "for (let $INDEX$ = 0; $INDEX$ < $ITEMS$.length; $INDEX$++) {\n\tconst $ITEM$ = $ITEMS$[$INDEX$];\n\t$END$\n}",
        &[("INDEX", "i"), ("ITEMS", "items"), ("ITEM", "item")],
    ),
    (
        "itin",
        SCRIPTS,
        "for (const $KEY$ in $OBJECT$) {\n\t$END$\n}",
        &[("KEY", "key"), ("OBJECT", "object")],
    ),
    (
        "ritar",
        SCRIPTS,
        "for (let $INDEX$ = $ITEMS$.length - 1; $INDEX$ >= 0; $INDEX$--) {\n\tconst $ITEM$ = \
         $ITEMS$[$INDEX$];\n\t$END$\n}",
        &[("INDEX", "i"), ("ITEMS", "items"), ("ITEM", "item")],
    ),
    (
        "prif",
        TYPESCRIPT,
        "private $NAME$($PARAMETERS$): $TYPE$ {\n\t$END$\n}",
        &[("NAME", "name"), ("TYPE", "void")],
    ),
    (
        "importitems",
        SCRIPTS,
        "import { $ITEMS$ } from \"$MODULE$\";$END$",
        &[],
    ),
    (
        "rafce",
        REACT,
        "const $NAME$ = () => {\n\treturn (\n\t\t<div>\n\t\t\t$END$\n\t\t</div>\n\t);\n};\n\nexport default $NAME$;",
        &[("NAME", "fileNameWithoutExtension()")],
    ),
    (
        "rfce",
        REACT,
        "function $NAME$() {\n\treturn (\n\t\t<div>\n\t\t\t$END$\n\t\t</div>\n\t);\n}\n\nexport default $NAME$;",
        &[("NAME", "fileNameWithoutExtension()")],
    ),
    (
        "T",
        MARKUP,
        "<$TAG$>$SELECTION$</$TAG$>$END$",
        &[("TAG", "div")],
    ),
    (
        "if",
        SCRIPTS,
        "if ($CONDITION$) {\n\t$SELECTION$$END$\n}",
        &[("CONDITION", "true")],
    ),
    (
        "try",
        SCRIPTS,
        "try {\n\t$SELECTION$\n} catch ($ERROR$) {\n\t$END$\n}",
        &[("ERROR", "error")],
    ),
    (
        "fn",
        SCRIPTS,
        "function $NAME$() {\n\t$SELECTION$$END$\n}",
        &[("NAME", "name")],
    ),
];

/// The live templates of the program.
pub fn built_in() -> Vec<Live> {
    let own = |(name, languages, template, variables): &BuiltIn| Live {
        name: (*name).into(),
        description: None,
        languages: languages.iter().map(|it| (*it).to_owned()).collect(),
        template: (*template).into(),
        variables: variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        is_own: false,
    };
    BUILT_IN.iter().map(own).collect()
}

/// Whether a template or a language of the file says `language`: `typescript` is the one with JSX too.
pub fn is_for(languages: &[String], language: &str) -> bool {
    let is = |of: &String| language == of || language.strip_suffix("react") == Some(of);
    languages.is_empty() || languages.iter().any(is)
}

/// What the functions of the variables know.
#[derive(Clone, Debug, Default)]
pub struct Around {
    pub now: Now,
    pub user: String,
    /// The name of the file, without its folders.
    pub file: String,
}

/// The time by the clock of the person.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Now {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Now {
    /// The time as `format` says: `yyyy`, `yy`, `MM`, `dd`, `HH`, `mm`, `ss`, the rest as it is.
    fn formatted(self, format: &str) -> String {
        let mut out = String::new();
        let mut rest = format;
        while let Some(first) = rest.chars().next() {
            let run = rest.len() - rest.trim_start_matches(first).len();
            match (first, run) {
                ('y', 4) => out += &format!("{:04}", self.year),
                ('y', 2) => out += &format!("{:02}", self.year.rem_euclid(100)),
                ('M', 2) => out += &format!("{:02}", self.month),
                ('d', 2) => out += &format!("{:02}", self.day),
                ('H', 2) => out += &format!("{:02}", self.hour),
                ('m', 2) => out += &format!("{:02}", self.minute),
                ('s', 2) => out += &format!("{:02}", self.second),
                _ => out += &rest[..run],
            }
            rest = &rest[run..];
        }
        out
    }
}

/// The functions a variable can be.
pub const FUNCTIONS: [&str; 5] = [
    "date",
    "time",
    "user",
    "fileName",
    "fileNameWithoutExtension",
];

/// The name and the argument of `name()` or `name("argument")`; `None`: a text, not a function.
fn call(value: &str) -> Option<(&str, Option<&str>)> {
    let (name, rest) = value.split_once('(')?;
    let argument = rest.strip_suffix(')')?;
    let is_name = !name.is_empty() && name.chars().all(|it| it.is_ascii_alphanumeric());
    if !is_name {
        return None;
    }
    if argument.is_empty() {
        return Some((name, None));
    }
    let argument = argument.strip_prefix('"')?.strip_suffix('"')?;
    Some((name, Some(argument)))
}

/// The function that a value calls and that is not there: the file of the person says it.
pub fn unknown_function(value: &str) -> Option<&str> {
    let (name, _) = call(value)?;
    (!FUNCTIONS.contains(&name)).then_some(name)
}

fn value_of(value: &str, around: &Around) -> Value {
    let Some((name, argument)) = call(value) else {
        return Value::Asked(value.to_owned());
    };
    let known = match name {
        "date" => around.now.formatted(argument.unwrap_or("yyyy-MM-dd")),
        "time" => around.now.formatted(argument.unwrap_or("HH:mm")),
        "user" => around.user.clone(),
        "fileName" => around.file.clone(),
        "fileNameWithoutExtension" => {
            let stem = around.file.split_once('.');
            stem.map_or(&*around.file, |(stem, _)| stem).to_owned()
        }
        _ => return Value::Asked(value.to_owned()),
    };
    Value::Known(known)
}

impl Live {
    /// Whether it goes around a selection.
    pub fn surrounds(&self) -> bool {
        variables(&self.template).contains(&SELECTION)
    }

    /// Whether the abbreviation that ends before the caret, at `start` of the text, is one to expand by Tab. A template
    /// of the program is a statement: it stands where one begins. One that goes around a selection is for the list.
    pub fn is_typed_at(&self, text: &str, start: usize) -> bool {
        if self.is_own {
            return !text[..start].ends_with('.');
        }
        let before = text[..start].trim_end_matches([' ', '\t']);
        let begins = before.is_empty() || before.ends_with(['\n', ';', '{', '}']);
        !self.surrounds() && begins && !scan::is_in_words(text, start)
    }

    /// The code of the template with the values of its variables.
    pub fn expanded(&self, layout: Layout<'_>, selection: &str, around: &Around) -> Expansion {
        expand(&self.template, layout, |name| {
            if name == SELECTION {
                return Value::Known(selection.to_owned());
            }
            let value = self.variables.iter().find(|(of, _)| of == name);
            value.map_or(Value::Asked(String::new()), |(_, value)| {
                value_of(value, around)
            })
        })
    }

    /// What the list says at the right: the description, or the first line of the code with the names of its variables.
    pub fn said(&self) -> String {
        if let Some(description) = &self.description {
            return description.clone();
        }
        let plain = Layout {
            indent: "",
            unit: "",
        };
        let out = expand(&self.template, plain, |name| {
            let value = self.variables.iter().find(|(of, _)| of == name);
            let text = value
                .map(|(_, value)| value)
                .filter(|value| call(value).is_none());
            Value::Asked(text.cloned().unwrap_or_else(|| match name {
                SELECTION => "…".into(),
                _ => name.to_lowercase(),
            }))
        });
        let mut lines = out.text.lines();
        let first = lines.next().unwrap_or_default().to_owned();
        match lines.next() {
            Some(_) => first + " …",
            None => first,
        }
    }
}

/// A piece of code as the code of a template: its dollars are no variables, the common indentation is not a part of it,
/// the steps of the document are tabs.
pub fn template_of(code: &str, unit: &str) -> String {
    let code = code.trim_end();
    // The first line may be taken from its middle: it says nothing of the indentation.
    let blank = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let filled = || code.split('\n').filter(|line| !line.trim().is_empty());
    let others = filled().skip(1).map(blank).min();
    let common = match (code.starts_with([' ', '\t']), others) {
        (true, others) => others.unwrap_or(usize::MAX).min(blank(code)),
        (false, others) => others.unwrap_or(0),
    };
    let lines = code.split('\n').enumerate().map(|(number, line)| {
        let cut = if number == 0 {
            blank(line)
        } else {
            common.min(blank(line))
        };
        let mut rest = &line[cut..];
        let mut out = String::new();
        while !unit.is_empty()
            && let Some(next) = rest.strip_prefix(unit)
        {
            out.push('\t');
            rest = next;
        }
        out + &rest.replace('$', "$$")
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Layout<'_> = Layout {
        indent: "",
        unit: "  ",
    };

    fn around() -> Around {
        Around {
            now: Now {
                year: 2026,
                month: 3,
                day: 7,
                hour: 9,
                minute: 5,
                second: 1,
            },
            user: "ann".into(),
            file: "Card.view.tsx".into(),
        }
    }

    fn named(name: &str) -> Live {
        let all = built_in().into_iter().find(|live| live.name == name);
        all.expect(name)
    }

    /// E48: the functions give a text at once, everything else is a place to fill in.
    #[test]
    fn e48_a_variable_is_a_function_or_a_text_to_change() {
        let value = |value: &str| value_of(value, &around());
        let known = |text: &str| Value::Known(text.into());
        assert_eq!(value("date()"), known("2026-03-07"));
        assert_eq!(value("date(\"dd.MM.yy\")"), known("07.03.26"));
        assert_eq!(value("time()"), known("09:05"));
        assert_eq!(value("time(\"HH:mm:ss y\")"), known("09:05:01 y"));
        assert_eq!(value("user()"), known("ann"));
        assert_eq!(value("fileName()"), known("Card.view.tsx"));
        assert_eq!(value("fileNameWithoutExtension()"), known("Card"));
        for text in ["item", "a (b)", "date(1)", "", "()", "go there(\"a\")"] {
            assert_eq!(value(text), Value::Asked(text.into()), "{text}");
            assert_eq!(unknown_function(text), None, "{text}");
        }
        assert_eq!(unknown_function("clipboard()"), Some("clipboard"));
        assert_eq!(unknown_function("user()"), None);
    }

    /// E48: every template of the program names variables it has, and goes into the code with nothing left of its marks.
    #[test]
    fn e48_the_templates_of_the_program_are_whole() {
        for live in built_in() {
            let names = variables(&live.template);
            for (name, value) in &live.variables {
                assert!(names.contains(&name.as_str()), "{}: {name}", live.name);
                assert_eq!(unknown_function(value), None, "{}", live.name);
            }
            let out = live.expanded(PLAIN, "a();", &around());
            assert!(
                !out.text.contains(['$', '\t']),
                "{}: {}",
                live.name,
                out.text
            );
            assert_eq!(out.text.contains("a();"), live.surrounds(), "{}", live.name);
        }
        let out = named("iter").expanded(PLAIN, "", &around());
        assert_eq!(out.text, "for (const item of items) {\n  \n}");
        for (name, first) in [
            ("fori", "for (let i = 0; i < count; i++) {"),
            ("itar", "for (let i = 0; i < items.length; i++) {"),
            ("ritar", "for (let i = items.length - 1; i >= 0; i--) {"),
        ] {
            let out = named(name).expanded(PLAIN, "", &around());
            assert_eq!(out.text.lines().next(), Some(first), "{name}");
        }
        let out = named("rafce").expanded(PLAIN, "", &around());
        assert!(out.text.starts_with("const Card = () => {") && out.stops.is_empty());
    }

    /// E48: Tab expands an abbreviation where a statement begins, one of the person everywhere but after a dot.
    #[test]
    fn e48_an_abbreviation_is_expanded_where_it_fits() {
        let is = |live: &Live, code: &str| live.is_typed_at(code, code.len());
        let iter = named("iter");
        for (code, fits) in [
            ("", true),
            ("a();\n  ", true),
            ("if (a) { ", true),
            ("a = ", false),
            ("a.", false),
            ("/*\n", false),
        ] {
            assert_eq!(is(&iter, code), fits, "{code}");
        }
        assert!(!is(&named("try"), ""), "it goes around a selection");
        let own = Live {
            is_own: true,
            ..iter
        };
        assert!(is(&own, "a = ") && is(&own, "// ") && !is(&own, "a."));
    }

    /// E48: a language is the one with JSX too, not the other way round.
    #[test]
    fn e48_a_template_is_for_its_languages() {
        let is = |languages: &[&str], language| {
            let languages: Vec<String> = languages.iter().map(|it| (*it).to_owned()).collect();
            is_for(&languages, language)
        };
        assert!(is(&["typescript"], "typescript") && is(&["typescript"], "typescriptreact"));
        assert!(!is(&["typescriptreact"], "typescript") && !is(&["typescript"], "css"));
        assert!(is(&[], "css"));
    }

    /// E48: the list says the description, or the code in a line.
    #[test]
    fn e48_the_list_says_what_the_template_puts() {
        assert_eq!(named("iter").said(), "for (const item of items) { …");
        assert_eq!(named("T").said(), "<div>…</div>");
        assert_eq!(
            named("importitems").said(),
            "import { items } from \"module\";"
        );
        let own = Live {
            description: Some("Mine".into()),
            ..named("T")
        };
        assert_eq!(own.said(), "Mine");
    }

    /// E48: a piece of code that is saved goes in again as it was, in another place too.
    #[test]
    fn e48_a_selection_becomes_a_template() {
        let code = "if (a) {\n      b(`${c}`);\n    }\n";
        let template = template_of(code, "  ");
        assert_eq!(template, "if (a) {\n\tb(`$${c}`);\n}");
        let layout = Layout {
            indent: "    ",
            unit: "  ",
        };
        let out = expand(&template, layout, |_| Value::Known("lost".into()));
        assert_eq!(out.text, code.trim_end());
        assert_eq!(template_of("    a();\n    b();", "  "), "a();\nb();");
        assert_eq!(template_of("  a", ""), "a");
    }
}
