//! The tests of the languages in strings (L45).

use rune::Runtime;
use rune_kit::syntax::Syntax;

use super::{
    AT_FIRST, RULES,
    card::{CARD, FIELD, Form, form_of, shown, written},
    find::{By, Injection, Rule, injections, string_at},
    highlights,
    languages::{Embedded, LANGUAGES},
    pieces_of,
};
use crate::{
    editor::{
        language::{
            sample::Answers,
            tests::{put_caret, window, window_of},
        },
        structure::Structure,
    },
    testing::{TestProject, press_keys, settle, type_text, wait_until},
    window::State,
};

/// The strings of a text in another language: what is between their quotes, and the language.
fn found(text: &str, rules: &[&str]) -> Vec<Injection> {
    let rules: Vec<Rule> = rules
        .iter()
        .map(|rule| Rule::read(rule).unwrap_or_else(|| panic!("{rule}")))
        .collect();
    let structure = Structure::of("typescript", text);
    let whole = 0..text.len();
    injections(&structure, text, std::slice::from_ref(&whole), &rules)
}

fn said(text: &str, rules: &[&str]) -> Vec<String> {
    let found = found(text, rules).into_iter();
    let said = found.map(|it| format!("{}: {}", it.language.name, &text[it.inside]));
    said.collect()
}

/// LG-085: a comment says the language of the first string behind it, on the same line or on the next one.
#[test]
fn l45_lg085_a_comment_says_the_language() {
    for (text, expected) in [
        ("a = /* language=SQL */ 'b';", vec!["SQL: b"]),
        (
            "// language=HTML\nconst a = `<b>${c}</b>`;",
            vec!["HTML: <b>${c}</b>"],
        ),
        ("/* language=sql */ db.query(`c`, 'd');", vec!["SQL: c"]),
        (
            "a(/* GraphQL */ `query { b }`);",
            vec!["GraphQL: query { b }"],
        ),
        ("// HTML\na = 'b';", vec![]),
        ("a('language=CSS', 'b');", vec![]),
        ("// language=SQL\n\na = 'b';", vec![]),
        ("/* language=SQL */ a(b); c = 'd';", vec![]),
        ("/* language=Nothing */ a = 'b';", vec![]),
        ("a = /* language=PostgreSQL */ 'b';", vec!["SQL: b"]),
        (
            "a = /* language=Shell Script */ 'ls';",
            vec!["Shell Script: ls"],
        ),
    ] {
        assert_eq!(said(text, &[]), expected, "{text}");
    }
    let text = "a = /* language=CSS prefix=\"a {\" suffix=\"}\" */ 'color: red';";
    let one = &found(text, &[])[0];
    assert_eq!((one.prefix.as_str(), one.suffix.as_str()), ("a {", "}"));
    assert_eq!(one.by, By::Comment(4..text.find(" 'color").unwrap()));
}

/// LG-087: the rules: the tag of a template, the function and the number of its argument, the name that gets the string; a
/// comment comes before them.
#[test]
fn l45_lg087_a_rule_says_the_language() {
    for (rule, text, expected) in [
        (
            "tag sql: SQL",
            "sql`a` + b.sql<C>`d` + sql + `e`",
            vec!["SQL: a", "SQL: d"],
        ),
        (
            "tag styled.*: CSS",
            "styled.div`a`; styled`b`; css`c`;",
            vec!["CSS: a"],
        ),
        (
            "call query: SQL",
            "db.query('a', 'b'); query<T>(`c`);",
            vec!["SQL: a", "SQL: b", "SQL: c"],
        ),
        (
            "call db.query 2: SQL",
            "db.query(f(x, y), 'a', 'b'); query('c', 'd');",
            vec!["SQL: a"],
        ),
        (
            "name *Html: HTML",
            "const pageHtml = 'a'; f({ rowHtml: 'b', html: 'c' });",
            vec!["HTML: a", "HTML: b"],
        ),
        (
            "name html: HTML",
            "let html: string = 'a'; if (html === 'b') {}",
            vec!["HTML: a"],
        ),
        ("name b: SQL", "a ? b : 'c';", vec![]),
        (
            "tag sql: SQL",
            "/* language=HTML */ sql`a`",
            vec!["HTML: a"],
        ),
    ] {
        assert_eq!(said(text, &[rule]), expected, "{rule} in {text}");
    }
    for wrong in [
        "",
        "sql: SQL",
        "tag: SQL",
        "tag a b: SQL",
        "call a 0: SQL",
        "tag a: Nothing",
        "word a: SQL",
    ] {
        assert_eq!(Rule::read(wrong), None, "{wrong}");
    }
    assert!(AT_FIRST.iter().all(|rule| Rule::read(rule).is_some()));
}

