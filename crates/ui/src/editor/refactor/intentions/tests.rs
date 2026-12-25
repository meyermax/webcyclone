use super::*;

/// The text after an intention at `‸`; `None`: it is not offered there.
fn done(intention: Intention, marked: &str) -> Option<String> {
    let caret = marked.find('‸').expect("a caret");
    let text = marked.replace('‸', "");
    let code = Code::read("typescript", text.as_str().into()).unwrap();
    let here = Here {
        code: &code,
        caret,
        unit: "  ",
    };
    let offer = intention(&here)?;
    let mut draft = Draft::default();
    for (range, new) in offer.edits {
        draft.put(range, new);
    }
    Some(draft.applied(&text))
}

/// Each line: the text before it and after it; without `=>` in the second one it is not offered.
fn all(intention: Intention, cases: &[(&str, Option<&str>)]) {
    for (before, after) in cases {
        assert_eq!(done(intention, before).as_deref(), *after, "{before}");
    }
}

#[test]
fn n45_nv134_a_comparison_is_flipped() {
    all(
        conditions::flip,
        &[
            ("a ‸=== b.c;\n", Some("b.c === a;\n")),
            ("a ‸< b + 1;\n", Some("b + 1 > a;\n")),
            ("a && b >=‸ c;\n", Some("a && c <= b;\n")),
            ("(a, b) =‸= c;\n", Some("c == (a, b);\n")),
            ("a + ‸b;\n", None),
        ],
    );
}

#[test]
fn n45_nv134_an_if_is_inverted() {
    all(
        conditions::invert,
        &[
            (
                "‸if (a === b) {\n  c();\n} else {\n  d();\n}\n",
                Some("if (a !== b) {\n  d();\n} else {\n  c();\n}\n"),
            ),
            (
                "i‸f (!a) b();\nelse if (c) d();\n",
                Some("if (a) {\n  if (c) d();\n}\nelse b();\n"),
            ),
            (
                "‸if (a && b) c(); else d();\n",
                Some("if (!(a && b)) d(); else c();\n"),
            ),
            // The end of a function, with its comments.
            (
                "function f() {\n  ‸if (a) {\n    // Why.\n    b();\n  }\n}\n",
                Some("function f() {\n  if (!a) {\n    return;\n  }\n  // Why.\n  b();\n}\n"),
            ),
            (
                "for (const a of b) {\n  ‸if (a < 1) {\n    c();\n  }\n}\n",
                Some("for (const a of b) {\n  if (a >= 1) {\n    continue;\n  }\n  c();\n}\n"),
            ),
            // The other way.
            (
                "function f() {\n  ‸if (a) return;\n  b();\n  // Last.\n}\n",
                Some("function f() {\n  if (!a) {\n    b();\n    // Last.\n  }\n}\n"),
            ),
            // What would be known there, or not any more; what goes on behind it.
            (
                "function f(b) {\n  ‸if (a) {\n    const b = 1;\n    c(b);\n  }\n}\n",
                None,
            ),
            (
                "function f() {\n  b();\n  ‸if (a) return;\n  function b() {}\n}\n",
                None,
            ),
            ("function f() {\n  ‸if (a) c();\n  b();\n}\n", None),
            ("‸if (a) b();\n", None),
        ],
    );
}

#[test]
fn n45_nv134_two_ifs_and_one() {
    all(
        conditions::merge,
        &[
            (
                "‸if (a || b) {\n  if (c) {\n    d();\n  }\n}\n",
                Some("if ((a || b) && c) {\n  d();\n}\n"),
            ),
            ("‸if (a) if (b) c();\n", Some("if (a && b) c();\n")),
            ("‸if (a) {\n  // Why.\n  if (b) c();\n}\n", None),
            ("‸if (a) {\n  if (b) c();\n} else d();\n", None),
            ("‸if (a) {\n  if (b) c(); else d();\n}\n", None),
        ],
    );
    all(
        conditions::split,
        &[
            (
                "if (a && ‸(b || c)) {\n  d();\n}\n",
                Some("if (a) {\n  if (b || c) {\n    d();\n  }\n}\n"),
            ),
            (
                "if (a &‸& b && c) d();\n",
                Some("if (a) {\n  if (b && c) d();\n}\n"),
            ),
            ("‸if (a || b) c();\n", None),
            ("‸if (a && b) c(); else d();\n", None),
        ],
    );
}

