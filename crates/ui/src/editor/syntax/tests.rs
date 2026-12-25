//! What the tree of a script has (N18, docs/decisions/0187).

use super::{
    Id, Kind, Role, Syntax,
    names::{Names, is_written},
};

fn read(language: &str, text: &str) -> Syntax {
    Syntax::of(language, text).expect("a script")
}

/// Every expression that has others in it, with parentheses around it: how strong the operators are is seen.
fn bracketed(language: &str, text: &str) -> String {
    let syntax = read(language, text);
    assert!(syntax.is_whole(syntax.root()), "not understood: {text}");
    let statement = syntax.children(syntax.root())[0];
    let value = syntax.child(statement, Role::Value).expect("an expression");
    let mut out = String::new();
    write(&syntax, text, value, &mut out);
    out
}

fn write(syntax: &Syntax, text: &str, id: Id, out: &mut String) {
    let children = syntax.children(id);
    if children.is_empty() {
        out.push_str(syntax.text(text, id));
        return;
    }
    out.push('(');
    for (at, child) in children.iter().enumerate() {
        if at > 0 {
            out.push(' ');
        }
        write(syntax, text, *child, out);
    }
    out.push(')');
}

fn typescript(text: &str) -> String {
    bracketed("typescript", text)
}

#[test]
fn n18_the_strength_of_the_operators() {
    for (text, expected) in [
        ("a + b * c - d", "((a + (b * c)) - d)"),
        ("a ** b ** c", "(a ** (b ** c))"),
        ("a || b && c ?? d", "((a || (b && c)) ?? d)"),
        ("a === b | c >> 2 > d", "((a === b) | ((c >> 2) > d))"),
        ("a = b += c ? d : e", "(a = (b += (c d e)))"),
        (
            "!a.b && typeof c === 'd'",
            "((! (a b)) && ((typeof c) === 'd'))",
        ),
        ("a as B[] < c", "((a as ((B))) < c)"),
        ("a!.b?.[0]?.(c)", "((((a) b) ?. 0) ?. c)"),
        ("a >>>= b >= c", "(a >>>= (b >= c))"),
        ("-a--, await b", "((- (a --)) (b))"),
        ("a in b instanceof C", "((a in b) instanceof C)"),
    ] {
        assert_eq!(typescript(text), expected, "{text}");
    }
}

#[test]
fn n18_the_functions_and_what_only_looks_like_one() {
    for (text, expected) in [
        ("(a, b) => a + b", "(((a) (b)) (a + b))"),
        ("a => ({ b: a })", "(((a)) (((b a))))"),
        ("(a + b)", "((a + b))"),
        ("(a, b)", "((a b))"),
        ("a ? (b) : c => d", "(a (b) (((c)) d))"),
        ("a ? (b): c => d : e", "(a (((b)) (c) d) e)"),
        ("async (a)", "(async a)"),
        ("async a => a", "(async ((a)) a)"),
        ("a < b", "(a < b)"),
        ("a<b>(c)", "(a (b) c)"),
        ("new A<B>(c).d", "((A (B) c) d)"),
        ("new a.B", "((a B))"),
        ("a\n/b/g", "((a / b) / g)"),
    ] {
        assert_eq!(typescript(text), expected, "{text}");
    }
}

#[test]
fn n18_the_strings_the_templates_and_the_regular_expressions() {
    assert_eq!(
        typescript("a.replace(/['\"/]/g, `x${b}y${`${c}`}`)"),
        "((a replace) /['\"/]/g (b (c)))"
    );
    assert_eq!(typescript("a`b${c}`.d"), "((a (c)) d)");
    assert_eq!(typescript("[, ...a, 'b',]"), "((a) 'b')");
}

#[test]
fn n18_the_elements() {
    let text = "<A.B c='d\n' e={f} {...g} h>it's {a /* } */} <b/>{/* */}<></></A.B>";
    let syntax = read("typescriptreact", text);
    assert!(syntax.is_whole(syntax.root()));
    let element = syntax
        .inside(syntax.root())
        .find(|id| syntax.kind(*id) == Kind::Element)
        .unwrap();
    assert_eq!(syntax.range(element), 0..text.len());
    assert_eq!(syntax.all(element, Role::Attribute).count(), 4);
    let items: Vec<&str> = syntax
        .all(element, Role::Item)
        .map(|id| syntax.text(text, id))
        .collect();
    assert_eq!(items, ["it's ", "{a /* } */}", "<b/>", "{/* */}", "<></>"]);
    assert_eq!(bracketed("javascript", "a < b"), "(a < b)");
    let generic = "const a = <T,>(b: T) => <p>{b}</p>;";
    let syntax = read("typescriptreact", generic);
    assert!(syntax.is_whole(syntax.root()));
}

