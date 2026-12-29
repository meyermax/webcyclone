//! Reformat Code and Optimize Imports of many files (N52, docs/decisions/0183): the ones of a directory of the project, by
//! a mask, or only the ones that version control has changes of. The window asks what to do, then counts the files and says
//! what went wrong.
//!
//! The providers work with open documents, so a file without a tab is one for them while its question is on the way
//! ([`Hidden`]). Nothing is written before all of the files are ready: Stop leaves the disk as it was. A file with a tab
//! changes in it, in one step of undo, and stays unsaved.

use std::{
    collections::{VecDeque, hash_map::DefaultHasher},
    hash::{Hash as _, Hasher as _},
    sync::Arc,
};

use rune::{El, Key, KeyEvent, TextEdit, TextStyle, Tx, TxHandler, col, row, text, text_input};
use rust_i18n::t;
use webcyclone_core::{
    Calls, LocalProject, ProjectPaths, Statuses,
    api::{
        BoxFuture,
        documents::{
            Document as Record, DocumentEdits, DocumentEvent, Documents as _, Indentation,
        },
        languages::Feature,
        project::{EntryKind, Project as _},
        text::{Range as Place, TextEdit as Edit},
        themes::ColorRole,
        vcs::FileState,
    },
    documents::{DocumentStore, OpenDocument, editorconfig::EditorConfigs},
};

use super::{
    Said, ask,
    controls::{Line, Sign, option},
    prettier::{self, may_format},
    saving,
    tidy::{self, Parts, Step, Then},
};
use crate::{
    dialog,
    editor::{
        Editor,
        code_view::settings::is_on,
        kinds::{self, indents, protection::is_protected, types::language_of},
        language::{
            ask::Question,
            tools::{self, Services},
        },
        plugin,
        text::{self as places, Snapshot},
        typing::change::edited,
    },
    project::Project,
    surface::{self, Face},
    window::State,
};

/// Reformat Code of the files of a directory, or of a file.
pub const REFORMAT: &str = "editor.reformat-files";
/// Optimize Imports of them.
pub const OPTIMIZE: &str = "editor.optimize-imports-in-files";
/// The arguments: a directory of the project, whose window asks, or a file, which is done at once. Without them it is the
/// whole project.
pub const DIRECTORY: &str = "directory";
pub const PATH: &str = "path";

pub const CARD: &str = "reformat-files";
pub const RUN: &str = "reformat-files-run";
pub const STATUS: &str = "reformat-files-status";
pub const LEAVE: &str = "reformat-files-leave";
const CLOSE: &str = "reformat-files-close";
pub const SUBDIRECTORIES: &str = "reformat-files-subdirectories";
pub const ONLY_CHANGED: &str = "reformat-files-only-changed";
pub const IMPORTS: &str = "reformat-files-imports";
pub const MASK: &str = "reformat-files-mask";

/// How many files are asked about at once.
pub(super) const AT_ONCE: usize = 4;
/// How many of the files that failed the window names.
pub(super) const NAMED: usize = 6;
/// What nobody formats, also when version control does not say so.
const PASSED: [&str; 4] = [".git", ".hg", ".svn", "node_modules"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editor) enum What {
    Reformat,
    /// Reformat with Prettier (L8).
    Prettier,
    Imports,
}

impl What {
    /// What a command does.
    pub(in crate::editor) fn of(command: &str) -> Self {
        match command {
            OPTIMIZE => Self::Imports,
            prettier::REFORMAT_FILES => Self::Prettier,
            _ => Self::Reformat,
        }
    }
}

/// What a person chose the last time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chosen {
    subdirectories: bool,
    only_changed: bool,
    imports: bool,
}

/// What the window keeps.
pub struct Window {
    open: Option<Open>,
    chosen: Chosen,
    mask: TextEdit,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            open: None,
            chosen: Chosen {
                subdirectories: true,
                only_changed: false,
                imports: false,
            },
            mask: TextEdit::new(""),
        }
    }
}

#[cfg(test)]
impl Window {
    /// What the window says of the work; `None` when it is closed.
    pub fn said(&self) -> Option<String> {
        self.open.as_ref().map(|open| status(&open.stage))
    }
}

