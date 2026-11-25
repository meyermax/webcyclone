use std::sync::Mutex;

use gpui_kit::{
    HighlightStyle,
    base::input::HighlightStyleResolver,
    component::{
        highlighter::{LanguageRegistry, SyntaxHighlighter},
        input::Rope,
    },
    hsla,
};
use tree_sitter::{Node, Parser};

use super::{ARGUMENT, register};

/// Numbers the names of captures and returns the number as a colour.
#[derive(Default)]
struct CaptureNames(Mutex<Vec<String>>);

impl HighlightStyleResolver for CaptureNames {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let mut names = self.0.lock().unwrap();
        let known = names.iter().position(|known| known == name);
        let index = known.unwrap_or_else(|| {
            names.push(name.to_owned());
            names.len() - 1
        });
        Some(HighlightStyle {
            color: Some(hsla(index as f32 / 1000., 1., 0.5, 1.)),
            ..HighlightStyle::default()
        })
    }
}

/// `(text, capture)` in the order of the document, by the highlighter the editor uses.
fn highlight(language: &str, source: &str) -> Vec<(String, String)> {
    let mut highlighter = SyntaxHighlighter::new(language);
    highlighter.update(None, &Rope::from(source), None);
    assert_eq!(
        highlighter.language().as_ref(),
        language,
        "the query compiles"
    );
    let names = CaptureNames::default();
    let styles = highlighter.styles(&(0..source.len()), &names);
    let table = names.0.lock().unwrap();
    let captures = styles.into_iter().filter_map(|(range, style)| {
        let index = (style.color?.h * 1000.).round() as usize;
        Some((source[range].to_owned(), table[index].clone()))
    });
    captures.collect()
}

#[test]
fn ed_1_the_rule_that_is_taken_out_is_in_the_query_of_the_grammar() {
    let query = tree_sitter_scss_modern::HIGHLIGHTS_QUERY;
    assert_eq!(query.matches(ARGUMENT).count(), 1);
}

/// What the highlighter says about the sample.
#[test]
fn ed_1_the_query_of_the_grammar_highlights_scss_in_the_editor_of_gpui_kit() {
    register(LanguageRegistry::singleton(), "probe-scss");
    let captures = highlight("probe-scss", HIGHLIGHTED);
    for (text, expected) in [
        ("@use", "keyword"),
        ("// Переменные", "comment"),
        ("$primary", "property"),
        ("!default", "keyword"),
        ("\"sass:map\"", "string"),
        ("small", "property"),
        ("480", "number"),
        ("px", "type"),
        ("%", "type"),
        ("muted", "type"),
        ("@mixin", "keyword"),
        ("rounded", "function"),
        ("@include", "keyword.import"),
        ("8", "number"),
        ("@function", "keyword.function"),
        ("@return", "keyword.return"),
        ("m.get", "function"),
        ("@each", "keyword.repeat"),
        ("#{", "punctuation.special"),
        ("$name", "variable"),
        ("@if", "keyword.conditional"),
        ("@else", "keyword.conditional"),
        ("hover", "attribute"),
        ("color", "property"),
        ("title", "property"),
    ] {
        let found: Vec<_> = captures
            .iter()
            .filter(|(token, _)| token == text)
            .map(|(_, capture)| capture.as_str())
            .collect();
        assert_eq!(found.first(), Some(&expected), "{text:?}: {found:?}");
    }
}