/// A text of all kinds of declarations is understood whole.
const DECLARATIONS: &str = r#"#!/usr/bin/env node
'use strict';
import a, { type b, c as d, default as e } from './a';
import * as f from "f" with { type: 'json' };
import type { G } from 'g';
import h = require('h');
import 'side';
export * from 'a'; export * as i from 'a'; export { a, d as j }; export type { G as default } from 'x';
export default class<T extends object = {}> extends mixin(A, B)<T> implements C, D.E<F> {
  static #count = 0;
  static { this.#count = 1 }
  declare readonly k?: string
  get
  l!: number;
  [key: string]: unknown;
  @Input({ a: 1 }) @Other m = () => { return 1 };
  constructor(private readonly n: N, @Inject(O) public o?: O, ...rest: P[]) { super(); }
  async *p<U>(this: Q, { a, b: [c = 1, ...d], ...e }: R = {}): AsyncGenerator<U> { yield* a; yield; }
  get q(): string { return `${this.k}` } set q(value) {}
  abstract r(): void;
  'quoted'() {} [Symbol.iterator]() {} 1() {}
}
@Injectable()
export abstract class S {}
declare global { interface Window { a: 1 } }
declare module 'x' { export function f(a: string): void; export const b: number }
namespace T.U { export enum V { A, B = 1 << 2, 'c' } }
const enum W { A = 'a' }
export interface X<Y> extends Z<Y>, A.B { (a: string): void; new (a: string): X<Y>; readonly a?: string, b(): void
  [index: number]: string; get c(): string }
type A1 = | 'a' | -1 | `x${string}` | { [K in keyof T as `a${K}`]?: T[K] } | readonly string[] | [a: string, b?: number, ...c: T[]];
type A2<T> = T extends (infer U extends string)[] ? U : T extends (...a: any[]) => infer R ? R : never;
type A3<T> = T extends infer U extends string ? U : never;
type A3 = typeof import('a') | import('b').C<D> | typeof a.b | (new () => X);
type A4 = abstract new () => Y; type A5 = (a: string) => a is string;
function g1(a: string): asserts a is 'b'; function g1(a?: any): void {}
export async function g2<T>(a: Array<Map<string, T>>, b = a >> 1): Promise<void> {}
for (const a of b) c: for (let i = 0, n = 1; i < n; i++) { if (a) continue c; else break }
for (const a in b) ; for await (a of b) {} for (;;) {}
do a++; while (a < 5) while (b) { b-- }
switch (a) { case 1: case 2: { b() } break; default: c() }
try { a() } catch { b() } finally { c() }
try { a() } catch ({ message }: any) { throw new Error(message) }
let type = 1, async = type; type = async; var let1 = <string>type;
label: { break label }
const { a: { b2 }, ...c2 } = d2, [e2, , f2 = 1] = g3 satisfies H as const;
if (a) b(); else if (c) d()
const re = a / b / c, fn = async function* () {}, cl = class Inner {};
x = { a, b: 1, async c() {}, get d() { return 1 }, [e]: 2, ...f, 'g': 3, async: 1 };
({ a, b = 2 } = c);
debugger
"#;

#[test]
fn n18_the_declarations_are_understood() {
    let syntax = read("typescript", DECLARATIONS);
    let broken: Vec<&str> = syntax
        .inside(syntax.root())
        .filter(|id| syntax.kind(*id) == Kind::Broken)
        .map(|id| syntax.text(DECLARATIONS, id))
        .collect();
    assert_eq!(broken, [""; 0]);
}

#[test]
fn n18_what_is_not_understood_is_one_statement() {
    let text = "const a = 1;\nfunction f() {\n  const b = ;\n  return a;\n}\nclass C { d( {} e = 1; }\nlet z = (1;\nz();\n";
    let syntax = read("typescript", text);
    let kinds: Vec<Kind> = syntax
        .children(syntax.root())
        .iter()
        .map(|id| syntax.kind(*id))
        .collect();
    assert_eq!(kinds[..2], [Kind::Variables, Kind::Function]);
    let function = syntax.children(syntax.root())[1];
    let body = syntax.child(function, Role::Body).unwrap();
    let inside: Vec<Kind> = syntax
        .children(body)
        .iter()
        .map(|id| syntax.kind(*id))
        .collect();
    assert_eq!(inside, [Kind::Broken, Kind::Return]);
    assert!(!syntax.is_whole(function));
    // However deep the brackets are.
    let deep = format!("{}1{};\na;", "(".repeat(5000), ")".repeat(5000));
    let syntax = read("typescript", &deep);
    let last = *syntax.children(syntax.root()).last().unwrap();
    assert_eq!(syntax.text(&deep, last), "a;");
    let long = format!("a{};", " + a".repeat(20_000));
    let syntax = read("typescript", &long);
    assert!(syntax.is_whole(syntax.root()));
}

#[test]
fn n18_the_node_at_a_place() {
    let text = "f(a + b, c);";
    let syntax = read("typescript", text);
    let at = |range| syntax.text(text, syntax.at(&range));
    assert_eq!(at(2..7), "a + b");
    assert_eq!(at(3..6), "a + b");
    assert_eq!(at(2..2), "a");
    assert_eq!(at(9..10), "c");
    assert_eq!(at(2..10), "f(a + b, c)");
    let touching: Vec<&str> = syntax
        .touching(3)
        .into_iter()
        .map(|id| syntax.text(text, id))
        .collect();
    assert_eq!(touching, ["a", "a + b", "f(a + b, c)", text, text]);
}

/// Where the names of a text are declared: each name with the line of its declaration, `0` for none.
fn declared(text: &str) -> Vec<(&str, usize)> {
    let syntax = read("typescript", text);
    let names = Names::of(&syntax, text);
    let mut all: Vec<Id> = syntax
        .inside(syntax.root())
        .filter(|id| matches!(syntax.kind(*id), Kind::Name | Kind::TypeReference))
        .collect();
    all.sort_by_key(|id| syntax.range(*id).start);
    let line = |id: Id| text[..syntax.range(id).start].matches('\n').count() + 1;
    all.into_iter()
        .map(|id| {
            let of = names.declared(id).map(|of| names.declaration(of).name);
            (syntax.text(text, id), of.map_or(0, line))
        })
        .collect()
}

#[test]
fn n18_each_name_has_its_declaration() {
    let text = "import { a } from 'a';\n\
                const b = a;\n\
                function f(a: T, c = a) {\n\
                { const b = a; b; }\n\
                if (c) { var d = b; }\n\
                return d + f + g;\n\
                }\n\
                interface T { a: T }\n\
                const { x: y } = b, h = function i() { i; };\n\
                y; x; i; h;\n";
    assert_eq!(
        declared(text),
        [
            ("a", 1),
            ("T", 8),
            ("a", 3),
            ("a", 3),
            ("b", 4),
            ("c", 3),
            ("b", 2),
            ("d", 5),
            ("f", 3),
            ("g", 0),
            ("T", 8),
            ("b", 2),
            ("i", 9),
            ("y", 9),
            ("x", 0),
            ("i", 0),
            ("h", 9),
        ]
    );
}

#[test]
fn n18_a_name_that_gets_a_value() {
    let text = "a = b; c++; [d, e.f] = g; ({ h: i, j } = k); for (l of m) ; (n) += o[p]; q[r] = s;";
    let syntax = read("typescript", text);
    let mut written: Vec<Id> = syntax
        .inside(syntax.root())
        .filter(|id| syntax.kind(*id) == Kind::Name && is_written(&syntax, *id))
        .collect();
    written.sort_by_key(|id| syntax.range(*id).start);
    let written: Vec<&str> = written
        .into_iter()
        .map(|id| syntax.text(text, id))
        .collect();
    assert_eq!(written, ["a", "c", "d", "i", "j", "l", "n"]);
}

#[test]
fn n18_the_names_that_are_taken() {
    let text = "const a = 1;\nfunction f(b) { c; { let d; } }\nfunction g() { e; }\n";
    let syntax = read("typescript", text);
    let names = Names::of(&syntax, text);
    let function = syntax.children(syntax.root())[1];
    let mut taken: Vec<String> = names.taken(&syntax, text, function).into_iter().collect();
    taken.sort();
    assert_eq!(taken, ["a", "b", "c", "d", "f", "g"]);
}
