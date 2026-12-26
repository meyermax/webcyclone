//! The schemas over files of JSON (L3).

use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::{
    super::{Tree, json as reader},
    *,
};

/// The regular expressions of the tests: the beginning `^name`, the whole `^name$` and a part.
fn matches(pattern: &str, text: &str) -> Option<bool> {
    let (is_start, rest) = match pattern.strip_prefix('^') {
        Some(rest) => (true, rest),
        None => (false, pattern),
    };
    Some(match (is_start, rest.strip_suffix('$')) {
        _ if pattern == "(" => return None,
        (true, Some(whole)) => text == whole,
        (true, None) => text.starts_with(rest),
        (false, Some(end)) => text.ends_with(end),
        (false, None) => text.contains(rest),
    })
}

const HERE: &str = "https://schemas.test/a.json";

fn library(schema: Json) -> Library {
    let mut library = Library::default();
    library.add(HERE, Arc::new(schema));
    library
}

fn tree(text: &str) -> Tree {
    reader::parse(text, true).tree
}

fn described<T>(library: &Library, text: &str, look: impl FnOnce(&Described<'_>, &Tree) -> T) -> T {
    let tree = tree(text);
    let described = Described::new(library, HERE, &tree, matches).expect("the schema");
    look(&described, &tree)
}

/// What is wrong in a text, with the pieces that are marked.
fn flaws(schema: &Json, text: &str) -> Vec<(String, What)> {
    described(&library(schema.clone()), text, |described, tree| {
        let flaws = described.flaws().into_iter();
        flaws
            .map(|flaw| (text[flaw.range(tree)].to_owned(), flaw.what))
            .collect()
    })
}

fn texts(list: &[&str]) -> Vec<String> {
    list.iter().map(|one| (*one).to_owned()).collect()
}

/// LG-062: the measures of the values, one by one.
#[test]
fn l3_lg062_a_value_is_measured() {
    for (schema, right, wrong, what) in [
        (
            json!({"type": "string"}),
            "\"a\"",
            "1",
            What::Type(texts(&["string"])),
        ),
        (
            json!({"type": ["string", "null"]}),
            "null",
            "[]",
            What::Type(texts(&["string", "null"])),
        ),
        (
            json!({"type": "integer"}),
            "2.0",
            "2.5",
            What::Type(texts(&["integer"])),
        ),
        (
            json!({"enum": ["a", 1, {"b": [2]}]}),
            "{\"b\": [2]}",
            "\"b\"",
            What::OneOf(texts(&["\"a\"", "1", "{\"b\":[2]}"])),
        ),
        (
            json!({"const": true}),
            "true",
            "false",
            What::OneOf(texts(&["true"])),
        ),
        (
            json!({"minLength": 2}),
            "\"éé\"",
            "\"é\"",
            What::TooShort(2),
        ),
        (json!({"maxLength": 1}), "\"é\"", "\"éé\"", What::TooLong(1)),
        (
            json!({"pattern": "^a"}),
            "\"ab\"",
            "\"ba\"",
            What::Pattern("^a".into()),
        ),
        (json!({"minimum": 2}), "2", "1.5", What::TooSmall(2.)),
        (
            json!({"exclusiveMinimum": 2}),
            "2.1",
            "2",
            What::TooSmall(2.),
        ),
        (
            json!({"minimum": 2, "exclusiveMinimum": true}),
            "3",
            "2",
            What::TooSmall(2.),
        ),
        (json!({"maximum": 2}), "2", "3", What::TooBig(2.)),
        (json!({"exclusiveMaximum": 2}), "1", "2", What::TooBig(2.)),
        (
            json!({"multipleOf": 0.1}),
            "0.3",
            "0.35",
            What::NotMultiple(0.1),
        ),
        (json!({"minItems": 1}), "[1]", "[]", What::TooFew(1)),
        (json!({"maxItems": 1}), "[1]", "[1, 2]", What::TooMany(1)),
        (
            json!({"uniqueItems": true}),
            "[1, \"1\", {\"a\": 1}, {\"a\": 2}]",
            "[{\"a\": 1, \"b\": 2}, {\"b\": 2, \"a\": 1}]",
            What::NotUnique,
        ),
        (
            json!({"items": [{}], "additionalItems": false}),
            "[1]",
            "[1, 2]",
            What::TooMany(1),
        ),
        (
            json!({"minProperties": 1}),
            "{\"a\": 1}",
            "{}",
            What::TooFew(1),
        ),
        (
            json!({"not": {"type": "null"}}),
            "1",
            "null",
            What::Forbidden,
        ),
        (json!(false), "", "1", What::Forbidden),
    ] {
        assert_eq!(flaws(&schema, right), [], "{schema}: {right}");
        let found: Vec<What> = flaws(&schema, wrong)
            .into_iter()
            .map(|(_, what)| what)
            .collect();
        assert_eq!(found, [what], "{schema}: {wrong}");
    }
    // An expression that nobody can read says nothing, and neither does a value that is not there yet.
    assert_eq!(flaws(&json!({"pattern": "("}), "\"a\""), []);
    assert_eq!(
        flaws(
            &json!({"properties": {"a": {"type": "string"}}}),
            "{\"a\": }"
        ),
        []
    );
}

/// LG-062: the keys of an object: the ones it has to have, the ones it cannot have, the ones by a pattern, the ones that
/// another key asks for; a mark is on the key or on the first brace.
#[test]
fn l3_lg062_the_keys_of_an_object() {
    let schema = json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "deep": {"$ref": "#/definitions/deep"},
            "old": {"deprecationMessage": "Use name"},
        },
        "patternProperties": {"^x-": {"type": "number"}},
        "additionalProperties": false,
        "required": ["name"],
        "dependencies": {"deep": ["x-size"]},
        "definitions": {"deep": {"properties": {"on": {"type": "boolean"}}, "required": ["on"]}},
    });
    let text = "{\"name\": \"a\", \"deep\": {\"on\": true}, \"x-size\": 1}";
    assert_eq!(flaws(&schema, text), []);
    let text = "{\"deep\": {\"no\": 1}, \"x-a\": \"b\", \"other\": 1, \"old\": 2}";
    let one = |piece: &str, what: What| (piece.to_owned(), what);
    let mut found = flaws(&schema, text);
    found.sort_by_key(|flaw| format!("{flaw:?}"));
    let mut expected = vec![
        one("{", What::Missing("name".into())),
        one("{", What::Missing("x-size".into())),
        one("\"deep\"", What::Missing("on".into())),
        one("\"b\"", What::Type(texts(&["number"]))),
        one("\"other\"", What::Unknown("other".into())),
        one("\"old\"", What::Deprecated(Some("Use name".into()))),
    ];
    expected.sort_by_key(|flaw| format!("{flaw:?}"));
    assert_eq!(found, expected);
    let names = json!({"propertyNames": {"enum": ["a"]}});
    assert_eq!(
        flaws(&names, "{\"a\": 1, \"b\": 2}"),
        [one("\"b\"", What::Unknown("b".into()))]
    );
}

