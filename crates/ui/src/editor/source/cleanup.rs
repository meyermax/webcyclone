//! Code Cleanup… (N58, NV-121, docs/decisions/0184): the linters of the project correct what they correct by themselves, then
//! the formatter has the last word, in every file of what the person chose: the project, the files that are not committed,
//! a scope (U50), a file, a directory. The window says how many files it is about before it does anything. Silent Code
//! Cleanup does the same with the last choice and asks nothing.
//!
//! The files without a tab are made ready first: until then nothing is changed, and Stop leaves everything as it was. Then
//! the documents with a tab change, and the others are written, all of them at once. It is one change for Undo: in a tab of
//! it (`editor::groups`), or by its command and the button of the notification, also when no file of it is open.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::Path,
    sync::Arc,
};

use rune::{El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, TxHandler, col, row, text};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, LocalProject, Statuses,
    api::{
        commands::{Argument, Command, Parameter},
        diagnostics::Severity,
        documents::{DocumentEdits, Documents as _},
        errors::ApiError,
        languages::Feature,
        manifest::Contribution,
        notifications::{Notification, NotificationAction, Notifications as _},
        texts::MessageArgument,
        themes::ColorRole,
        values::{Value, ValueKind},
    },
};

use super::{
    Said, ask,
    bulk::{self, AT_ONCE, Failed, NAMED, Ready},
    controls::{Line, Sign, option},
    prettier::may_format,
    tidy::{self, Parts, Step},
};
use crate::{
    bell::{Inbox, answer_of},
    dialog,
    editor::{
        Editor,
        groups::Member,
        kinds::{protection::is_protected, types::language_of},
        language::{
            ask::Question,
            tools::{self, Services},
        },
        problems::inspection::{Scope, uncommitted},
    },
    find_in_files::{
        replace::{incomplete, nothing_to_undo},
        rewrite::{self, Back, Files},
    },
    key_contexts,
    shell::places::Focus,
    surface::{self, Face},
    window::State,
};

pub const CLEANUP: &str = "editor.code-cleanup";
pub const SILENT: &str = "editor.silent-code-cleanup";
/// Takes back the last cleanup, also without a tab.
pub const UNDO: &str = "editor.undo-code-cleanup";
/// The arguments of [`CLEANUP`]: what is chosen at first.
pub const DIRECTORY: &str = "directory";
pub const PATH: &str = "path";
/// The notification of what was changed, with the button that takes it back.
pub const CLEANED: &str = "editor.code-cleaned";
/// The one that says that nothing was to be changed.
pub const CLEAN: &str = "editor.code-was-clean";
const DONE: &str = "done";

pub const CARD: &str = "code-cleanup";
pub const RUN: &str = "code-cleanup-run";
pub const LEAVE: &str = "code-cleanup-leave";
pub const STATUS: &str = "code-cleanup-status";
const CLOSE: &str = "code-cleanup-close";

/// How many cleanups can be taken back, the last one first.
const KEPT: usize = 16;

/// The key of a choice, by its place in the list.
pub fn choice_key(at: usize) -> String {
    format!("code-cleanup-choice-{at}")
}

/// What can be chosen. Which files it is about is found out when it is chosen, and again for the next silent one.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Choice {
    Project,
    Uncommitted,
    /// A scope by its name.
    Named(String),
    File(String),
    Directory(String),
}

impl Choice {
    fn title(&self) -> String {
        let title = match self {
            Self::Project => t!("editor.problems.inspect.project"),
            Self::Uncommitted => t!("editor.problems.inspect.uncommitted"),
            Self::Named(name) => return name.clone(),
            Self::File(name) => t!("editor.problems.inspect.file", name = name),
            Self::Directory(name) => t!("editor.problems.inspect.directory", name = name),
        };
        title.into_owned()
    }

    fn scope(&self, editor: &Editor) -> Option<Scope> {
        Some(match self {
            Self::Project => Scope::Project,
            Self::Uncommitted => Scope::Uncommitted(uncommitted(editor)),
            Self::Named(name) => Scope::Named(editor.parts.scopes.find(name)?.clone()),
            Self::File(path) => Scope::File(path.clone()),
            Self::Directory(path) => Scope::Directory(path.clone()),
        })
    }
}

