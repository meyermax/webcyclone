//! The samples of the probe of step 1: what erases, what is refused and where, a plugin of five files.

use std::collections::BTreeMap;

use webcyclone_plugin_typescript::{Code, SDK_MODULE};

use crate::{assert_same_places, codes, convert, convert_one, places, read, samples};

/// The samples of `features` that are more than types, with the place of each refusal (line:column from
/// one) — the rest erase.
pub const REFUSED: [(&str, &[&str]); 8] = [
    ("06-enum.ts", &["06-enum.ts:2:1"]),
    ("07-const-enum.ts", &["07-const-enum.ts:2:1"]),
    ("08-namespace.ts", &["08-namespace.ts:2:1"]),
    (
        "10-parameter-properties.ts",
        &[
            "10-parameter-properties.ts:3:15",
            "10-parameter-properties.ts:3:33",
        ],
    ),
    ("11-decorators.ts", &["11-decorators.ts:6:3"]),
    (
        "13-import-equals.ts",
        &["13-import-equals.ts:2:1", "13-import-equals.ts:3:1"],
    ),
    ("14-angle-assertion.ts", &["14-angle-assertion.ts:3:14"]),
    ("15-accessor.ts", &["15-accessor.ts:3:3"]),
];

pub fn feature_samples() -> Vec<(String, String)> {
    let mut files: Vec<_> = std::fs::read_dir(samples().join("features"))
        .expect("the samples")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    files.sort();
    files
        .iter()
        .map(|path| {
            (
                path.file_name()
                    .expect("a name")
                    .to_string_lossy()
                    .into_owned(),
                read(path),
            )
        })
        .collect()
}

#[test]
fn pl1_every_sample_that_erases_keeps_its_lines_and_places() {
    let samples = feature_samples();
    assert_eq!(samples.len(), 19);
    let mut erased = 0;
    for (name, source) in &samples {
        if REFUSED.iter().any(|(refused, _)| refused == name) {
            continue;
        }
        // `02-import-type.ts` imports its helper: both are files of one plugin.
        let helper = read(&crate::samples().join("features/02-helper.ts"));
        let converted = convert(
            &[(name.as_str(), source.as_str()), ("02-helper.ts", &helper)],
            name,
        )
        .unwrap_or_else(|problems| panic!("{name}: {problems:#?}"));
        let javascript = &converted.modules[name];
        assert_same_places(name, source, javascript);
        // No type is left: the words that only types have.
        for word in [
            "interface ",
            "type ",
            ": number",
            ": string",
            "private ",
            "readonly ",
            "declare ",
            "implements ",
        ] {
            let left: Vec<_> = javascript
                .lines()
                .filter(|line| line.contains(word) && !line.trim_start().starts_with("//"))
                .collect();
            assert!(left.is_empty(), "{name}: `{word}` is left in {left:?}");
        }
        erased += 1;
    }
    assert_eq!(erased, 11);
}

#[test]
fn pl1_samples_that_cannot_be_erased_are_refused_at_their_places() {
    let samples: BTreeMap<_, _> = feature_samples().into_iter().collect();
    for (name, expected) in REFUSED {
        let problems = convert_one(name, &samples[name]).expect_err(name);
        let expected: Vec<_> = expected
            .iter()
            .map(|place| format!("{place} [plugin.unsupported-syntax]"))
            .collect();
        assert_eq!(places(&problems), expected, "{name}: {problems:#?}");
        for problem in &problems {
            assert!(
                !problem.expected.is_empty() && !problem.fix.is_empty(),
                "{problem:?}"
            );
        }
    }
}

#[test]
fn ag6_errors_of_the_samples_have_their_places_after_non_ascii_text() {
    let errors = samples().join("errors");
    // A missing `)` after "ё🌍" on line 5: column 40 in UTF-16 from one, as the probe found.
    let problems =
        convert_one("src/parse.ts", &read(&errors.join("parse.ts"))).expect_err("parse.ts");
    assert_eq!(places(&problems), ["src/parse.ts:5:40 [typescript.syntax]"]);
    let error = problems[0].api_error("acme.sample");
    assert_eq!(error.code, "typescript.syntax");
    assert_eq!(error.place, "plugin acme.sample, file src/parse.ts:5:40");
    assert!(error.message.contains("Expected"), "{error:?}");
    assert_eq!(error.expected, "TypeScript that parses");
    // Two refusals of one file at once: an enum on line 3, a parameter property on line 6.
    let problems = convert_one("src/unsupported.ts", &read(&errors.join("unsupported.ts")))
        .expect_err("unsupported.ts");
    assert_eq!(
        places(&problems),
        [
            "src/unsupported.ts:3:8 [plugin.unsupported-syntax]",
            "src/unsupported.ts:6:15 [plugin.unsupported-syntax]"
        ]
    );
    assert_eq!(
        problems[0].fix,
        "use a union of string literals and an object with `as const`"
    );
    // The samples of errors at run time convert, with their places.
    for name in ["runtime.ts", "reference.ts"] {
        let source = read(&errors.join(name));
        let converted =
            convert_one(name, &source).unwrap_or_else(|problems| panic!("{name}: {problems:#?}"));
        assert_same_places(name, &source, &converted.modules[name]);
    }
}

