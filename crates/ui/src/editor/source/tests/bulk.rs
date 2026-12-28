//! Reformat Code and Optimize Imports of the files of a directory (N52).

use std::sync::Arc;

use rune::{Key, Runtime};
use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        commands::Argument,
        documents::DocumentEdits,
        errors::ApiError,
        languages::{CodeAction, CodeActionKind},
        text::{Position, Range, TextEdit},
        vcs::{Annotation, FileBase, FileState, FileStatus, VcsEvent},
        vcs_handler::VcsHandler,
    },
};
use webcyclone_view_api::CHECKED;

use crate::{
    editor::{
        language::{
            sample::{Answers, SampleLanguage},
            tests::{press, text, window_of},
        },
        source::bulk::{
            CARD, DIRECTORY, IMPORTS, LEAVE, MASK, ONLY_CHANGED, OPTIMIZE, PATH, REFORMAT, RUN,
            SUBDIRECTORIES,
        },
        source::prettier,
        tests::run,
    },
    testing::{TestProject, click, element, open_file, press_keys, settle, type_text, wait_until},
    window::State,
};

const VCS: &str = "samplevcs.repository";
pub(super) const BEFORE: &str = "import b\nimport a\nlet x=1\n";
pub(super) const FORMATTED: &str = "import b\nimport a\nlet x = 1\n";
const ORGANIZED: &str = "import a\nimport b\nlet x=1\n";
pub(super) const BOTH: &str = "import a\nimport b\nlet x = 1\n";

/// The files with the text, and others that nobody formats.
pub(super) const FILES: [&str; 4] = ["src/a.ts", "src/b.ts", "src/deep/c.ts", "lib/d.ts"];
const OTHERS: [&str; 2] = ["src/node_modules/e.ts", "src/notes.txt"];

pub(super) struct Desk {
    pub(super) project: TestProject,
    pub(super) rt: Runtime<State>,
    pub(super) language: Arc<SampleLanguage>,
}

impl Desk {
    /// The files of the project; `src/a.ts` has a tab. The provider formats every text the same way.
    pub(super) fn new() -> Self {
        let project = TestProject::new();
        let files = FILES.iter().skip(1).chain(&OTHERS);
        let project = files.fold(project, |project, path| project.file(path, BEFORE));
        let edit = |line, from, to, new: &str| TextEdit {
            range: Range::new(Position::new(line, from), Position::new(line, to)),
            new_text: new.into(),
        };
        let organized = |path: &&str| DocumentEdits {
            path: (*path).into(),
            version: None,
            edits: vec![edit(0, 7, 8, "a"), edit(1, 7, 8, "b")],
        };
        let answers = Answers {
            formatted: Some(vec![edit(2, 5, 6, " = ")]),
            actions: vec![CodeAction {
                title: "Organize Imports".into(),
                kind: CodeActionKind::OrganizeImports,
                preferred: false,
                data: "organize".into(),
            }],
            action_edits: FILES.iter().map(organized).collect(),
            ..Answers::default()
        };
        let (project, rt, language) = window_of(project, BEFORE, answers);
        language.forget_the_questions();
        Self {
            project,
            rt,
            language,
        }
    }

    fn open(&mut self, command: &str, name: &str, path: &str) {
        run(&self.rt, command, vec![Argument::new(name, path)]);
        wait_until(&mut self.rt, "the command ran", |s| {
            s.editor.parts.source.bulk.said().is_some()
        });
        settle(&mut self.rt, 30);
    }

    fn until(&mut self, said: &str) {
        wait_until(&mut self.rt, said, |s| {
            s.editor.parts.source.bulk.said().as_deref() == Some(said)
        });
        settle(&mut self.rt, 2);
    }

    fn is_open(&self) -> bool {
        self.rt.find(CARD).is_some()
    }

    fn is_on(&self, key: &str) -> bool {
        element(&self.rt, key).test_id.as_deref() == Some(CHECKED)
    }

    pub(super) fn on_disk(&self, path: &str) -> String {
        std::fs::read_to_string(self.project.root().join(path)).unwrap()
    }

