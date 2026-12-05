//! A real grammar colours a text in the host: whole, after an edit, with the predicates of its query, with an
//! external scanner; a query with an error is told at its place.

use webcyclone_plugin_host::grammar::GrammarState;

use super::*;

/// The query of the tests, like the one of the editor for JSON.
pub(crate) const JSON: &str = r#"
(comment) @comment
(string) @string
(escape_sequence) @string.escape
(number) @number
(pair key: (string) @property)
[(true) (false)] @boolean
(null) @constant.builtin
["," ":" "{" "}" "[" "]"] @punctuation
"#;

/// PL-11: the module of the grammar of JSON colours a text of thousands of lines whole: every token has the
/// captures of the query.
#[test]
fn pl11_a_grammar_of_a_plugin_colours_a_text_in_wasm() {
    let host = host(limits());
    let fixture = fixture(&host, "json.wasm", JSON, None);
    let session = fixture.grammar.open();
    let text = big_json(3000);
    let colours = colour(&session, Vec::new(), &text).expect("the colours");
    let whole = 0..text.len();
    assert_eq!(colours.regions, vec![whole], "a new text is coloured whole");
    assert_eq!(fixture.grammar.state(), GrammarState::Ready);
    let painted = Painted::of(&colours);
    let at = |needle: &str| text.find(needle).expect(needle);
    let names = |offset: usize| painted.at(offset);
    assert_eq!(names(at("\"key1500\"") + 2), ["property", "property"]);
    assert_eq!(names(at("1500,")), ["number"]);
    assert_eq!(names(at("true")), ["boolean"]);
    assert_eq!(names(at("null")), ["constant.builtin"]);
    assert_eq!(
        names(at("\\u00e9")),
        ["string", "string.escape"],
        "the escape wins inside the string"
    );
    assert_eq!(names(at("\"value 7")), ["string"]);
    assert_eq!(names(at(":")), ["punctuation"]);
    assert_eq!(
        names(at("\n  \"key2")),
        Vec::<String>::new(),
        "a line break has no colour"
    );
    assert!(painted.0.len() > 3000 * 10, "{} runs", painted.0.len());
    drop(session);
}

/// PL-11, AR-4: an edit in the middle of a large text: the module parses with the tree it had and colours only
/// what changed; the runs moved by the edit and replaced in the regions are the ones of the new text coloured
/// whole by a new instance.
#[test]
fn pl11_an_edit_in_the_middle_of_a_large_text_colours_what_changed() {
    let host = host(limits());
    let fixture = fixture(&host, "json.wasm", JSON, None);
    let session = fixture.grammar.open();
    let text = big_json(5000);
    let mut painted = Painted::of(&colour(&session, Vec::new(), &text).expect("the colours"));

    // A quote opens a string up to the next one; a key becomes a value: the structure changes near it.
    let mut current = text.clone();
    for (needle, inserted) in [
        ("\"value 2500", "\""),
        ("\"key2400\"", "x"),
        ("[2600,", "\n\n"),
    ] {
        let at = current.find(needle).expect(needle);
        let edit = insertion(&current, at, inserted);
        current.insert_str(at, inserted);
        let colours = colour(&session, vec![edit], &current).expect("the colours after the edit");
        let coloured: usize = colours.regions.iter().map(|region| region.len()).sum();
        assert!(
            coloured < current.len() / 20,
            "only near the edit: {:?} of {}",
            colours.regions,
            current.len()
        );
        painted.moved(&edit);
        painted.take(&colours);
    }

    let fresh = fixture.grammar.open();
    let whole =
        Painted::of(&colour(&fresh, Vec::new(), &current).expect("the colours of the new text"));
    assert_eq!(painted.0.len(), whole.0.len());
    assert!(
        painted == whole,
        "the runs after the edits are the ones of the text coloured whole"
    );
}