struct Open {
    what: What,
    /// The directory or the file; the root is empty.
    path: String,
    is_directory: bool,
    /// Whether version control says anything.
    has_statuses: bool,
    services: Services,
    root: std::path::PathBuf,
    statuses: Arc<Statuses>,
    stage: Stage,
}

enum Stage {
    Asking,
    Running(Running),
    Done {
        changed: usize,
        total: usize,
        failed: Vec<Failed>,
    },
}

/// A file and why it stays as it is.
pub(super) type Failed = (String, String);

#[derive(Default)]
struct Running {
    questions: Vec<Question>,
    /// The files that wait for their turn.
    left: VecDeque<String>,
    total: usize,
    done: usize,
    /// The files with a tab that changed.
    changed: usize,
    ready: Vec<Ready>,
    failed: Vec<Failed>,
    is_writing: bool,
}

/// The new text of a file that has no tab.
pub(in crate::editor) struct Ready {
    pub(super) path: String,
    /// Of the text the edits are for.
    hash: u64,
    pub(super) edits: Vec<Edit>,
}

impl Ready {
    /// Whether the edits are for this text.
    pub(super) fn is_for(&self, text: &str) -> bool {
        hash(text) == self.hash
    }
}

/// What the tasks say.
pub(in crate::editor) enum Found {
    Files(Vec<String>),
    /// What came of one file; `None`: there is nothing to change in it.
    File(String, Result<Option<Ready>, String>),
    /// The same of a file with a tab: whether it changed.
    Tab(String, Result<bool, String>),
    Written {
        changed: usize,
        failed: Vec<Failed>,
    },
}

/// The names that a list of masks lets in: `*.ts, !*.spec.ts`. Without a mask that lets in, all of them.
fn fits(masks: &str, name: &str) -> bool {
    let masks = masks.split([',', ';', ' ']).filter(|mask| !mask.is_empty());
    let (mut has_any, mut is_in) = (false, false);
    for mask in masks {
        match mask.strip_prefix('!') {
            Some(mask) if matches(mask.as_bytes(), name.as_bytes()) => return false,
            Some(_) => {}
            None => {
                has_any = true;
                is_in |= matches(mask.as_bytes(), name.as_bytes());
            }
        }
    }
    is_in || !has_any
}

/// `*` is any part of a name, `?` a letter of it; the case is not looked at.
fn matches(mask: &[u8], name: &[u8]) -> bool {
    let (mut at, mut from) = (0, 0);
    // Where the last `*` is, and what of the name it has taken.
    let mut star = None;
    while from < name.len() {
        match mask.get(at) {
            Some(b'*') => {
                star = Some((at, from));
                at += 1;
            }
            Some(byte) if *byte == b'?' || byte.eq_ignore_ascii_case(&name[from]) => {
                at += 1;
                from += 1;
            }
            _ => {
                let Some((of, taken)) = star else {
                    return false;
                };
                star = Some((of, taken + 1));
                at = of + 1;
                from = taken + 1;
            }
        }
    }
    mask[at..].iter().all(|byte| *byte == b'*')
}

fn is_changed(state: Option<FileState>) -> bool {
    matches!(
        state,
        Some(
            FileState::Added
                | FileState::Modified
                | FileState::Renamed
                | FileState::Untracked
                | FileState::Conflicted
        )
    )
}

// The window.

/// The command: of a row of the tree, by its menu, or of the project.
pub(in crate::editor) fn open(
    editor: &mut Editor,
    project: Option<&Project>,
    what: What,
    directory: Option<String>,
    path: Option<String>,
) {
    let (Some(project), Some(services)) = (project, tools::services(editor)) else {
        return;
    };
    let vcs = &project.services.vcs;
    let is_directory = path.is_none();
    let open = Open {
        what,
        path: path.or(directory).unwrap_or_default(),
        is_directory,
        has_statuses: vcs.provider().is_some(),
        services,
        root: project.root.clone(),
        statuses: vcs.statuses(),
        stage: Stage::Asking,
    };
    editor.parts.source.bulk.open = Some(open);
    editor.touched();
    if !is_directory {
        start(editor);
    }
}