/// LG-085: every language has a lexer, and its name is found in any case.
#[test]
fn l45_lg085_the_languages() {
    for language in &LANGUAGES {
        assert!(
            language.lexer == "regexp" || rune_kit::syntax::known(language.lexer),
            "{}",
            language.name
        );
        assert_eq!(Embedded::of(&language.name.to_lowercase()), Some(language));
    }
    assert_eq!(Embedded::of(""), None);
}

/// LG-085: the words of the string have the kinds of its language, the code of `${…}` keeps its own; what stands before the
/// string for the language is not in it.
#[test]
fn l45_lg085_the_pieces_of_a_string() {
    let text = "sql`select * from ${table} where a = 1`";
    let one = &found(text, &["tag sql: SQL"])[0];
    let pieces = pieces_of(text, one);
    let kind = |word: &str| {
        let at = text.find(word).unwrap();
        let found = pieces.iter().find(|(range, _)| range.contains(&at));
        found.map(|(_, kind)| *kind)
    };
    assert_eq!(kind("select"), Some(Some(Syntax::Keyword)));
    assert_eq!(kind("where"), Some(Some(Syntax::Keyword)));
    assert_eq!(kind("1`"), Some(Some(Syntax::Number)));
    assert_eq!((kind("${table"), kind("table")), (None, None));
    let mut at = one.inside.start;
    for (range, _) in &pieces {
        assert!(at <= range.start && range.start < range.end, "{pieces:?}");
        at = range.end;
    }
    assert_eq!(at, one.inside.end);

    let text = "a = /* language=RegExp prefix=\"(\" suffix=\")\" */ 'b+';";
    let pieces = pieces_of(text, &found(text, &[])[0]);
    let start = text.find("b+").unwrap();
    assert_eq!(
        pieces,
        [
            (start..start + 1, None),
            (start + 1..start + 2, Some(Syntax::Function)),
        ]
    );
}

