//! Replace in Files (N11): the window of Find in Files with a field for what takes the place of the matches. Replace
//! changes the chosen line and goes on to the next one; Replace All looks for all the matches first, asks how many of them
//! in how many files, and changes them at once ([`rewrite`]).
//!
//! Undo in a tab takes the whole change back in all its files (`editor::groups`). Undo Replace in Files, which the
//! notification of Replace All has as its button, does it without a tab too: the files may all be closed.
//!
//! The files that are not the person's own, the ones of libraries, stay as they are: a single one of them is asked about
//! before it is changed (E22), and nobody reads a thousand questions.

use std::sync::Arc;

use rune::{El, Key, KeyEvent, Mods, Tx};
use rust_i18n::t;
use webcyclone_core::api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    languages::Location,
    manifest::Contribution,
    notifications::{Notification, NotificationAction, Notifications as _},
    texts::MessageArgument,
    values::{Value, ValueKind},
};

use super::{
    Asked, FindInFiles, again, close, follow,
    live::{Found, Live, place_of},
    open,
    rewrite::{self, Back, Files, Made, Places, Rewrite},
    view::counted,
    within,
};
use crate::{
    bell::{Inbox, answer_of},
    dialog::{self, Words},
    editor::{find, kinds::protection, plugin::language_command},
    key_contexts,
    plugin::DIRECTORY,
    surface::{self, Face},
    window::State,
};

/// The command that opens the window with the field of the replacement; it may get the directory to replace in (UI-68).
pub const REPLACE_IN_FILES: &str = "editor.replace-in-files";
/// The command that takes the last change of the window back.
pub const UNDO: &str = "editor.undo-replace-in-files";
/// The notification of Replace All.
pub const REPLACED: &str = "editor.replaced-in-files";
/// Its argument: how much was replaced.
const DONE: &str = "done";

/// The question of Replace All.
pub const QUESTION: &str = "replace-in-files-question";
pub const DETAIL: &str = "replace-in-files-detail";
pub const CONFIRM: &str = "replace-in-files-confirm";
pub const CANCEL: &str = "replace-in-files-cancel";

/// Replace All changes at most so many lines at once: the most that a source of the search gives.
pub const MOST: u32 = 10_000;
/// How many changes can be taken back, the last one first.
const KEPT: usize = 16;
/// How much of a text the question shows, in characters.
const SHOWN: usize = 80;

/// What the window replaces now, and what it replaced.
#[derive(Default)]
pub struct Replacing {
    stage: Option<Stage>,
    pub(super) made: Vec<Arc<Vec<Back>>>,
}

enum Stage {
    /// All the matches are looked for: the list has the first thousand lines only, and maybe not all of them yet.
    Counting(Box<Live>),
    Asking(Plan),
    /// The files are changed; with the line of the list and its query when it is one line.
    Working(Inbox<Result<Made, ApiError>>, Option<(Asked, Location)>),
    TakingBack(Inbox<Result<Vec<String>, ApiError>>, Arc<Vec<Back>>),
}

/// What Replace All does once the person says so.
struct Plan {
    rewrite: Rewrite,
    files: Vec<String>,
    matches: usize,
    /// How many files are not the person's own: they stay as they are.
    foreign: usize,
}

impl Replacing {
    /// Whether something goes on that the next change waits for.
    pub fn is_busy(&self) -> bool {
        self.stage.is_some()
    }

    /// Whether the person is asked about Replace All.
    pub fn is_asking(&self) -> bool {
        matches!(self.stage, Some(Stage::Asking(_)))
    }

    /// What goes on, for the status of the window.
    pub(super) fn says(&self) -> Option<String> {
        match self.stage {
            Some(Stage::Counting(_)) => Some(t!("find_in_files.counting").into_owned()),
            Some(Stage::Working(..) | Stage::TakingBack(..)) => {
                Some(t!("find_in_files.replacing").into_owned())
            }
            Some(Stage::Asking(_)) | None => None,
        }
    }
}

