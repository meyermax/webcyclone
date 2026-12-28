//! The guest on the machine, with the grammar of JSON the test modules are built from.

use super::*;

const QUERY: &str = r#"
(string) @string
(number) @number
(pair key: (string) @property)
[(true) (false)] @boolean
(null) @constant.builtin
"#;

fn started(query: &str) -> Grammar {
    started_with(Queries {
        highlights: query.to_owned(),
        ..Queries::default()
    })
}

fn started_with(queries: Queries) -> Grammar {
    let mut grammar = Grammar::new(tree_sitter_json::LANGUAGE.into());
    let (kind, _) = grammar.start(&queries);
    assert_eq!(kind, protocol::STARTED);
    grammar
}

/// The runs of an answer as `(start, end, names)`.
fn runs(grammar: &Grammar, colours: &Colours) -> Vec<(usize, usize, Vec<String>)> {
    let names = grammar.highlights.as_ref().unwrap().capture_names();
    let name = |list: u32| {
        let list = &colours.lists[list as usize];
        list.iter()
            .map(|&capture| names[capture as usize].to_owned())
            .collect()
    };
    colours
        .runs
        .iter()
        .map(|&(start, end, list)| (start, end, name(list)))
        .collect()
}

fn colour(grammar: &Grammar, text: &str, regions: Vec<Range<usize>>) -> Colours {
    let tree = grammar.tree.as_ref().unwrap();
    Colours::of(
        grammar.highlights.as_ref().unwrap(),
        tree,
        text.as_bytes(),
        regions,
    )
}

/// PL-11: a key of a pair is a string and a property; the cursor finds the pair first, and the later capture of
/// the same node takes the name of the one before it, as in the editor, so the key is a property.
#[test]
fn pl11_a_text_is_coloured_in_runs_that_do_not_overlap() {
    let mut grammar = started(QUERY);
    let text = r#"{"a": 1, "b": [true, null, "x\n"]}"#;
    let (kind, _) = grammar.parse(&[], text.as_bytes());
    assert_eq!(kind, protocol::COLOURED);
    let colours = colour(&grammar, text, std::iter::once(0..text.len()).collect());
    let runs = runs(&grammar, &colours);
    let at = |needle: &str| text.find(needle).unwrap();
    assert_eq!(
        runs[0],
        (
            at("\"a\""),
            at("\"a\"") + 3,
            vec!["property".to_owned(), "property".to_owned()]
        )
    );
    assert!(runs.contains(&(at("1"), at("1") + 1, vec!["number".to_owned()])));
    assert!(runs.contains(&(at("true"), at("true") + 4, vec!["boolean".to_owned()])));
    assert!(runs.contains(&(
        at("null"),
        at("null") + 4,
        vec!["constant.builtin".to_owned()]
    )));
    for pair in runs.windows(2) {
        assert!(pair[0].1 <= pair[1].0, "{pair:?}");
    }
}