/// What the window keeps.
#[derive(Default)]
pub struct Window {
    open: Option<Open>,
    /// What was cleaned up the last time.
    last: Option<Choice>,
    /// The changes that can be taken back.
    made: Vec<Arc<Vec<Back>>>,
    /// The files go back.
    going_back: Option<GoingBack>,
    /// How many files changed, and of how many, until the notification says it.
    says: Option<(usize, usize)>,
}

type GoingBack = (Inbox<Result<Vec<String>, ApiError>>, Arc<Vec<Back>>);

#[cfg(test)]
impl Window {
    /// What the window says of the work; `None` when it is closed.
    pub fn said(&self) -> Option<String> {
        self.open.as_ref().map(|open| status(&open.stage))
    }

    pub fn is_going_back(&self) -> bool {
        self.going_back.is_some()
    }
}

struct Open {
    choices: Vec<Choice>,
    chosen: Choice,
    /// Nothing is asked: it begins as soon as the files are found.
    is_silent: bool,
    stage: Stage,
}

enum Stage {
    Asking {
        question: Option<Question>,
        /// `None`: they are looked for.
        files: Option<Vec<String>>,
    },
    Running(Running),
    /// Some files stay as they are.
    Failed {
        changed: usize,
        total: usize,
        failed: Vec<Failed>,
    },
}

#[derive(Default)]
struct Running {
    questions: Vec<Question>,
    /// The files without a tab that wait for their turn.
    left: VecDeque<String>,
    /// The ones with a tab: they change when all of the others are ready.
    tabs: VecDeque<String>,
    /// The texts of the documents that change now, with their tabs.
    before: BTreeMap<String, (u64, Arc<str>)>,
    total: usize,
    done: usize,
    ready: Vec<Ready>,
    /// Stop is over: something changes already.
    is_changing: bool,
    is_written: bool,
    members: Vec<Member>,
    backs: Vec<Back>,
    failed: Vec<Failed>,
}

/// What the tasks say.
pub(in crate::editor) enum Found {
    Files(Vec<String>),
    /// What came of one file.
    Of(bulk::Found),
    Written {
        backs: Vec<Back>,
        failed: Vec<Failed>,
    },
}

pub(in crate::editor) fn contributions() -> Vec<Contribution> {
    let parameter = |name: &str| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required: false,
    };
    let command = |id: &str, title: &str, condition: Option<&str>, parameters| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters,
        })
    };
    let notification = |id: &str, actions| {
        Contribution::from(Notification {
            id: id.into(),
            severity: Severity::Information,
            text_key: "editor.source.cleanup.said".into(),
            actions,
        })
    };
    let undo = NotificationAction {
        title_key: "editor.source.cleanup.undo".into(),
        command: UNDO.into(),
    };
    vec![
        command(
            CLEANUP,
            "editor.source.commands.code_cleanup",
            None,
            vec![parameter(DIRECTORY), parameter(PATH)],
        ),
        command(
            SILENT,
            "editor.source.commands.silent_code_cleanup",
            None,
            Vec::new(),
        ),
        command(
            UNDO,
            "editor.source.commands.undo_code_cleanup",
            Some(key_contexts::MAIN_WINDOW),
            Vec::new(),
        ),
        notification(CLEANED, vec![undo]),
        notification(CLEAN, Vec::new()),
    ]
}

/// The commands. `None`: not one of them.
pub(in crate::editor) fn run_command(
    s: &mut State,
    command: &str,
    args: &[Argument],
) -> Option<Result<(), ApiError>> {
    match command {
        CLEANUP | SILENT => Some(open(s, args, command == SILENT)),
        UNDO => Some(undo(s)),
        _ => None,
    }
}