    /// The files that have this text on the disk.
    pub(super) fn with(&self, text: &str) -> Vec<&'static str> {
        let files = FILES.into_iter().chain(OTHERS);
        files.filter(|path| self.on_disk(path) == text).collect()
    }

    /// The documents that the providers take for open ones.
    pub(super) fn known(&self) -> Vec<String> {
        let link = self.rt.state.editor.link.as_ref().expect("a project");
        let documents = link.store.documents().into_iter();
        documents.map(|document| document.path).collect()
    }

    /// The questions about the format and the imports, without their order: several files are asked about at once.
    pub(super) fn asked(&self) -> Vec<String> {
        let asked = self.language.asked().into_iter();
        let mut asked: Vec<String> = asked
            .filter(|question| {
                question.starts_with("format ") || question.starts_with("code-actions ")
            })
            .collect();
        asked.sort();
        asked
    }

    /// Version control with changes of these files.
    pub(super) fn has_changes(&self, files: &[(&str, FileState)]) {
        let project = self.rt.state.project.as_ref().expect("a project");
        let provider = webcyclone_core::testing::vcs_provider(VCS);
        let plugin = Plugin {
            handlers: Handlers {
                vcs_handler: Some(Arc::new(NoBases)),
                ..Handlers::default()
            },
            ..webcyclone_core::testing::plugin("samplevcs", vec![provider.into()])
        };
        let registry = &project.registry;
        registry
            .register(plugin, TrustLevel::BuiltIn)
            .expect("the provider");
        let statuses = files.iter().map(|(path, state)| FileStatus {
            path: (*path).into(),
            state: *state,
        });
        let vcs = &project.services.vcs;
        vcs.set_statuses(VCS, statuses.collect())
            .expect("the statuses");
    }
}

struct NoBases;

impl VcsHandler for NoBases {
    fn base(&self, _: String, _: String) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        Box::pin(async { Ok(None) })
    }

    fn annotations(
        &self,
        _: String,
        _: String,
    ) -> BoxFuture<'_, Result<Vec<Annotation>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn event(&self, _: String, _: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}

/// N52: the files of a directory and of the ones in it are written formatted, the one with a tab changes in the tab and
/// stays unsaved; what nobody formats is not touched, and no file stays open for the providers.
#[test]
fn n52_the_files_of_a_directory_are_formatted() {
    let mut desk = Desk::new();
    desk.open(REFORMAT, DIRECTORY, "src");
    let label = element(&desk.rt, CARD).label.expect("a title");
    assert_eq!(label.to_string(), "Reformat Code: src");
    assert!(desk.is_on(SUBDIRECTORIES) && !desk.is_on(IMPORTS) && !desk.is_on(ONLY_CHANGED));
    assert_eq!(desk.asked(), [""; 0], "nothing before the button");
    click(&mut desk.rt, RUN);
    desk.until("Files changed: 3 of 3");
    assert_eq!(desk.with(FORMATTED), ["src/b.ts", "src/deep/c.ts"]);
    assert_eq!(text(&desk.rt), FORMATTED);
    assert!(desk.rt.state.editor.front().unwrap().is_modified());
    let asked = ["format src/a.ts", "format src/b.ts", "format src/deep/c.ts"];
    assert_eq!(desk.asked(), asked);
    assert_eq!(desk.known(), ["src/a.ts"]);
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 30);
    assert!(!desk.is_open());
    press_keys(&mut desk.rt, "cmd-z");
    settle(&mut desk.rt, 1);
    assert_eq!(text(&desk.rt), BEFORE, "one step");
}

/// N52: the imports go before the format, and the window remembers what was chosen; Optimize Imports of a directory has
/// only them. The mask and the row of the subdirectories say which files are done.
#[test]
fn n52_the_window_says_which_files_and_what() {
    let mut desk = Desk::new();
    desk.open(REFORMAT, DIRECTORY, "src");
    click(&mut desk.rt, IMPORTS);
    click(&mut desk.rt, SUBDIRECTORIES);
    click(&mut desk.rt, MASK);
    type_text(&mut desk.rt, "*.ts, !a.*");
    assert_eq!(desk.asked(), [""; 0]);
    press(&mut desk.rt, Key::Enter);
    desk.until("Files changed: 1 of 1");
    assert_eq!(desk.with(BOTH), ["src/b.ts"]);
    assert_eq!(text(&desk.rt), BEFORE);
    press(&mut desk.rt, Key::Escape);
    settle(&mut desk.rt, 30);
    assert!(!desk.is_open());

    desk.open(OPTIMIZE, DIRECTORY, "");
    let label = element(&desk.rt, CARD).label.expect("a title");
    assert_eq!(label.to_string(), "Optimize Imports: the project");
    assert!(desk.rt.find(IMPORTS).is_none());
    assert!(!desk.is_on(SUBDIRECTORIES));
    click(&mut desk.rt, SUBDIRECTORIES);
    click(&mut desk.rt, RUN);
    // The one that is in order already is not written.
    desk.until("Files changed: 2 of 3");
    assert_eq!(desk.with(ORGANIZED), ["src/deep/c.ts", "lib/d.ts"]);
}