/// LG-062: of several branches the one that the value is the most like says what is wrong; when it is of none, they say
/// together what it may be.
#[test]
fn l3_lg062_the_branches_of_a_schema() {
    let schema = json!({"anyOf": [
        {"type": "string"},
        {"enum": [1, 2]},
        {"type": "object", "properties": {"kind": {"const": "a"}, "size": {"type": "number"}}, "required": ["kind"]},
        {"type": "object", "properties": {"kind": {"const": "b"}, "name": {"type": "string"}}, "required": ["kind", "name"]},
    ]});
    for right in [
        "\"a\"",
        "2",
        "{\"kind\": \"a\", \"size\": 1}",
        "{\"kind\": \"b\", \"name\": \"c\"}",
    ] {
        assert_eq!(flaws(&schema, right), [], "{right}");
    }
    let what = |text: &str| -> Vec<What> {
        flaws(&schema, text)
            .into_iter()
            .map(|(_, what)| what)
            .collect()
    };
    assert_eq!(what("{\"kind\": \"b\"}"), [What::Missing("name".into())]);
    assert_eq!(
        what("{\"kind\": \"a\", \"size\": \"1\"}"),
        [What::Type(texts(&["number"]))]
    );
    let all = texts(&["1", "2", "string", "object"]);
    assert_eq!(what("null"), [What::OneOf(all)]);

    let conditional = json!({
        "properties": {"on": {"type": "boolean"}},
        "if": {"properties": {"on": {"const": true}}, "required": ["on"]},
        "then": {"required": ["port"]},
        "else": {"properties": {"port": false}},
    });
    assert_eq!(flaws(&conditional, "{\"on\": true, \"port\": 1}"), []);
    let missing = flaws(&conditional, "{\"on\": true}");
    assert_eq!(missing, [("{".to_owned(), What::Missing("port".into()))]);
    let unknown = flaws(&conditional, "{\"port\": 1}");
    assert_eq!(
        unknown,
        [("\"port\"".to_owned(), What::Unknown("port".into()))]
    );

    let evaluated = json!({
        "allOf": [{"properties": {"a": {}}}],
        "anyOf": [{"properties": {"b": {"type": "number"}}, "required": ["b"]}, {"properties": {"c": {}}}],
        "unevaluatedProperties": false,
    });
    assert_eq!(flaws(&evaluated, "{\"a\": 1, \"b\": 2, \"c\": 3}"), []);
    let unknown = flaws(&evaluated, "{\"a\": 1, \"d\": 2}");
    assert_eq!(unknown, [("\"d\"".to_owned(), What::Unknown("d".into()))]);
}

