//! Before the window loses its documents — it closes, the program quits — what is not saved is saved or asked about (ED-5, docs/decisions/0161): with `editor.autosave` the documents are
//! written, and the window waits for the disk; a document that cannot be written, and every one without the setting,
//! asks in its tab, as Close Tab does. Cancel there keeps the window. The questions of `main` about what plugins do
//! (docs/decisions/0073) come with the windows of questions of the next stage.

use std::time::Duration;

use rune::{QuitCleanup, Tx};

use crate::{
    editor::{self, Unsaved},
    projects,
    window::State,
};

/// What the window does once nothing is lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// The program quits: Quit WebCyclone, the end of the session.
    Quit,
    /// The window closes: by its button, by Close Project.
    Close,
}

/// The window waits for its documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Leaving {
    after: After,
    /// The last frame found nothing to save: the keys pressed before it are in the documents by now.
    saved: bool,
    /// The window asked in front, or came there to ask.
    came: bool,
}

/// Asks to leave the documents of the window; whether there is nothing to wait for. Otherwise [`poll`] does `after`
/// when the documents are written, unless the person answers Cancel; a later request takes the place of this one.
///
/// `at_once`: the session of the person ends, which a wait would call off, so only what is unsaved is waited for.
pub fn may_leave(s: &mut State, after: After, at_once: bool) -> bool {
    s.leaving = None;
    // The program quits window by window: this one waited for its keys already, and the other ones were asked since.
    let was_let_go = s.projects.let_go && after == After::Quit;
    // A key that came right before this gets into the document in the next frame; keys come to a window with the focus.
    let keys_may_wait = s.has_focus && s.editor.front().is_some() && !at_once && !was_let_go;
    if editor::unsaved(&mut s.editor, !was_let_go) == Unsaved::Nothing && !keys_may_wait {
        return true;
    }
    s.leaving = Some(Leaving {
        after,
        saved: false,
        came: false,
    });
    s.bell.ring();
    false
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
    projects::end(s);
    if let Some(project) = &s.project {
        s.ending = Some(Box::pin(project.close()));
    }
}

/// The process lives until what [`end`] began is over, [`END`] at most; the window is gone meanwhile.
pub fn wait_for_the_end(s: &mut State, cleanup: QuitCleanup) {
    // Every window told how its project is by now: the first of them has the set of the projects written.
    let (ending, last_write) = (s.ending.take(), projects::last_write(s));
    if ending.is_none() && last_write.is_none() {
        return;
    }
    std::thread::spawn(move || {
        if let Some(write) = last_write {
            write();
        }
        if let Some(ending) = ending {
            futures_lite::future::block_on(ending);
        }
        cleanup.finish();
    });
}

/// The start of a frame while the window waits for its documents.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let Some(leaving) = &mut s.leaving else {
        return false;
    };
    match editor::unsaved(&mut s.editor, false) {
        Unsaved::Waits => {
            leaving.saved = false;
            // The question of a project behind another one comes to the front with its window (UI-8), once: a person who
            // goes to another window while this one asks stays there.
            let asks = s.editor.closing.is_some();
            let comes = asks && !s.has_focus && !leaving.came;
            leaving.came |= asks;
            if comes {
                projects::come_to_the_front(s);
            }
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
            projects::stays(s);
        }
        Unsaved::Nothing => match s.leaving.take().map(|leaving| leaving.after) {
            // Every window is asked again: this one lets the program go, the next one may have its own questions.
            Some(After::Quit) => {
                s.projects.let_go = true;
                tx.request_quit();
            }
            Some(After::Close) => projects::leave(s, tx),
            None => {}
        },
    }
    true
}

#[cfg(test)]
mod tests;
