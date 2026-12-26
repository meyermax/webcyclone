//! YAML as a tree (L4, LG-063).

use super::*;

/// The tree as JSON without blanks; `?` is a value that is not there.
fn shown(tree: &Tree, id: Id) -> String {
    let list = |items: Vec<String>| items.join(",");
    match &tree.nodes[id].value {
        Value::Object(properties) => {
            let properties = properties.iter();
            let properties = properties.map(|it| format!("{}:{}", it.key, shown(tree, it.value)));
            format!("{{{}}}", list(properties.collect()))
        }
        Value::Array(items) => {
            let items = items.iter().map(|item| shown(tree, *item));
            format!("[{}]", list(items.collect()))
        }
        Value::Text(text) => format!("{text:?}"),
        Value::Number(number) => number.to_string(),
        Value::Boolean(is) => is.to_string(),
        Value::Null => "null".into(),
        Value::Nothing => "?".into(),
    }
}

/// The documents of a text, each as JSON.
fn read(text: &str) -> Vec<String> {
    let documents = parse(text).documents.into_iter();
    let documents = documents.filter_map(|document| {
        let root = document.tree.root()?;
        Some(shown(&document.tree, root))
    });
    documents.collect()
}

fn wrong(text: &str) -> Vec<(&str, Wrong)> {
    let problems = parse(text).problems.into_iter();
    problems
        .map(|problem| (&text[problem.range], problem.wrong))
        .collect()
}

/// LG-063: a file of settings is a tree, and nothing is wrong in it.
#[test]
fn l4_lg063_a_right_file_is_a_tree() {
    for (text, tree) in [
        ("a: 1\nb: two\n", "{a:1,b:\"two\"}"),
        ("a:\n  b: true\n  c: ~\nd:\n", "{a:{b:true,c:null},d:null}"),
        ("a:\n- 1\n- 2\nb: 3\n", "{a:[1,2],b:3}"),
        (
            "a:\n  - 1\n  -\n  - c: 2\n    d: 3\n",
            "{a:[1,null,{c:2,d:3}]}",
        ),
        ("- - 1\n  - 2\n- 3\n", "[[1,2],3]"),
        (
            "a: \"b: # c\" # d\n'e f': 'it''s'\n",
            "{a:\"b: # c\",e f:\"it's\"}",
        ),
        ("a: b c # d\ne: f#g\n", "{a:\"b c\",e:\"f#g\"}"),
        (
            "url: http://a.b:80/c\ntime: 12:30\n",
            "{url:\"http://a.b:80/c\",time:\"12:30\"}",
        ),
        (
            "a: |\n  b: c\n   d\n\n  e\nf: >-\n  g\n  h\n",
            "{a:\"b: c\\n d\\n\\ne\",f:\"g h\"}",
        ),
        (
            "a: one\n  two\n  three\nb: 1\n",
            "{a:\"one two three\",b:1}",
        ),
        ("a: \"one\n  two\"\nb: 1\n", "{a:\"one two\",b:1}"),
        (
            "a: {b: 1, c: [x, \"y\"], d}\n",
            "{a:{b:1,c:[\"x\",\"y\"],d:null}}",
        ),
        (
            "a: [\n  1, # one\n  {b: 2},\n  c: 3,\n]\nd: 4\n",
            "{a:[1,{b:2},{c:3}],d:4}",
        ),
        ("# only\n\n", ""),
        ("just words\n", "\"just words\""),
        (
            "a: 0x1F\nb: -1.5e3\nc: 1.2.3\nd: yes\ne: .5\nf: 08\n",
            "{a:31,b:-1500,c:\"1.2.3\",d:\"yes\",e:0.5,f:8}",
        ),
        ("a: !!str 12\nb: !Ref c\n", "{a:\"12\",b:\"c\"}"),
        (
            "a:\n  # comment\n\n  b: 1\n# at the edge\n  c: 2\n",
            "{a:{b:1,c:2}}",
        ),
        ("a: b\r\nc:\r\n  - d\r\n", "{a:\"b\",c:[\"d\"]}"),
        ("\u{feff}ключ: значение 🚀\n", "{ключ:\"значение 🚀\"}"),
    ] {
        assert_eq!(wrong(text), [], "{text}");
        assert_eq!(read(text).join(" "), tree, "{text}");
    }
}

/// The files of Kubernetes: several documents, each with its own places.
#[test]
fn l4_lg064_a_file_has_several_documents() {
    let text = "%YAML 1.2\n---\na: 1\n---\nb: 2\n...\n---\n- c\n";
    assert_eq!(wrong(text), []);
    assert_eq!(read(text), ["{a:1}", "{b:2}", "[\"c\"]"]);
    let file = parse(text);
    let found = file.at(text.find("b:").unwrap()).unwrap();
    assert!(found.tree.get(0, "b").is_some());
    let first = file.at(text.find("a:").unwrap()).unwrap();
    assert!(first.tree.get(0, "a").is_some());
}

