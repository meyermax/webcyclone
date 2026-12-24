//! The structure of the code: the nodes, the brackets, the statements and the elements, the growth of a selection. The
//! caret of a sample is `|`.

use std::ops::Range;

use super::*;

/// A sample without its `|`, and where the mark was.
fn caret(sample: &str) -> (String, usize) {
    let at = sample.find('|').expect("the sample has a caret");
    (sample.replacen('|', "", 1), at)
}

fn texts<'a>(text: &'a str, ranges: impl IntoIterator<Item = Range<usize>>) -> Vec<&'a str> {
    ranges.into_iter().map(|range| &text[range]).collect()
}

/// The texts that growing from the caret goes through.
fn growth(language: &str, sample: &str) -> Vec<String> {
    let (text, at) = caret(sample);
    let structure = Structure::of(language, &text);
    let mut selection = at..at;
    let mut chain = Vec::new();
    while let Some(larger) = structure.grow(&text, &selection) {
        assert!(larger.start <= selection.start && selection.end <= larger.end);
        assert!(
            larger.len() > selection.len(),
            "{larger:?} after {selection:?}"
        );
        chain.push(text[larger.clone()].to_owned());
        selection = larger;
    }
    assert_eq!(chain.last(), Some(&text), "it ends with the whole text");
    chain
}

/// The parts of the innermost level of the caret, and which of them it is in.
fn level(language: &str, sample: &str, depth: usize) -> (Vec<String>, usize) {
    let (text, at) = caret(sample);
    let structure = Structure::of(language, &text);
    let levels = structure.levels(&text, at);
    let level = &levels[depth];
    let ranges = level.parts.iter().map(|part| part.range.clone());
    let parts = texts(&text, ranges).into_iter().map(str::to_owned);
    (parts.collect(), level.at)
}

fn statements(language: &str, text: &str) -> Vec<String> {
    let structure = Structure::of(language, text);
    let parts = structure.parts(text, None).into_iter();
    parts.map(|part| text[part.range].to_owned()).collect()
}

/// E35, E10: the nodes stand in each other as the code does, a bracket without a pair is none.
#[test]
fn e35_e10_the_nodes_are_in_each_other() {
    let text = "f(`a${b[1]}`, {c: '}'); // x\n";
    let structure = Structure::of("typescript", text);
    let nodes = structure.nodes().iter().enumerate();
    let seen: Vec<_> = nodes
        .map(|(at, node)| (&text[node.range()], node.kind, structure.parent(at)))
        .collect();
    assert_eq!(
        seen,
        [
            ("(`a${b[1]}`, {c: '}')", Kind::Parentheses, None),
            ("`a${b[1]}`", Kind::Template, Some(0)),
            ("${b[1]}", Kind::Hole, Some(1)),
            ("[1]", Kind::Brackets, Some(2)),
            ("'}'", Kind::String, Some(0)),
            ("// x", Kind::LineComment, None),
        ]
    );
    let node = &structure.nodes()[2];
    assert_eq!(&text[node.opening()], "${");
    assert_eq!(&text[node.inside()], "b[1]");
    assert_eq!(&text[node.closing()], "}");
}

/// E32, ED-65: the bracket the caret stands before goes first, then the one behind it; a string has no brackets.
#[test]
fn e32_ed65_a_bracket_has_its_pair() {
    let pair = |sample: &str| {
        let (text, at) = caret(sample);
        let structure = Structure::of("typescript", &text);
        let found = structure.pair_at(at);
        found.map(|(open, close)| (open.start, close.start))
    };
    assert_eq!(pair("|(a[1])"), Some((0, 5)));
    assert_eq!(pair("(|a[1])"), Some((0, 5)), "behind the opening one");
    assert_eq!(pair("(a|[1])"), Some((2, 4)));
    assert_eq!(pair("(a[1]|)"), Some((0, 5)), "before the closing one");
    assert_eq!(pair("(a[1])|"), Some((0, 5)), "behind the closing one");
    assert_eq!(pair("(|)"), Some((0, 1)));
    assert_eq!(
        pair("()|{}"),
        Some((2, 3)),
        "the one before the caret first"
    );
    assert_eq!(pair("(a|b)"), None);
    assert_eq!(pair("('|(')"), None, "in a string");
    assert_eq!(pair("`${|a}`"), Some((1, 4)));
}

