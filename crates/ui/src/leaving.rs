//! Before the window loses its documents — it closes, the program quits, another project takes the place of this one —
//! what is not saved is saved or asked about (ED-5, docs/decisions/0161): with `editor.autosave` the documents are
//! written, and the window waits for the disk; a document that cannot be written, and every one without the setting,
//! asks in its tab, as Close Tab does. Cancel there keeps the window. The questions of `main` about what plugins do
//! (docs/decisions/0073) come with the windows of questions of the next stage.

use std::{path::PathBuf, time::Duration};

use rune::{QuitCleanup, Tx};

use crate::{
    editor::{self, Unsaved},
    window::State,
};

/// What the window does once nothing is lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum After {
    /// The program quits: Quit WebCyclone, the end of the session.
    Quit,
    /// The window closes by its button.
    Close,
    /// Another project opens in this window, in place of the one it has.
    Open(PathBuf),
}

/// The window waits for its documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Leaving {
    after: After,
    /// The last frame found nothing to save: the keys pressed before it are in the documents by now.
    saved: bool,
}

/// Asks to leave the documents of the window; whether there is nothing to wait for. Otherwise [`poll`] does `after`
/// when the documents are written, unless the person answers Cancel; a later request takes the place of this one.
///
/// `at_once`: the session of the person ends, which a wait would call off, so only what is unsaved is waited for.
pub fn may_leave(s: &mut State, after: After, at_once: bool) -> bool {
    s.leaving = None;
    // A key that came right before this gets into the document in the next frame; keys come to a window with the focus.
    let keys_may_wait = s.has_focus && s.editor.front().is_some() && !at_once;
    if editor::unsaved(&mut s.editor, true) == Unsaved::Nothing && !keys_may_wait {
        return true;
    }
    s.leaving = Some(Leaving {
        after,
        saved: false,
    });
    s.bell.ring();
    false
}

/// Opens a project in this window, once the documents of the one it has are safe. The directory of the project that is
/// open already changes nothing.
pub fn open_project(s: &mut State, path: PathBuf) {
    let same = |s: &State| {
        let project = s.project.as_ref()?;
        let given = path.canonicalize().ok()?;
        Some(project.root.canonicalize().ok()? == given)
    };
    if same(s) == Some(true) {
        return;
    }
    if may_leave(s, After::Open(path.clone()), false) {
        open_now(s, path);
    }
}

/// The system opens files with the program: the first directory of them is the project; a file is none.
pub fn opened_by_the_system(s: &mut State, paths: &[PathBuf]) {
    if let Some(directory) = paths.iter().find(|path| path.is_dir()) {
        open_project(s, directory.clone());
    }
}

fn open_now(s: &mut State, path: PathBuf) {
    if let Some(opening) = s.opening {
        s.open(opening(path));
    }
}

/// How long the program waits at its end for what [`end`] began, at most: the window is gone by then, and the process ends
/// as soon as it is over — in 0.13 s as a rule. A program of the project gets its input closed, 50 ms later a signal and
/// 30 ms after that the last one, and on a busy Mac that took more than 200 ms once in twelve times: `main` waits no
/// longer, GPUI gave no more, and a shell deaf to the first signal lived on.
pub const END: Duration = Duration::from_secs(1);

/// The program quits: the programs of the project — its shells, its servers — end with it, and the data of the plugins
/// is written (PL-13). A write that waits for its next try is tried now (docs/decisions/0114).
pub fn end(s: &mut State) {
    webcyclone_core::writes::finish();
    // The program first: a recording of a plugin is written whole before its project closes.
    let program = s.program.clone().map(|program| program.quit(s));
    let project = s.project.as_ref().map(|project| project.close());
    if program.is_some() || project.is_some() {
        s.ending = Some(Box::pin(async move {
            let program = async {
                if let Some(program) = program {
                    program.await;
                }
            };
            let project = async {
                if let Some(project) = project {
                    project.await;
                }
            };
            futures_lite::future::zip(program, project).await;
        }));
    }
}

/// The process lives until what [`end`] began is over, [`END`] at most; the window is gone meanwhile.
pub fn wait_for_the_end(s: &mut State, cleanup: QuitCleanup) {
    if let Some(ending) = s.ending.take() {
        std::thread::spawn(move || {
            futures_lite::future::block_on(ending);
            cleanup.finish();
        });
    }
}

/// The start of a frame while the window waits for its documents.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let Some(leaving) = &mut s.leaving else {
        return false;
    };
    match editor::unsaved(&mut s.editor, false) {
        Unsaved::Waits => {
            leaving.saved = false;
            return false;
        }
        // The keys of this frame come to the document after this: one more frame says that they changed nothing.
        Unsaved::Nothing if !leaving.saved => {
            leaving.saved = true;
            // A window at rest draws no frame by itself.
            tx.wake_after(Duration::ZERO);
            return false;
        }
        Unsaved::Kept => {
            s.leaving = None;
            tx.cancel_quit();
        }
        Unsaved::Nothing => match s.leaving.take().map(|leaving| leaving.after) {
            // Nobody is asked once more. The window is the only one of the program: closing it quits too.
            Some(After::Quit | After::Close) => tx.quit(),
            Some(After::Open(path)) => open_now(s, path),
            None => {}
        },
    }
    true
}

#[cfg(test)]
mod tests;