/// LG-063: an alias is the value of its anchor, `<<` brings its keys, and the ones that are there stay.
#[test]
fn l4_lg063_anchors_aliases_and_what_is_merged() {
    let text = "base: &base\n  image: node\n  tags: [a]\none:\n  <<: *base\n  image: go\ntwo: *base\nlist: [*base, &x 1, *x]\n";
    assert_eq!(wrong(text), []);
    assert_eq!(
        read(text),
        [
            "{base:{image:\"node\",tags:[\"a\"]},one:{image:\"go\",tags:[\"a\"]},two:{image:\"node\",tags:[\"a\"]},list:[{image:\"node\",tags:[\"a\"]},1,1]}"
        ]
    );
    let file = parse(text);
    let names = |list: &[Named]| {
        let names = list.iter().map(|named| named.name.clone());
        names.collect::<Vec<_>>()
    };
    assert_eq!(names(&file.anchors), ["base", "x"]);
    assert_eq!(names(&file.aliases), ["base", "base", "base", "x"]);
    let anchor = file.anchor_of(&file.aliases[2]).unwrap();
    assert_eq!(&text[anchor.range.clone()], "base");
    assert_eq!(anchor.range.start, text.find("&base").unwrap() + 1);
    assert_eq!(file.aliases_of(anchor).count(), 3);
    assert_eq!(
        file.named_at(text.find("*base").unwrap()).unwrap(),
        &file.aliases[0]
    );
    assert_eq!(file.named_at(0), None);

    // Another document does not know it, a second one of the name is another one, and one in itself has no end.
    assert_eq!(
        wrong("a: &x 1\n---\nb: *x\n"),
        [("x", Wrong::UnknownAlias("x".into()))]
    );
    let twice = "a: &x 1\nb: *x\nc: &x 2\nd: *x\n";
    assert_eq!(read(twice), ["{a:1,b:1,c:2,d:2}"]);
    let file = parse(twice);
    assert_eq!(file.anchor_of(&file.aliases[1]), Some(&file.anchors[1]));
    assert_eq!(wrong("a: &x\n  b: *x\n").len(), 1);
}

/// LG-063: what is wrong is said where it is, and the rest is read.
#[test]
fn l4_lg063_what_is_wrong_is_said() {
    for (text, expected, tree) in [
        (
            "a: 1\na: 2\n",
            vec![("a", Wrong::SameKey("a".into()))],
            "{a:1,a:2}",
        ),
        (
            "a:\n    b: 1\n  c: 2\nd: 3\n",
            vec![("c: 2", Wrong::Indent)],
            "{a:{b:1},d:3}",
        ),
        (
            "a: 1\n  b: 2\nc: 3\n",
            vec![("b: 2", Wrong::Indent)],
            "{a:1,c:3}",
        ),
        (
            "a: b: c\nd: 1\n",
            vec![(":", Wrong::Unexpected(':'))],
            "{a:\"b: c\",d:1}",
        ),
        (
            "a: - b\n",
            vec![("-", Wrong::Unexpected('-'))],
            "{a:\"- b\"}",
        ),
        (
            "a: 1\nb\nc: 2\n",
            vec![("b", Wrong::NoColon)],
            "{a:1,b:?,c:2}",
        ),
        (
            "a: \"b\nc: 1\n",
            vec![("\"b", Wrong::NoQuote)],
            "{a:\"b\",c:1}",
        ),
        (
            "a: \"b\" c\nd: 1\n",
            vec![("c", Wrong::AfterTheEnd)],
            "{a:\"b\",d:1}",
        ),
        (
            "a: [1, 2\nb: 3\n",
            vec![("[", Wrong::NotClosed('['))],
            "{a:[1,2,{b:3}]}",
        ),
        ("a: [1}]\n", vec![("}", Wrong::Unexpected('}'))], "{a:[1]}"),
        ("a:\n\tb: 1\n", vec![("\t", Wrong::Tab)], "{a:{b:1}}"),
        (
            "a: *b\n",
            vec![("b", Wrong::UnknownAlias("b".into()))],
            "{a:?}",
        ),
        (
            "a: 1\n- b\nc: 2\n",
            vec![("-", Wrong::Unexpected('-'))],
            "{a:1,c:2}",
        ),
        (
            "a: |x\n  b\n",
            vec![("|x", Wrong::AfterTheEnd)],
            "{a:\"b\"}",
        ),
    ] {
        assert_eq!(wrong(text), expected, "{text}");
        assert_eq!(read(text).join(" "), tree, "{text}");
    }
}

#[test]
fn l4_lg064_a_comment_names_the_schema() {
    for (text, address) in [
        (
            "# yaml-language-server: $schema=https://a/b.json\na: 1\n",
            Some("https://a/b.json"),
        ),
        (
            "\n# One\n# $schema: ./b.json\n---\na: 1\n",
            Some("./b.json"),
        ),
        ("a: 1\n# $schema: ./b.json\n", None),
        ("# see $schema: b\n", None),
        ("# $schema:\n", None),
    ] {
        assert_eq!(schema_in_a_comment(text), address, "{text}");
    }
}