/// N52: with version control only the files that have changes may be done; without it the row is off.
#[test]
fn n52_only_the_changed_files() {
    let mut desk = Desk::new();
    desk.open(REFORMAT, DIRECTORY, "");
    click(&mut desk.rt, ONLY_CHANGED);
    settle(&mut desk.rt, 1);
    assert!(!desk.is_on(ONLY_CHANGED), "there is no version control");
    press(&mut desk.rt, Key::Escape);
    settle(&mut desk.rt, 30);

    desk.has_changes(&[
        ("src/deep/c.ts", FileState::Modified),
        ("lib", FileState::Untracked),
        ("src/b.ts", FileState::Ignored),
    ]);
    desk.open(REFORMAT, DIRECTORY, "");
    click(&mut desk.rt, ONLY_CHANGED);
    settle(&mut desk.rt, 1);
    assert!(desk.is_on(ONLY_CHANGED));
    click(&mut desk.rt, RUN);
    desk.until("Files changed: 2 of 2");
    assert_eq!(desk.with(FORMATTED), ["src/deep/c.ts", "lib/d.ts"]);
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 30);

    // What version control ignores is not done with the rest either.
    desk.open(REFORMAT, DIRECTORY, "src");
    click(&mut desk.rt, ONLY_CHANGED);
    click(&mut desk.rt, RUN);
    // The sample changes a text each time it is asked.
    desk.until("Files changed: 2 of 2");
    assert_eq!(desk.on_disk("src/b.ts"), BEFORE);
}

/// N52: Stop leaves the disk as it was and closes the files for the providers, also when their answers come later.
#[test]
fn n52_stop_writes_nothing() {
    let mut desk = Desk::new();
    desk.open(REFORMAT, DIRECTORY, "lib");
    desk.language.hold();
    click(&mut desk.rt, RUN);
    let language = desk.language.clone();
    wait_until(&mut desk.rt, "the question", |_| {
        let asked = language.asked();
        asked.iter().any(|question| question == "format lib/d.ts")
    });
    desk.until("0 of 1 files");
    assert_eq!(desk.known(), ["lib/d.ts", "src/a.ts"]);
    click(&mut desk.rt, LEAVE);
    settle(&mut desk.rt, 30);
    assert!(!desk.is_open());
    let link = desk.rt.state.editor.link.as_ref().unwrap();
    let store = link.store.clone();
    wait_until(&mut desk.rt, "the file is closed", |_| {
        store.documents().len() == 1
    });
    desk.language.release();
    settle(&mut desk.rt, 10);
    assert_eq!(desk.with(BEFORE).len(), FILES.len() + OTHERS.len());
}

/// Whether a line of the window starts with these words.
pub(super) fn named(desk: &Desk, said: &str) -> bool {
    let elements = desk.rt.elements().into_iter();
    let mut texts = elements.filter_map(|element| element.text);
    texts.any(|text| text.starts_with(said))
}