/// Opens the window; a silent one only when it was not chosen yet what it is about.
fn open(s: &mut State, args: &[Argument], is_silent: bool) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    if !project.trust.is_trusted() {
        return Err(untrusted());
    }
    let window = &s.editor.parts.source.cleanup;
    let stage = window.open.as_ref().map(|open| &open.stage);
    if matches!(stage, Some(Stage::Running(_))) {
        return Ok(());
    }
    let given = |name: &str| {
        let argument = args.iter().find(|argument| argument.name == name)?;
        match &argument.value {
            Value::Text(text) if !text.is_empty() => Some(text.clone()),
            _ => None,
        }
    };
    let front = s.editor.current().map(|tab| tab.name.clone());
    // One of outside of the project is no file of it.
    let front = front.filter(|name| !name.starts_with('/'));
    let in_the_tree = match s.shell.places.focus() {
        Focus::ToolWindow(id) => s.tool_windows.selected_directory(id),
        Focus::Editors | Focus::Elsewhere => None,
    };
    let in_the_tree = in_the_tree.filter(|directory| !directory.is_empty());
    let last = window.last.clone();
    // The file is the one that is in front now.
    let last = match last {
        Some(Choice::File(_)) => front.clone().map(Choice::File),
        last => last,
    };
    let file = given(PATH).or_else(|| front.clone());
    let of_the_file = file
        .as_ref()
        .and_then(|name| Some(name.rsplit_once('/')?.0.to_owned()));
    let is_given = given(DIRECTORY).or_else(|| in_the_tree.clone());
    let directory = is_given.clone().or(of_the_file);
    let first = match (is_given, given(PATH)) {
        (Some(directory), _) => Some(Choice::Directory(directory)),
        (None, Some(path)) => Some(Choice::File(path)),
        (None, None) => None,
    };
    let mut choices = vec![Choice::Project];
    if project.services.vcs.provider().is_some() {
        choices.push(Choice::Uncommitted);
    }
    let scopes = s.editor.parts.scopes.all().iter();
    choices.extend(scopes.map(|scope| Choice::Named(scope.name.clone())));
    choices.extend(file.map(Choice::File));
    choices.extend(directory.map(Choice::Directory));
    let is_silent = is_silent && last.is_some();
    let known = last.filter(|last| is_silent || choices.contains(last));
    let first = first.filter(|_| !is_silent).or(known);
    let is_a_file = |choice: &&Choice| matches!(choice, Choice::File(_));
    let chosen = first.or_else(|| choices.iter().find(is_a_file).cloned());
    let open = Open {
        chosen: chosen.unwrap_or(Choice::Project),
        choices,
        is_silent,
        stage: Stage::Asking {
            question: None,
            files: None,
        },
    };
    s.editor.parts.source.cleanup.open = Some(open);
    count(&mut s.editor);
    Ok(())
}

fn untrusted() -> ApiError {
    ErrorCode::ProcessesUntrusted.error(
        format!("command {CLEANUP}"),
        "the project is not trusted, and its linters are programs of the project",
        "a trusted project",
        "trust the project first",
    )
}

/// Closes the window; what is not done yet is not done.
fn close(s: &mut State) {
    s.editor.parts.source.cleanup.open = None;
}

fn choose(s: &mut State, choice: Choice) {
    if let Some(open) = &mut s.editor.parts.source.cleanup.open {
        open.chosen = choice;
        count(&mut s.editor);
    }
}

/// Finds the files of what is chosen.
fn count(editor: &mut Editor) {
    let Some(open) = &editor.parts.source.cleanup.open else {
        return;
    };
    let scope = open.chosen.scope(editor);
    let services = tools::services(editor);
    let (Some(scope), Some(services), Some(link)) = (scope, services, &editor.link) else {
        return;
    };
    let (root, statuses) = (link.paths.root().to_owned(), link.vcs.statuses());
    let project = LocalProject::new(&root, services.runtime);
    let question = ask(editor, async move {
        let files = match project {
            Ok(project) => files_in(&project, &root, statuses, &scope).await,
            Err(_) => BTreeSet::new(),
        };
        Said::Cleanup(Found::Files(files.into_iter().collect()))
    });
    if let Some(open) = &mut editor.parts.source.cleanup.open {
        open.stage = Stage::Asking {
            question,
            files: None,
        };
    }
    editor.touched();
}