pub fn contributions() -> Vec<Contribution> {
    let replace = Command {
        id: REPLACE_IN_FILES.into(),
        title_key: "editor.find.replace_in_files".into(),
        condition: Some(key_contexts::MAIN_WINDOW.into()),
        parameters: vec![Parameter {
            name: DIRECTORY.into(),
            kind: ValueKind::Text,
            required: false,
        }],
    };
    let replaced = Notification {
        id: REPLACED.into(),
        severity: Severity::Information,
        text_key: "editor.find.replaced_in_files".into(),
        actions: vec![NotificationAction {
            title_key: "editor.find.undo_replaced".into(),
            command: UNDO.into(),
        }],
    };
    let undo = "editor.find.undo_replace_in_files";
    vec![
        replace.into(),
        language_command(UNDO, undo, Some(key_contexts::MAIN_WINDOW)),
        replaced.into(),
    ]
}

/// The commands of the replacement in the window. `None`: not one of them, or one of the search in the file.
pub fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    match command {
        REPLACE_IN_FILES => {
            let directory = args.iter().find(|argument| argument.name == DIRECTORY);
            let directory = match directory.map(|argument| &argument.value) {
                Some(Value::Text(directory)) => Some(directory.clone()),
                _ => None,
            };
            open(s, directory, true, tx);
            Some(Ok(()))
        }
        UNDO => Some(undo(s)),
        find::REPLACE_MATCH if s.find_in_files.has_the_focus() => {
            line(s);
            Some(Ok(()))
        }
        find::REPLACE_ALL if s.find_in_files.has_the_focus() => {
            all(s);
            Some(Ok(()))
        }
        _ => None,
    }
}

impl FindInFiles {
    /// Reads the replacement again: the window has other words or switches.
    pub(super) fn read_replacement(&mut self) {
        let asked = self.asked().filter(|_| self.replaces);
        self.rewrite = asked.and_then(|asked| {
            let new = &self.replacement.text;
            Rewrite::new(&asked, new, self.keeps_case)
        });
    }

    /// Whether the replacement cannot be read, or has a group that the expression does not have.
    pub fn is_wrong_replacement(&self) -> bool {
        let is_searched = self.asked().is_some() && self.live.shown().error.is_none();
        self.replaces && is_searched && self.rewrite.is_none()
    }

    /// Whether there is something to replace, and nothing goes on.
    pub fn can_replace(&self) -> bool {
        let has_lines = self.live.shows_last() && !self.live.shown().lines.is_empty();
        self.replaces && has_lines && self.rewrite.is_some() && !self.replacing.is_busy()
    }

    pub fn replacing(&self) -> &Replacing {
        &self.replacing
    }
}

/// Replace: the matches of the chosen line.
pub(super) fn line(s: &mut State) {
    let dialog = &mut s.find_in_files;
    let place = dialog.chosen().cloned().filter(|_| dialog.can_replace());
    let (Some(place), Some(asked), Some(rewrite)) = (place, dialog.asked(), dialog.rewrite.clone())
    else {
        return;
    };
    dialog.refusal = None;
    if protection::is_protected(&s.editor, &place.path) {
        let file = place.path.as_str();
        dialog.refusal = Some(t!("find_in_files.foreign", file = file).into_owned());
        return;
    }
    let places = Places::Lines(vec![place.clone()]);
    work(s, rewrite, places, Some((asked, place)));
}

/// Replace All: all the matches are looked for, unless the list has them all already, and the person is asked.
pub(super) fn all(s: &mut State) {
    let Some(asked) = s.find_in_files.asked() else {
        return;
    };
    let plan = within::Plan::of(s, &asked);
    let dialog = &mut s.find_in_files;
    let (true, Some(project)) = (dialog.can_replace(), &s.project) else {
        return;
    };
    dialog.refusal = None;
    if dialog.live.has_ended() && !dialog.live.shown().is_cut {
        let found = dialog.live.shown().clone();
        return ask(s, &found);
    }
    let mut live = Live::default();
    live.start(asked, plan, MOST, project, &s.bell);
    dialog.replacing.stage = Some(Stage::Counting(Box::new(live)));
}