/// Closes the window; what is not written yet is not written.
fn close(s: &mut State) {
    s.editor.parts.source.bulk.open = None;
}

/// The button and Return.
fn run(s: &mut State) {
    let stage = s.editor.parts.source.bulk.open.as_ref();
    match stage.map(|open| &open.stage) {
        Some(Stage::Asking) => start(&mut s.editor),
        Some(Stage::Done { .. }) => close(s),
        Some(Stage::Running(_)) | None => {}
    }
}

/// Finds the files.
fn start(editor: &mut Editor) {
    let bulk = &mut editor.parts.source.bulk;
    let (chosen, mask) = (bulk.chosen, bulk.mask.text.clone());
    let Some(open) = &mut bulk.open else {
        return;
    };
    open.stage = Stage::Running(Running::default());
    if !open.is_directory {
        let file = vec![open.path.clone()];
        take(editor, file);
        return;
    }
    let walk = Walk {
        chosen: Chosen {
            only_changed: chosen.only_changed && open.has_statuses,
            ..chosen
        },
        mask,
        statuses: open.statuses.clone(),
    };
    let project = LocalProject::new(&open.root, open.services.runtime.clone());
    let directory = open.path.clone();
    let task = async move {
        let mut files = Vec::new();
        if let Ok(project) = project {
            walk.files(&project, directory, &mut files).await;
        }
        files.sort();
        Said::Bulk(Found::Files(files))
    };
    let question = ask(editor, task);
    if let Some(running) = running(editor) {
        running.questions.extend(question);
    }
    editor.touched();
}

fn running(editor: &mut Editor) -> Option<&mut Running> {
    match &mut editor.parts.source.bulk.open.as_mut()?.stage {
        Stage::Running(running) => Some(running),
        Stage::Asking | Stage::Done { .. } => None,
    }
}

/// Which files of a directory are wanted.
struct Walk {
    chosen: Chosen,
    mask: String,
    statuses: Arc<Statuses>,
}

impl Walk {
    fn files<'a>(
        &'a self,
        project: &'a LocalProject,
        directory: String,
        files: &'a mut Vec<String>,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let Ok(entries) = project.read_directory(directory.clone()).await else {
                return; // it is gone, or not ours to read
            };
            for entry in entries {
                let path = match directory.is_empty() {
                    true => entry.name.clone(),
                    false => format!("{directory}/{}", entry.name),
                };
                let state = self.statuses.of(&path);
                let is_passed = state == Some(FileState::Ignored)
                    || self.chosen.only_changed && !is_changed(state);
                match entry.kind {
                    _ if is_passed => {}
                    // A link may lead above.
                    EntryKind::Directory if entry.symbolic_link => {}
                    EntryKind::Directory => {
                        let is_ours = !PASSED.contains(&entry.name.as_str());
                        if self.chosen.subdirectories && is_ours {
                            self.files(project, path, files).await;
                        }
                    }
                    EntryKind::File if fits(&self.mask, &entry.name) => files.push(path),
                    _ => {}
                }
            }
        })
    }
}

/// Every file of a directory and of the ones in it that version control does not leave out (U39).
pub(in crate::editor) async fn files_of(
    project: &LocalProject,
    statuses: Arc<Statuses>,
    directory: String,
) -> Vec<String> {
    let walk = Walk {
        chosen: Chosen {
            subdirectories: true,
            only_changed: false,
            imports: false,
        },
        mask: String::new(),
        statuses,
    };
    let mut files = Vec::new();
    walk.files(project, directory, &mut files).await;
    files
}

/// The files that somebody can do, and the first questions about them.
fn take(editor: &mut Editor, files: Vec<String>) {
    let Some(open) = &editor.parts.source.bulk.open else {
        return;
    };
    let what = open.what;
    let calls = open.services.calls.clone();
    // Who asks about one file hears why it is not done.
    let is_one = !open.is_directory && what == What::Prettier;
    let can = |file: &String| {
        let language = language_of(editor, file);
        let can = match what {
            What::Reformat => {
                calls.has_feature(&language, Feature::Formatting) && may_format(&language, file)
            }
            What::Prettier => is_one || may_format(&language, file),
            What::Imports => calls.has_feature(&language, Feature::CodeActions),
        };
        can && !is_protected(editor, file)
    };
    let files: VecDeque<String> = files.into_iter().filter(can).collect();
    if let Some(running) = running(editor) {
        running.total = files.len();
        running.left = files;
    }
    go_on(editor);
}

