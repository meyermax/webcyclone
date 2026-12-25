//! What is extracted from the code (N47, docs/decisions/0187): the texts that the refactorings make, then their keys, lists
//! and names in the window.

use std::ops::Range;

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::api::languages::HoverText;

use super::{
    choice::choice_key,
    code::{Code, Draft, Refused},
    constant,
    expressions::{candidates, occurrences},
    extract::member_key,
    field::{self, Init},
    form_view::{CONFIRM_ID, ERROR_ID, FORM, field_key},
    function::{self, Target, Written},
    in_place::{DOCUMENTATION, WORDS, word_key},
    interface, parameter,
    server_types::Types,
    types,
};
use crate::{
    editor::{
        language::{
            sample::Answers,
            tests::{answered, text, window_of},
        },
        syntax::Id,
        tests::{front_text, open, typed, until_text, window},
    },
    testing::{TestProject, click, element_text, press_keys, select, settle, wait_until},
    window::State,
};

/// The text without the marks `«` and `»`, and where what is between them is; `‸` is a caret.
fn marked(text: &str) -> (String, Range<usize>) {
    if let Some(at) = text.find('‸') {
        return (text.replace('‸', ""), at..at);
    }
    let start = text.find('«').expect("a mark");
    let end = text.find('»').expect("a mark") - '«'.len_utf8();
    (text.replace(['«', '»'], ""), start..end)
}

fn read(text: &str) -> (Code, Range<usize>) {
    let (text, range) = marked(text);
    (Code::read("typescript", text.into()).unwrap(), range)
}

/// The text after a draft with the name `x`, which has to be one that is read without a mistake.
fn after(code: &Code, draft: Result<Draft, Refused>) -> Result<String, Refused> {
    let named = draft?.named("x");
    let text = named.applied(&code.text);
    for name in &named.names {
        assert_eq!(&text[name.clone()], "x", "{text}");
    }
    let read = Code::read("typescript", text.as_str().into()).unwrap();
    assert!(read.syntax.is_whole(read.syntax.root()), "{text}");
    Ok(text)
}

fn uses(name: &str) -> Refused {
    Refused::UsesWhatIsInside(name.to_owned())
}

#[test]
fn n47_nv144_a_constant_goes_before_the_statement_of_the_module() {
    let constant = |text: &str| {
        let (code, range) = read(text);
        let value = candidates(&code, range)?[0];
        let places = occurrences(&code, value, code.syntax.root());
        after(&code, constant::introduced(&code, value, &places))
    };
    for (text, expected) in [
        (
            "function f() {\n  wait(«1000»);\n}\n",
            "const x = 1000;\n\nfunction f() {\n  wait(x);\n}\n",
        ),
        ("a(«'b'»);\n", "const x = 'b';\na(x);\n"),
        (
            "// Why.\nexport function f() {\n  a(«1»);\n}\n\nfunction g() {\n  a(1);\n}\n",
            "const x = 1;\n\n// Why.\nexport function f() {\n  a(x);\n}\n\nfunction g() {\n  a(x);\n}\n",
        ),
    ] {
        assert_eq!(constant(text).as_deref(), Ok(expected), "{text}");
    }
    let of_a_parameter = "function f(a) {\n  b(«a + 1»);\n}\n";
    assert_eq!(constant(of_a_parameter), Err(uses("a")));
    for (name, capitals) in [
        ("maxSize", "MAX_SIZE"),
        ("text", "TEXT"),
        ("urlParser2", "URL_PARSER2"),
    ] {
        assert_eq!(constant::in_capitals(name), capitals);
    }
}

const CLASS: &str = "class A {
  b = 1; // why

  constructor(private c: C) {
    this.c.d();
  }

  e() {
    return this.c.f(«'g'»);
  }

  h() {
    this.c.f('g');
  }
}
";

fn a_field(text: &str, init: Init, all: bool) -> Result<String, Refused> {
    let (code, range) = read(text);
    let value = candidates(&code, range)?[0];
    let places = match all {
        true => field::places(&code, value),
        false => vec![value],
    };
    let draft = field::introduced(&code, value, &places, init, "private", "  ");
    after(&code, draft)
}