/// A schema is in several documents, refers to itself, and asks for the ones it needs.
#[test]
fn l3_lg062_a_schema_refers_to_others() {
    let main = json!({
        "$id": "https://schemas.test/deep/main.json",
        "properties": {
            "a": {"$ref": "../b.json#/definitions/x%2Dy"},
            "b": {"$ref": "own.json"},
            "c": {"$ref": "#anchor"},
            "tree": {"$ref": "#"},
            "loop": {"$ref": "#/$defs/loop"},
            "draft": {"$ref": "http://json-schema.org/draft-07/schema#"},
        },
        "$defs": {
            "own": {"$id": "own.json", "type": "number"},
            "named": {"$anchor": "anchor", "type": "null"},
            "loop": {"anyOf": [{"$ref": "#/$defs/loop"}, {"type": "string"}]},
        },
    });
    let mut library = library(main);
    let needed: Vec<String> = library.needs().into_iter().collect();
    assert_eq!(needed, ["https://schemas.test/b.json"]);
    let other = json!({"definitions": {"x-y": {"type": "boolean"}}});
    library.add("https://schemas.test/b.json", Arc::new(other));
    assert!(library.needs().is_empty() && library.has(HERE));
    let text = "{\"a\": 1, \"b\": \"\", \"c\": 2, \"tree\": {\"tree\": {\"a\": 3}}, \"loop\": 1}";
    let found = described(&library, text, |described, tree| {
        let flaws = described.flaws().into_iter();
        let flaws = flaws.map(|flaw| (flaw.range(tree).start, flaw.what));
        flaws
            .map(|(at, what)| (text[at..].chars().next().unwrap(), what))
            .collect::<Vec<_>>()
    });
    // A schema that is itself, `loop`, says nothing.
    let types = |name: &str| What::Type(texts(&[name]));
    assert_eq!(
        found,
        [
            ('1', types("boolean")),
            ('"', types("number")),
            ('2', types("null")),
            ('3', types("boolean")),
        ]
    );
    let tree = tree("1");
    assert!(Described::new(&library, "https://schemas.test/none.json", &tree, matches).is_none());
}

#[test]
fn l3_lg062_the_address_of_a_reference() {
    for (base, reference, whole) in [
        (
            "https://a.b/c/d.json",
            "e.json#/f",
            "https://a.b/c/e.json#/f",
        ),
        ("https://a.b/c/d.json#", "../e.json", "https://a.b/e.json"),
        (
            "https://a.b/c/d.json",
            "../../../e.json",
            "https://a.b/e.json",
        ),
        ("https://a.b/c/d.json", "/e.json", "https://a.b/e.json"),
        ("https://a.b/c/d.json", "#/f", "https://a.b/c/d.json#/f"),
        ("https://a.b", "e.json", "https://a.b/e.json"),
        ("/home/a/b.json", "./c.json", "/home/a/c.json"),
        ("https://a.b/c", "http://d/e", "http://d/e"),
    ] {
        assert_eq!(join(base, reference), whole, "{base} {reference}");
    }
}

fn settings() -> Json {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "description": "The name"},
            "module": {"description": "The modules", "enum": ["commonjs", "esnext"], "enumDescriptions": ["The old ones"], "default": "commonjs"},
            "strict": {"$ref": "#/definitions/flag", "markdownDescription": "**All** checks"},
            "hidden": {"doNotSuggest": true},
            "old": {"type": "string", "deprecated": true},
            "paths": {"additionalProperties": {"type": "array", "items": {"enum": ["src", "lib"]}}},
        },
        "required": ["module"],
        "anyOf": [
            {"properties": {"kind": {"const": "app"}, "port": {"type": "number", "examples": [80]}}},
            {"properties": {"kind": {"const": "lib"}, "target": {"type": ["string", "null"]}}},
        ],
        "definitions": {"flag": {"type": "boolean", "description": "Whether it is on"}},
    })
}