/// The next questions, or the end.
fn go_on(editor: &mut Editor) {
    editor.touched();
    loop {
        let Some(running) = running(editor) else {
            return;
        };
        if running.questions.len() >= AT_ONCE {
            return;
        }
        let Some(file) = running.left.pop_front() else {
            break;
        };
        let question = question(editor, file);
        if let Some(running) = self::running(editor) {
            running.questions.extend(question);
        }
    }
    let Some(running) = running(editor).filter(|running| running.questions.is_empty()) else {
        return;
    };
    if running.is_writing || running.ready.is_empty() {
        end(editor);
        return;
    }
    running.is_writing = true;
    let ready = std::mem::take(&mut running.ready);
    let Some(services) = tools::services(editor) else {
        return;
    };
    let task = async move { Said::Bulk(write(&services, ready).await) };
    let question = ask(editor, task);
    if let Some(running) = self::running(editor) {
        running.questions.extend(question);
    }
}

fn end(editor: &mut Editor) {
    let Some(open) = &mut editor.parts.source.bulk.open else {
        return;
    };
    let Stage::Running(running) = &mut open.stage else {
        return;
    };
    let failed = std::mem::take(&mut running.failed);
    let (changed, total) = (running.changed, running.total);
    // One file that went well shows itself.
    if !open.is_directory && failed.is_empty() && total > 0 {
        editor.parts.source.bulk.open = None;
        return;
    }
    open.stage = Stage::Done {
        changed,
        total,
        failed,
    };
}

/// Asks about one file.
fn question(editor: &mut Editor, file: String) -> Option<Question> {
    let bulk = &editor.parts.source.bulk;
    let open = bulk.open.as_ref()?;
    let steps = match open.what {
        What::Imports => vec![Step::Imports],
        What::Prettier if open.is_directory => vec![Step::PrettierOfMany],
        What::Prettier => vec![Step::Prettier(Parts::Whole)],
        What::Reformat if bulk.chosen.imports && open.is_directory => {
            vec![Step::Imports, Step::Format(Parts::Whole)]
        }
        What::Reformat => vec![Step::Format(Parts::Whole)],
    };
    of_file(editor, file, steps, Said::Bulk)
}

/// Asks for the steps of one file, with a tab or without; `say` makes of what comes of it what the window hears.
pub(super) fn of_file(
    editor: &mut Editor,
    file: String,
    steps: Vec<Step>,
    say: fn(Found) -> Said,
) -> Option<Question> {
    if let Some(id) = editor.named(&file).map(|tab| tab.id) {
        let (told, heard) = async_channel::bounded(1);
        tidy::start(editor, id, steps, Then::Tell(told), None);
        let task = async move {
            let said = heard.recv().await;
            say(Found::Tab(file, said.unwrap_or(Ok(false))))
        };
        return ask(editor, task);
    }
    let work = work(editor, &file, steps)?;
    ask(editor, async move {
        let found = work.done(&file).await;
        say(Found::File(file, found))
    })
}

/// The steps of a file without a tab.
pub(super) fn work(editor: &Editor, file: &str, steps: Vec<Step>) -> Option<Work> {
    let services = tools::services(editor)?;
    let link = editor.link.as_ref()?;
    let says = is_on(&link.settings, saving::EDITORCONFIG);
    let detects = is_on(&link.settings, kinds::settings::DETECTS);
    let by_default = kinds::settings::indentation_of(editor, indents::Said::default());
    Some(Work {
        services,
        paths: link.paths.clone(),
        store: link.store.clone(),
        language: language_of(editor, file),
        indentation: Box::new(move |mut said: indents::Said| {
            if !says {
                said.properties = Default::default();
            }
            said.with(by_default, detects)
        }),
        steps,
    })
}