#[test]
fn n47_nv144_a_field_gets_its_value_where_the_person_says() {
    let (whole, _) = marked(CLASS);
    let with = |changes: &[(&str, &str)]| {
        let mut text = whole.clone();
        for (from, to) in changes {
            text = text.replacen(from, to, 1);
        }
        Ok(text)
    };
    let field = ("// why\n", "// why\n  private x = 'g';\n");
    let used = ("f('g')", "f(this.x)");
    assert_eq!(
        a_field(CLASS, Init::Declaration, false),
        with(&[field, used])
    );
    assert_eq!(
        a_field(CLASS, Init::Declaration, true),
        with(&[field, used, used])
    );
    assert_eq!(
        a_field(CLASS, Init::Constructor, false),
        with(&[
            ("// why\n", "// why\n  private x;\n"),
            ("d();\n", "d();\n    this.x = 'g';\n"),
            used
        ])
    );
    assert_eq!(
        a_field(CLASS, Init::Here, false),
        with(&[
            ("// why\n", "// why\n  private x: string;\n"),
            ("    return", "    this.x = 'g';\n    return"),
            used
        ])
    );
}

#[test]
fn n47_nv144_a_field_is_refused_where_its_value_is_not_known() {
    let of_a_local = "class A {\n  b(c) {\n    d(«c.e»);\n  }\n}\n";
    assert_eq!(
        a_field(of_a_local, Init::Declaration, false),
        Err(uses("c"))
    );
    assert_eq!(
        a_field(of_a_local, Init::Here, false).as_deref(),
        Ok("class A {\n  private x;\n\n  b(c) {\n    this.x = c.e;\n    d(this.x);\n  }\n}\n")
    );
    let outside = a_field("a(«1»);\n", Init::Declaration, false);
    assert_eq!(outside, Err(Refused::NotInAClass));
    // `this` of a function in a method is another one.
    let another = "class A {\n  b() {\n    c(function () { d(«1»); });\n  }\n}\n";
    let another = a_field(another, Init::Declaration, false);
    assert_eq!(another, Err(Refused::NotInAClass));
    // The constructor runs after the values of the fields.
    let late = "class A {\n  constructor() {\n    a(«1»);\n  }\n}\n";
    let late = a_field(late, Init::Constructor, false);
    assert_eq!(late, Err(Refused::NothingHere));
    let of_the_class = "class A {\n  static b() {\n    c(«1»);\n  }\n}\n";
    assert_eq!(
        a_field(of_the_class, Init::Declaration, false).as_deref(),
        Ok(
            "class A {\n  private static readonly x = 1;\n\n  static b() {\n    c(this.x);\n  }\n}\n"
        )
    );
}

#[test]
fn n47_nv145_a_parameter_has_the_expression_as_its_value() {
    let parameter = |text: &str| {
        let (code, range) = read(text);
        let value = candidates(&code, range)?[0];
        after(&code, parameter::introduced(&code, value, &[value]))
    };
    for (text, expected) in [
        (
            "function f(a: string) {\n  g(«1000», a);\n}\n",
            "function f(a: string, x = 1000) {\n  g(x, a);\n}\n",
        ),
        (
            "function f() { g(«1»); }\n",
            "function f(x = 1) { g(x); }\n",
        ),
        (
            "const f = a => a + «1»;\n",
            "const f = (a, x = 1) => a + x;\n",
        ),
        (
            "function f(\n  a,\n  b,\n) {\n  g(«a.c»);\n}\n",
            "function f(\n  a,\n  b,\n  x = a.c,\n) {\n  g(x);\n}\n",
        ),
        // A callback has no name to be called by.
        (
            "function f(a) { a.map(b => g(b, «1»)); }\n",
            "function f(a, x = 1) { a.map(b => g(b, x)); }\n",
        ),
        (
            "class A {\n  b() {\n    c(«this.d»);\n  }\n}\n",
            "class A {\n  b(x = this.d) {\n    c(x);\n  }\n}\n",
        ),
    ] {
        assert_eq!(parameter(text).as_deref(), Ok(expected), "{text}");
    }
    for (text, refused) in [
        ("function f() { const a = 1; g(«a + 1»); }", uses("a")),
        ("async function f() { g(«await a»); }", uses("await")),
        ("function f(a) { a.map(b => g(«b.c»)); }", uses("b")),
        ("function f(...a) { g(«1»); }", Refused::TakesTheRest),
        (
            "class A { get b() { return c(«1»); } }",
            Refused::NotInAFunction,
        ),
        ("a(«1»);", Refused::NotInAFunction),
    ] {
        assert_eq!(parameter(text), Err(refused), "{text}");
    }
}