#[test]
fn n45_nv134_braces_come_and_go() {
    all(
        braces::add,
        &[
            (
                "‸if (a)\n  b();\nelse\n  c();\n",
                Some("if (a) {\n  b();\n} else {\n  c();\n}\n"),
            ),
            ("if (a) ‸b();\n", Some("if (a) {\n  b();\n}\n")),
            (
                "‸for (;;) if (a) b();\n",
                Some("for (;;) {\n  if (a) b();\n}\n"),
            ),
            (
                "‸if (a) b(); else if (c) d();\n",
                Some("if (a) {\n  b();\n} else if (c) d();\n"),
            ),
            ("‸if (a) {}\n", None),
        ],
    );
    all(
        braces::remove,
        &[
            (
                "‸if (a) {\n  b();\n} else {\n  c();\n}\n",
                Some("if (a) b();\nelse c();\n"),
            ),
            ("wh‸ile (a) {\n  b();\n}\n", Some("while (a) b();\n")),
            ("‸if (a) {\n  b();\n  c();\n}\n", None),
            ("‸if (a) {\n  b(); // Why.\n}\n", None),
            ("‸if (a) {\n  const b = 1;\n}\n", None),
            ("‸if (a) {\n  if (b) c();\n} else {\n  d();\n}\n", None),
        ],
    );
}

#[test]
fn n45_nv134_the_braces_of_an_arrow_function() {
    all(
        braces::add_to_an_arrow,
        &[
            (
                "f((a) ‸=> a.b);\n",
                Some("f((a) => {\n  return a.b;\n});\n"),
            ),
            (
                "f((a) ‸=> ({ a }));\n",
                Some("f((a) => {\n  return { a };\n});\n"),
            ),
            ("f((a) => a.b‸);\n", None),
            ("f((a) ‸=> {});\n", None),
        ],
    );
    all(
        braces::remove_from_an_arrow,
        &[
            (
                "f((a) ‸=> {\n  return a.b;\n});\n",
                Some("f((a) => a.b);\n"),
            ),
            (
                "f((a) ‸=> {\n  return { a };\n});\n",
                Some("f((a) => ({ a }));\n"),
            ),
            ("f((a) ‸=> {\n  g(a);\n});\n", None),
            ("f((a) ‸=> {\n  return;\n});\n", None),
        ],
    );
}

#[test]
fn n45_nv134_declarations_are_split_and_joined() {
    all(
        declarations::split,
        &[
            (
                "export const ‸a = 1, b = f(2, 3);\n",
                Some("export const a = 1;\nexport const b = f(2, 3);\n"),
            ),
            ("const ‸a = 1;\n", None),
            ("for (let ‸a = 1, b = 2;;) {}\n", None),
        ],
    );
    all(
        declarations::split_off_the_value,
        &[
            ("  let ‸a = 1;\n", Some("  let a: number;\n  a = 1;\n")),
            ("let ‸a: B = c;\n", Some("let a: B;\na = c;\n")),
            ("const ‸a = 1;\n", None),
            ("let ‸a;\n", None),
        ],
    );
    all(
        declarations::join,
        &[
            ("let ‸a: B;\na = c;\n", Some("let a: B = c;\n")),
            ("let ‸a;\nb = c;\n", None),
            ("let ‸a;\na = a || 1;\n", None),
            ("let ‸a;\n// Why.\na = 1;\n", None),
        ],
    );
    all(
        declarations::annotate,
        &[
            ("const ‸a = 'b';\n", Some("const a: string = 'b';\n")),
            (
                "function f(‸a = 1) {}\n",
                Some("function f(a: number = 1) {}\n"),
            ),
            (
                "class A { ‸b = true; }\n",
                Some("class A { b: boolean = true; }\n"),
            ),
            ("const ‸a = b();\n", None),
            ("const ‸a: string = 'b';\n", None),
        ],
    );
}

#[test]
fn n45_nv134_strings_and_templates() {
    all(
        strings::to_a_template,
        &[
            (
                "f('a ' + ‸b + ' c' + d.e);\n",
                Some("f(`a ${b} c${d.e}`);\n"),
            ),
            ("f('http://' + ‸a + '/b');\n", Some("f(`http://${a}/b`);\n")),
            ("f('http://' + ‸a /* why */ + '/b');\n", None),
            // What is added first is a sum of numbers.
            (
                "f(a + b + '‸c' + (d + e));\n",
                Some("f(`${a + b}c${d + e}`);\n"),
            ),
            (
                "f('it\\'s ‸`a` ${b}\\n');\n",
                Some("f(`it's \\`a\\` \\${b}\\n`);\n"),
            ),
            ("import a from '‸b';\n", None),
            ("const a = { '‸b': 1 };\n", None),
            ("type A = '‸b';\n", None),
            ("'‸use strict';\n", None),
            ("f(a ‸+ b);\n", None),
        ],
    );
    all(
        strings::to_a_string,
        &[
            ("f(`it's ‸\\`a\\``);\n", Some("f('it\\'s `a`');\n")),
            ("f(\"a\", `b‸`);\n", Some("f(\"a\", \"b\");\n")),
            ("f(`‸${a}`);\n", None),
            ("f(`‸a\nb`);\n", None),
            ("f`‸a`;\n", None),
        ],
    );
}