/// Asks about all the lines that were found.
fn ask(s: &mut State, found: &Found) {
    let dialog = &mut s.find_in_files;
    // A part of the files must not change without the others.
    if let Some(error) = &found.error {
        dialog.refusal = Some(t!("find_in_files.failed", reason = error.message).into_owned());
        return;
    }
    if found.is_cut {
        dialog.refusal = Some(t!("find_in_files.too_many", count = MOST).into_owned());
        return;
    }
    let Some(rewrite) = dialog.rewrite.clone() else {
        return;
    };
    let mut plan = Plan {
        rewrite,
        files: Vec::new(),
        matches: 0,
        foreign: 0,
    };
    let mut last: Option<(&str, bool)> = None;
    let mut seen = std::collections::HashSet::new();
    for line in &found.lines {
        let Some(place) = place_of(line) else {
            continue;
        };
        let path = place.path.as_str();
        // The lines of a file come one after another.
        let is_foreign = match last {
            Some((file, is_foreign)) if file == path => is_foreign,
            _ => protection::is_protected(&s.editor, path),
        };
        last = Some((path, is_foreign));
        let is_new = seen.insert(path);
        match is_foreign {
            true => plan.foreign += usize::from(is_new),
            false => {
                plan.matches += line.matches.len().max(1);
                if is_new {
                    plan.files.push(path.to_owned());
                }
            }
        }
    }
    if plan.files.is_empty() {
        let says = t!("find_in_files.only_foreign");
        dialog.refusal = (plan.foreign > 0).then(|| says.into_owned());
        return;
    }
    dialog.replacing.stage = Some(Stage::Asking(plan));
}

/// The person said so.
fn confirmed(s: &mut State) {
    if let Some(Stage::Asking(plan)) = s.find_in_files.replacing.stage.take() {
        work(s, plan.rewrite, Places::Files(plan.files), None);
    }
}

fn not_confirmed(s: &mut State) {
    if s.find_in_files.replacing.is_asking() {
        s.find_in_files.replacing.stage = None;
    }
}

fn work(s: &mut State, rewrite: Rewrite, places: Places, line: Option<(Asked, Location)>) {
    let Some(project) = &s.project else {
        return;
    };
    let files = Files::of(project);
    // What was typed in the code of the chosen line is on the disk first.
    let preview = &mut s.find_in_files.preview;
    preview.flush(project, &s.bell);
    let written = preview.written();
    let made = answer_of(project, &s.bell, async move {
        if let Some(written) = written {
            let _ = written.recv().await;
        }
        rewrite::make(files, rewrite, places).await
    });
    s.find_in_files.replacing.stage = Some(Stage::Working(made, line));
}

/// Undo Replace in Files.
fn undo(s: &mut State) -> Result<(), ApiError> {
    let replacing = &mut s.find_in_files.replacing;
    if replacing.is_busy() {
        return Ok(());
    }
    let (Some(made), Some(project)) = (replacing.made.pop(), &s.project) else {
        return Err(nothing_to_undo(UNDO));
    };
    let left = rewrite::take_back(Files::of(project), made.clone());
    replacing.stage = Some(Stage::TakingBack(answer_of(project, &s.bell, left), made));
    Ok(())
}

/// The window closes: what it only looked for or asked about is over. What is written goes on.
pub(super) fn closes(dialog: &mut FindInFiles) {
    let stage = &mut dialog.replacing.stage;
    if matches!(stage, Some(Stage::Counting(_) | Stage::Asking(_))) {
        *stage = None;
    }
}