/// E32, ED-66: the block around the caret; the braces of a string and of a call are not it.
#[test]
fn e32_ed66_the_block_around_the_caret() {
    let block = |sample: &str| {
        let (text, at) = caret(sample);
        let structure = Structure::of("typescript", &text);
        structure
            .block_around(at)
            .map(|node| text[node.range()].to_owned())
    };
    assert_eq!(block("a() { b('{|') }").as_deref(), Some("{ b('{') }"));
    assert_eq!(block("a() { b({c|}) }").as_deref(), Some("{c}"));
    assert_eq!(block("a() {} |"), None);
}

/// E10, ED-2, ED-7: a selection grows from a word to a string, an argument, a call, a statement, a block, over Cyrillic
/// and emoji.
#[test]
fn e10_ed2_a_selection_grows_by_the_code() {
    let chain = growth(
        "typescript",
        "function f(цена: number) {\n  return g(\"🚀 рак|ета\", цена);\n}\n",
    );
    assert_eq!(
        chain,
        [
            "ракета",
            "🚀 ракета",
            "\"🚀 ракета\"",
            "\"🚀 ракета\", цена",
            "(\"🚀 ракета\", цена)",
            "g(\"🚀 ракета\", цена)",
            "return g(\"🚀 ракета\", цена);",
            "{\n  return g(\"🚀 ракета\", цена);\n}",
            "function f(цена: number) {\n  return g(\"🚀 ракета\", цена);\n}",
            "function f(цена: number) {\n  return g(\"🚀 ракета\", цена);\n}\n",
        ]
    );
}

/// E10, ED-59: names with their members and calls, then the operations by how tightly they hold.
#[test]
fn e10_ed59_a_selection_grows_by_the_expressions() {
    assert_eq!(
        growth("typescript", "const x = !a.b|.c(1) * 2 + d && e ? f : g;"),
        [
            "b",
            "a.b",
            "a.b.c",
            "a.b.c(1)",
            "!a.b.c(1)",
            "!a.b.c(1) * 2",
            "!a.b.c(1) * 2 + d",
            "!a.b.c(1) * 2 + d && e",
            "!a.b.c(1) * 2 + d && e ? f : g",
            "x = !a.b.c(1) * 2 + d && e ? f : g",
            "const x = !a.b.c(1) * 2 + d && e ? f : g;",
        ]
    );
    // The value of a property, the property, all of them.
    assert_eq!(
        growth("typescript", "f({a: b + |1, c}, d => d.e)")[..6],
        [
            "1",
            "b + 1",
            "a: b + 1",
            "a: b + 1, c",
            "{a: b + 1, c}",
            "{a: b + 1, c}, d => d.e"
        ]
    );
    // The arguments of a type have a comma of their own.
    assert_eq!(
        growth("typescript", "f(a: Map<string, |T>, b)")[..5],
        [
            "T",
            "<string, T>",
            "Map<string, T>",
            "a: Map<string, T>",
            "a: Map<string, T>, b",
        ]
    );
}

/// E10: what has no code grows by its lines and paragraphs.
#[test]
fn e10_a_selection_grows_in_comments_and_in_prose() {
    assert_eq!(
        growth("typescript", "/* one t|wo\n   three */\na();")[..4],
        [
            "two",
            "one two",
            "one two\n   three",
            "/* one two\n   three */"
        ]
    );
    assert_eq!(
        growth("markdown", "# A\n\nOne t|wo.\nThree.\n\nB\n"),
        [
            "two",
            "One two.",
            "One two.\nThree.",
            "# A\n\nOne two.\nThree.\n\nB",
            "# A\n\nOne two.\nThree.\n\nB\n"
        ]
    );
}

/// E10, ED-2: a script of HTML is selected by its own code first, an attribute and an element by theirs.
#[test]
fn e10_ed2_an_embedded_code_is_selected_by_its_own_structure() {
    let chain = growth(
        "html",
        "<p>a</p>\n<script>\nconst x = [1, 2|2];\n</script>\n",
    );
    assert_eq!(
        chain[..7],
        [
            "22",
            "1, 22",
            "[1, 22]",
            "x = [1, 22]",
            "const x = [1, 22];",
            "<script>\nconst x = [1, 22];\n</script>",
            "<p>a</p>\n<script>\nconst x = [1, 22];\n</script>",
        ]
    );
    assert_eq!(
        growth("typescriptreact", "f(<a b c=\"d |e\" {...g}>h</a>)")[..6],
        [
            "e",
            "d e",
            "\"d e\"",
            "c=\"d e\"",
            "b c=\"d e\" {...g}",
            "<a b c=\"d e\" {...g}>",
        ]
    );
}