#[test]
fn n45_nv134_the_ways_to_write_a_function() {
    all(
        functions::to_an_arrow,
        &[
            (
                "f(async func‸tion (a: B): C { return a; });\n",
                Some("f(async (a: B): C => { return a; });\n"),
            ),
            (
                "const a = b || func‸tion <T>(c: T) {};\n",
                Some("const a = b || (<T,>(c: T) => {});\n"),
            ),
            ("f(func‸tion () { return this.a; });\n", None),
            ("f(func‸tion a() { return a(); });\n", None),
            ("f(func‸tion* () {});\n", None),
        ],
    );
    all(
        functions::to_a_function,
        &[
            (
                "f(async a ‸=> a.b);\n",
                Some("f(async function (a) {\n  return a.b;\n});\n"),
            ),
            (
                "f((a) ‸=> { b(); });\n",
                Some("f(function (a) { b(); });\n"),
            ),
            ("f(() ‸=> this.a);\n", None),
        ],
    );
    all(
        functions::to_a_variable,
        &[
            (
                "export async function ‸f(a: B) {\n  return a;\n}\n",
                Some("export const f = async (a: B) => {\n  return a;\n};\n"),
            ),
            // A function that is called later may stand before it.
            (
                "const g = () => f();\nfunction ‸f() {}\n",
                Some("const g = () => f();\nconst f = () => {};\n"),
            ),
            ("f();\nfunction ‸f() {}\n", None),
            ("function ‸f() { return this; }\n", None),
            ("export default function ‸f() {}\n", None),
        ],
    );
    all(
        functions::to_a_declaration,
        &[
            (
                "export const ‸f = async (a: B): C => a.d;\n",
                Some("export async function f(a: B): C {\n  return a.d;\n}\n"),
            ),
            (
                "const ‸f = function* (a) { yield a; };\n",
                Some("function* f(a) { yield a; }\n"),
            ),
            ("const ‸f: A = () => 1;\n", None),
            ("const ‸f = () => 1, g = 2;\n", None),
            ("let ‸f = () => 1;\nf = g;\n", None),
            ("class A { a() { const ‸f = () => this.b; } }\n", None),
        ],
    );
    all(
        functions::add_async,
        &[
            (
                "export function ‸f(): A { }\n",
                Some("export async function f(): Promise<A> { }\n"),
            ),
            (
                "class A { static ‸b(): Promise<C> { } }\n",
                Some("class A { static async b(): Promise<C> { } }\n"),
            ),
            ("const f‸ = () => 1;\n", Some("const f = async () => 1;\n")),
            ("class A { con‸structor() { } }\n", None),
            ("class A { get ‸b() { return 1; } }\n", None),
            ("async function ‸f() {}\n", None),
        ],
    );
}

#[test]
fn n45_nv134_a_loop_becomes_for_each() {
    all(
        loops::to_for_each,
        &[
            (
                "‸for (const a of b.c) {\n  if (a) continue;\n  for (const d of a) {\n    if (d) break;\n  }\n  e(a);\n}\n",
                Some(
                    "b.c.forEach((a) => {\n  if (a) return;\n  for (const d of a) {\n    if (d) break;\n  }\n  e(a);\n});\n",
                ),
            ),
            (
                "‸for (const { a } of b || c) d(a);\n",
                Some("(b || c).forEach(({ a }) => {\n  d(a);\n});\n"),
            ),
            ("‸for (const a of b) {\n  if (a) break;\n}\n", None),
            ("function f() { ‸for (const a of b) { return a; } }\n", None),
            (
                "async function f() { ‸for (const a of b) { await a; } }\n",
                None,
            ),
            ("‸for (const [a, c] of b) {\n  d(a, c);\n}\n", None),
            ("‸for (const a of b.values()) {\n  d(a);\n}\n", None),
            ("‸for (const a in b) {\n  d(a);\n}\n", None),
        ],
    );
}