async fn files_in(
    project: &LocalProject,
    root: &Path,
    statuses: Arc<Statuses>,
    scope: &Scope,
) -> BTreeSet<String> {
    let everything = || vec![String::new()];
    let paths = match scope {
        Scope::Project => everything(),
        Scope::Uncommitted(paths) => paths.clone(),
        Scope::Directory(path) | Scope::File(path) => vec![path.clone()],
        Scope::Named(scope) => scope.paths().unwrap_or_else(everything),
    };
    let mut files = BTreeSet::new();
    for path in paths {
        if root.join(&path).is_file() {
            files.insert(path);
        } else {
            files.extend(bulk::files_of(project, statuses.clone(), path).await);
        }
    }
    files.retain(|file| scope.has(file));
    files
}

/// What is done with a file; nothing when nobody corrects it nor formats it.
fn steps_of(editor: &Editor, services: &Services, file: &str) -> Vec<Step> {
    if is_protected(editor, file) {
        return Vec::new();
    }
    let language = language_of(editor, file);
    let has = |feature| services.calls.has_feature(&language, feature);
    let fixes = has(Feature::CodeActions).then_some(Step::Fixes);
    let formats = has(Feature::Formatting) && may_format(&language, file);
    // As a save does it: the formatter has the last word about what a linter wrote.
    let formats = formats.then_some(Step::Format(Parts::Whole));
    fixes.into_iter().chain(formats).collect()
}

/// The button and Return.
fn go(s: &mut State) {
    let stage = s.editor.parts.source.cleanup.open.as_ref();
    match stage.map(|open| &open.stage) {
        Some(Stage::Asking { .. }) => start(&mut s.editor),
        Some(Stage::Failed { .. }) => close(s),
        Some(Stage::Running(_)) | None => {}
    }
}

/// Begins with the files that were counted.
fn start(editor: &mut Editor) {
    let window = &mut editor.parts.source.cleanup;
    let Some(open) = &mut window.open else {
        return;
    };
    let Stage::Asking {
        files: Some(files), ..
    } = &mut open.stage
    else {
        return;
    };
    if files.is_empty() && !open.is_silent {
        return;
    }
    let files = std::mem::take(files);
    window.last = Some(open.chosen.clone());
    let total = files.len();
    let (tabs, left): (Vec<_>, Vec<_>) = files
        .into_iter()
        .partition(|file| editor.named(file).is_some());
    let running = Running {
        left: left.into(),
        tabs: tabs.into(),
        total,
        ..Running::default()
    };
    if let Some(open) = &mut editor.parts.source.cleanup.open {
        open.stage = Stage::Running(running);
    }
    go_on(editor);
}

fn running(editor: &mut Editor) -> Option<&mut Running> {
    match &mut editor.parts.source.cleanup.open.as_mut()?.stage {
        Stage::Running(running) => Some(running),
        Stage::Asking { .. } | Stage::Failed { .. } => None,
    }
}