/// E7, ED-29: where a statement ends without a `;`, and what goes on over the lines.
#[test]
fn e7_ed29_the_statements_of_a_module() {
    let text = "\
import a from 'a'
const b = c
  .d()
  + e
if (b) {
  f()
} else if (c)
  g();
@Injectable()
export class H extends I<J, K>
{
}
const l = {
  m: 1,
}
const n = () => {
}
n(); o()
do {
} while (p)
type Q =
  | R
let s = t
++u
";
    assert_eq!(
        statements("typescript", text),
        [
            "import a from 'a'",
            "const b = c\n  .d()\n  + e",
            "if (b) {\n  f()\n} else if (c)\n  g();",
            "@Injectable()\nexport class H extends I<J, K>\n{\n}",
            "const l = {\n  m: 1,\n}",
            "const n = () => {\n}",
            "n();",
            "o()",
            "do {\n} while (p)",
            "type Q =\n  | R",
            "let s = t",
            "++u",
        ]
    );
}

/// E7, ED-29: the members of a class are statements, the properties of an object and the cases of a list are elements.
#[test]
fn e7_ed29_the_levels_around_a_place() {
    let class = "class A {\n  b = 1\n  /** c */\n  c() {\n    |d();\n  }\n  e?: string;\n}\nf();\n";
    assert_eq!(level("typescript", class, 0), (vec!["d();".into()], 0));
    let (members, at) = level("typescript", class, 1);
    assert_eq!(members, ["b = 1", "c() {\n    d();\n  }", "e?: string;"]);
    assert_eq!(at, 1);
    assert_eq!(level("typescript", class, 2).1, 0);
    let object = "const a = {\n  b: 1,\n  c() {},\n  |d,\n};";
    let expected = ["b: 1", "c() {}", "d"].map(str::to_owned).to_vec();
    assert_eq!(level("typescript", object, 0), (expected, 2));
    let cases = "switch (a) {\n  case 1: {\n    |b();\n    c()\n  }\n}";
    assert_eq!(level("typescript", cases, 0).0, ["b();", "c()"]);
    let names = "enum A {\n  B,\n  |C = 2,\n}";
    assert_eq!(
        level("typescript", names, 0),
        (vec!["B".into(), "C = 2".into()], 1)
    );
}

/// E7, ED-30: the arguments, the parameters and the elements of an array.
#[test]
fn e7_ed30_the_elements_of_a_list() {
    let arguments = "f(a, g(|b, c), d < e, {h, i})";
    assert_eq!(
        level("typescript", arguments, 0),
        (vec!["b".into(), "c".into()], 0)
    );
    let (outer, at) = level("typescript", arguments, 1);
    assert_eq!(outer, ["a", "g(b, c)", "d < e", "{h, i}"]);
    assert_eq!(at, 1);
}

/// E7: the comments right above a statement are its own, the one behind the code before and one with an empty line after
/// it are not.
#[test]
fn e7_the_comments_above_a_statement_are_its_own() {
    let text = "a(); // a\n// b\n/* c */\nb();\n\n// d\n\nc();\n/** e */ d();\n";
    let structure = Structure::of("typescript", text);
    let parts = structure.parts(text, None);
    let with_comments = parts.iter().map(|part| part.from..part.range.end);
    assert_eq!(
        texts(text, with_comments),
        ["a();", "// b\n/* c */\nb();", "c();", "/** e */ d();"]
    );
}