/// LG-064: the places where a key or a value may be written; `|` is the caret.
#[test]
fn l4_lg064_what_may_be_written_at_a_place() {
    let found = |marked: &str| {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let file = parse(&text);
        let document = file.at(at)?;
        let place = place(&text, document, at)?;
        let tree = &document.tree;
        let way = |id: Id| {
            let steps = tree.path(id).into_iter().map(|step| match step {
                super::super::Step::Key(key) => key,
                super::super::Step::Item(number) => number.to_string(),
            });
            steps.collect::<Vec<_>>().join(".")
        };
        let keys = place
            .keys
            .map(|(id, typed)| format!("keys of <{}>{typed:?} ", way(id)));
        let values = place.values.map(|id| format!("value of <{}> ", way(id)));
        let words = &text[place.written];
        Some(format!(
            "{}{}{words:?} {}",
            keys.unwrap_or_default(),
            values.unwrap_or_default(),
            place.column
        ))
    };
    for (text, expected) in [
        ("|", Some("\"\" 0")),
        ("na|", Some("keys of <>None value of <> \"na\" 0")),
        ("a: 1\nna|\n", Some("keys of <>Some(1) \"na\" 0")),
        ("a: 1\n|\n", Some("keys of <>None \"\" 0")),
        ("a:\n  |\n", Some("keys of <a>None \"\" 2")),
        ("a:\n  b|\n", Some("keys of <a>None value of <a> \"b\" 2")),
        ("a:\n  b: 1\n  |\n", Some("keys of <a>None \"\" 2")),
        ("a:\n  b: 1\n  |\nc: 1\n", Some("keys of <a>None \"\" 2")),
        ("a:\n  b: 1\n|", Some("keys of <>None \"\" 0")),
        ("a:\n  b: 1\nc: 2\n  |", None),
        ("a: |\n", Some("value of <a> \"\" 0")),
        ("a: b|c\n", Some("value of <a> \"bc\" 0")),
        ("a: \"b|\"\n", Some("value of <a> \"b\" 0")),
        ("a: b |\n", None),
        ("a: [b|, c]\n", Some("value of <a.0> \"b\" 5")),
        ("a: [b, |]\n", Some("\"\" 7")),
        ("a: [b |]\n", None),
        ("a|: b\n", Some("keys of <>Some(0) \"a\" 0")),
        (
            "a:\n  - |\n",
            Some("keys of <a.0>None value of <a.0> \"\" 4"),
        ),
        (
            "a:\n  - b|\n",
            Some("keys of <a.0>None value of <a.0> \"b\" 4"),
        ),
        ("a:\n  - b: 1\n    |\n", Some("keys of <a.0>None \"\" 4")),
        (
            "a:\n  - b: 1\n    c|\n",
            Some("keys of <a.0>Some(1) \"c\" 4"),
        ),
        ("a: 1 # |\n", None),
        ("# |\n", None),
    ] {
        assert_eq!(found(text).as_deref(), expected, "{text}");
    }
}

/// A long file is read in no time that a person sees, and one that never closes does not end the program.
#[test]
fn l4_pf1_a_long_or_a_deep_file_is_read() {
    let long = "- name: value\n  list: [1, two]\n  text: |\n    a\n    b\n".repeat(10_000);
    let started = std::time::Instant::now();
    assert_eq!(parse(&long).problems, []);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    for sign in ["[", "{", "- ", "a: [", "&a ", "\"", "? ", "|\n", ": ", "*"] {
        let _ = parse(&sign.repeat(3_000));
    }
    let deep: String = (0..400)
        .map(|depth| format!("{}a:\n", " ".repeat(depth)))
        .collect();
    let _ = parse(&deep);
}

/// LG-063: a way to a key becomes keys in each other where a key may begin.
#[test]
fn l4_lg063_a_way_to_a_key_is_expanded() {
    let pasted = |marked: &str, way: &str| {
        let at = marked.find('|').unwrap();
        expanded(&marked.replacen('|', "", 1), at, way)
    };
    let of = |text: &str| Some(text.to_owned());
    assert_eq!(pasted("|", "a.b-c.d"), of("a:\n  b-c:\n    d: "));
    assert_eq!(pasted("x:\n  |\n", "a.b"), of("a:\n    b: "));
    assert_eq!(pasted("- |", "a.b"), of("a:\n    b: "));
    assert_eq!(pasted("|", "a.b=http://c"), of("a:\n  b: http://c"));
    assert_eq!(pasted("|", "a.b: 1\n"), of("a:\n  b: 1"));
    for (place, other) in [
        ("x: |", "a.b"),
        ("|x", "a.b"),
        ("-|", "a.b"),
        ("|", "a"),
        ("|", "1.2.3"),
        ("|", "a..b"),
        ("|", "a.b c"),
        ("|", "a.b://c"),
        ("|", "a.b:\n  c: 1"),
    ] {
        assert_eq!(pasted(place, other), None, "{place} {other}");
    }
}