/// The next questions, or the end.
fn go_on(editor: &mut Editor) {
    editor.touched();
    let Some(services) = tools::services(editor) else {
        return;
    };
    loop {
        let Some(running) = running(editor) else {
            return;
        };
        if running.questions.len() >= AT_ONCE {
            return;
        }
        let file = match running.left.pop_front() {
            Some(file) => file,
            // The documents with a tab change when all of the others are ready.
            None if !running.is_changing && !running.questions.is_empty() => return,
            None => {
                running.is_changing = true;
                let Some(file) = running.tabs.pop_front() else {
                    break;
                };
                file
            }
        };
        let tab = editor.named(&file);
        let tab = tab.map(|tab| (tab.id, Arc::<str>::from(tab.edit.text.as_str())));
        let steps = steps_of(editor, &services, &file);
        let Some(running) = self::running(editor) else {
            return;
        };
        match (tab, running.is_changing) {
            // Somebody opened it meanwhile.
            (Some(_), false) => {
                running.tabs.push_back(file);
                continue;
            }
            // Its tab was closed meanwhile.
            (None, true) => {
                running.done += 1;
                let stale = t!("editor.source.bulk.stale").into_owned();
                running.failed.push((file, stale));
                continue;
            }
            (Some(tab), true) => {
                running.before.insert(file.clone(), tab);
            }
            (None, false) => {}
        }
        let question = bulk::of_file(editor, file, steps, |found| Said::Cleanup(Found::Of(found)));
        if let Some(running) = self::running(editor) {
            running.questions.extend(question);
        }
    }
    let Some(running) = running(editor).filter(|running| running.questions.is_empty()) else {
        return;
    };
    let ready = std::mem::take(&mut running.ready);
    if std::mem::replace(&mut running.is_written, true) || ready.is_empty() {
        end(editor);
        return;
    }
    let Some(link) = &editor.link else {
        return;
    };
    let files = Files {
        documents: services.shared.documents.clone(),
        paths: link.paths.clone(),
    };
    let question = ask(
        editor,
        async move { Said::Cleanup(write(files, ready).await) },
    );
    if let Some(running) = self::running(editor) {
        running.questions.extend(question);
    }
}

