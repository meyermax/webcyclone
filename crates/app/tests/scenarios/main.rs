//! The end-to-end scenarios of the window (RU-9, stage R, docs/decisions/0155): every `crates/app/tests/scenarios/*.json`
//! is a script of Rune's `--script` (tap, type, key with `cmd`/`shift`, wheel, drag, marks) that the program plays
//! without a window on the project `crates/app/tests/fixtures/sample`, with a temporary configuration; at its end the
//! accessibility tree of the window must be the golden text `crates/app/tests/golden/scenario-<name>.txt`.
//! `WEBCYCLONE_BLESS=1` writes the goldens instead; the diff is reviewed before the commit.
//!
//! Rune's flags of a scenario are in `<name>.flags` beside it, one a line — such as `--scene dark`, or `--realtime` for a
//! scenario that waits for the core on its real threads (a tree of the project, a search); without the file they are
//! `--settle`. The name of a scenario starts with the code of its station (`r1-…`, `s3-…`, `e4-…`, `u2-…`).
//!
//! With `<name>.patch` beside it (the station S2) the project of the scenario is a repository of git: HEAD has the
//! sample, and the patch is what the person changed since. The project is trusted, as if the person had said so before;
//! the name of the commit HEAD has at the end, short and whole, is `<head>` in the golden text.

#[path = "../support/mod.rs"]
mod support;

use std::{
    fs,
    panic::catch_unwind,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

fn scenarios() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios");
    let mut found: Vec<PathBuf> = fs::read_dir(&dir)
        .expect("the directory of the scenarios")
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    found.sort();
    found
}

/// Plays one scenario and gives the text of the tree at its end.
fn play(script: &Path) -> String {
    let config = tempfile::tempdir().unwrap();
    let tree = config.path().join("tree.json");
    let flags =
        fs::read_to_string(script.with_extension("flags")).unwrap_or_else(|_| "--settle".into());
    let mut rune: Vec<&str> = vec![
        "--script",
        script.to_str().unwrap(),
        "--tree",
        tree.to_str().unwrap(),
    ];
    rune.extend(flags.lines().map(str::trim).filter(|flag| !flag.is_empty()));
    // A copy outside of the repository (the station R1): what git says of it does not depend on the checkout. The window
    // Project names the directory of the project after its root (R2): the temporary one is not a part of the golden text,
    // neither as it is given nor as the system resolves it.
    let project = support::sample_copy(config.path());
    let patch = script.with_extension("patch");
    if patch.exists() {
        support::changed_since_head(&project, &patch);
        support::trusted(config.path(), &project);
    }
    support::run(config.path(), &[&project], &rune);
    let resolved = project.canonicalize().expect("the copy is there");
    let mut text = support::accessibility_text(&tree);
    for path in [&resolved, &project] {
        text = text.replace(path.to_str().expect("a path in UTF-8"), "<sample>");
    }
    if patch.exists() {
        for name in [
            &["rev-parse", "HEAD"][..],
            // The menu of a commit has one sign more than git.
            &["rev-parse", "--short=8", "HEAD"],
            &["rev-parse", "--short", "HEAD"],
        ] {
            let head = support::git(&project, name);
            text = text.replace(head.trim(), "<head>");
        }
    }
    text
}

/// How many scenarios play at once: each is a process of its own, most of its time it waits for the core.
const AT_ONCE: usize = 4;

/// RU-9: every scenario ends with the tree of its golden text. They play a few at once, and each one that ends otherwise
/// is told.
#[test]
fn ru9_every_scenario_ends_as_its_golden_text() {
    let scenarios = scenarios();
    assert!(!scenarios.is_empty(), "no scenarios");
    for script in &scenarios {
        let name = script.file_stem().unwrap().to_str().unwrap();
        let code = name.split('-').next().unwrap_or_default();
        assert!(
            code.len() == 2
                && code.starts_with(['e', 'g', 'l', 'r', 's', 'u'])
                && code[1..].chars().all(|c| c.is_ascii_digit()),
            "{name}: the name of a scenario starts with the code of its station, such as r1-, s3- or e4-"
        );
    }
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..AT_ONCE {
            scope.spawn(|| {
                while let Some(script) = scenarios.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let name = script.file_stem().unwrap().to_str().unwrap();
                    // The panic of a scenario is written by its thread; the others go on.
                    let ended = catch_unwind(|| {
                        webcyclone_ui::testing::golden(
                            env!("CARGO_MANIFEST_DIR"),
                            &format!("scenario-{name}"),
                            &play(script),
                        );
                    });
                    if ended.is_err() {
                        failed.lock().unwrap().push(name.to_owned());
                    }
                }
            });
        }
    });
    let mut failed = failed.into_inner().unwrap();
    failed.sort();
    assert!(
        failed.is_empty(),
        "these scenarios end otherwise: {failed:?}"
    );
}