/// E7: the rules and the declarations of a style, the pairs of JSON, the elements of HTML.
#[test]
fn e7_the_parts_of_the_other_languages() {
    assert_eq!(
        statements(
            "scss",
            "@use 'a';\n.b,\n.c:hover {\n  d: e;\n}\n.f { g: h }\n"
        ),
        ["@use 'a';", ".b,\n.c:hover {\n  d: e;\n}", ".f { g: h }"]
    );
    let style = ".a {\n  b: c d,\n    e;\n  |f: g;\n}";
    assert_eq!(
        level("css", style, 0),
        (vec!["b: c d,\n    e;".into(), "f: g;".into()], 1)
    );
    let json = "{\n  \"a\": [1, 2],\n  |\"b\": {}\n}";
    assert_eq!(
        level("json", json, 0),
        (vec!["\"a\": [1, 2]".into(), "\"b\": {}".into()], 1)
    );
    let html = "<ul>\n  <li>|A</li>\n  text here\n  <br>\n</ul>\n";
    assert_eq!(
        level("html", html, 1),
        (
            vec!["<li>A</li>".into(), "text here".into(), "<br>".into()],
            0
        )
    );
}

/// E4, E8: what is written at a place, and in which language.
#[test]
fn e4_e8_what_is_at_a_place() {
    let context = |language: &str, sample: &str| {
        let (text, at) = caret(sample);
        let structure = Structure::of(language, &text);
        (
            structure.context_at(at),
            structure.language_at(at).to_owned(),
        )
    };
    let typescript = |sample| context("typescript", sample).0;
    assert_eq!(typescript("a(|'b')"), Context::Code);
    assert_eq!(typescript("a('|b')"), Context::String);
    assert_eq!(typescript("a('b'|)"), Context::Code);
    assert_eq!(typescript("`a|${b}`"), Context::String);
    assert_eq!(typescript("`a${b|}`"), Context::Code);
    assert_eq!(typescript("a = /b|c/g"), Context::RegularExpression);
    assert_eq!(typescript("a // b|\nc"), Context::LineComment, "its end");
    assert_eq!(typescript("a // b\n|c"), Context::Code);
    assert_eq!(typescript("/* a| */"), Context::BlockComment);
    let html = "<p>a</p><script>b</script><style>c {}</style>";
    let at = |place: &str| context("html", &html.replacen(place, &format!("|{place}"), 1));
    assert_eq!(at("a</p>"), (Context::Text, "html".into()));
    assert_eq!(at("b</script>"), (Context::Code, "javascript".into()));
    assert_eq!(at("c {}"), (Context::Code, "css".into()));
    assert_eq!(context("typescriptreact", "f(<a>b|</a>)").0, Context::Text);
    assert_eq!(
        context("markdown", "a|"),
        (Context::Text, "markdown".into())
    );
}

/// E35, E16, E37: the block of a function, of a method and of an arrow, unlike the one of a condition, of a class and an
/// object.
#[test]
fn e35_the_block_of_a_function() {
    let text = "\
function a(b = {c: 1}) {1}
class D<E> {
  f(): Promise<{g: 1}> {2}
  f(): {g: 1} {2}
  get h() {3}
}
const i = async (j) => {4};
if (k) {5} else {6}
for (;;) {7}
switch (l) {8}
try {9} catch (m) {10}
const n = {o() {11}, p: {q: 12}};
r(function (s): t is u {13});
";
    let structure = Structure::of("typescript", text);
    let nodes = structure.nodes().iter().enumerate();
    let bodies = nodes.filter(|(at, _)| structure.is_a_function(text, *at));
    let bodies = texts(text, bodies.map(|(_, node)| node.range()));
    assert_eq!(bodies, ["{1}", "{2}", "{2}", "{3}", "{4}", "{11}", "{13}"]);
    // A style has no functions.
    let style = Structure::of("scss", "@mixin a($b) {c: d}");
    assert!(!style.is_a_function("@mixin a($b) {c: d}", 1));
}

/// The kinds and the names of the scopes around the caret, the outermost first.
fn scopes(language: &str, sample: &str) -> Vec<(ScopeKind, String)> {
    let (text, at) = caret(sample);
    let structure = Structure::of(language, &text);
    let scopes = structure.scopes_around(&text, at).into_iter();
    scopes
        .map(|scope| (scope.kind, text[scope.name].to_owned()))
        .collect()
}