/// N47: the parameter in the documentation of the function, among the tags that are there; one that has none gets it.
#[test]
fn n47_nv145_the_documentation_says_the_parameter() {
    let parameter = |text: &str| {
        let (code, range) = read(text);
        let value = candidates(&code, range).unwrap()[0];
        let plain = parameter::introduced(&code, value, &[value]).unwrap();
        let documented = parameter::documented(&code, value, &plain, "typescript");
        documented.map(|draft| after(&code, Ok(draft)).unwrap())
    };
    for (text, expected) in [
        (
            "a();\n\nexport function f(b: string) {\n  g(«1», b);\n}\n",
            "a();\n\n/**\n * @param b\n * @param x\n */\nexport function f(b: string, x = 1) {\n  g(x, b);\n}\n",
        ),
        (
            "class A {\n  /**\n   * Does it.\n   *\n   * @param b what\n   * @returns it\n   */\n  f(b) {\n    return g(«1», b);\n  }\n}\n",
            "class A {\n  /**\n   * Does it.\n   *\n   * @param b what\n   * @param x\n   * @returns it\n   */\n  f(b, x = 1) {\n    return g(x, b);\n  }\n}\n",
        ),
        (
            "/** Does it. */\nconst f = () => g(«1»);\n",
            "/**\n * Does it.\n * @param x\n * @returns\n */\nconst f = (x = 1) => g(x);\n",
        ),
    ] {
        assert_eq!(parameter(text).as_deref(), Some(expected), "{text}");
    }
    assert_eq!(parameter("a.map(b => g(b, «1»));\n"), None, "a callback");
}

/// The text after Extract Method to the target with this number; the types of the server are `S`.
fn a_function(text: &str, target: usize) -> Result<String, Refused> {
    written(text, target, false)
}

fn written(text: &str, target: usize, is_documented: bool) -> Result<String, Refused> {
    let (code, range) = read(text);
    let part = function::selected(&code, range)?;
    let targets = function::targets(&code, &part)?;
    let of = |_| Some("S".to_owned());
    let how = Written {
        word: "private",
        unit: "  ",
        is_documented,
    };
    let draft = function::extracted(&code, &part, targets[target], how, &of);
    after(&code, draft)
}

/// N47: the documentation has what the function is given and whether it gives something back.
#[test]
fn n47_nv143_the_function_may_have_a_documentation() {
    let documented = |text: &str, target: usize| written(text, target, true).unwrap();
    assert_eq!(
        documented("class A {\n  b(c: string) {\n    «d(c);»\n  }\n}\n", 0),
        "class A {\n  b(c: string) {\n    this.x(c);\n  }\n\n  /**\n   * @param c\n   */\n  private x(c: string) {\n    d(c);\n  }\n}\n"
    );
    assert_eq!(
        documented("function f(a: string) {\n  g(«a + 1»);\n}\n", 1),
        "function f(a: string) {\n  g(x(a));\n}\n\n/**\n * @param a\n * @returns\n */\nfunction x(a: string) {\n  return a + 1;\n}\n"
    );
    let gives = |code: &str| {
        let text = format!("function f() {{\n  {code}\n}}\n");
        documented(&text, 1).contains(" * @returns\n")
    };
    assert!(gives("«const a = b();»\n  c(a);"));
    assert!(gives("«return b();»"));
    assert!(!gives("«b();\n  return;»"));
    let nothing = "function f() {\n  «g();»\n}\n";
    assert_eq!(written(nothing, 1, true), written(nothing, 1, false));
}

/// [`a_function`] of the module, which is the last target.
fn of_the_module(text: &str) -> Result<String, Refused> {
    let (code, range) = read(text);
    let targets = function::targets(&code, &function::selected(&code, range)?)?;
    a_function(text, targets.len() - 1)
}

