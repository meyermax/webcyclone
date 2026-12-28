//! The grammars of the languages of plugins in the host (PL-11, PL-16, AR-4, REL-1, SEC-1, docs/decisions/0080):
//! the modules of `tests/grammars`, built by the script of the SDK from grammars of crates.io.
//!
//! No test here has a threshold of time except the limits of the host themselves: they run in CI under load.

use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tempfile::TempDir;
use webcyclone_core::api::{errors::ApiError, languages};
use webcyclone_plugin_host::grammar::{
    Colours, Grammar, GrammarEdit, GrammarHost, GrammarLimits, GrammarSession, GrammarSettings,
    GrammarSpec,
};

mod colours;
mod hostile;
mod life;
mod looks;
mod modules;

/// The modules of the tests.
fn modules() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/grammars")
}

/// A host with the cache of compiled modules shared by the tests: a debug build of wasmtime compiles a module
/// of a megabyte in seconds.
fn host(limits: GrammarLimits) -> GrammarHost {
    let cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("grammar-cache");
    GrammarHost::new(GrammarSettings {
        cache: Some(cache),
        limits,
    })
}

/// The limits of the host with a shorter time of a request, so a grammar that never answers ends a test soon.
fn limits() -> GrammarLimits {
    GrammarLimits {
        call: Duration::from_millis(1500),
        ..GrammarLimits::default()
    }
}

/// A grammar of a plugin in a folder of its own: the module, the queries, and what the user is told.
struct Fixture {
    _folder: TempDir,
    grammar: Grammar,
    told: Arc<Mutex<Vec<ApiError>>>,
}

fn fixture(host: &GrammarHost, module: &str, highlights: &str, folds: Option<&str>) -> Fixture {
    let folder = tempfile::tempdir().expect("a folder");
    std::fs::create_dir_all(folder.path().join("grammar")).expect("a folder of the grammar");
    let source = modules().join(module);
    if source.is_file() {
        std::fs::copy(&source, folder.path().join("grammar/module.wasm")).expect("the module");
    }
    std::fs::write(folder.path().join("grammar/highlights.scm"), highlights).expect("the query");
    if let Some(folds) = folds {
        std::fs::write(folder.path().join("grammar/folds.scm"), folds).expect("the folds");
    }
    fixture_in(host, folder, folds.is_some())
}

fn fixture_in(host: &GrammarHost, folder: TempDir, folds: bool) -> Fixture {
    fixture_with(host, folder, |files| {
        files.folds = folds.then(|| "grammar/folds.scm".to_owned());
    })
}

/// A grammar in a folder, whose contribution names its module and the query of the colours, and what `more` adds.
fn fixture_with(
    host: &GrammarHost,
    folder: TempDir,
    more: impl FnOnce(&mut languages::Grammar),
) -> Fixture {
    let mut files = languages::Grammar {
        module: "grammar/module.wasm".to_owned(),
        highlights: "grammar/highlights.scm".to_owned(),
        folds: None,
        structure: None,
        injections: None,
    };
    more(&mut files);
    let told = Arc::new(Mutex::new(Vec::new()));
    let telling = told.clone();
    let grammar = host.grammar(
        GrammarSpec {
            plugin: "acme.data".to_owned(),
            language: "data".to_owned(),
            folder: folder.path().to_owned(),
            files,
        },
        Arc::new(move |error| telling.lock().unwrap().push(error)),
    );
    Fixture {
        _folder: folder,
        grammar,
        told,
    }
}

/// The answer to a text, waited for: at most a minute, a module of a megabyte is compiled first.
fn colour(
    session: &GrammarSession,
    edits: Vec<GrammarEdit>,
    text: &str,
) -> Result<Colours, ApiError> {
    waited(&session.colour(edits, text.to_owned()))
}

/// An answer, waited for.
fn waited<T>(answer: &async_channel::Receiver<Result<T, ApiError>>) -> Result<T, ApiError> {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        match answer.try_recv() {
            Ok(answer) => return answer,
            Err(async_channel::TryRecvError::Closed) => panic!("the session dropped the answer"),
            Err(async_channel::TryRecvError::Empty) => {}
        }
        assert!(Instant::now() < until, "no answer in a minute");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The edit that puts `inserted` at `at` of `text`.
fn insertion(text: &str, at: usize, inserted: &str) -> GrammarEdit {
    let point = |offset: usize| {
        let row = text[..offset].matches('\n').count();
        let column = offset - text[..offset].rfind('\n').map_or(0, |line| line + 1);
        (row, column)
    };
    let start = point(at);
    let end_row = start.0 + inserted.matches('\n').count();
    let end_column = match inserted.rfind('\n') {
        Some(line) => inserted.len() - line - 1,
        None => start.1 + inserted.len(),
    };
    GrammarEdit {
        start_byte: at,
        old_end_byte: at,
        new_end_byte: at + inserted.len(),
        start,
        old_end: start,
        new_end: (end_row, end_column),
    }
}

/// Runs as the editor keeps them: `(start, end, names of the captures)`, apart and in order.
#[derive(Clone, Debug, Default, PartialEq)]
struct Painted(Vec<(usize, usize, Vec<String>)>);

impl Painted {
    fn of(colours: &Colours) -> Self {
        let mut painted = Self::default();
        painted.take(colours);
        painted
    }

    /// The runs of the regions of an answer replace the ones there.
    fn take(&mut self, colours: &Colours) {
        let names = |list: u32| -> Vec<String> {
            colours.lists[list as usize]
                .iter()
                .map(|&capture| colours.captures[capture as usize].clone())
                .collect()
        };
        let regions: &[Range<usize>] = &colours.regions;
        self.0.retain(|run| {
            !regions
                .iter()
                .any(|region| run.0 < region.end && run.1 > region.start)
        });
        self.0.extend(
            colours
                .runs
                .iter()
                .map(|&(start, end, list)| (start, end, names(list))),
        );
        self.0.sort_by_key(|run| run.0);
    }

    /// Moves the runs by an insertion.
    fn moved(&mut self, edit: &GrammarEdit) {
        let length = edit.new_end_byte - edit.old_end_byte;
        for run in &mut self.0 {
            if run.0 >= edit.start_byte {
                run.0 += length;
            }
            if run.1 > edit.start_byte {
                run.1 += length;
            }
        }
    }

    /// The names at a byte.
    fn at(&self, offset: usize) -> Vec<String> {
        let run = self.0.iter().find(|run| run.0 <= offset && offset < run.1);
        run.map(|run| run.2.clone()).unwrap_or_default()
    }
}

/// A JSON of some thousands of lines.
fn big_json(lines: usize) -> String {
    let mut text = String::from("{\n");
    for n in 0..lines {
        text.push_str(&format!(
            "  \"key{n}\": [{n}, true, \"value {n} \\u00e9\", null, -{n}.5e3, {{\"inner\": false}}],\n"
        ));
    }
    text.push_str("  \"end\": 0\n}\n");
    text
}
