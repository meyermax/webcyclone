//! What a grammar says of a whole text once it rests: its declarations and its pieces in other languages, by the queries
//! that the published grammars have as `tags.scm` and `injections.scm` (PL-11, docs/decisions/0215).

use webcyclone_plugin_host::grammar::Look;

use super::{colours::JSON, *};

const STRUCTURE: &str = "(pair key: (string (string_content) @name) value: (object)) @definition.class\n\
                         (pair key: (string (string_content) @name)) @definition.field\n";
const INJECTIONS: &str = "((pair key: (string (string_content) @_key) value: (string (string_content) @injection.content))\n \
                          (#eq? @_key \"query\") (#set! injection.language \"sql\"))\n";
const TEXT: &str = "{\"a\": {\"query\": \"select 1\"}, \"é\": 2}\n";

/// A grammar of JSON with the two queries, and a session of it.
fn looking(host: &GrammarHost, structure: &str) -> (Fixture, GrammarSession) {
    let folder = tempfile::tempdir().expect("a folder");
    let file = |name: &str| folder.path().join("grammar").join(name);
    std::fs::create_dir_all(folder.path().join("grammar")).expect("a folder of the grammar");
    std::fs::copy(modules().join("json.wasm"), file("module.wasm")).expect("the module");
    std::fs::write(file("highlights.scm"), JSON).expect("the query");
    std::fs::write(file("structure.scm"), structure).expect("the structure");
    std::fs::write(file("injections.scm"), INJECTIONS).expect("the injections");
    let fixture = fixture_with(host, folder, |files| {
        files.structure = Some("grammar/structure.scm".to_owned());
        files.injections = Some("grammar/injections.scm".to_owned());
    });
    let session = fixture.grammar.open();
    (fixture, session)
}

fn look(session: &GrammarSession) -> Result<Look, ApiError> {
    waited(&session.look())
}

/// PL-11: a look is about the text that was coloured last, also after an edit, and a text is coloured after it as before.
#[test]
fn pl11_a_look_is_about_the_last_text() {
    let host = host(limits());
    let (_fixture, session) = looking(&host, STRUCTURE);
    assert!(session.looks());
    colour(&session, Vec::new(), TEXT).expect("the colours");
    let of = |text: &str, look: &Look| {
        let symbols = look.symbols.iter().flatten();
        let symbols = symbols.map(|one| format!("{} {}", one.kind, &text[one.name.clone()]));
        let pieces = look.pieces.iter().flatten();
        let pieces = pieces.map(|one| format!("{} {}", one.language, &text[one.range.clone()]));
        (symbols.collect::<Vec<_>>(), pieces.collect::<Vec<_>>())
    };
    let found = of(TEXT, &look(&session).expect("a look"));
    let symbols = [
        "definition.class a",
        "definition.field query",
        "definition.field é",
    ];
    assert_eq!(found.0, symbols);
    assert_eq!(found.1, ["sql select 1"]);

    let at = TEXT.find("select").unwrap();
    let edit = insertion(TEXT, at, "un");
    let edited = format!("{}un{}", &TEXT[..at], &TEXT[at..]);
    colour(&session, vec![edit], &edited).expect("the colours after the edit");
    let found = of(&edited, &look(&session).expect("a look"));
    assert_eq!(found.1, ["sql unselect 1"]);
    colour(&session, Vec::new(), "{}").expect("the colours of a new text");
    assert_eq!(of("{}", &look(&session).unwrap()), (Vec::new(), Vec::new()));
}

/// PL-11: an error in one of the two queries is told at its place, in its file.
#[test]
fn pl11_a_wrong_query_of_the_structure_is_told_in_its_file() {
    let host = host(limits());
    let (fixture, session) = looking(&host, "(pair) @definition\n(nothing) @name\n");
    let error = colour(&session, Vec::new(), TEXT).expect_err("a wrong query");
    assert_eq!(error.code, "grammar.invalid-query");
    let source = error.source.expect("a place");
    assert_eq!(source.path, "grammar/structure.scm");
    assert_eq!((source.position.line, source.position.character), (1, 1));
    assert!(look(&session).is_err(), "it has ended");
    assert_eq!(fixture.told.lock().unwrap().len(), 1);
}

/// PL-11: a grammar without the two queries has nothing to say, and is not asked.
#[test]
fn pl11_a_grammar_without_the_queries_does_not_look() {
    let host = host(limits());
    let fixture = fixture(&host, "json.wasm", JSON, None);
    let session = fixture.grammar.open();
    assert!(!session.looks());
    assert_eq!(look(&session).unwrap(), Look::default());
}
