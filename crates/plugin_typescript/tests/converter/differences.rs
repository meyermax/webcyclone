//! The eraser against `swc_ts_fast_strip` 61.0.0 in its mode `strip-only`, the one Node.js runs TypeScript
//! with, on the corpus of samples. Where both convert, the JavaScript is the same up to a `;` that one of them
//! writes over a blank; what swc refuses, the eraser refuses too.

use std::sync::{Arc, Mutex};

use swc_common::{
    GLOBALS, Globals, SourceMap,
    errors::{DiagnosticBuilder, Emitter, HANDLER, Handler},
    sync::Lrc,
};
use swc_ts_fast_strip::{Options, operate};

use crate::{convert, read, samples, samples::feature_samples};

#[derive(Clone, Default)]
struct Collected(Arc<Mutex<Vec<String>>>);

impl Emitter for Collected {
    fn emit(&mut self, diagnostic: &mut DiagnosticBuilder<'_>) {
        self.0
            .lock()
            .expect("not poisoned")
            .push(diagnostic.message());
    }
}

/// The JavaScript of swc in `strip-only`, or its errors.
fn swc_strip(source: &str) -> Result<String, Vec<String>> {
    let options: Options = serde_json::from_str(
        r#"{"module":true,"filename":"plugin.ts","mode":"strip-only","sourceMap":false}"#,
    )
    .expect("options");
    let collected = Collected::default();
    let handler = Handler::with_emitter(true, false, Box::new(collected.clone()));
    let map: Lrc<SourceMap> = Default::default();
    let result = GLOBALS.set(&Globals::new(), || {
        HANDLER.set(&handler, || {
            operate(&map, &handler, source.to_owned(), options)
        })
    });
    match result {
        Ok(output) => Ok(output.code),
        Err(error) => {
            let mut errors = collected.0.lock().expect("not poisoned").clone();
            errors.push(error.to_string());
            Err(errors)
        }
    }
}

/// The places where the two differ other than by `;` against a blank.
fn differences(ours: &str, theirs: &str) -> Vec<String> {
    let ours: Vec<char> = ours.chars().collect();
    let theirs: Vec<char> = theirs.chars().collect();
    if ours.len() != theirs.len() {
        return vec![format!(
            "{} characters against {}",
            ours.len(),
            theirs.len()
        )];
    }
    ours.iter()
        .zip(&theirs)
        .enumerate()
        .filter(|(_, (a, b))| a != b && !matches!((a, b), (' ', ';') | (';', ' ')))
        .map(|(index, (a, b))| format!("character {index}: {a:?} against {b:?}"))
        .collect()
}

/// More sources where erasing needs care: what the samples of the probe do not have.
const MORE: [(&str, &str); 6] = [
    (
        "asi-as.ts",
        "let a = b as any\n[1].forEach(f)\nlet c = d satisfies unknown\n(e)\n",
    ),
    (
        "asi-class.ts",
        "class A {\n  x: number\n  [key]() { return 1 }\n  declare y: string\n  ['z']() {}\n}\n",
    ),
    (
        "exports.ts",
        "export { type A, b } from './b.ts';\nexport type { C } from './c.ts';\nexport type * from './d.ts';\nimport { type E } from './e.ts';\n",
    ),
    (
        "generics.ts",
        "const f = <T,>(x: T): T => x;\nconst n = f<number>(1);\nnew Map<string, number>();\nclass B<T> extends Array<T> implements Iterable<T> {}\n",
    ),
    (
        "optional.ts",
        "class C {\n  a?: number;\n  b!: string;\n  m?(): void {}\n  constructor(x?: number) {}\n}\nfunction g(this: C, y?: string) {}\nlet z!: number;\n",
    ),
    (
        "unicode.ts",
        "type Ключ = \"🌍\";\nconst к: Ключ = \"🌍\" as Ключ;\nexport const r = `${к}:${\"ё\".length}`;\n",
    ),
];

#[test]
fn pl1_the_eraser_gives_what_swc_strip_only_gives_on_the_corpus() {
    let mut corpus = feature_samples();
    for name in ["runtime.ts", "reference.ts", "parse.ts", "unsupported.ts"] {
        corpus.push((
            format!("errors/{name}"),
            read(&samples().join("errors").join(name)),
        ));
    }
    for name in [
        "src/main.ts",
        "src/util.ts",
        "src/model/index.ts",
        "src/model/item.ts",
        "src/npm.ts",
    ] {
        corpus.push((
            format!("plugin-multi/{name}"),
            read(&samples().join("plugin-multi").join(name)),
        ));
    }
    for (name, source) in MORE {
        corpus.push((name.to_owned(), source.to_owned()));
    }
    let mut compared = 0;
    let mut only_ours = Vec::new();
    for (name, source) in &corpus {
        // One file as a plugin of its own: its imports are not followed, only erased.
        let ours = crate::converter_one_file(name, source);
        let theirs = swc_strip(source);
        match (&ours, &theirs) {
            (Ok(ours), Ok(theirs)) => {
                let found = differences(ours, theirs);
                assert!(
                    found.is_empty(),
                    "{name}: {found:?}\nours:\n{ours}\nswc:\n{theirs}"
                );
                compared += 1;
            }
            (Err(_), Err(_)) => {}
            (Err(problems), Ok(_)) => only_ours.push(format!("{name}: {}", problems.join("; "))),
            (Ok(_), Err(errors)) => panic!("{name}: swc refuses what the eraser takes: {errors:?}"),
        }
    }
    // swc passes decorators and `accessor` through, QuickJS does not run them: only the eraser refuses them.
    assert_eq!(only_ours.len(), 2, "{only_ours:#?}");
    assert!(
        only_ours[0].starts_with("11-decorators.ts: "),
        "{only_ours:#?}"
    );
    assert!(
        only_ours[1].starts_with("15-accessor.ts: "),
        "{only_ours:#?}"
    );
    assert_eq!(compared, 24, "the corpus shrank");
    // The converter of a plugin is the same eraser.
    let source = &corpus[0].1;
    let converted =
        convert(&[(corpus[0].0.as_str(), source.as_str())], &corpus[0].0).expect("converted");
    assert_eq!(
        converted.modules[&corpus[0].0],
        crate::converter_one_file(&corpus[0].0, source).expect("erased")
    );
}