/// The start of a frame, also while the window is closed. Whether something changed.
pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(stage) = s.find_in_files.replacing.stage.take() else {
        return false;
    };
    let goes_on = match stage {
        Stage::Counting(mut live) => {
            // The window looks for something else meanwhile.
            if s.find_in_files.asked().as_ref() != live.asked() {
                return true;
            }
            live.drain(now);
            if live.has_ended() {
                ask(s, live.shown());
                return true;
            }
            Stage::Counting(live)
        }
        Stage::Working(made, line) => match made.drain().pop() {
            Some(made) => {
                replaced(s, made, line, tx);
                return true;
            }
            None => Stage::Working(made, line),
        },
        Stage::TakingBack(left, made) => match left.drain().pop() {
            Some(left) => {
                went_back(s, left, made);
                return true;
            }
            None => Stage::TakingBack(left, made),
        },
        asking @ Stage::Asking(_) => asking,
    };
    s.find_in_files.replacing.stage = Some(goes_on);
    false
}

/// The files are changed, or not one of them.
fn replaced(
    s: &mut State,
    made: Result<Made, ApiError>,
    line: Option<(Asked, Location)>,
    tx: &mut Tx,
) {
    let made = match made {
        Ok(made) => made,
        Err(error) => {
            let says = t!("find_in_files.not_replaced", reason = error.message).into_owned();
            if s.find_in_files.is_open {
                // The texts are other ones than the list says.
                again(s);
                s.find_in_files.refusal = Some(says);
            } else if let Some(project) = &s.project {
                project.messages.command_failed(error);
            }
            return;
        }
    };
    let (matches, added) = (made.matches, made.added_lines());
    let is_read_only = !made.read_only.is_empty();
    let Some((asked, place)) = line else {
        done(s, made, &[]);
        close(s, tx);
        return;
    };
    keep(s, made.files);
    let dialog = &mut s.find_in_files;
    if !dialog.is_open {
        return;
    }
    dialog.preview.forget(&place.path);
    if matches > 0 && dialog.live.asked() == Some(&asked) && dialog.live.shows_last() {
        dialog.live.remove(&place, added);
        let last = dialog.live.shown().lines.len().checked_sub(1);
        dialog.selected = last.map(|last| dialog.selected.unwrap_or(0).min(last));
        dialog.reveal = true;
        dialog.version += 1;
        follow(s);
        return;
    }
    again(s);
    let file = place.path.as_str();
    s.find_in_files.refusal = match (matches, is_read_only) {
        (0, true) => Some(t!("find_in_files.read_only", file = file).into_owned()),
        (0, false) => Some(t!("find_in_files.line_is_gone").into_owned()),
        _ => None,
    };
}

/// The files can be taken back.
fn keep(s: &mut State, files: Vec<Back>) {
    if files.is_empty() {
        return;
    }
    let kept = &mut s.find_in_files.replacing.made;
    if kept.len() == KEPT {
        kept.remove(0);
    }
    kept.push(Arc::new(files));
}

/// Many files were changed: the notification says how much was replaced, `more` after it, and has the button that takes
/// it back.
pub fn done(s: &mut State, made: Made, more: &[String]) {
    let mut says = said(&made);
    for more in more {
        says.push(' ');
        says.push_str(more);
    }
    keep(s, made.files);
    let done = MessageArgument {
        name: DONE.into(),
        value: says,
    };
    if let Some(project) = &s.project {
        // The notification is of this plugin: it is always there.
        let _ = project
            .services
            .notifications
            .show(REPLACED.into(), vec![done]);
    }
}

/// «Replaced 24 matches in 7 files», and which files stayed as they were.
fn said(made: &Made) -> String {
    let found = counted(made.matches, made.files.len(), false);
    let says = t!("find_in_files.replaced", found = found).into_owned();
    match made.read_only.is_empty() {
        true => says,
        false => {
            let files = made.read_only.join(", ");
            format!(
                "{says} {}",
                t!("find_in_files.read_only_left", files = files)
            )
        }
    }
}