/// Writes the files, all of them at once; one that is another one by now, or may not be written, stays.
async fn write(files: Files, ready: Vec<Ready>) -> Found {
    let (mut edits, mut backs, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    for ready in ready {
        let now = files.documents.read(ready.path.clone()).await;
        let Some(now) = now.ok().filter(|now| ready.is_for(now)) else {
            failed.push((ready.path, t!("editor.source.bulk.stale").into_owned()));
            continue;
        };
        if files.is_read_only(&ready.path) {
            let why = t!("editor.source.cleanup.read_only").into_owned();
            failed.push((ready.path, why));
            continue;
        }
        let in_bytes = tidy::in_bytes(&now, &ready.edits);
        backs.push(Back::of(&ready.path, &now, &in_bytes));
        edits.push(DocumentEdits {
            path: ready.path,
            version: None,
            edits: ready.edits,
        });
    }
    let first = edits.first().map(|edits| edits.path.clone());
    if let Some(first) = first
        && let Err(error) = files.documents.apply(edits).await
    {
        // The refusal names its file itself, and no file is changed.
        failed.push((first, error.message));
        backs.clear();
    }
    Found::Written { backs, failed }
}

fn end(editor: &mut Editor) {
    let window = &mut editor.parts.source.cleanup;
    let Some(open) = &mut window.open else {
        return;
    };
    let Stage::Running(running) = &mut open.stage else {
        return;
    };
    let Running {
        backs,
        members,
        failed,
        total,
        ..
    } = std::mem::take(running);
    let changed = backs.len();
    if changed > 0 || failed.is_empty() {
        window.says = Some((changed, total));
    }
    if failed.is_empty() {
        window.open = None;
    } else {
        open.stage = Stage::Failed {
            changed,
            total,
            failed,
        };
    }
    if changed > 0 {
        let made = Arc::new(backs);
        if window.made.len() == KEPT {
            window.made.remove(0);
        }
        window.made.push(made.clone());
        editor.groups.keep_made(members, made);
    }
}

/// What a task said.
pub(super) fn heard(editor: &mut Editor, id: u64, found: Found) -> bool {
    if let Found::Files(files) = found {
        return counted(editor, id, files);
    }
    let Some(running) = running(editor) else {
        return false;
    };
    let had = running.questions.len();
    running.questions.retain(|question| !question.is(id));
    if running.questions.len() == had {
        return false;
    }
    match found {
        Found::Files(_) | Found::Of(bulk::Found::Files(_) | bulk::Found::Written { .. }) => {}
        Found::Of(bulk::Found::File(file, said)) => {
            running.done += 1;
            match said {
                Ok(ready) => running.ready.extend(ready),
                Err(why) => running.failed.push((file, why)),
            }
        }
        Found::Of(bulk::Found::Tab(file, said)) => {
            running.done += 1;
            if let Err(why) = said {
                running.failed.push((file.clone(), why));
            }
            changed(editor, file);
        }
        Found::Written { backs, failed } => {
            running.backs.extend(backs);
            running.failed.extend(failed);
        }
    }
    go_on(editor);
    true
}

/// The files of the choice are found.
fn counted(editor: &mut Editor, id: u64, files: Vec<String>) -> bool {
    let Some(services) = tools::services(editor) else {
        return false;
    };
    let is_asked = editor.parts.source.cleanup.open.as_ref().is_some_and(
        |open| matches!(&open.stage, Stage::Asking { question: Some(question), .. } if question.is(id)),
    );
    if !is_asked {
        return false;
    }
    let is_done = |file: &String| !steps_of(editor, &services, file).is_empty();
    let files: Vec<String> = files.into_iter().filter(is_done).collect();
    let Some(open) = &mut editor.parts.source.cleanup.open else {
        return false;
    };
    open.stage = Stage::Asking {
        question: None,
        files: Some(files),
    };
    if open.is_silent {
        start(editor);
    }
    true
}

/// What became of a document with a tab, also when only some of the steps were done.
fn changed(editor: &mut Editor, file: String) {
    let after = editor.named(&file).map(|tab| tab.edit.text.clone());
    let Some(running) = running(editor) else {
        return;
    };
    let (Some((tab, before)), Some(after)) = (running.before.remove(&file), after) else {
        return;
    };
    if *before == *after {
        return;
    }
    let edits = tidy::by_lines(&before, &after);
    running.backs.push(Back::of(&file, &before, &edits));
    running.members.push(Member {
        tab,
        name: file,
        // The others go back by their hashes ([`rewrite::take_back`]).
        back: Vec::new(),
        before,
        after: after.as_str().into(),
    });
}

/// Undo Code Cleanup.
fn undo(s: &mut State) -> Result<(), ApiError> {
    let window = &mut s.editor.parts.source.cleanup;
    if window.going_back.is_some()
        || matches!(&window.open, Some(open) if matches!(open.stage, Stage::Running(_)))
    {
        return Ok(());
    }
    let (Some(made), Some(project)) = (window.made.pop(), &s.project) else {
        return Err(nothing_to_undo(UNDO));
    };
    let left = rewrite::take_back(Files::of(project), made.clone());
    window.going_back = Some((answer_of(project, &s.bell, left), made));
    Ok(())
}

/// The start of a frame: what was changed is said, and what could not go back.
pub(super) fn poll(s: &mut State) -> bool {
    let window = &mut s.editor.parts.source.cleanup;
    let says = window.says.take();
    if let (Some((changed, total)), Some(project)) = (says, &s.project) {
        let id = if changed > 0 { CLEANED } else { CLEAN };
        let said = MessageArgument {
            name: DONE.into(),
            value: said(changed, total),
        };
        // The notifications are of this plugin: they are always there.
        let _ = project.services.notifications.show(id.into(), vec![said]);
    }
    let Some((inbox, made)) = &window.going_back else {
        return false;
    };
    let Some(left) = inbox.drain().pop() else {
        return false;
    };
    let error = match left {
        Ok(left) if left.is_empty() => None,
        Ok(left) => Some(incomplete("Code Cleanup", &left)),
        Err(error) => {
            // Nothing went back: it can be tried again.
            window.made.push(made.clone());
            Some(error)
        }
    };
    window.going_back = None;
    if let (Some(error), Some(project)) = (error, &s.project) {
        project.messages.command_failed(error);
    }
    true
}

// What is shown.

fn files(count: usize) -> String {
    match count {
        1 => t!("editor.source.cleanup.files_one").into_owned(),
        count => t!("editor.source.cleanup.files_other", count = count).into_owned(),
    }
}

fn said(changed: usize, total: usize) -> String {
    let said = match changed {
        0 => t!("editor.source.cleanup.clean", files = files(total)),
        changed => t!(
            "editor.source.cleanup.cleaned",
            changed = changed,
            files = files(total)
        ),
    };
    said.into_owned()
}

fn status(stage: &Stage) -> String {
    let said = match stage {
        Stage::Asking { files: None, .. } => t!("editor.source.bulk.looking"),
        Stage::Asking {
            files: Some(found), ..
        } if found.is_empty() => t!("editor.source.bulk.nothing"),
        Stage::Asking {
            files: Some(found), ..
        } => t!("editor.source.cleanup.found", files = files(found.len())),
        Stage::Running(running) if running.is_changing => t!("editor.source.bulk.writing"),
        Stage::Running(running) => t!(
            "editor.source.bulk.running",
            done = running.done,
            total = running.total
        ),
        Stage::Failed { changed, total, .. } => return said(*changed, *total),
    };
    said.into_owned()
}

pub(in crate::editor) fn view(s: &State) -> Option<El> {
    let open = s.editor.parts.source.cleanup.open.as_ref()?;
    // A silent one shows itself when there is something to wait for.
    if open.is_silent && matches!(open.stage, Stage::Asking { .. }) {
        return None;
    }
    let look = &s.look;
    let title = t!("editor.source.cleanup.title").into_owned();
    let words = |words: String, color| {
        text(words)
            .wrap_anywhere()
            .font(TextStyle::new(14., 400.))
            .color(color)
    };
    let status = words(status(&open.stage), look.text())
        .key(STATUS)
        .role("status");
    let body = match &open.stage {
        Stage::Asking { .. } => {
            let mut choices = col()
                .role("radiogroup")
                .label(t!("editor.source.cleanup.scope").into_owned());
            for (at, choice) in open.choices.iter().enumerate() {
                let title = choice.title();
                let line = Line {
                    key: choice_key(at),
                    title: &title,
                    detail: None,
                    sign: Sign::Radio,
                    is_on: open.chosen == *choice,
                };
                let choice = choice.clone();
                choices = choices.child(option(look, &line, true, move |s| {
                    choose(s, choice.clone());
                }));
            }
            // A project may have many scopes.
            let choices = choices.max_h(280.).scroll(ScrollSpec::default());
            col()
                .gap(12.)
                .child(words(
                    t!("editor.source.cleanup.about").into_owned(),
                    look.muted(),
                ))
                .child(choices)
                .child(status)
        }
        Stage::Running(_) => col().child(status),
        Stage::Failed { failed, .. } => {
            let named = failed
                .iter()
                .take(NAMED)
                .map(|(file, why)| words(tools::failed(file, why), look.color(ColorRole::Error)));
            let more = failed.len().saturating_sub(NAMED);
            let more = (more > 0).then(|| {
                let more = t!("editor.source.bulk.more", count = more).into_owned();
                words(more, look.muted())
            });
            col().gap(6.).child(status).children(named).children(more)
        }
    };
    let (can_go, can_leave, go_title, leave_title) = match &open.stage {
        Stage::Asking { files, .. } => (
            Some(files.as_ref().is_some_and(|files| !files.is_empty())),
            true,
            t!("editor.source.cleanup.run"),
            t!("confirm.cancel"),
        ),
        Stage::Running(running) => (
            None,
            !running.is_changing,
            t!("editor.source.cleanup.run"),
            t!("editor.source.bulk.stop"),
        ),
        Stage::Failed { .. } => (Some(true), false, t!("dialog.close"), t!("confirm.cancel")),
    };
    let leave = dialog::button(look, LEAVE, leave_title.into_owned(), false, |s, _| {
        close(s);
    });
    let go_button = can_go.map(|can| {
        let press = TxHandler::new(|s: &mut State, _tx: &mut Tx| go(s));
        let button = surface::button(RUN, go_title.into_owned(), Face::Main, look, press);
        match can {
            true => button,
            false => button.disabled(true).opacity(0.5),
        }
    });
    let buttons = row()
        .justify_end()
        .gap(8.)
        .children(can_leave.then_some(leave))
        .children(go_button);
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
                go(s);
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
    Some(dialog::layer("code-cleanup-layer", look, card))
}