/// N52: a file that is another one by the time it is written, or that its provider refuses, stays, and the window names it
/// with the reason. A file of the tree is done without the window, which opens only for a refusal.
#[test]
fn n52_the_files_that_stay_are_named() {
    let mut desk = Desk::new();
    desk.open(REFORMAT, DIRECTORY, "lib");
    desk.language.hold();
    click(&mut desk.rt, RUN);
    let language = desk.language.clone();
    wait_until(&mut desk.rt, "the question", |_| {
        let asked = language.asked();
        asked.iter().any(|question| question == "format lib/d.ts")
    });
    let other = "let other=1\n";
    std::fs::write(desk.project.root().join("lib/d.ts"), other).unwrap();
    desk.language.release();
    desk.until("Files changed: 0 of 1");
    assert_eq!(desk.on_disk("lib/d.ts"), other);
    assert!(named(&desk, "lib/d.ts: the file changed"));
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 30);

    run(&desk.rt, REFORMAT, vec![Argument::new(PATH, "src/b.ts")]);
    let file = desk.project.root().join("src/b.ts");
    wait_until(&mut desk.rt, "the file is formatted", |s| {
        std::fs::read_to_string(&file).unwrap() == FORMATTED
            && s.editor.parts.source.bulk.said().is_none()
    });
    assert!(!desk.is_open());

    desk.language
        .says(|answers| answers.format_fails = Some("no such rule".into()));
    run(
        &desk.rt,
        REFORMAT,
        vec![Argument::new(PATH, "src/deep/c.ts")],
    );
    desk.until("Files changed: 0 of 1");
    assert!(desk.is_open() && named(&desk, "src/deep/c.ts: no such rule"));
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 30);

    // Nobody formats it.
    let path = vec![Argument::new(PATH, "src/notes.txt")];
    run(&desk.rt, REFORMAT, path);
    desk.until("There are no files to change here");
    assert!(desk.is_open());
}

/// L8, LG-097: Reformat with Prettier of a directory asks Prettier only, also about the files that the editor has no
/// language for, and not about the ones nobody formats; of one file it says why it stays as it is.
#[test]
fn l8_prettier_formats_the_files_of_a_directory() {
    let mut desk = Desk::new();
    let registry = desk.rt.state.project.as_ref().unwrap().registry.clone();
    desk.language.register_prettier(&registry).unwrap();
    let yaml = desk.project.root().join("src/deep/ci.yml");
    std::fs::write(&yaml, BEFORE).unwrap();
    // It is asked about, and it is nothing to tell of.
    let script = desk.project.root().join("src/deep/run.sh");
    std::fs::write(&script, BEFORE).unwrap();
    desk.open(prettier::REFORMAT_FILES, DIRECTORY, "src/deep");
    let label = element(&desk.rt, CARD).label.expect("a title");
    assert_eq!(label.to_string(), "Reformat with Prettier: src/deep");
    assert!(desk.rt.find(IMPORTS).is_none());
    click(&mut desk.rt, RUN);
    desk.until("Files changed: 2 of 3");
    assert!(!named(&desk, "src/deep/run.sh:"));
    assert_eq!(std::fs::read_to_string(&yaml).unwrap(), FORMATTED);
    assert_eq!(std::fs::read_to_string(&script).unwrap(), BEFORE);
    assert_eq!(desk.with(FORMATTED), ["src/deep/c.ts"]);
    let mut asked = desk.language.asked();
    asked.sort();
    assert_eq!(
        asked,
        [
            "prettier src/deep/c.ts",
            "prettier src/deep/ci.yml",
            "prettier src/deep/run.sh"
        ]
    );
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 30);

    let why = "it does not know files of this kind";
    desk.language
        .says(|answers| answers.format_fails = Some(why.into()));
    let path = vec![Argument::new(PATH, "src/notes.txt")];
    run(&desk.rt, prettier::REFORMAT_FILES, path);
    desk.until("Files changed: 0 of 1");
    assert!(desk.is_open());
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 30);
    // Whoever asks about the one file hears of it.
    let path = vec![Argument::new(PATH, "src/deep/run.sh")];
    run(&desk.rt, prettier::REFORMAT_FILES, path);
    desk.until("Files changed: 0 of 1");
}

/// N52: a tab that opens while its file is on the way is the one that counts: the file is not written under it.
#[test]
fn n52_a_file_that_opens_meanwhile_is_left_to_its_tab() {
    let mut desk = Desk::new();
    desk.open(REFORMAT, DIRECTORY, "lib");
    desk.language.hold();
    click(&mut desk.rt, RUN);
    let language = desk.language.clone();
    wait_until(&mut desk.rt, "the question", |_| {
        let asked = language.asked();
        asked.iter().any(|question| question == "format lib/d.ts")
    });
    open_file(&mut desk.rt, "lib/d.ts");
    desk.language.release();
    desk.until("Files changed: 0 of 1");
    assert_eq!(desk.on_disk("lib/d.ts"), BEFORE);
    assert_eq!(text(&desk.rt), BEFORE);
    assert_eq!(desk.known(), ["lib/d.ts", "src/a.ts"]);
}