/// PL-11: the predicates of a query are checked in the module, with their negations: without them the query
/// captures every string and every number.
#[test]
fn pl11_the_predicates_of_a_query_are_checked_in_the_module() {
    let query = r#"
((string (string_content) @keyword) (#any-of? @keyword "name" "version"))
((string (string_content) @constant) (#match? @constant "^[A-Z_]+$"))
((string (string_content) @label) (#not-match? @label "^[A-Za-z_]+$"))
((string (string_content) @tag) (#eq? @tag "id"))
((number) @number (#not-eq? @number "0"))
((string (string_content) @type) (#not-any-of? @type "name" "version" "id" "MAX" "x y"))
"#;
    let host = host(limits());
    let fixture = fixture(&host, "json.wasm", query, None);
    let session = fixture.grammar.open();
    let text = r#"{"name": 0, "version": 1, "MAX": "id", "x y": 2, "other": 3}"#;
    let painted = Painted::of(&colour(&session, Vec::new(), text).expect("the colours"));
    let named = |word: &str| painted.at(text.find(&format!("\"{word}\"")).expect(word) + 1);
    assert_eq!(named("name"), ["keyword"]);
    assert_eq!(named("version"), ["keyword"]);
    assert_eq!(named("MAX"), ["constant"]);
    assert_eq!(named("id"), ["tag"]);
    assert_eq!(named("x y"), ["label"]);
    assert_eq!(named("other"), ["type"]);
    assert_eq!(
        painted.at(text.find(": 0").unwrap() + 2),
        Vec::<String>::new(),
        "#not-eq? 0"
    );
    assert_eq!(painted.at(text.find(": 1").unwrap() + 2), ["number"]);

    // The same patterns without their predicates capture more: every string five times, every number.
    let bare = query
        .lines()
        .map(|line| match line.find(" (#") {
            Some(at) => format!("{})", &line[..at]),
            None => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let without = fixture_with_query(&host, &bare);
    let session = without.grammar.open();
    let all = Painted::of(&colour(&session, Vec::new(), text).expect("the colours"));
    assert_eq!(
        all.at(text.find("\"name\"").unwrap() + 1).len(),
        5,
        "{:?}",
        all.0
    );
    assert_eq!(all.at(text.find(": 0").unwrap() + 2), ["number"]);
}

fn fixture_with_query(host: &GrammarHost, query: &str) -> Fixture {
    fixture(host, "json.wasm", query, None)
}

/// PL-11, AG-6: a query that does not compile is told once, with its file and its line; the grammar is broken:
/// no instance is made for the next document.
#[test]
fn pl11_a_query_with_an_error_is_told_at_its_place() {
    let host = host(limits());
    let fixture = fixture(
        &host,
        "json.wasm",
        "(string) @string\n\n  (nothing) @x\n",
        None,
    );
    let session = fixture.grammar.open();
    let error = colour(&session, Vec::new(), "{}").expect_err("an error");
    assert_eq!(error.code, "grammar.invalid-query");
    assert_eq!(
        error.place,
        "plugin acme.data, language data, grammar/highlights.scm"
    );
    let source = error.source.as_ref().expect("a place in the query");
    assert_eq!(source.path, "grammar/highlights.scm");
    assert_eq!((source.position.line, source.position.character), (2, 3));
    assert!(matches!(
        fixture.grammar.state(),
        GrammarState::Failed { broken: true, .. }
    ));
    let made = host.made();
    let again = fixture.grammar.open();
    let error = colour(&again, Vec::new(), "{}").expect_err("the same error");
    assert_eq!(error.code, "grammar.invalid-query");
    assert_eq!(host.made(), made, "no new instance for a broken grammar");
    assert_eq!(fixture.told.lock().unwrap().len(), 1, "told once");
}

/// PL-11: the query of folds gives the lines that fold, by the rule of the editor: three lines or more.
#[test]
fn pl11_the_folds_of_a_grammar_are_the_nodes_of_its_query() {
    let host = host(limits());
    let fixture = fixture(
        &host,
        "json.wasm",
        JSON,
        Some("(object) @fold\n(array) @fold\n"),
    );
    let session = fixture.grammar.open();
    let text = "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": [1, 2]\n}\n";
    let colours = colour(&session, Vec::new(), text).expect("the colours");
    assert_eq!(colours.folds, Some(vec![(0, 6), (1, 4)]));
}

/// PL-11: the grammar of CSS has an external scanner of its author, in C: it runs in the module too.
#[test]
fn pl11_a_grammar_with_an_external_scanner_colours_in_wasm() {
    let query = r#"
(comment) @comment
(tag_name) @tag
(class_name) @property
(property_name) @property
(plain_value) @string
(integer_value) @number
(unit) @type
(descendant_selector) @selector
"#;
    let host = host(limits());
    let fixture = fixture(&host, "css.wasm", query, None);
    let session = fixture.grammar.open();
    let text = "/* a comment */\nnav a.link {\n  margin: 10px auto;\n}\n";
    let painted = Painted::of(&colour(&session, Vec::new(), text).expect("the colours"));
    let at = |needle: &str| text.find(needle).expect(needle);
    assert_eq!(painted.at(at("a comment")), ["comment"]);
    assert_eq!(painted.at(at("link")), ["selector", "property"]);
    assert_eq!(painted.at(at("margin")), ["property"]);
    assert_eq!(painted.at(at("10px")), ["number"]);
    assert_eq!(painted.at(at("px")), ["number", "type"]);
    assert_eq!(painted.at(at("auto")), ["string"]);
}