const HIGHLIGHTED: &str = r##"@use "sass:map" as m;
// Переменные
$primary: #3366ff !default;
$map: (small: 480px, "wide": 10px);
%muted { color: red; }
@mixin rounded($radius: 4px) { border-radius: $radius; }
@function double($v) { @return $v * 2; }
.card {
  @include rounded(8);
  padding: m.get($map, small);
  &:hover { @extend %muted; }
  .title { top: 0; }
  @each $name, $w in $map { .c-#{$name} { width: $w; } }
  @if $a { top: 1px; } @else { top: 0; }
}
"##;

const PROJECT: &str = include_str!("../samples/project.scss");

/// The sections of the sample: what is in it and its text.
fn sections() -> Vec<(&'static str, &'static str)> {
    let sections = PROJECT.split("//! ").skip(1);
    sections
        .map(|section| section.split_once('\n').expect("a title and a text"))
        .collect()
}

fn errors(source: &str) -> usize {
    let mut parser = Parser::new();
    let language = tree_sitter_scss_modern::LANGUAGE.into();
    parser.set_language(&language).expect("the grammar loads");
    let tree = parser.parse(source, None).expect("there is no limit");
    count_errors(tree.root_node())
}

fn count_errors(node: Node) -> usize {
    if node.is_error() || node.is_missing() {
        return 1;
    }
    let mut cursor = node.walk();
    let children = node.children(&mut cursor);
    children.map(count_errors).sum()
}

#[test]
fn ed_1_the_grammar_loads_into_the_tree_sitter_of_gpui_kit() {
    let language = tree_sitter::Language::from(tree_sitter_scss_modern::LANGUAGE);
    assert_eq!(language.abi_version(), 15);
    assert!(language.abi_version() <= tree_sitter::LANGUAGE_VERSION);
}

/// The numbers of the report. Another version of the grammar changes them, look at what it lost.
#[test]
fn ed_1_the_grammar_reads_most_of_the_scss_of_real_projects() {
    let found: Vec<_> = sections()
        .into_iter()
        .map(|(title, text)| (title, errors(text)))
        .collect();
    let expected = [
        ("use and forward", 0),
        ("variables and flags", 0),
        ("map", 0),
        ("nested map", 3),
        ("comments", 0),
        ("mixin and include", 1),
        ("include of several lines", 2),
        ("include with lists", 6),
        ("include of a module", 0),
        ("function", 1),
        ("return of a list", 2),
        ("each over a map", 0),
        ("for and while", 0),
        ("if", 0),
        ("placeholders", 0),
        ("placeholders with interpolation", 2),
        ("interpolation in selectors", 4),
        ("interpolation followed by a number in selectors", 2),
        ("interpolation in properties", 0),
        ("interpolation in values", 3),
        ("nesting", 0),
        ("operators", 2),
        ("plain css", 1),
        ("bootstrap", 0),
    ];
    assert_eq!(found, expected);
}

/// Each of the constructs that tree-sitter-scss 1.0.0 does not read, alone.
#[test]
fn ed_1_maps_placeholders_and_interpolation_are_read() {
    for source in [
        "$breakpoints: (small: 480px, wide: 1200px);",
        "$nested: (a: (b: (c: 1px)), d: rgba(0, 0, 0, 0.5),);",
        ".a { @extend %muted; }",
        ".a { padding: 0 #{$gap}; }",
        "@each $name, $width in $breakpoints { .a-#{$name} { width: $width; } }",
        "@use 'library' with ($black: #222, $radius: 1px);",
        "@forward 'src/list' hide list-reset, $gap;",
        ".a { --#{$prefix}gap: 1px; }",
    ] {
        assert_eq!(errors(source), 0, "{source}");
    }
}

/// What is left. All of it is valid Sass: grass 0.13.4 reads it.
#[test]
fn ed_1_gap_the_grammar_does_not_read_some_of_sass() {
    for source in [
        // Very common in real projects: the list of arguments ends on a line of its own.
        ".a {\n  @include b(\n    $c: d\n  );\n}",
        "@mixin a() { b: c; }",
        "@function a() { @return b; }",
        "@function a($b) { @return $b 0; }",
        "@function a($b) { @return c($b), d($b); }",
        ".a { @include transition(opacity 0s); }",
        ".a { @include b($c,); }",
        "$a: (b: (1px 2px));",
        "$a: (b: (0 1px #000, 0 2px #000));",
        "%a-#{$b} { c: d; }",
        "#a-#{$b} { c: d; }",
        ".a-#{$b}-1 { c: d; }",
        "@keyframes #{$a} { from { b: c; } }",
        ".a { b: \"c #{d(\"e\")} f\"; }",
        ".a { b: -($c + 1px); }",
        ".a { --b: { c: d }; }",
    ] {
        assert_ne!(errors(source), 0, "it is read now: {source}");
    }
}

/// A part that is not read does not spoil the text after it.
#[test]
fn ed_1_the_highlighting_goes_on_after_what_is_not_read() {
    register(LanguageRegistry::singleton(), "probe-scss-recovery");
    let source = ".a {\n  @include b(\n    $c: d\n  );\n  color: $red;\n}\n.next { top: 0; }\n";
    assert_ne!(errors(source), 0);
    let captures = highlight("probe-scss-recovery", source);
    for expected in [
        ("@include", "keyword.import"),
        ("color", "property"),
        ("next", "property"),
        ("top", "property"),
    ] {
        let found = captures
            .iter()
            .any(|(text, capture)| (text.as_str(), capture.as_str()) == expected);
        assert!(found, "{expected:?} in {captures:?}");
    }
}