/// PL-11: the predicates of a query are checked in the guest, with their negations.
#[test]
fn pl11_the_predicates_of_a_query_are_checked() {
    let query = r#"
((string (string_content) @keyword) (#any-of? @keyword "name" "version"))
((string (string_content) @constant) (#match? @constant "^[A-Z_]+$"))
((string (string_content) @label) (#not-match? @label "^[A-Za-z_]+$"))
((string (string_content) @tag) (#eq? @tag "id"))
((number) @number (#not-eq? @number "0"))
((string (string_content) @type) (#not-any-of? @type "name" "version" "id" "MAX" "x y"))
"#;
    let mut grammar = started(query);
    let text = r#"{"name": 0, "version": 1, "MAX": "id", "x y": 2}"#;
    grammar.parse(&[], text.as_bytes());
    let colours = colour(&grammar, text, std::iter::once(0..text.len()).collect());
    let named = |word: &str| -> Vec<String> {
        let start = text.find(&format!("\"{word}\"")).unwrap() + 1;
        let runs = runs(&grammar, &colours);
        let run = runs
            .iter()
            .find(|run| run.0 == start)
            .unwrap_or_else(|| panic!("no run at {word}"));
        assert_eq!(run.1, start + word.len(), "{word}");
        run.2.clone()
    };
    assert_eq!(named("name"), ["keyword"]);
    assert_eq!(named("version"), ["keyword"]);
    assert_eq!(named("MAX"), ["constant"]);
    assert_eq!(named("id"), ["tag"]);
    assert_eq!(named("x y"), ["label"]);
    let runs = runs(&grammar, &colours);
    let numbers: Vec<_> = runs.iter().filter(|run| run.2 == ["number"]).collect();
    assert_eq!(numbers.len(), 2, "0 is not a number by #not-eq?: {runs:?}");
}

/// PL-11: after an edit only what changed is coloured again, and the runs are the ones of the whole new text.
#[test]
fn pl11_an_edit_colours_again_what_changed_as_a_new_text_would() {
    let mut grammar = started(QUERY);
    let line = |n: usize| format!("  \"key{n}\": [{n}, true, \"value {n}\", null],\n");
    let mut text = String::from("{\n");
    for n in 0..2000 {
        text.push_str(&line(n));
    }
    text.push_str("  \"end\": 0\n}\n");
    grammar.parse(&[], text.as_bytes());
    let mut ours = runs(
        &grammar,
        &colour(&grammar, &text, std::iter::once(0..text.len()).collect()),
    );

    // A quote in the middle opens a string up to the next one: the structure changes there.
    let at = text.find("\"value 1000\"").unwrap();
    let row = text[..at].matches('\n').count() as u32;
    let column = (at - text[..at].rfind('\n').unwrap() - 1) as u32;
    let mut new = text.clone();
    new.insert(at, '"');
    let edit = Edit {
        start_byte: at as u32,
        old_end_byte: at as u32,
        new_end_byte: at as u32 + 1,
        start: (row, column),
        old_end: (row, column),
        new_end: (row, column + 1),
    };
    let (kind, payload) = grammar.parse(&[edit], new.as_bytes());
    assert_eq!(kind, protocol::COLOURED);
    let regions = read_regions(&payload);
    assert!(!regions.is_empty());
    let whole: usize = regions.iter().map(|region| region.len()).sum();
    assert!(whole < new.len() / 10, "only near the edit: {regions:?}");

    // The runs before move by the edit; the ones in the regions are replaced.
    let moved = |offset: usize| if offset >= at { offset + 1 } else { offset };
    ours = ours
        .into_iter()
        .map(|(start, end, names)| (moved(start), moved(end), names))
        .collect();
    let fresh = colour(&grammar, &new, regions.clone());
    ours.retain(|run| {
        !regions
            .iter()
            .any(|region| run.0 < region.end && run.1 > region.start)
    });
    ours.extend(runs(&grammar, &fresh));
    ours.sort_by_key(|run| run.0);

    let mut whole = started(QUERY);
    whole.parse(&[], new.as_bytes());
    let expected = runs(
        &whole,
        &colour(&whole, &new, std::iter::once(0..new.len()).collect()),
    );
    assert_eq!(ours.len(), expected.len());
    assert_eq!(ours, expected);
}

/// The regions of a `coloured` answer.
fn read_regions(payload: &[u8]) -> Vec<Range<usize>> {
    let number = |at: usize| u32::from_le_bytes(payload[at..at + 4].try_into().unwrap()) as usize;
    (0..number(0))
        .map(|index| number(4 + index * 8)..number(8 + index * 8))
        .collect()
}

/// PL-11: a query that does not compile is told with its place.
#[test]
fn pl11_a_query_with_an_error_says_where() {
    let wrong = || Some("(string) @string\n(nothing) @x\n".to_owned());
    let queries = |at: u32| Queries {
        highlights: wrong().filter(|_| at == 0).unwrap_or_default(),
        folds: wrong().filter(|_| at == 1),
        structure: wrong().filter(|_| at == 2),
        injections: wrong().filter(|_| at == 3),
    };
    for query in 0..4 {
        let mut grammar = Grammar::new(tree_sitter_json::LANGUAGE.into());
        let (kind, payload) = grammar.start(&queries(query));
        assert_eq!(kind, protocol::INVALID_QUERY);
        let number = |at: usize| u32::from_le_bytes(payload[at..at + 4].try_into().unwrap());
        assert_eq!((number(0), number(4), number(8)), (query, 1, 1));
    }
}

/// PL-11: the queries of `tags.scm` and `injections.scm`: what a text declares, the wider first, and its pieces in other
/// languages, named by the query or by a word of the text. They are of the text of the last parse.
#[test]
fn pl11_a_look_says_the_declarations_and_the_pieces() {
    let mut grammar = started_with(Queries {
        highlights: QUERY.to_owned(),
        structure: Some(
            "(pair key: (string (string_content) @name) value: (object)) @definition.class\n\
             (pair key: (string (string_content) @name)) @definition.field\n\
             (array) @definition.list\n"
                .to_owned(),
        ),
        injections: Some(
            "((pair key: (string (string_content) @_key) value: (string (string_content) @injection.content))\n \
             (#eq? @_key \"query\") (#set! injection.language \"sql\"))\n\
             (array . (string (string_content) @injection.language) (string (string_content) @injection.content))\n"
                .to_owned(),
        ),
        ..Queries::default()
    });
    assert_eq!(grammar.look().0, protocol::FAILED, "before a text");
    let text = r#"{"a": {"query": "select 1"}, "b": ["css", "x {}"], "c": 1}"#;
    grammar.parse(&[], b"{}");
    let answer = grammar.answer(Request::Parse {
        edits: Vec::new(),
        text: text.as_bytes().to_vec(),
    });
    assert_eq!(answer.0, protocol::COLOURED);
    assert_eq!(grammar.look().0, protocol::LOOKED);
    let tree = grammar.tree.as_ref().unwrap();
    let query = grammar.structure.as_ref().unwrap();
    let symbols = looks::symbols(query, tree, &grammar.text).into_iter();
    let symbols: Vec<_> = symbols
        .map(|symbol| {
            let kind = query.capture_names()[symbol.capture as usize];
            (kind, &text[symbol.name], &text[symbol.range])
        })
        .collect();
    let expected = [
        ("definition.class", "a", r#""a": {"query": "select 1"}"#),
        ("definition.field", "query", r#""query": "select 1""#),
        ("definition.field", "b", r#""b": ["css", "x {}"]"#),
        ("definition.field", "c", r#""c": 1"#),
    ];
    assert_eq!(symbols, expected);
    let query = grammar.injections.as_ref().unwrap();
    let pieces = looks::pieces(query, tree, &grammar.text).into_iter();
    let pieces: Vec<_> = pieces
        .map(|piece| (piece.language, &text[piece.range]))
        .collect();
    let expected = [("sql".to_owned(), "select 1"), ("css".to_owned(), "x {}")];
    assert_eq!(pieces, expected);
}

/// PL-11: a host of the version 1 sends no more than the two queries it knows.
#[test]
fn pl11_the_start_of_the_version_1_is_read() {
    let mut writer = Writer::default();
    writer.u32(1);
    writer.bytes(b"(string) @string");
    writer.u32(1);
    writer.bytes(b"(object) @fold");
    let mut bytes = Vec::new();
    protocol::write_answer(&mut bytes, protocol::START, &writer.0).unwrap();
    let read = |bytes: &[u8]| match protocol::read_request(&mut &*bytes) {
        Ok(Some(Request::Start { queries, .. })) => queries,
        _ => panic!("no start"),
    };
    let mut expected = Queries {
        highlights: "(string) @string".to_owned(),
        folds: Some("(object) @fold".to_owned()),
        ..Queries::default()
    };
    assert_eq!(read(&bytes), expected);
    writer.u32(0);
    writer.u32(1);
    writer.bytes(b"(string) @injection.content");
    bytes.clear();
    protocol::write_answer(&mut bytes, protocol::START, &writer.0).unwrap();
    expected.injections = Some("(string) @injection.content".to_owned());
    assert_eq!(read(&bytes), expected);
}

/// PL-11: the lines that fold are the nodes of the query over three lines or more.
#[test]
fn pl11_folds_are_the_nodes_of_their_query() {
    let mut grammar = started_with(Queries {
        highlights: QUERY.to_owned(),
        folds: Some("(object) @fold (array) @fold (document) @fold".to_owned()),
        ..Queries::default()
    });
    let text = "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": [1, 2]\n}\n";
    grammar.parse(&[], text.as_bytes());
    let folds = colours::folds(
        grammar.folds.as_ref().unwrap(),
        grammar.tree.as_ref().unwrap(),
        text.as_bytes(),
        std::slice::from_ref(&(0..text.len())),
    );
    // The document ends with its line feed, at the start of a line that it does not have.
    assert_eq!(folds, [(0, 6), (1, 4)]);
}

#[test]
fn pl11_ranges_grow_to_whole_lines_and_join() {
    let text = b"ab\ncd\nef\n";
    let one = |range: Range<usize>| vec![range];
    assert_eq!(lines(one(4..4), text), one(3..6));
    assert_eq!(lines(vec![0..1, 4..5], text), one(0..6));
    assert_eq!(lines(one(7..9), text), one(6..9));
}

/// PL-11: an edit that changes no structure — a word in a string — is coloured again: a predicate may say
/// otherwise of the new text.
#[test]
fn pl11_an_edit_inside_a_token_is_coloured_again_for_the_predicates() {
    let mut grammar = started(r#"((string (string_content) @keyword) (#eq? @keyword "on"))"#);
    let text = "{\"a\": \"of\"}\n";
    grammar.parse(&[], text.as_bytes());
    let at = text.find("of").unwrap() + 1;
    let new = text.replacen("of", "on", 1);
    let edit = Edit {
        start_byte: at as u32,
        old_end_byte: at as u32 + 1,
        new_end_byte: at as u32 + 1,
        start: (0, at as u32),
        old_end: (0, at as u32 + 1),
        new_end: (0, at as u32 + 1),
    };
    let (kind, payload) = grammar.parse(&[edit], new.as_bytes());
    assert_eq!(kind, protocol::COLOURED);
    let regions = read_regions(&payload);
    assert!(
        regions.iter().any(|region| region.contains(&at)),
        "{regions:?}"
    );
    let colours = colour(&grammar, &new, regions);
    let runs = runs(&grammar, &colours);
    assert_eq!(runs, [(at - 1, at + 1, vec!["keyword".to_owned()])]);
}

/// PL-11: of two captures that start together, the one the cursor finds later wins, as in the editor: the
/// pattern of the pair comes first, the one of its key after it.
#[test]
fn pl11_of_two_captures_that_start_together_the_later_one_wins() {
    let mut grammar = started("(pair) @outer\n(pair key: (string) @inner)\n");
    let text = r#"{"k": 1}"#;
    grammar.parse(&[], text.as_bytes());
    let colours = colour(&grammar, text, std::iter::once(0..text.len()).collect());
    let runs = runs(&grammar, &colours);
    let key = text.find("\"k\"").unwrap();
    assert_eq!(
        runs[0],
        (key, key + 3, vec!["outer".to_owned(), "inner".to_owned()])
    );
    assert_eq!(
        runs[1],
        (key + 3, text.find('}').unwrap(), vec!["outer".to_owned()])
    );
}