#[test]
fn n47_nv143_what_goes_in_and_out_of_the_function() {
    let in_f = |text: &str| format!("function f(a: A) {{\n  {text}\n}}\n");
    for (body, call, function) in [
        // What is needed goes in, with the types that the text or the server says.
        (
            "const b = a + 1;\n  «log(a, b);»",
            "const b = a + 1;\n  x(a, b);",
            "function x(a: A, b: S) {\n  log(a, b);\n}",
        ),
        (
            "return g(«a + 1»);",
            "return g(x(a));",
            "function x(a: A) {\n  return a + 1;\n}",
        ),
        // What is needed behind comes out.
        (
            "«const b = g(a);»\n  return b;",
            "const b = x(a);\n  return b;",
            "function x(a: A) {\n  return g(a);\n}",
        ),
        (
            "«const b = g(a);\n  h(b);»\n  return b;",
            "const b = x(a);\n  return b;",
            "function x(a: A) {\n  const b = g(a);\n  h(b);\n  return b;\n}",
        ),
        (
            "let b = 0;\n  «b += a;»\n  return b;",
            "let b = 0;\n  b = x(b, a);\n  return b;",
            "function x(b: number, a: A) {\n  b += a;\n  return b;\n}",
        ),
        (
            "«const b = 1;\n  const c = 2;»\n  return b + c;",
            "const { b, c } = x();\n  return b + c;",
            "function x() {\n  const b = 1;\n  const c = 2;\n  return { b, c };\n}",
        ),
        (
            "«const b = g();\n  a = b;»\n  return a + b;",
            "const { b, a: newA } = x(a);\n  a = newA;\n  return a + b;",
            "function x(a: A) {\n  const b = g();\n  a = b;\n  return { b, a };\n}",
        ),
        // A loop around needs in its next round what this one left.
        (
            "let b = 0;\n  while (g()) {\n    «b++;»\n  }",
            "let b = 0;\n  while (g()) {\n    b = x(b);\n  }",
            "function x(b: number) {\n  b++;\n  return b;\n}",
        ),
        // The ways out of the function around.
        (
            "«if (a) return 1;\n  return 2;»",
            "return x(a);",
            "function x(a: A) {\n  if (a) return 1;\n  return 2;\n}",
        ),
        (
            "«if (a) return;»\n  g();",
            "if (x(a)) return;\n  g();",
            "function x(a: A) {\n  if (a) return true;\n  return false;\n}",
        ),
        (
            "«for (;;) {\n    break;\n  }»",
            "x();",
            "function x() {\n  for (;;) {\n    break;\n  }\n}",
        ),
    ] {
        let expected = format!("{}\n{function}\n", in_f(call));
        assert_eq!(of_the_module(&in_f(body)), Ok(expected), "{body}");
    }
    for (body, refused) in [
        (
            "«if (a) return 1;»\n  return 2;",
            Refused::LeavesInTheMiddle,
        ),
        ("for (;;) {\n    «break;»\n  }", Refused::LeavesInTheMiddle),
        ("«g(a);\n  if (a» > 1) {}", Refused::NotWholeStatements),
        ("«function b() {}»\n  b();", uses("b")),
        ("«g(arguments);»", uses("arguments")),
    ] {
        assert_eq!(of_the_module(&in_f(body)), Err(refused), "{body}");
    }
}

#[test]
fn n47_nv143_the_function_has_what_its_code_needs() {
    for (text, expected) in [
        (
            "async function f() {\n  «await g();»\n}\n",
            "async function f() {\n  await x();\n}\n\nasync function x() {\n  await g();\n}\n",
        ),
        (
            "async function f() {\n  return («await g()»).h;\n}\n",
            "async function f() {\n  return (await x()).h;\n}\n\nasync function x() {\n  return await g();\n}\n",
        ),
        (
            "async function f() {\n  return «g(await h())».i;\n}\n",
            "async function f() {\n  return (await x()).i;\n}\n\nasync function x() {\n  return g(await h());\n}\n",
        ),
        (
            "function f<T extends B>(a: T) {\n  «g(a);»\n}\n",
            "function f<T extends B>(a: T) {\n  x(a);\n}\n\nfunction x<T extends B>(a: T) {\n  g(a);\n}\n",
        ),
        // The statements of the module, with the comment that is selected.
        (
            "«// Why.\na();\nb();»\nc();\n",
            "function x() {\n  // Why.\n  a();\n  b();\n}\n\nx();\nc();\n",
        ),
        // The lines of a text stay.
        (
            "if (a) {\n    «b(`c\n    d`);\n    e();»\n}\n",
            "if (a) {\n    x();\n}\n\nfunction x() {\n  b(`c\n    d`);\n  e();\n}\n",
        ),
    ] {
        assert_eq!(of_the_module(text).as_deref(), Ok(expected), "{text}");
    }
}