#[test]
fn n45_nv134_a_loop_becomes_for_of() {
    all(
        loops::to_for_of,
        &[
            (
                "b.‸forEach((a) => {\n  if (a) return;\n  c(a);\n});\n",
                Some("for (const a of b) {\n  if (a) continue;\n  c(a);\n}\n"),
            ),
            (
                "b.‸forEach((a, i) => c(a, i));\n",
                Some("for (const [i, a] of b.entries()) {\n  c(a, i);\n}\n"),
            ),
            ("b.‸forEach((a) => { for (;;) { return; } });\n", None),
            ("b.‸forEach(async (a) => { await a; });\n", None),
            ("b.‸forEach(c);\n", None),
            (
                "for (let ‸i = 0; i < b.items.length; i++) {\n  const a = b.items[i];\n  c(a, b.items[i].d);\n}\n",
                Some("for (const a of b.items) {\n  c(a, a.d);\n}\n"),
            ),
            (
                "for (let ‸i = 0; i < items.length; i += 1) {\n  c(items[i]);\n}\n",
                Some("for (const item of items) {\n  c(item);\n}\n"),
            ),
            (
                "for (let ‸i = 0; i < b.length; i++) {\n  c(b[i], i);\n}\n",
                None,
            ),
            (
                "for (let ‸i = 0; i < b.length; i++) {\n  b[i] = 1;\n}\n",
                None,
            ),
            (
                "for (let ‸i = 1; i < b.length; i++) {\n  c(b[i]);\n}\n",
                None,
            ),
        ],
    );
}

#[test]
fn n45_nv134_then_becomes_await() {
    all(
        promises::to_await,
        &[
            (
                "function f() {\n  ‸return a().then((b) => b.c());\n}\n",
                Some("async function f() {\n  const b = await a();\n  return b.c();\n}\n"),
            ),
            (
                "const f = (a) ‸=> a.b().then((c) => c.d).then(g);\n",
                Some(
                    "const f = async (a) => {\n  const c = await a.b();\n  return g(await c.d);\n};\n",
                ),
            ),
            (
                "async function f() {\n  ‸await a().then((b) => {\n    c(b);\n  });\n  d();\n}\n",
                Some("async function f() {\n  const b = await a();\n  c(b);\n  d();\n}\n"),
            ),
            (
                "function f() {\n  ‸return a()\n    .then((b) => {\n      c(b);\n      return b.d;\n    })\n    .catch((e) => {\n      g(e);\n      return null;\n    });\n}\n",
                Some(
                    "async function f() {\n  try {\n    const b = await a();\n    c(b);\n    return await b.d;\n  } catch (e) {\n    g(e);\n    return null;\n  }\n}\n",
                ),
            ),
            // It returns before its end; a name that is there already; somebody does not wait for it.
            (
                "function f() {\n  ‸return a().then((b) => {\n    if (b) return 1;\n    return 2;\n  });\n}\n",
                None,
            ),
            (
                "function f(b) {\n  ‸return a(b).then((b) => b.c);\n}\n",
                None,
            ),
            ("function f() {\n  ‸a().then((b) => c(b));\n}\n", None),
            ("function f() {\n  ‸return a().finally(b);\n}\n", None),
        ],
    );
}

#[test]
fn n45_nv134_a_chain_that_may_end() {
    all(
        chains::to_optional,
        &[
            ("f(a ‸&& a.b);\n", Some("f(a?.b);\n")),
            ("f(a ‸&& a.b && a.b.c());\n", Some("f(a?.b?.c());\n")),
            ("f(d ‸&& a && a[0]);\n", Some("f(d && a?.[0]);\n")),
            ("a.b ‸&& a.b(c);\n", Some("a.b?.(c);\n")),
            ("f(a ‸? a.b : undefined);\n", Some("f(a?.b);\n")),
            ("f(a ‸? a.b : c);\n", None),
            ("f(a ‸&& b.c);\n", None),
            ("f(a() ‸&& a().b);\n", None),
        ],
    );
}

/// The whole list has the ones of the place, in one order, and nothing where the code has a mistake.
#[test]
fn n45_nv134_what_is_offered_at_a_place() {
    let titles = |marked: &str| {
        let caret = marked.find('‸').unwrap();
        let text = marked.replace('‸', "");
        let code = Code::read("typescript", text.as_str().into()).unwrap();
        let here = Here {
            code: &code,
            caret,
            unit: "  ",
        };
        let all = offered(&here).into_iter().map(|offer| offer.title);
        all.collect::<Vec<_>>()
    };
    assert_eq!(
        titles("function f() {\n  ‸if (a && a.b) {\n    c();\n  }\n}\n"),
        [
            "Invert 'if' Condition",
            "Split into 2 'if' Statements",
            "Remove Braces"
        ]
    );
    assert_eq!(
        titles("const f‸ = (a) => a;\n"),
        [
            "Add Braces to Arrow Function Body",
            "Convert to Function Expression",
            "Convert to Function Declaration",
            "Add 'async' Modifier"
        ]
    );
    assert_eq!(titles("‸if (a b) {\n  c();\n}\n"), [""; 0]);
    assert_eq!(
        titles("‸if (a && b) {\n  const c = ;\n}\n"),
        [""; 0],
        "the mistake is inside"
    );
}