/// LG-062: the keys that are not there yet, the needed ones first and the old ones last; a branch that the file is not of
/// offers nothing.
#[test]
fn l3_lg062_the_keys_that_may_stand_in_an_object() {
    let library = library(settings());
    let keys = |text: &str, typed: Option<usize>| {
        described(&library, text, |described, _| {
            let keys = described.keys(0, typed).into_iter();
            keys.map(|key| key.name).collect::<Vec<_>>()
        })
    };
    let all = [
        "module", "kind", "name", "paths", "port", "strict", "target", "old",
    ];
    assert_eq!(keys("{}", None), all);
    let of_the_library = ["module", "paths", "strict", "target", "old"];
    assert_eq!(
        keys("{\"kind\": \"lib\", \"name\": \"a\"}", None),
        of_the_library
    );
    // The one that is typed is offered as what it may be.
    assert_eq!(
        keys("{\"name\": 1, \"stri\"}", Some(1)).len(),
        all.len() - 1
    );
    described(&library, "{}", |described, _| {
        let keys = described.keys(0, None);
        let strict = keys.iter().find(|key| key.name == "strict").unwrap();
        assert_eq!(strict.about.words.as_deref(), Some("**All** checks"));
        assert_eq!(strict.about.kind().as_deref(), Some("boolean"));
        assert!(keys[0].is_required && keys.last().unwrap().about.is_deprecated);
        assert_eq!(
            keys[0].about.kind().as_deref(),
            Some("\"commonjs\" | \"esnext\"")
        );
    });
}

/// LG-062: the values of a place, whatever is typed there, and what a key means.
#[test]
fn l3_lg062_the_values_and_the_words_of_a_place() {
    let library = library(settings());
    let values = |text: &str, key: &[&str]| {
        described(&library, text, |described, tree| {
            let mut id = 0;
            for key in key {
                id = tree.get(id, key).unwrap();
            }
            if let super::super::Value::Array(items) = &tree.nodes[id].value {
                id = items[0];
            }
            let values = described.values(id).into_iter();
            values
                .map(|one| (one.value.to_string(), one.words))
                .collect::<Vec<_>>()
        })
    };
    let one = |value: &str| (value.to_owned(), None);
    assert_eq!(
        values("{\"module\": \"x\"}", &["module"]),
        [
            ("\"commonjs\"".to_owned(), Some("The old ones".to_owned())),
            one("\"esnext\"")
        ]
    );
    assert_eq!(
        values("{\"strict\": }", &["strict"]),
        [one("true"), one("false")]
    );
    assert_eq!(values("{\"port\": 1}", &["port"]), [one("80")]);
    assert_eq!(
        values("{\"paths\": {\"a\": [1]}}", &["paths", "a"]),
        [one("\"src\""), one("\"lib\"")]
    );
    described(&library, "{\"strict\": 1, \"b\": {}}", |described, tree| {
        let about = described.about(tree.get(0, "strict").unwrap()).unwrap();
        assert_eq!(about.words.as_deref(), Some("**All** checks"));
        assert_eq!(about.types, ["boolean"]);
        assert_eq!(described.about(tree.get(0, "b").unwrap()), None);
    });
}

/// A schema whose branches are full of branches is looked at for a moment, not for ever.
#[test]
fn l3_pf1_a_schema_that_never_ends() {
    let schema = json!({
        "definitions": {"any": {"anyOf": [
            {"type": "object", "additionalProperties": {"$ref": "#/definitions/any"}},
            {"type": "object", "properties": {"a": {"$ref": "#/definitions/any"}}, "additionalProperties": {"$ref": "#/definitions/any"}},
            {"type": "array", "items": {"$ref": "#/definitions/any"}},
            {"$ref": "#/definitions/any"},
        ]}},
        "$ref": "#/definitions/any",
    });
    let deep = format!("{}1{}", "{\"a\": ".repeat(60), "}".repeat(60));
    let started = std::time::Instant::now();
    let _ = flaws(&schema, &deep);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}