pub(super) fn went_back(s: &mut State, left: Result<Vec<String>, ApiError>, made: Arc<Vec<Back>>) {
    let error = match left {
        Ok(left) if left.is_empty() => None,
        Ok(left) => Some(incomplete("Replace in Files", &left)),
        Err(error) => {
            // Nothing went back: it can be tried again.
            s.find_in_files.replacing.made.push(made);
            Some(error)
        }
    };
    if let (Some(error), Some(project)) = (error, &s.project) {
        project.messages.command_failed(error);
    }
    if s.find_in_files.is_open {
        again(s);
    }
}

/// Some files keep a change of several.
pub(crate) fn incomplete(change: &str, left: &[String]) -> ApiError {
    let files = left.join(", ");
    ApiError {
        code: "editor.undo-incomplete".into(),
        place: format!("undo of {change}"),
        message: format!("these files were changed after it and keep it: {files}"),
        expected: "files whose text is the one the change left".into(),
        fix: "take the change back in them by hand".into(),
        source: None,
    }
}

/// There is no change of several files that the command takes back.
pub(crate) fn nothing_to_undo(command: &str) -> ApiError {
    ApiError {
        code: "editor.nothing-to-undo".into(),
        place: format!("command {command}"),
        message: "nothing was changed in the files in this window yet, or all of it went back"
            .into(),
        expected: "a change of several files, which the command takes back".into(),
        fix: "change something first".into(),
        source: None,
    }
}

/// A text in the question: one line of it, not longer than [`SHOWN`].
pub fn shortened(text: &str) -> String {
    let text = text.replace('\n', "⏎");
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

/// That so many files are not the person's own and stay as they are.
pub fn foreign_left(count: usize) -> String {
    let files = match count {
        1 => t!("find_in_files.files_one"),
        count => t!("find_in_files.files_other", count = count, more = ""),
    };
    t!("find_in_files.foreign_left", files = files).into_owned()
}

/// The question over the window.
pub(super) fn question(s: &State) -> Option<El> {
    let dialog = &s.find_in_files;
    let Some(Stage::Asking(plan)) = &dialog.replacing.stage else {
        return None;
    };
    let look = &s.look;
    let found = counted(plan.matches, plan.files.len(), false);
    let title = t!("find_in_files.replace_question", found = found).into_owned();
    let old = shortened(&dialog.query.text);
    let mut detail = match dialog.replacement.text.is_empty() {
        true => t!("find_in_files.is_removed", old = old).into_owned(),
        false => {
            let new = shortened(&dialog.replacement.text);
            t!("find_in_files.becomes", old = old, new = new).into_owned()
        }
    };
    if plan.foreign > 0 {
        detail.push(' ');
        detail.push_str(&foreign_left(plan.foreign));
    }
    let words = Words {
        key: "replace-in-files-dialog",
        title_key: QUESTION,
        title: &title,
        detail_key: DETAIL,
        detail: &detail,
        is_private: false,
    };
    let buttons = [
        dialog::button(
            look,
            CANCEL,
            t!("find_in_files.cancel").into_owned(),
            false,
            |s, _| not_confirmed(s),
        ),
        surface::button(
            CONFIRM,
            t!("find_in_files.replace").into_owned(),
            Face::Main,
            look,
            rune::TxHandler::new(|s: &mut State, _: &mut Tx| confirmed(s)),
        ),
    ];
    // The person asked for it with a button or with keys of three: Return is the answer, as at the reference.
    let card = dialog::card(look, words, not_confirmed, buttons).key_layer(
        |s: &mut State, event: &KeyEvent, _: &mut Tx| {
            let is_yes = matches!(event.key, Key::Enter) && event.mods == Mods::NONE;
            if is_yes {
                confirmed(s);
            }
            is_yes
        },
    );
    Some(dialog::layer("replace-in-files-layer", look, card))
}