#[test]
fn pl1_the_plugin_of_five_files_converts_with_its_imports_and_its_order() {
    let root = samples().join("plugin-multi");
    let files: Vec<(String, String)> = [
        "src/main.ts",
        "src/util.ts",
        "src/model/index.ts",
        "src/model/item.ts",
        "src/npm.ts",
    ]
    .iter()
    .map(|path| ((*path).to_owned(), read(&root.join(path))))
    .collect();
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let converted =
        convert(&borrowed, "src/main.ts").unwrap_or_else(|problems| panic!("{problems:#?}"));
    // `src/npm.ts` is not imported: it is not converted, its imports do not matter.
    assert_eq!(
        converted.modules.keys().collect::<Vec<_>>(),
        [
            "src/main.ts",
            "src/model/index.ts",
            "src/model/item.ts",
            "src/util.ts"
        ]
    );
    for (path, text) in &files[..4] {
        assert_same_places(path, text, &converted.modules[path]);
    }
    let imports: Vec<_> = converted
        .imports
        .iter()
        .map(|((importer, specifier), target)| format!("{importer}: {specifier} -> {target}"))
        .collect();
    assert_eq!(
        imports,
        [
            "src/main.ts: ./model -> src/model/index.ts",
            "src/main.ts: ./model/item.js -> src/model/item.ts",
            "src/main.ts: ./util -> src/util.ts",
            format!("src/main.ts: {SDK_MODULE} -> {SDK_MODULE}").as_str(),
            "src/model/index.ts: ./item.ts -> src/model/item.ts",
        ]
    );
    assert_eq!(
        converted.order,
        [
            "src/util.ts",
            "src/model/item.ts",
            "src/model/index.ts",
            "src/main.ts"
        ]
    );
    assert_eq!(converted.entry, "src/main.ts");
}

#[test]
fn pl1_imports_from_npm_node_missing_and_outside_are_refused_all_at_once() {
    let root = samples().join("plugin-multi");
    let npm = read(&root.join("src/npm.ts"));
    let problems = convert(&[("src/npm.ts", &npm)], "src/npm.ts").expect_err("refused");
    assert_eq!(
        places(&problems),
        [
            "src/npm.ts:2:26 [plugin.npm-import]",
            "src/npm.ts:3:26 [plugin.npm-import]",
            "src/npm.ts:4:24 [plugin.missing-file]",
            "src/npm.ts:5:24 [plugin.outside]",
        ]
    );
    assert_eq!(
        problems[0].fix,
        "copy the code you need into the folder of the plugin and import it with `./`"
    );
    assert_eq!(codes(&problems)[1], Code::NpmImport);
    assert!(problems[1].message.contains("Node.js"), "{:?}", problems[1]);
}

#[test]
fn pl1_an_import_cycle_converts_and_has_an_order() {
    // QuickJS runs a cycle as ES modules do (docs/decisions/0072): it is not refused.
    let files = [
        (
            "src/main.ts",
            "import { b } from './b.ts';\nexport function a(): string { return 'a'; }\nexport const result: string = b() + a();\n",
        ),
        (
            "src/b.ts",
            "import { a } from './main.ts';\nexport function b(): string { return 'b' + a(); }\n",
        ),
        (
            "src/self.ts",
            "import * as me from './self.ts';\nexport const kind: string = typeof me;\n",
        ),
    ];
    let converted =
        convert(&files, "src/main.ts").unwrap_or_else(|problems| panic!("{problems:#?}"));
    assert_eq!(converted.order, ["src/b.ts", "src/main.ts"]);
    let converted =
        convert(&files, "src/self.ts").unwrap_or_else(|problems| panic!("{problems:#?}"));
    assert_eq!(converted.order, ["src/self.ts"]);
    assert_eq!(
        converted.imports[&("src/self.ts".to_owned(), "./self.ts".to_owned())],
        "src/self.ts"
    );
}

#[test]
fn pl1_the_entry_must_be_a_file_of_the_plugin() {
    let problems =
        convert(&[("src/main.ts", "export {};")], "src/missing.ts").expect_err("refused");
    assert_eq!(places(&problems), ["src/missing.ts [plugin.missing-file]"]);
}