#[test]
fn n47_nv143_the_function_goes_where_its_code_can() {
    let class = "class A {\n  b() {\n    «this.c();»\n  }\n\n  c() {}\n}\n";
    let (code, range) = read(class);
    let part = function::selected(&code, range).unwrap();
    let targets = function::targets(&code, &part).unwrap();
    assert!(
        matches!(targets[..], [Target::Method(_)]),
        "only a method has the same `this`: {targets:?}"
    );
    assert_eq!(
        a_function(class, 0).as_deref(),
        Ok(
            "class A {\n  b() {\n    this.x();\n  }\n\n  private x() {\n    this.c();\n  }\n\n  c() {}\n}\n"
        )
    );
    let of_the_class = "class A {\n  static b() {\n    «c();»\n  }\n}\n";
    assert_eq!(
        a_function(of_the_class, 0).as_deref(),
        Ok(
            "class A {\n  static b() {\n    this.x();\n  }\n\n  private static x() {\n    c();\n  }\n}\n"
        )
    );
    // Inside of the function everything that is declared there is known.
    let inside = "function f(a) {\n  const b = 1;\n  «g(a, b);»\n}\n";
    assert_eq!(
        a_function(inside, 0).as_deref(),
        Ok("function f(a) {\n  const b = 1;\n  function x() {\n    g(a, b);\n  }\n\n  x();\n}\n")
    );
    let names = [
        ("a(«getUser()»);", "getUser1"),
        ("function f() { «const b = 1;» c(b); }", "getB"),
        ("«a();»", "extracted"),
    ];
    for (text, name) in names {
        let (code, range) = read(text);
        let part = function::selected(&code, range).unwrap();
        let wanted = function::name_for(&code, &part);
        assert_eq!(code.free_name(&wanted, code.syntax.root()), name, "{text}");
    }
}

#[test]
fn n47_nv146_a_type_gets_a_name() {
    let named = |text: &str, is_an_interface: bool| {
        let (code, range) = read(text);
        let value = types::candidates(&code, range, is_an_interface)?[0];
        let places = types::occurrences(&code, value);
        after(
            &code,
            types::introduced(&code, value, &places, is_an_interface),
        )
    };
    for (text, expected) in [
        (
            "function f(a: «{ b: string }»): { b: string } {}\n",
            "type x = { b: string };\nfunction f(a: x): x {}\n",
        ),
        ("let a: («B | C»)[];\n", "type x = B | C;\nlet a: x[];\n"),
        (
            "function f<T extends B, U>(a: «T[]») {}\n",
            "type x<T extends B> = T[];\nfunction f<T extends B, U>(a: x<T>) {}\n",
        ),
    ] {
        assert_eq!(named(text, false).as_deref(), Ok(expected), "{text}");
    }
    assert_eq!(
        named("let a: «{\n  b: string;\n}»;\n", true).as_deref(),
        Ok("interface x {\n  b: string;\n}\n\nlet a: x;\n")
    );
    for (text, is_an_interface, refused) in [
        ("let a: «B | C»;", true, Refused::NoMembers),
        ("let a = «b»;", false, Refused::NotAType),
        ("type A = «B»;", false, Refused::NotAType),
        (
            "function f() { type A = 1; let b: «A[]»; }",
            false,
            uses("A"),
        ),
        ("class A { b(): «this[]» {} }", false, uses("this")),
    ] {
        assert_eq!(named(text, is_an_interface), Err(refused), "{text}");
    }
    let name = |text: &str| {
        let (code, range) = read(text);
        let value = types::candidates(&code, range, false).unwrap()[0];
        types::name_for(&code, value)
    };
    assert_eq!(name("function f(user: «{ a: B }») {}"), "User");
    assert_eq!(name("function getUser(): «{ a: B }» {}"), "User");
    assert_eq!(name("a<«B[]»>();"), "NewType");
}