/// E37, E38, ED-93: the class and its method, the function of a variable, the objects with a name; a condition is none.
#[test]
fn e38_ed93_the_scopes_around_a_place() {
    use ScopeKind::*;
    let names = |sample: &str| {
        let scopes = scopes("typescript", sample).into_iter();
        scopes.map(|(_, name)| name).collect::<Vec<_>>()
    };
    let class = "@A()\nexport class B<C> extends D {\n  async e(f: G): H {\n    if (i) {\n      |j();\n    }\n  }\n}\n";
    assert_eq!(
        scopes("typescript", class),
        [(Class, "B".to_owned()), (Function, "e".to_owned())]
    );
    assert_eq!(
        names("function a() { const b = async (c) => { | }; }"),
        ["a", "b"]
    );
    assert_eq!(names("const a: B = { c: { d() { | } } };"), ["a", "c", "d"]);
    assert_eq!(names("a.b = function () { | };"), ["b"]);
    assert_eq!(names("a('b', () => { | });"), [""], "without a name");
    assert_eq!(names("class A { b = () => { | } }"), ["A", "b"]);
    assert_eq!(names("interface A { | }"), ["A"]);
    assert_eq!(names("const a = class { | };"), ["a"]);
    assert_eq!(names("a();\n|"), [""; 0]);
}

/// E38: the elements of HTML, the rules of a style, the keys of JSON.
#[test]
fn e38_the_scopes_of_the_other_languages() {
    let names = |language: &str, sample: &str| {
        let scopes = scopes(language, sample).into_iter();
        scopes.map(|(_, name)| name).collect::<Vec<_>>()
    };
    assert_eq!(
        names("html", "<body>\n<p>a</p><ul><li>|</li></ul>"),
        ["ul", "li"]
    );
    assert_eq!(
        names("scss", ".a {\n  b: c;\n  &:hover, d {\n    |\n  }\n}"),
        [".a", "&:hover, d"]
    );
    assert_eq!(
        names("json", "{\"a\": 1, \"b\": [{\"c\": {|}}]}"),
        ["b", "c"]
    );
    assert_eq!(
        names(
            "typescriptreact",
            "function A() { return <b><C d={|} /></b>; }"
        ),
        ["A", "b", "C"]
    );
}

/// The usages of what is at the caret, as their lines: `=` before the ones that are written.
fn usages(sample: &str) -> Vec<String> {
    let (text, at) = caret(sample);
    let structure = Structure::of("typescript", &text);
    let usages = structure.usages_at(&text, at).into_iter();
    let line_of = |at: usize| {
        let start = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
        let end = text[at..].find('\n').map_or(text.len(), |feed| at + feed);
        let line = &text[start..end];
        format!("{}^{}", &line[..at - start], &line[at - start..])
    };
    usages
        .map(|usage| {
            let sign = if usage.is_written { "=" } else { " " };
            format!("{sign}{}", line_of(usage.range.start).trim())
        })
        .collect()
}

/// E16, ED-97: every place of a variable, the ones where it is written apart; not in a string, in a comment, of a member.
#[test]
fn e16_ed97_the_usages_of_a_variable() {
    let text = "\
let na|me = 1;
name += name; // name
a.name('name', `name ${name}`);
b({name: 2, name});
name++;
names;
";
    assert_eq!(
        usages(text),
        [
            "=let ^name = 1;",
            "=^name += name; // name",
            " name += ^name; // name",
            " a.name('name', `name ${^name}`);",
            " b({name: 2, ^name});",
            "=^name++;",
        ]
    );
}

/// E16: a variable is one of the block that declares it: another one of the same name is not it.
#[test]
fn e16_another_variable_of_the_same_name_is_not_it() {
    let text = "\
const a = 1;
function b(a: number) {
  return a;
}
const c = (d) => {
  a;
};
if (e) {
  let a = 2, f = a;
}
a;
";
    let at = |place: &str| usages(&text.replacen(place, &format!("|{place}"), 1));
    assert_eq!(at("a = 1"), ["=const ^a = 1;", " ^a;", " ^a;"]);
    assert_eq!(
        at("a: number"),
        ["=function b(^a: number) {", " return ^a;"]
    );
    assert_eq!(at("a = 2"), ["=let ^a = 2, f = a;", " let a = 2, f = ^a;"]);
    assert_eq!(at("f = a"), ["=let a = 2, ^f = a;"]);
    assert_eq!(at("d)"), ["=const c = (^d) => {"]);
}