/// What a task said.
pub(super) fn heard(editor: &mut Editor, id: u64, found: Found) -> bool {
    let Some(running) = running(editor) else {
        return false;
    };
    let had = running.questions.len();
    running.questions.retain(|question| !question.is(id));
    if running.questions.len() == had {
        return false;
    }
    match found {
        Found::Files(files) => {
            take(editor, files);
            return true;
        }
        Found::File(_, Ok(ready)) => {
            running.ready.extend(ready);
            running.done += 1;
        }
        Found::Tab(_, Ok(changed)) => {
            running.changed += usize::from(changed);
            running.done += 1;
        }
        Found::File(file, Err(why)) | Found::Tab(file, Err(why)) => {
            running.failed.push((file, why));
            running.done += 1;
        }
        Found::Written { changed, failed } => {
            running.changed += changed;
            running.failed.extend(failed);
        }
    }
    go_on(editor);
    true
}

// A file without a tab.

pub(super) struct Work {
    services: Services,
    paths: Arc<ProjectPaths>,
    store: DocumentStore,
    language: String,
    indentation: Box<dyn Fn(indents::Said) -> Indentation + Send + Sync>,
    steps: Vec<Step>,
}

/// A document that is open for the providers only. It is closed for them when this is dropped, also when a person stops
/// everything; the tab that somebody opened meanwhile stays.
pub(super) struct Hidden {
    store: DocumentStore,
    calls: Calls,
    record: Record,
}

impl Hidden {
    /// Nobody sees it until it has a text.
    pub(super) fn new(store: DocumentStore, calls: Calls, record: Record) -> Self {
        Self {
            store,
            calls,
            record,
        }
    }

    /// The next version of the text.
    pub(super) fn put(&mut self, text: &Arc<str>) {
        self.record.version = self.store.next_version();
        self.store.put(OpenDocument {
            document: self.record.clone(),
            text: Arc::new(Snapshot::new(text.clone(), (0, 0))),
            is_modified: true,
        });
        let opened = DocumentEvent::Opened(self.record.clone());
        self.calls.document_event(&self.record.language, opened);
    }

    fn is_ours(&self) -> bool {
        let open = self.store.get(&self.record.path);
        open.is_some_and(|open| open.document.version == self.record.version)
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        if self.is_ours() {
            self.store.remove(&self.record.path);
            let closed = DocumentEvent::Closed(self.record.path.clone());
            self.calls.document_event(&self.record.language, closed);
        }
    }
}

impl Work {
    pub(super) async fn done(self, path: &str) -> Result<Option<Ready>, String> {
        let opened = plugin::read(&self.paths, &EditorConfigs::new(), path);
        let opened = opened.map_err(|error| error.message)?;
        let before: Arc<str> = opened.read.file.text.as_str().into();
        let stale = || t!("editor.source.bulk.stale").into_owned();
        if self.store.get(path).is_some() {
            return Err(stale());
        }
        let mut hidden = Hidden {
            store: self.store.clone(),
            calls: self.services.calls.clone(),
            record: Record {
                path: path.to_owned(),
                language: self.language.clone(),
                version: 0,
                indentation: (self.indentation)(opened.indents),
            },
        };
        let mut now = before.clone();
        for step in &self.steps {
            hidden.put(&now);
            let edits = self.edits(&hidden.record, step).await?;
            if !hidden.is_ours() {
                return Err(stale());
            }
            now = edited(&now, &tidy::in_bytes(&now, &edits)).into();
        }
        drop(hidden);
        let position = |at| places::position(&before, at);
        let edits = tidy::by_lines(&before, &now).into_iter();
        let edits: Vec<Edit> = edits
            .map(|(range, new_text)| Edit {
                range: Place::new(position(range.start), position(range.end)),
                new_text,
            })
            .collect();
        Ok((!edits.is_empty()).then(|| Ready {
            path: path.to_owned(),
            hash: hash(&before),
            edits,
        }))
    }

