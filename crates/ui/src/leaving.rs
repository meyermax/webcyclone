//! Before the window loses its documents — it closes, the program quits — what is not saved is saved or asked about (ED-5,
//! docs/decisions/0161): with `editor.autosave` the documents are written, and the window waits for the disk; a document
//! that cannot be written, and every one without the setting, asks in its tab, as Close Tab does. Then the window asks
//! about what the plugins would lose and waits for what changes the files ([`questions`]). Cancel anywhere keeps the
//! window, and the program with every other one.

use std::time::Duration;

use rune::{QuitCleanup, Tx};

use crate::{
    editor::{self, Unsaved},
    palettes, projects,
    window::State,
};

pub mod questions;

use questions::{Answer, Step};

/// What the window does once nothing is lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// The program quits: Quit WebCyclone, the end of the session.
    Quit,
    /// The window closes: by its button, by Close Project.
    Close,
}

/// The window waits for its documents, for the person or for what changes the files.
#[derive(Debug)]
pub(crate) struct Leaving {
    after: After,
    /// The session of the person ends: only what is unsaved is waited for.
    at_once: bool,
    step: Step,
    /// The person wants to be asked before the program quits, and was not yet (UI-128).
    confirms: bool,
    /// What the person said to the question of `step`.
    answer: Option<Answer>,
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
    // The same question is open: it goes on, with the focus where it is.
    let is_open =
        |leaving: &Leaving| leaving.after == after && !matches!(leaving.step, Step::Documents);
    if !at_once && s.leaving.as_ref().is_some_and(is_open) {
        s.bell.ring();
        return false;
    }
    s.leaving = None;
    // The program quits window by window: this one waited for its keys already, and the other ones were asked since.
    let was_let_go = s.projects.let_go && after == After::Quit;
    // A key that came right before this gets into the document in the next frame; keys come to a window with the focus.
    let keys_may_wait = s.has_focus && s.editor.front().is_some() && !at_once && !was_let_go;
    let confirms = after == After::Quit && !at_once && !was_let_go && questions::confirms(s);
    let has_any = s.project.as_ref().is_some_and(questions::has_any);
    let asks = !at_once && !was_let_go && (has_any || confirms);
    let unsaved = editor::unsaved(&mut s.editor, !was_let_go);
    if unsaved == Unsaved::Nothing && !keys_may_wait && !asks {
        return true;
    }
    s.leaving = Some(Leaving {
        after,
        // The answers of this window are given: only the documents that changed since are asked about again.
        at_once: at_once || was_let_go,
        step: Step::Documents,
        confirms,
        answer: None,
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
    crate::tool_windows::closes(&s.tool_windows);
    projects::end(s);
    // The program first: a recording of a plugin is written whole before its project closes.
    let program = s.program.clone().map(|program| program.quit());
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

/// The start of a frame while the window waits.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(leaving) = &mut s.leaving else {
        return false;
    };
    match (&leaving.step, leaving.answer.take()) {
        (Step::Documents, _) => documents(s, now, tx),
        (_, Some(Answer::Stay)) => stay(s, tx),
        // Who quits though something runs is asked no more.
        (Step::Marks(_) | Step::Confirm, Some(Answer::Go)) => {
            projects::confirms(s);
            finish(s, now, tx)
        }
        (Step::Finishing(_), Some(Answer::Go)) => go(s, tx),
        (Step::Finishing(waiting), None) if waiting.is_over(now) => go(s, tx),
        (Step::Marks(_) | Step::Confirm | Step::Finishing(_), None) => {
            come_to_the_front(s, true);
            false
        }
    }
}

/// The question of a project behind another one comes to the front with its window (UI-8), once: a person who goes to
/// another window while this one asks stays there.
fn come_to_the_front(s: &mut State, asks: bool) {
    let Some(leaving) = &mut s.leaving else {
        return;
    };
    let comes = asks && !s.has_focus && !leaving.came;
    leaving.came |= asks;
    if comes {
        projects::come_to_the_front(s);
    }
}

fn documents(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let unsaved = editor::unsaved(&mut s.editor, false);
    let Some(leaving) = &mut s.leaving else {
        return false;
    };
    match unsaved {
        Unsaved::Waits => {
            leaving.saved = false;
            let asks = s.editor.closing.is_some();
            come_to_the_front(s, asks);
            false
        }
        // The keys of this frame come to the document after this: one more frame says that they changed nothing.
        Unsaved::Nothing if !leaving.saved => {
            leaving.saved = true;
            // A window at rest draws no frame by itself.
            tx.wake_after(Duration::ZERO);
            false
        }
        Unsaved::Kept => stay(s, tx),
        Unsaved::Nothing if leaving.at_once => go(s, tx),
        Unsaved::Nothing => {
            let confirms = leaving.confirms;
            match s.project.as_ref().and_then(questions::marks) {
                Some(marks) => shows(s, Step::Marks(marks), tx),
                None if confirms => shows(s, Step::Confirm, tx),
                None => finish(s, now, tx),
            }
        }
    }
}

/// Nothing is lost any more: what changes the files ends first.
fn finish(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let project = s.project.as_ref();
    match project.and_then(|project| questions::finishing(project, &s.bell, now)) {
        Some(waiting) => {
            tx.wake_at(waiting.until());
            shows(s, Step::Finishing(waiting), tx)
        }
        None => go(s, tx),
    }
}

/// A question of this step, over everything the window shows.
fn shows(s: &mut State, step: Step, tx: &mut Tx) -> bool {
    palettes::close(s, tx);
    if let Some(leaving) = &mut s.leaving {
        leaving.step = step;
    }
    come_to_the_front(s, true);
    true
}

/// The person keeps working.
fn stay(s: &mut State, tx: &mut Tx) -> bool {
    s.leaving = None;
    tx.cancel_quit();
    projects::stays(s);
    true
}

fn go(s: &mut State, tx: &mut Tx) -> bool {
    match s.leaving.take().map(|leaving| leaving.after) {
        // Every window is asked again: this one lets the program go, the next one may have its own questions.
        Some(After::Quit) => projects::quits_again(s, tx),
        Some(After::Close) => projects::leave(s, tx),
        None => {}
    }
    true
}

/// The scene of the question about a program that runs in the terminal.
pub(crate) fn scene_running(s: &mut State) {
    s.leaving = Some(Leaving {
        after: After::Close,
        at_once: false,
        step: Step::Marks(questions::Lines {
            text: "Terminal: node server.js, vim".into(),
            is_private: false,
        }),
        confirms: false,
        answer: None,
        saved: true,
        came: true,
    });
}

#[cfg(test)]
pub(crate) mod tests;
