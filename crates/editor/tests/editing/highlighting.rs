//! ED-1: every language of the first release is highlighted by its grammar in an editor tab, with the
//! languages embedded in it.

use std::sync::Mutex;

use gpui_kit::{
    HighlightStyle, TestAppContext,
    base::input::HighlightStyleResolver,
    component::highlighter::{SyntaxHighlighter, read_syntax_highlighter},
    hsla,
};

use crate::desk;

/// Every name of the highlighter has a colour of its own.
#[derive(Default)]
struct Names(Mutex<Vec<String>>);

const MANY: f32 = 1000.;

impl HighlightStyleResolver for Names {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let mut names = self.0.lock().expect("nothing panics");
        let known = names.iter().position(|known| known == name);
        let index = known.unwrap_or_else(|| {
            names.push(name.to_owned());
            names.len() - 1
        });
        Some(HighlightStyle {
            color: Some(hsla((index + 1) as f32 / MANY, 1., 0.5, 1.)),
            ..Default::default()
        })
    }
}

/// The name of the highlight of the first character of every part, empty when it has none.
fn names_of(highlighter: &SyntaxHighlighter, parts: &[(&str, usize)]) -> Vec<String> {
    let text = highlighter.text().to_string();
    let names = Names::default();
    let styles = highlighter.styles(&(0..text.len()), &names);
    let names = names.0.into_inner().expect("nothing panics");
    parts
        .iter()
        .map(|(part, n)| {
            let at = crate::nth(&text, part, *n).start;
            let run = styles.iter().find(|(range, _)| range.contains(&at));
            let colour = run.and_then(|(_, style)| style.color);
            let index = colour.map(|colour| (colour.h * MANY).round() as usize);
            index.map_or(String::new(), |index| names[index - 1].clone())
        })
        .collect()
}

/// What the grammar of the tab says: its name, whether its tree has errors, and the names of the parts.
fn highlighted(
    file: &str,
    text: &str,
    parts: &[(&str, usize)],
    cx: &mut TestAppContext,
) -> (String, bool, Vec<String>) {
    let desk = desk::open(&[(file, text.as_bytes())], cx);
    desk.open_file(file, cx);
    let editor = desk.editor(file, cx);
    let found = cx.read(|cx| {
        read_syntax_highlighter(editor.read(cx), |highlighter| {
            let tree = highlighter.tree().expect("the text is parsed");
            (
                highlighter.language().to_string(),
                tree.root_node().has_error(),
                names_of(highlighter, parts),
            )
        })
    });
    found.unwrap_or_else(|| panic!("{file}: no highlighter"))
}

/// The name of a highlight starts with one of these.
fn is(names: &[String], expected: &[&str], file: &str) {
    assert_eq!(names.len(), expected.len(), "{file}");
    for (name, expected) in names.iter().zip(expected) {
        assert!(
            name == expected || name.starts_with(&format!("{expected}.")),
            "{file}: {name:?} is not {expected:?} ({names:?})"
        );
    }
}

#[gpui_kit::test]
fn ed1_typescript_and_javascript_are_highlighted(cx: &mut TestAppContext) {
    let typescript = "const цена: number = 1; // сумма 🚀\nlet s = `x${цена}`;\nclass A {}\n";
    let (grammar, errors, names) = highlighted(
        "main.ts",
        typescript,
        &[
            ("const", 0),
            ("number", 0),
            ("1", 0),
            ("// сумма", 0),
            ("`x", 0),
            ("A", 0),
        ],
        cx,
    );
    assert_eq!((grammar.as_str(), errors), ("typescript", false));
    // A type of TypeScript itself is a keyword, as in the reference (UI-12); a class is a type.
    is(
        &names,
        &["keyword", "keyword", "number", "comment", "string", "type"],
        "main.ts",
    );
    let javascript = "function f() {\n  return 'x'; // c\n}\n";
    let (grammar, errors, names) = highlighted(
        "main.js",
        javascript,
        &[("function", 0), ("'x'", 0), ("// c", 0)],
        cx,
    );
    assert_eq!((grammar.as_str(), errors), ("javascript", false));
    is(&names, &["keyword", "string", "comment"], "main.js");
}