    /// What the providers say to a step.
    async fn edits(&self, record: &Record, step: &Step) -> Result<Vec<Edit>, String> {
        let answer = match step {
            Step::Imports | Step::Fixes => match tidy::acted(&self.services, record, step) {
                Ok(edits) => edits.await,
                // Nobody has imports in this language.
                Err(_) => return Ok(Vec::new()),
            },
            Step::Format(_) | Step::Prettier(_) | Step::PrettierOfMany => {
                match tidy::formatted(&self.services.calls, record, step, None) {
                    Ok(edits) => edits.await.map(Option::unwrap_or_default),
                    Err(error) => Err(error),
                }
            }
        };
        answer.map_err(|error| error.message)
    }
}

fn hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Writes the files, all of them at once; a file that is another one by now stays.
pub(super) async fn write(services: &Services, ready: Vec<Ready>) -> Found {
    let documents = &services.shared.documents;
    let (mut edits, mut failed) = (Vec::new(), Vec::new());
    for Ready {
        path,
        hash: known,
        edits: of_the_file,
    } in ready
    {
        let now = documents.read(path.clone()).await;
        if now.is_ok_and(|now| hash(&now) == known) {
            edits.push(DocumentEdits {
                path,
                version: None,
                edits: of_the_file,
            });
        } else {
            failed.push((path, t!("editor.source.bulk.stale").into_owned()));
        }
    }
    let changed = edits.len();
    if changed == 0 {
        return Found::Written { changed, failed };
    }
    let first = edits[0].path.clone();
    match documents.apply(edits).await {
        Ok(()) => Found::Written { changed, failed },
        Err(error) => {
            // The refusal names its file itself.
            failed.push((first, error.message));
            Found::Written { changed: 0, failed }
        }
    }
}

// What is shown.

fn title(open: &Open) -> String {
    let name = match open.path.as_str() {
        "" => t!("editor.source.bulk.project").into_owned(),
        path => path.to_owned(),
    };
    let title = match open.what {
        What::Reformat => t!("editor.source.bulk.reformat", name = name),
        What::Prettier => t!("editor.source.bulk.prettier", name = name),
        What::Imports => t!("editor.source.bulk.imports", name = name),
    };
    title.into_owned()
}

/// What the window says of the work.
fn status(stage: &Stage) -> String {
    let said = match stage {
        Stage::Asking => return String::new(),
        Stage::Running(running) if running.is_writing => t!("editor.source.bulk.writing"),
        Stage::Running(running) if running.total == 0 => t!("editor.source.bulk.looking"),
        Stage::Running(running) => t!(
            "editor.source.bulk.running",
            done = running.done,
            total = running.total
        ),
        Stage::Done { total: 0, .. } => t!("editor.source.bulk.nothing"),
        Stage::Done { changed, total, .. } => {
            t!("editor.source.bulk.done", changed = changed, total = total)
        }
    };
    said.into_owned()
}

fn choices(open: &Open, bulk: &Window, look: &webcyclone_view_api::Look) -> El {
    let chosen = bulk.chosen;
    let row_of = |key: &str, title: String, is_on, is_possible, choose: fn(&mut Chosen)| {
        let line = Line {
            key: key.to_owned(),
            title: &title,
            detail: None,
            sign: Sign::Check,
            is_on,
        };
        option(look, &line, is_possible, move |s| {
            choose(&mut s.editor.parts.source.bulk.chosen);
        })
    };
    let imports = (open.what == What::Reformat).then(|| {
        let title = t!("editor.commands.optimize_imports").into_owned();
        row_of(IMPORTS, title, chosen.imports, true, |chosen| {
            chosen.imports = !chosen.imports;
        })
    });
    let subdirectories = t!("editor.source.bulk.subdirectories").into_owned();
    let only_changed = t!("editor.source.bulk.only_changed").into_owned();
    let words = TextStyle::new(14., 400.);
    let label = t!("editor.source.bulk.mask").into_owned();
    let field = text_input(&bulk.mask, words)
        .key(MASK)
        .label(label.clone())
        .single_line()
        .grow(1.)
        .placeholder("*.ts, !*.spec.ts", look.muted())
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(|s: &mut State| Some(&mut s.editor.parts.source.bulk.mask));
    col()
        .gap(4.)
        .child(row_of(
            SUBDIRECTORIES,
            subdirectories,
            chosen.subdirectories,
            true,
            |chosen| chosen.subdirectories = !chosen.subdirectories,
        ))
        .child(row_of(
            ONLY_CHANGED,
            only_changed,
            chosen.only_changed && open.has_statuses,
            open.has_statuses,
            |chosen| chosen.only_changed = !chosen.only_changed,
        ))
        .children(imports)
        .child(
            row()
                .gap(8.)
                .center_y()
                .child(text(label).font(words).color(look.text()).a11y_hidden())
                .child(surface::field_box(false, look).grow(1.).child(field)),
        )
}