#[test]
fn n47_nv146_an_interface_has_the_public_members_of_a_class() {
    let text = "// Why.
export class A<T> extends B {
  readonly b: T;
  private c = 1;
  static s = 1;
  #p = 1;
  d = 2;
  constructor(public e: string, private f: string, g: string) {}
  get h(): number { return 1; }
  i(a: string, b = 1) { a; }
  j() { return 2; }
  k(a: string): void;
  k(a: number): void;
  k(a: any) {}
}
";
    let code = Code::read("typescript", text.into()).unwrap();
    let class = interface::class_at(&code, text.find("extends").unwrap()).unwrap();
    let members = interface::members(&code, class);
    let shown: Vec<String> = members
        .iter()
        .map(|it| interface::shown(&code, *it))
        .collect();
    assert_eq!(shown, ["b", "d", "e", "h", "i()", "j()", "k()", "k()"]);
    let asked = interface::untyped(&code, &members);
    let asked: Vec<usize> = asked.iter().map(|name| name.of).collect();
    assert_eq!(asked, [5], "the text says the other types");
    let types = Types::from([(5, "() => number".to_owned())]);
    let draft = interface::extracted(&code, class, &members, "x", "  ", &types)
        .unwrap()
        .draft;
    let after = draft.named("").applied(&code.text);
    let interface = "export interface x<T> {
  readonly b: T;
  d: number;
  e: string;
  readonly h: number;
  i(a: string, b?: number): void;
  j(): number;
  k(a: string): void;
  k(a: number): void;
}

";
    let class_after = text.replace("extends B {", "extends B implements x<T> {");
    assert_eq!(after, format!("{interface}{class_after}"));
    // Without a member that says `T` the interface has no parameter.
    let one: Vec<Id> = members[1..2].to_vec();
    let draft = interface::extracted(&code, class, &one, "x", "  ", &Types::new())
        .unwrap()
        .draft;
    let after = draft.named("").applied(&code.text);
    assert!(after.starts_with("export interface x {\n  d: number;\n}\n\n// Why.\n"));
    assert!(after.contains("extends B implements x {"));
}

// In the window.

fn with_code(text: &str) -> (TestProject, Runtime<State>) {
    let (text, range) = marked(text);
    let project = TestProject::new().file("a.ts", &text);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    select(&mut rt, range);
    settle(&mut rt, 2);
    (project, rt)
}

fn plain(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::NONE,
    });
    settle(rt, 2);
}

fn labels(rt: &Runtime<State>) -> Vec<String> {
    let choice = rt.state.editor.parts.refactor.choice.as_ref();
    let rows = choice.map(|choice| choice.rows()).unwrap_or_default();
    rows.iter().map(|row| row.label.clone()).collect()
}

fn list(rt: &mut Runtime<State>) -> Vec<String> {
    wait_until(rt, "a list", |s| s.editor.parts.refactor.choice.is_some());
    settle(rt, 1);
    labels(rt)
}

/// NV-143: the key asks where the method goes, the name is typed in both places, Shift+Tab changes who sees it.
#[test]
fn n47_nv143_the_key_extracts_a_method() {
    let class = "class A {\n  b(c: string) {\n    «d(c);»\n  }\n}\n";
    let (_project, mut rt) = with_code(class);
    press_keys(&mut rt, "alt-cmd-m");
    assert_eq!(
        list(&mut rt),
        [
            "Method of the class A",
            "Inside b",
            "Function of the module"
        ]
    );
    plain(&mut rt, Key::Enter);
    let with = |word: &str, name: &str| {
        format!(
            "class A {{\n  b(c: string) {{\n    this.{name}(c);\n  }}\n\n  {word} {name}(c: string) {{\n    d(c);\n  }}\n}}\n"
        )
    };
    until_text(&mut rt, &with("private", "extracted"));
    typed(&mut rt, "e");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), with("private", "e"));
    click(&mut rt, &word_key("public"));
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), with("public", "e"));
    plain(&mut rt, Key::Enter);
    let edit = &rt.state.editor.front().unwrap().edit;
    assert!(
        edit.text[..edit.focus].ends_with("this.e"),
        "the person goes on at the call"
    );
}

