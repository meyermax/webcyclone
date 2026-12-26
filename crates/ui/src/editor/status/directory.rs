//! The line breaks of the files of a directory (U39, UI-82): the command of the selected rows of the tree of the project. The files
//! are read in the background; the person is told how many of them change and says Change, as Undo does not take it back.
//! A file with a tab changes in its tab, the others on the disk, each only if it is still the one that was read.

use std::path::Path;

use async_channel::{Receiver, Sender};
use rune::{El, Tx, TxHandler};
use rust_i18n::t;
use webcyclone_core::{
    Calls, LocalProject, ProjectPaths,
    api::project::{ChangeKind, FileChange, ProjectEvent},
    documents::{
        disk,
        text_file::{LineBreak, TextFile, Wanted as Encoded, decode_wanted, encode},
    },
};

use super::line_breaks::convert;
use crate::{
    dialog::{self, Words},
    editor::{kinds::protection::is_protected, language::tools, source::bulk::files_of},
    surface::{self, Face},
    window::{Scene, State},
};

/// The card, its question and what it says more.
pub const CARD: &str = "line-breaks";
pub const QUESTION: &str = "line-breaks-question";
pub const DETAIL: &str = "line-breaks-detail";
/// Its buttons.
pub const CHANGE: &str = "line-breaks-change";
pub const CLOSE: &str = "line-breaks-leave";
/// How many files that could not be changed are named.
const NAMED: usize = 6;

/// What the window keeps.
pub struct Window {
    card: Option<Card>,
    /// The last command: what an earlier one finds is of no use.
    asked: u64,
    came: (Sender<Came>, Receiver<Came>),
}

impl Default for Window {
    fn default() -> Self {
        Self {
            card: None,
            asked: 0,
            came: async_channel::unbounded(),
        }
    }
}

impl Window {
    /// The question of the open card and what it says more.
    pub fn said(&self) -> Option<(String, String)> {
        let card = self.card.as_ref()?;
        Some((card.title(), card.detail()))
    }
}

/// What the card asks or says.
enum Card {
    Asks(Wanted),
    /// Every file has these line breaks.
    Nothing {
        name: String,
        to: LineBreak,
    },
    Failed(Vec<String>),
}

/// The files that change.
struct Wanted {
    /// Of the directory, for the person; how many rows there are when they are several.
    name: String,
    to: LineBreak,
    files: Vec<String>,
    /// The person asked for one file, which needs no question.
    is_one: bool,
}

enum Came {
    Found(u64, Wanted),
    /// The names of the files that were not written.
    Written(Vec<String>),
}

/// The command on rows of the tree: finds the files in them whose line breaks are other ones.
pub(super) fn ask(s: &mut State, rows: Vec<String>, to: LineBreak) {
    let (Some(project), Some(link)) = (&s.project, &s.editor.link) else {
        return;
    };
    let (paths, runtime) = (link.paths.clone(), link.runtime.clone());
    let (root, bell) = (project.root.clone(), s.bell.clone());
    let statuses = project.services.vcs.statuses();
    let window = &mut s.editor.parts.status.directory;
    window.asked += 1;
    let (asked, send) = (window.asked, window.came.0.clone());
    let name = match rows.as_slice() {
        [row] if row.is_empty() => crate::projects::titles::name_of(&root),
        [row] => row.rsplit('/').next().unwrap_or(row).to_owned(),
        several => t!("editor.status.directory.selected", count = several.len()).into_owned(),
    };
    let local = LocalProject::new(&root, runtime.clone());
    runtime.spawn(Box::pin(async move {
        let is_file = |row: &String| paths.absolute(row).is_ok_and(|path| path.is_file());
        let (mut files, directories): (Vec<String>, Vec<String>) =
            rows.into_iter().partition(is_file);
        let is_one = files.len() == 1 && directories.is_empty();
        if let Ok(local) = local {
            for directory in directories {
                files.extend(files_of(&local, statuses.clone(), directory).await);
            }
        }
        // A row may be in another one.
        files.sort();
        files.dedup();
        let changes = |name: &String| {
            let file = paths.absolute(name).ok();
            let bytes = file.and_then(|file| other_bytes(&file, to, paths.encoding_of(name)));
            bytes.is_some()
        };
        let wanted = Wanted {
            name,
            to,
            files: files.into_iter().filter(changes).collect(),
            is_one,
        };
        // The window may be gone.
        if send.try_send(Came::Found(asked, wanted)).is_ok() {
            bell.ring();
        }
    }));
}

/// The bytes a file has and the ones it gets; `None` when it stays: it is no text, has one line or has the line breaks.
fn other_bytes(file: &Path, to: LineBreak, wanted: Encoded) -> Option<(Vec<u8>, Vec<u8>)> {
    let name = file.to_string_lossy();
    let (bytes, _) = disk::read_bytes(file, &name).ok()?;
    let read: TextFile = decode_wanted(&bytes, wanted).ok()?;
    let now = read.line_break?;
    let is_changed = now != to || read.mixed_line_breaks;
    if !is_changed {
        return None;
    }
    // Every letter came from a byte of the encoding.
    let new = encode(&read.text, read.encoding, to).ok()?;
    Some((bytes, new))
}

/// What came from the background.
pub(super) fn poll(s: &mut State) -> bool {
    let mut is_new = false;
    while let Ok(came) = s.editor.parts.status.directory.came.1.try_recv() {
        is_new = true;
        match came {
            Came::Found(asked, wanted) => {
                if asked == s.editor.parts.status.directory.asked {
                    found(s, wanted);
                }
            }
            Came::Written(failed) => {
                if !failed.is_empty() {
                    s.editor.parts.status.directory.card = Some(Card::Failed(failed));
                }
            }
        }
    }
    is_new
}