/// LG-086: a string goes into the card without its escapes and comes back with the ones it needs; the code of a template stays
/// as it is.
#[test]
fn l45_lg086_the_text_of_a_string() {
    for (literal, text) in [
        (r"'a \'b\' \\ c\n'", "a 'b' \\ c\n"),
        (r#""a 'b' \"c\"""#, "a 'b' \"c\""),
        ("`a \\` ${b(`c`)} \\\\ d\ne`", "a ` ${b(`c`)} \\ d\ne"),
        (r"`\${a} ${ {b: 1}.b }`", r"\${a} ${ {b: 1}.b }"),
        ("''", ""),
    ] {
        let inside = &literal[1..literal.len() - 1];
        let form = form_of(literal, inside);
        assert_ne!(form, Form::Raw, "{literal}");
        assert_eq!(shown(inside, form), text, "{literal}");
        assert_eq!(written(text, form), inside, "{literal}");
    }
    // An escape that has a shorter way back would change the code: the text stays as it is there.
    for literal in [r"'\u0041'", r"'\d'", "`\\n`", "`a\\\\${b}`"] {
        let inside = &literal[1..literal.len() - 1];
        let form = form_of(literal, inside);
        assert_eq!(shown(inside, form), inside, "{literal}");
        assert_eq!(form, Form::Raw, "{literal}");
    }
    assert_eq!(written("a'b", Form::Quoted('\'')), "a\\'b");
}

/// LG-085: a comment goes before the tag of a template; the name of a module and the value of an attribute get none.
#[test]
fn l45_lg085_where_a_comment_goes() {
    let place = |marked: &str| {
        let caret = marked.find('‸').expect("a caret");
        let text = marked.replace('‸', "");
        let structure = Structure::of("typescriptreact", &text);
        string_at(&structure, &text, caret).map(|(_, before)| before)
    };
    assert_eq!(place("a = '‸b'"), Some(4));
    assert_eq!(place("a = b.sql`‸c`"), Some(4));
    assert_eq!(place("a = `b${‸c}`"), None);
    assert_eq!(place("import a from '‸b'"), None);
    assert_eq!(place("a = <b c=\"‸d\" />"), None);
    assert_eq!(place("a‸ = 'b'"), None);
}

fn titles(s: &State) -> Vec<String> {
    let pick = s.editor.language.tools.pick();
    let rows = pick.map(|pick| pick.rows.iter().map(|(title, _)| title.clone()));
    rows.map(Iterator::collect).unwrap_or_default()
}

fn choose(rt: &mut Runtime<State>, title: &str) {
    press_keys(rt, "alt-enter");
    wait_until(rt, "the list", |s| !titles(s).is_empty());
    settle(rt, 1);
    let all = titles(&rt.state);
    let at = all.iter().position(|row| row == title);
    for _ in 0..at.unwrap_or_else(|| panic!("{title}: {all:?}")) {
        press_keys(rt, "down");
    }
    press_keys(rt, "enter");
    settle(rt, 3);
}

fn text(s: &State) -> String {
    s.editor.front().unwrap().edit.text.as_str().to_owned()
}

fn colored(s: &State) -> usize {
    highlights(s, s.editor.front().unwrap()).len()
}

/// LG-085, LG-086: a language from the list of ⌥⏎, its colors, the text in the card and back, the comment goes; each of them is
/// one step of undo.
#[test]
fn l45_lg085_lg086_a_string_gets_a_language() {
    let before = "const a = 'select \\'b\\'';\n";
    let (_project, mut rt, _language) = window(before, Answers::default());
    put_caret(&mut rt, before.find("select").unwrap());
    choose(&mut rt, "Inject Language or Reference…");
    wait_until(&mut rt, "the languages", |s| {
        s.editor.parts.menu.open.is_some()
    });
    settle(&mut rt, 1);
    assert_eq!(colored(&rt.state), 0);
    let sql = LANGUAGES.iter().position(|it| it.name == "SQL").unwrap();
    for _ in 0..sql {
        press_keys(&mut rt, "down");
    }
    press_keys(&mut rt, "enter");
    let with_sql = "const a = /* language=SQL */ 'select \\'b\\'';\n";
    wait_until(&mut rt, "the comment", |s| text(s) == with_sql);
    wait_until(&mut rt, "the colors", |s| colored(s) > 0);

    choose(&mut rt, "Edit SQL Fragment");
    wait_until(&mut rt, "the card", |s| {
        s.editor.parts.injected.card.is_some()
    });
    settle(&mut rt, 1);
    let card = rt.state.editor.parts.injected.card.as_ref();
    assert_eq!(card.expect("the card").field.text.as_str(), "select 'b'");
    assert!(rt.find(FIELD).is_some());
    rt.update(|s, _| {
        let card = s.editor.parts.injected.card.as_mut().unwrap();
        let end = card.field.text.len();
        card.field.set_caret(end);
    });
    type_text(&mut rt, "\\");
    press_keys(&mut rt, "cmd-enter");
    settle(&mut rt, 2);
    assert_eq!(
        text(&rt.state),
        "const a = /* language=SQL */ 'select \\'b\\'\\\\';\n"
    );
    assert!(rt.find(CARD).is_none());
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(text(&rt.state), with_sql);

    put_caret(&mut rt, with_sql.find("select").unwrap());
    choose(&mut rt, "Uninject SQL");
    wait_until(&mut rt, "no comment", |s| text(s) == before);
    wait_until(&mut rt, "no colors", |s| colored(s) == 0);
}

/// LG-087: the rules of the settings color the strings; without them there are no colors.
#[test]
fn l45_lg087_the_rules_of_the_settings() {
    let code = "const a = run('select 1');\n";
    let key = RULES.strip_prefix("editor.").unwrap();
    let rules = format!("[editor]\n{key} = [\"call run: SQL\", \"nonsense\"]\n");
    let project = TestProject::new().settings(&rules);
    let (_project, mut rt, _language) = window_of(project, code, Answers::default());
    wait_until(&mut rt, "the colors", |s| colored(s) > 0);
    let (_project, mut rt, _language) = window(code, Answers::default());
    settle(&mut rt, 5);
    assert_eq!(colored(&rt.state), 0);
}

/// L28, LG-084: the style of a component that is made by a call, whatever its arguments and its types are, and of the other
/// helpers, by the rules that are there at first.
#[test]
fn l28_lg084_the_styles_of_components() {
    for (text, expected) in [
        ("a = styled(Button)`b`;", vec!["CSS: b"]),
        ("a = styled(Button)<Props>`b`;", vec!["CSS: b"]),
        ("a = styled(Button).attrs({ b: ')' })`c`;", vec!["CSS: c"]),
        (
            "a = styled(Button)\n  .attrs<P>((p) => ({ b: p }))`c`;",
            vec!["CSS: c"],
        ),
        ("a = styled.div.attrs({ b: 1 })`c`;", vec!["CSS: c"]),
        (
            "a = keyframes`b`; c = createGlobalStyle`d`;",
            vec!["CSS: b", "CSS: d"],
        ),
        ("a = other(Button)`b`; (c)`d`; styled(e) + `f`;", vec![]),
    ] {
        assert_eq!(said(text, &AT_FIRST), expected, "{text}");
    }
}

/// L28, LG-084: a query needs no tag; the comment and the other rules come first, and a rule that is taken out of the
/// setting is off.
#[test]
fn l28_lg084_a_query_needs_no_tag() {
    let sql = "db.query(`SELECT id FROM users WHERE id = ${id}`, 'Select a file from here');";
    let expected = ["SQL: SELECT id FROM users WHERE id = ${id}"];
    assert_eq!(said(sql, &AT_FIRST), expected);
    let without = AT_FIRST.iter().filter(|rule| !rule.starts_with("text"));
    assert!(said(sql, &without.copied().collect::<Vec<_>>()).is_empty());
    let graphql = "const user = `\n  query User { id }\n`;";
    assert_eq!(
        said(graphql, &AT_FIRST),
        ["GraphQL: \n  query User { id }\n"]
    );
    let marked = "a = /* language=HTML */ 'SELECT a FROM b';";
    assert_eq!(said(marked, &AT_FIRST), ["HTML: SELECT a FROM b"]);
    for wrong in ["text a: SQL", "text: SQL", "text query 1: SQL"] {
        assert_eq!(Rule::read(wrong), None, "{wrong}");
    }
}

/// L28, LG-084: the declarations of a component have no braces around them and the colors they have in a sheet; what is a
/// sheet itself is read as it stands.
#[test]
fn l28_lg084_bare_declarations_have_the_colors_of_a_sheet() {
    let sheet = "a { color: red; }";
    let at = sheet.find("color").unwrap();
    let kinds = crate::editor::code::tokens("css", sheet).into_iter();
    let in_a_sheet = kinds
        .filter(|(range, _)| range.contains(&at))
        .map(|(_, kind)| kind)
        .next();
    assert!(in_a_sheet.is_some(), "a property has a color");
    for text in [
        "styled.div`color: red;`",
        "css`\n  ${mixin};\n  color: ${(p) => p.color};\n  &:hover { top: 1px; }\n`",
    ] {
        let one = &found(text, &AT_FIRST)[0];
        assert_eq!((one.prefix.as_str(), one.suffix.as_str()), ("a {", "}"));
        let at = text.find("color").unwrap();
        let pieces = pieces_of(text, one);
        let piece = pieces.iter().find(|(range, _)| range.contains(&at));
        assert_eq!(piece.map(|(_, kind)| *kind), Some(in_a_sheet), "{text}");
        assert_eq!(pieces.first().unwrap().0.start, one.inside.start);
        assert_eq!(pieces.last().unwrap().0.end, one.inside.end);
    }
    for text in [
        "createGlobalStyle`body { color: red; }`",
        "keyframes`from { top: 0 } to { top: 1px }`",
        "css`--a: 1;`",
        "sql`a: b`",
    ] {
        assert_eq!(found(text, &AT_FIRST)[0].prefix, "", "{text}");
    }
}