/// N47: the check box and its keys write the documentation while the name is typed; the caret stays in the name, and
/// Escape takes everything back. The next function has one from the start.
#[test]
fn n47_the_check_box_writes_the_documentation() {
    let before = "function f(a) {\n  g({ size: «10» }, a);\n}\n";
    let (_project, mut rt) = with_code(before);
    press_keys(&mut rt, "alt-cmd-p");
    let plain =
        |name: &str| format!("function f(a, {name} = 10) {{\n  g({{ size: {name} }}, a);\n}}\n");
    let documented =
        |name: &str| format!("/**\n * @param a\n * @param {name}\n */\n{}", plain(name));
    until_text(&mut rt, &plain("size"));
    typed(&mut rt, "b");
    settle(&mut rt, 1);
    let said = |rt: &Runtime<State>| element_text(rt, DOCUMENTATION).unwrap_or_default();
    let off = said(&rt);
    click(&mut rt, DOCUMENTATION);
    settle(&mut rt, 1);
    assert_ne!(said(&rt), off, "it says that it is on");
    assert_eq!(front_text(&rt), documented("b"));
    typed(&mut rt, "c");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), documented("bc"), "in all of its places");
    press_keys(&mut rt, "alt-shift-o");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), plain("bc"));
    press_keys(&mut rt, "alt-shift-o");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), documented("bc"));
    plain_escape(&mut rt, "bc");
    assert_eq!(front_text(&rt), marked(before).0);
    settle(&mut rt, 1);
    press_keys(&mut rt, "alt-cmd-p");
    until_text(&mut rt, &documented("size"));
}

/// Escape; the first one may close the list of the completion.
fn plain_escape(rt: &mut Runtime<State>, name: &str) {
    plain(rt, Key::Escape);
    if front_text(rt).contains(name) {
        plain(rt, Key::Escape);
    }
}

/// N47: a method has the words and the check box in one card; the word that was chosen stays with the documentation.
#[test]
fn n47_the_word_stays_when_the_documentation_comes() {
    let (_project, mut rt) = with_code("class A {\n  b(c) {\n    «d(c);»\n  }\n}\n");
    press_keys(&mut rt, "alt-cmd-m");
    list(&mut rt);
    plain(&mut rt, Key::Enter);
    wait_until(&mut rt, "the method", |s| {
        let tab = s.editor.front().expect("a tab");
        tab.edit.text.contains("private extracted(")
    });
    settle(&mut rt, 1);
    assert!(rt.find(WORDS).is_some());
    click(&mut rt, &word_key("public"));
    settle(&mut rt, 1);
    click(&mut rt, DOCUMENTATION);
    settle(&mut rt, 2);
    let text = front_text(&rt);
    assert!(
        text.contains("  /**\n   * @param c\n   */\n  public extracted(c"),
        "{text}"
    );
    typed(&mut rt, "e");
    settle(&mut rt, 1);
    let text = front_text(&rt);
    assert!(
        text.contains("this.e(c);") && text.contains("public e(c"),
        "{text}"
    );
}

/// The type of a parameter that only the server knows is asked for.
#[test]
fn n47_nv143_the_server_says_the_type_of_a_parameter() {
    let (code, range) = marked("function f() {\n  const b = g();\n  «h(b);»\n}\n");
    let (_project, mut rt, language) = window_of(TestProject::new(), &code, Answers::default());
    language.says(|answers| {
        answers.hover = Some(HoverText {
            contents: "```ts\nconst b: Promise<B>\n```".into(),
            range: None,
        });
    });
    select(&mut rt, range);
    settle(&mut rt, 2);
    press_keys(&mut rt, "alt-cmd-m");
    assert_eq!(list(&mut rt), ["Inside f", "Function of the module"]);
    plain(&mut rt, Key::Down);
    plain(&mut rt, Key::Enter);
    wait_until(&mut rt, "the function", |s| {
        let tab = s.editor.front().expect("a tab");
        tab.edit
            .text
            .contains("function extracted(b: Promise<B>) {\n  h(b);\n}")
    });
    answered(&mut rt);
    assert!(text(&rt).contains("  extracted(b);\n"));
}

/// NV-144: a constant of a value that is written out has a name in capitals.
#[test]
fn n47_nv144_the_key_makes_a_constant() {
    let (_project, mut rt) = with_code("function f() {\n  g({ maxSize: «10» });\n}\n");
    press_keys(&mut rt, "alt-cmd-c");
    until_text(
        &mut rt,
        "const MAX_SIZE = 10;\n\nfunction f() {\n  g({ maxSize: MAX_SIZE });\n}\n",
    );
    plain(&mut rt, Key::Escape);
    until_text(&mut rt, "function f() {\n  g({ maxSize: 10 });\n}\n");
}