fn found(s: &mut State, mut wanted: Wanted) {
    let Wanted { to, is_one, .. } = wanted;
    let editor = &s.editor;
    // A file with a tab says itself what it has; one of a library is not changed with the others.
    wanted.files.retain(|file| match editor.named(file) {
        Some(tab) => tab.format.is_broken_otherwise(to),
        None => !is_protected(editor, file),
    });
    match (wanted.files.is_empty(), is_one) {
        (false, true) => change(s, wanted),
        (true, true) => {}
        (true, false) => {
            let name = wanted.name;
            s.editor.parts.status.directory.card = Some(Card::Nothing { name, to });
        }
        (false, false) => s.editor.parts.status.directory.card = Some(Card::Asks(wanted)),
    }
}

/// The person said Change.
fn change(s: &mut State, wanted: Wanted) {
    let Wanted { to, files, .. } = wanted;
    let mut on_disk = Vec::new();
    for file in files {
        match s.editor.named(&file).map(|tab| tab.id) {
            Some(id) => convert(&mut s.editor, id, to),
            None => on_disk.push(file),
        }
    }
    let editor = &s.editor;
    let (Some(link), Some(services)) = (&editor.link, tools::services(editor)) else {
        return;
    };
    if on_disk.is_empty() {
        return;
    }
    let (paths, bell) = (link.paths.clone(), s.bell.clone());
    let send = editor.parts.status.directory.came.0.clone();
    link.runtime.spawn(Box::pin(async move {
        let failed = write(&paths, &services.calls, on_disk, to);
        if send.try_send(Came::Written(failed)).is_ok() {
            bell.ring();
        }
    }));
}

/// Writes the files, and tells the plugins; the names of the ones that stayed as they were.
fn write(paths: &ProjectPaths, calls: &Calls, files: Vec<String>, to: LineBreak) -> Vec<String> {
    let (mut written, mut failed) = (Vec::new(), Vec::new());
    for name in files {
        let Ok(file) = paths.absolute(&name) else {
            failed.push(name);
            continue;
        };
        // Somebody may have done it meanwhile.
        let Some((old, new)) = other_bytes(&file, to, paths.encoding_of(&name)) else {
            continue;
        };
        let still = |target: &Path| disk::has_bytes(target, &name, &old);
        match disk::write_if(&file, &new, &name, still) {
            Ok(Ok(_)) => written.push(FileChange {
                path: name,
                kind: ChangeKind::Changed,
            }),
            Ok(Err(_)) | Err(_) => failed.push(name),
        }
    }
    if !written.is_empty() {
        calls.project_event(ProjectEvent::FilesChanged(written));
    }
    failed
}

impl Card {
    fn title(&self) -> String {
        let title = match self {
            Self::Asks(wanted) => t!("editor.status.directory.asks", to = wanted.to.name()),
            Self::Nothing { .. } => t!("editor.status.directory.nothing"),
            Self::Failed(_) => t!("editor.status.directory.failed"),
        };
        title.into_owned()
    }

    fn detail(&self) -> String {
        match self {
            Self::Asks(Wanted { name, files, .. }) => {
                let count = files.len();
                let detail = match count {
                    1 => t!("editor.status.directory.one", name = name),
                    _ => t!("editor.status.directory.many", name = name, count = count),
                };
                detail.into_owned()
            }
            Self::Nothing { name, to } => t!(
                "editor.status.directory.all_have_them",
                name = name,
                to = to.name()
            )
            .into_owned(),
            Self::Failed(files) => {
                let named = files.iter().take(NAMED).map(String::as_str);
                let named = named.collect::<Vec<_>>().join(", ");
                match files.len().saturating_sub(NAMED) {
                    0 => named,
                    more => {
                        let more = t!("editor.status.directory.more", count = more);
                        format!("{named} {more}")
                    }
                }
            }
        }
    }
}

fn close(s: &mut State) {
    s.editor.parts.status.directory.card = None;
}

pub(crate) fn overlay(s: &State) -> Option<El> {
    let card = s.editor.parts.status.directory.card.as_ref()?;
    let look = &s.look;
    let (title, detail) = (card.title(), card.detail());
    let words = Words {
        key: CARD,
        title_key: QUESTION,
        title: &title,
        detail_key: DETAIL,
        detail: &detail,
        is_private: false,
    };
    let asks = matches!(card, Card::Asks(_));
    let leave = match asks {
        true => t!("editor.status.directory.cancel"),
        false => t!("editor.status.directory.close"),
    };
    let mut buttons = vec![dialog::button(
        look,
        CLOSE,
        leave.into_owned(),
        !asks,
        |s, _| close(s),
    )];
    if asks {
        let pressed = TxHandler::new(|s: &mut State, _: &mut Tx| {
            if let Some(Card::Asks(wanted)) = s.editor.parts.status.directory.card.take() {
                change(s, wanted);
            }
        });
        let change = t!("editor.status.directory.change").into_owned();
        buttons.push(surface::button(CHANGE, change, Face::Main, look, pressed));
    }
    let card = dialog::card(look, words, close, buttons);
    Some(dialog::layer("line-breaks-layer", look, card))
}

/// The scenes of the card.
pub const SCENES: &[Scene] = &[("u39-line-breaks", |s| {
    let files = (1..=12).map(|at| format!("src/{at}.ts")).collect();
    s.editor.parts.status.directory.card = Some(Card::Asks(Wanted {
        name: "src".into(),
        to: LineBreak::Lf,
        files,
        is_one: false,
    }));
})];

/// The line breaks a tab has, for the tests.
#[cfg(test)]
pub(super) fn of_the_tab(editor: &crate::editor::Editor, name: &str) -> Option<&'static str> {
    Some(editor.named(name)?.format.line_break.name())
}