pub(in crate::editor) fn view(s: &State) -> Option<El> {
    let bulk = &s.editor.parts.source.bulk;
    let open = bulk.open.as_ref()?;
    let is_running = matches!(open.stage, Stage::Running(_));
    if is_running && !open.is_directory {
        return None; // the window would only flash
    }
    let look = &s.look;
    let title = title(open);
    let words = |words: String, color| {
        text(words)
            .wrap_anywhere()
            .font(TextStyle::new(14., 400.))
            .color(color)
    };
    let body = match &open.stage {
        Stage::Asking => choices(open, bulk, look),
        stage @ Stage::Running(_) => {
            col().child(words(status(stage), look.text()).key(STATUS).role("status"))
        }
        stage @ Stage::Done { failed, .. } => {
            let named = failed
                .iter()
                .take(NAMED)
                .map(|(file, why)| words(tools::failed(file, why), look.color(ColorRole::Error)));
            let more = failed.len().saturating_sub(NAMED);
            let more = (more > 0).then(|| {
                let more = t!("editor.source.bulk.more", count = more).into_owned();
                words(more, look.muted())
            });
            col()
                .gap(6.)
                .child(words(status(stage), look.text()).key(STATUS).role("status"))
                .children(named)
                .children(more)
        }
    };
    let is_asking = matches!(open.stage, Stage::Asking);
    let leave = match is_running {
        true => t!("editor.source.bulk.stop"),
        false => t!("confirm.cancel"),
    };
    let leave = dialog::button(look, LEAVE, leave.into_owned(), false, |s, _| {
        close(s);
    });
    let go = match is_asking {
        true => t!("editor.source.reformat_file.run"),
        false => t!("dialog.close"),
    };
    let go = surface::button(
        RUN,
        go.into_owned(),
        Face::Main,
        look,
        TxHandler::new(|s: &mut State, _tx: &mut Tx| run(s)),
    );
    let buttons = row()
        .justify_end()
        .gap(8.)
        .children((is_asking || is_running).then_some(leave))
        .children((!is_running).then_some(go));
    let card = surface::card(look.editor_card(), look)
        .key(CARD)
        .role("dialog")
        .label(title.clone())
        .w(480.)
        .padding(16.)
        .gap(12.)
        .modal(true, close)
        .key_layer(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
            let is_return = matches!(event.key, Key::Enter);
            if is_return {
                run(s);
            }
            is_return
        })
        .child(
            text(title)
                .role("heading")
                .focusable(true)
                .wrap_anywhere()
                .pr(24.)
                .font(TextStyle::new(16., 600.))
                .color(look.text()),
        )
        .child(body)
        .child(buttons)
        .child(surface::cross(
            CLOSE,
            t!("dialog.close").into_owned(),
            look,
            TxHandler::new(|s: &mut State, _tx: &mut Tx| close(s)),
        ));
    Some(dialog::layer("reformat-files-layer", look, card))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n52_the_masks_say_which_files_are_done() {
        for (masks, name, is_in) in [
            ("", "a.ts", true),
            ("*.ts", "a.ts", true),
            ("*.ts", "a.tsx", false),
            ("*.TS", "a.ts", true),
            ("*.ts, *.css", "a.css", true),
            ("!*.spec.ts", "a.ts", true),
            ("!*.spec.ts", "a.spec.ts", false),
            ("*.ts,!*.spec.ts", "a.spec.ts", false),
            ("a?.ts", "ab.ts", true),
            ("a?.ts", "a.ts", false),
            ("*a*b*", "xaxbx", true),
            ("*ab", "aab", true),
            ("a", "ab", false),
        ] {
            assert_eq!(fits(masks, name), is_in, "{masks} {name}");
        }
    }
}