/// NV-144: a field asks where it gets its value: only the places that know it.
#[test]
fn n47_nv144_the_key_makes_a_field() {
    let (_project, mut rt) = with_code(&CLASS.replace("    this.c.f('g');\n", ""));
    press_keys(&mut rt, "alt-cmd-f");
    assert_eq!(
        list(&mut rt),
        ["Field declaration", "Current method", "Constructor"]
    );
    click(&mut rt, &choice_key(0));
    wait_until(&mut rt, "the field", |s| {
        let tab = s.editor.front().expect("a tab");
        tab.edit.text.contains("  private readonly text = 'g';\n")
    });
    assert!(front_text(&rt).contains("return this.c.f(this.text);"));
}

/// NV-145.
#[test]
fn n47_nv145_the_key_makes_a_parameter() {
    let (_project, mut rt) = with_code("function f(a) {\n  g({ size: «10» }, a);\n}\n");
    press_keys(&mut rt, "alt-cmd-p");
    until_text(
        &mut rt,
        "function f(a, size = 10) {\n  g({ size: size }, a);\n}\n",
    );
    typed(&mut rt, "b");
    settle(&mut rt, 1);
    assert_eq!(
        front_text(&rt),
        "function f(a, b = 10) {\n  g({ size: b }, a);\n}\n"
    );
}

/// NV-146: Refactor This has the interface of a class, whose dialog has a check box for each member.
#[test]
fn n47_nv146_the_dialog_makes_an_interface_of_a_class() {
    let class = "class ‸A {\n  b = 1;\n  c(): void {}\n}\n\nclass D {}\n";
    let (_project, mut rt) = with_code(class);
    press_keys(&mut rt, "ctrl-t");
    let labels = list(&mut rt);
    let at = labels.iter().position(|it| it == "Extract Interface…");
    assert!(!labels.iter().any(|it| it == "Extract Type Alias…"));
    click(&mut rt, &choice_key(at.expect("the interface")));
    wait_until(&mut rt, "the dialog", |s| {
        s.editor.parts.refactor.form.is_some()
    });
    settle(&mut rt, 1);
    assert!(rt.find(FORM).is_some());
    let edit = |rt: &Runtime<State>| {
        let form = rt.state.editor.parts.refactor.form.as_ref();
        form.map(|form| form.fields[0].edit.text.clone())
    };
    assert_eq!(edit(&rt).as_deref(), Some("IA"));
    click(&mut rt, &field_key(0));
    press_keys(&mut rt, "cmd-a");
    typed(&mut rt, "D");
    click(&mut rt, CONFIRM_ID);
    settle(&mut rt, 1);
    assert!(
        element_text(&rt, ERROR_ID)
            .unwrap_or_default()
            .contains("D is declared here already")
    );
    click(&mut rt, &field_key(0));
    press_keys(&mut rt, "cmd-a");
    typed(&mut rt, "E");
    click(&mut rt, &member_key(0));
    click(&mut rt, CONFIRM_ID);
    until_text(
        &mut rt,
        "interface E {\n  c(): void;\n}\n\nclass A implements E {\n  b = 1;\n  c(): void {}\n}\n\nclass D {}\n",
    );
    assert!(rt.state.editor.parts.refactor.form.is_none());
}

/// What is not done is said, and nothing changes.
#[test]
fn n47_what_cannot_be_extracted_is_said() {
    for (keys, code, said) in [
        (
            "alt-cmd-f",
            "a(«1»);\n",
            "A field needs a class around the expression",
        ),
        (
            "alt-cmd-p",
            "a(«1»);\n",
            "No function around the expression can get a parameter",
        ),
        (
            "alt-cmd-m",
            "a(«1);\nb(»2);\n",
            "Select whole statements or one expression",
        ),
    ] {
        let (_project, mut rt) = with_code(code);
        press_keys(&mut rt, keys);
        wait_until(&mut rt, said, |s| {
            s.editor.language.tools.note() == Some(said)
        });
        assert_eq!(front_text(&rt), marked(code).0);
    }
}