/// E16: the parameter of an arrow function without a block is known in its expression only, alone and in parentheses;
/// with a block in the block.
#[test]
fn e16_the_parameter_of_an_arrow_function_is_its_own() {
    let text = "\
const a = b.map(c => c.d).filter((c) => c.e, c);
const f = ({c}): c is g => c
  && c;
h(c => { return c; });
c;
";
    let at = |place: &str| usages(&text.replacen(place, &format!("|{place}"), 1));
    let line = "const a = b.map(c => c.d).filter((c) => c.e, c);";
    let nth = |nth: usize| {
        let (before, after) = line.split_at(line.match_indices("c").nth(nth).unwrap().0);
        format!("{}^{after}", before)
    };
    // The first `c` of the line is the one of `const`.
    assert_eq!(
        at("c => c.d"),
        [format!("={}", nth(1)), format!(" {}", nth(2))]
    );
    assert_eq!(
        at("c) => c.e"),
        [format!("={}", nth(3)), format!(" {}", nth(4))]
    );
    let of_the_second = at("c}");
    assert_eq!(of_the_second.len(), 4, "{of_the_second:?}");
    assert_eq!(
        at("c => {"),
        ["=h(^c => { return c; });", " h(c => { return ^c; });"]
    );
    assert_eq!(at("g =>"), [" const f = ({c}): c is ^g => c"], "a type");
    // What no function has: the last argument of the first line and the last line.
    assert_eq!(at("c);"), [format!(" {}", nth(5)), " ^c;".to_owned()]);
}

/// E16, NFR-1: a name with ten thousand places, each in a function of its own, is found in the time of a frame or two.
#[test]
fn e16_nfr1_a_name_of_many_functions_is_found_fast() {
    let text = "function b(a: number) { return a + c; }\n".repeat(10_000);
    let structure = Structure::of("typescript", &text);
    let began = std::time::Instant::now();
    let of_the_function = structure.usages_at(&text, text.find("a:").unwrap());
    assert_eq!(of_the_function.len(), 2);
    let of_the_file = structure.usages_at(&text, text.find("c;").unwrap());
    assert_eq!(of_the_file.len(), 10_000);
    let took = began.elapsed();
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
}

/// E16: a member is its declaration in a class, the keys of objects and what is behind a `.`.
#[test]
fn e16_the_usages_of_a_member() {
    let text = "\
class A {
  private count = 0;
  b(count: number) {
    this.|count = count;
    return {count: this.count};
  }
}
";
    assert_eq!(
        usages(text),
        [
            "=private ^count = 0;",
            "=this.^count = count;",
            "=return {^count: this.count};",
            " return {count: this.^count};",
        ]
    );
}

/// E16, NV-12: on `return` and `throw` the ways out of the function, on `await` where it waits; the ones of a function
/// inside are its own.
#[test]
fn e16_nv12_the_ways_out_of_a_function() {
    let text = "\
async function a() {
  if (b) return 1;
  c(() => { return 2; });
  await d;
  throw e;
}
";
    let at = |place: &str| usages(&text.replacen(place, &format!("|{place}"), 1));
    assert_eq!(at("return 1"), [" if (b) ^return 1;", " ^throw e;"]);
    assert_eq!(at("return 2"), [" c(() => { ^return 2; });"]);
    assert_eq!(at("await"), [" ^async function a() {", " ^await d;"]);
    assert_eq!(at("if"), [""; 0]);
    assert_eq!(at("1"), [""; 0]);
}

/// E16, ED-98: a selected text is found everywhere, a blank and several lines are not looked for.
#[test]
fn e16_ed98_the_same_text_as_the_selected_one() {
    let text = "ab ab xab Ab\nab";
    assert_eq!(occurrences(text, &(0..2)), [0..2, 3..5, 7..9, 13..15]);
    assert!(occurrences(text, &(2..3)).is_empty());
    assert!(occurrences(text, &(10..15)).is_empty());
    assert!(occurrences(text, &(4..4)).is_empty());
}

/// E10, NFR-1: a selection grows in a long file as in a short one, once the file was read.
#[test]
fn e10_nfr1_a_question_does_not_read_the_text_again() {
    let text = crate::editor::sample::typescript(100_000);
    let structure = Structure::of("typescript", &text);
    let mut at = text.len() / 2;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    let began = std::time::Instant::now();
    for _ in 0..1000 {
        assert!(structure.pair_at(at).is_none() || structure.around(&(at..at)).is_some());
        std::hint::black_box(structure.context_at(at));
    }
    let took = began.elapsed();
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
}