/// TSX and JSX: keywords, strings, comments and the tags of JSX have colours (`report-editor-gaps.md`:
/// the bundled TSX coloured only types, JSX had no colour for tags).
#[gpui_kit::test]
fn ed1_tsx_and_jsx_have_colours_for_keywords_and_tags(cx: &mut TestAppContext) {
    let tsx = "export function Card(): JSX.Element {\n  // карточка\n  return <div className=\"a\">{\"t\"}</div>;\n}\n";
    let (grammar, errors, names) = highlighted(
        "Card.tsx",
        tsx,
        &[
            ("export", 0),
            ("// карточка", 0),
            ("div", 0),
            ("className", 0),
            ("\"a\"", 0),
            ("div", 1),
        ],
        cx,
    );
    assert_eq!((grammar.as_str(), errors), ("tsx", false));
    is(
        &names,
        &["keyword", "comment", "tag", "attribute", "string", "tag"],
        "Card.tsx",
    );
    let jsx = "const a = <Button kind=\"x\" />;\nconst b = <List.Item />;\n";
    let (grammar, errors, names) = highlighted(
        "List.jsx",
        jsx,
        &[("const", 0), ("Button", 0), ("kind", 0), ("List", 0)],
        cx,
    );
    assert_eq!((grammar.as_str(), errors), ("javascript", false));
    is(&names, &["keyword", "tag", "attribute", "tag"], "List.jsx");
}

/// SCSS: the grammar of Sass with maps, placeholders and interpolation in a value (variant B1 of
/// `report-step-1-probes.md`), where the bundled one is CSS and has errors.
#[gpui_kit::test]
fn ed1_scss_reads_maps_placeholders_and_interpolation(cx: &mut TestAppContext) {
    let scss = "\
$breakpoints: (small: 576px, large: 992px);
%button { color: red; }
.a {
  @extend %button;
  margin: 0 #{$gap};
  // строка
  @each $name, $size in $breakpoints { .b-#{$name} { width: $size; } }
}
";
    let (grammar, errors, names) = highlighted(
        "theme.scss",
        scss,
        &[
            ("$breakpoints", 0),
            ("small", 0),
            ("%button", 0),
            ("@extend", 0),
            ("#{", 0),
            ("// строка", 0),
            ("color", 0),
        ],
        cx,
    );
    assert_eq!((grammar.as_str(), errors), ("scss", false));
    is(
        &names,
        &[
            "variable",
            "property",
            "type",
            "keyword",
            "punctuation",
            "comment",
            "property",
        ],
        "theme.scss",
    );
}

/// JSON, CSS, HTML and Markdown, HTML with a script and a style, Markdown with code.
#[gpui_kit::test]
fn ed1_json_css_html_and_markdown_are_highlighted_with_what_they_embed(cx: &mut TestAppContext) {
    let (grammar, errors, names) = highlighted(
        "package.json",
        "{\"name\": \"ракета\", \"n\": 1, \"ok\": true}\n",
        &[("\"name\"", 0), ("\"ракета\"", 0), ("1", 0), ("true", 0)],
        cx,
    );
    assert_eq!((grammar.as_str(), errors), ("json", false));
    is(
        &names,
        &["property", "string", "number", "boolean"],
        "package.json",
    );

    let (grammar, errors, names) = highlighted(
        "main.css",
        "a.b { color: red; } /* c */\n",
        &[("color", 0), ("/* c */", 0)],
        cx,
    );
    assert_eq!((grammar.as_str(), errors), ("css", false));
    is(&names, &["property", "comment"], "main.css");

    let html =
        "<p class=\"x\">т</p>\n<script>let a = 1;</script>\n<style>p { color: red; }</style>\n";
    let (grammar, errors, names) = highlighted(
        "index.html",
        html,
        &[("p", 0), ("class", 0), ("let", 0), ("color", 0)],
        cx,
    );
    assert_eq!((grammar.as_str(), errors), ("html", false));
    is(
        &names,
        &["tag", "attribute", "keyword", "property"],
        "index.html",
    );

    let markdown = "# Заголовок\n\n```ts\nconst a = 1;\n```\n";
    let (grammar, errors, names) =
        highlighted("README.md", markdown, &[("Заголовок", 0), ("const", 0)], cx);
    assert_eq!((grammar.as_str(), errors), ("markdown", false));
    is(&names, &["title", "keyword"], "README.md");
}
