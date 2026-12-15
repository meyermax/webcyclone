//! The question before quitting and before closing a project (ED-5, UI-8; docs/decisions/0031, 0044).
//!
//! The question is a dialog of one window, and the other windows of projects stay usable while it is
//! open: the user may change documents there meanwhile. So the documents are gathered again after every
//! answer and after every round of writes, and the application quits — or the project closes — only when
//! nothing that changed is left that was neither written nor asked about. "Save All" writes what is changed
//! at the moment of the answer; "Do Not Save" leaves only the documents that were listed.
//!
//! The plugins that would lose something (`leaving.mark`, a program in the foreground of a terminal) are in the
//! same question, under the documents; with no document to ask about, the question is about them alone: go on
//! or keep working (docs/decisions/0073). The marks are in memory: no plugin is called (AR-4). An answer other
//! than going back is the answer about them too, and they are not asked about again in that leave.
//!
//! A leave that is not over is known to the process ([`Leaves`]): quitting, the close button or Close
//! Project while a question is open in another window is never dropped. When the open question covers what
//! is asked for, its window comes to the front; when what is asked for is wider (quitting while a project
//! asks before it closes), the open question gives way to a question about everything.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::{Rc, Weak},
};

use gpui_kit::{
    AnyWindowHandle, App, Entity, EntityId, Global, InteractiveElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity,
    Window,
    component::{
        WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::DialogFooter,
    },
    div,
};
use rust_i18n::t;
use webcyclone_core::{LeavingMarks, ShownMark};

use super::{
    EditorTabs, KEEP_WORKING_ID, LEAVE_ANYWAY_ID, QUIT_ADVICE_ID, QUIT_MARKS_ID, QUIT_QUESTION_ID,
    QUIT_QUESTION_TITLE_ID, QUIT_WITHOUT_SAVING_ID, Quit, SAVE_AND_QUIT_ID, quit_line,
};
use crate::document::{Document, NotSaved};

/// What the question before quitting or before closing a project is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// The application quits.
    Quit,
    /// A project is closed, the others stay (UI-8).
    CloseProject,
}

/// The application wants to quit, by the command or by the close button of the window, or a project is
/// closed (ED-5, decision 0031, UI-8). The documents of every project in `all` are asked about in one
/// question in this window. What the documents save themselves is saved first; the ones they do not — the
/// documents save nothing by themselves, the file changed on the disk meanwhile, the file is gone — are
/// asked about in one question: save them all, do not save them, or keep working. `quit` runs when
/// everything that has to be written is written and nothing changed since that was not asked about. What
/// is not written is asked about in the same question, with why; "Do Not Save" quits without it.
///
/// `marks` are what the plugins of these projects would lose (`leaving`): they are in the same question.
///
/// While a question about some of the same documents is open in another window, that window comes to the
/// front if its question covers these documents; else its question gives way to this one.
pub fn ask_before_leaving(
    all: &[Entity<EditorTabs>],
    marks: Vec<LeavingMarks>,
    leaving: Leaving,
    quit: Quit,
    window: &mut Window,
    cx: &mut App,
) {
    let ids: HashSet<EntityId> = all.iter().map(Entity::entity_id).collect();
    let open = Leaves::open(cx);
    let overlapping: Vec<Rc<Leave>> = open
        .into_iter()
        .filter(|other| !other.ids.is_disjoint(&ids))
        .collect();
    if let Some(covering) = overlapping.iter().find(|other| other.covers(&ids, leaving)) {
        // It does this too: its question comes to the front, or its writes go on.
        if covering.asks.get() {
            let shown = covering.window.get();
            let _ = shown.update(cx, |_, window, _| window.activate_window());
            cx.activate(true);
        }
        return;
    }
    // Wider than the open ones: their questions give way to this one; their writes go on.
    for other in overlapping {
        if other.asks.get() {
            other.end();
            let shown = other.window.get();
            // The window of the question may be this one, which is being updated now.
            match shown.window_id() == window.window_handle().window_id() {
                true => window.close_dialog(cx),
                false => {
                    let _ = shown.update(cx, |_, window, cx| window.close_dialog(cx));
                }
            }
        }
    }
    let leave = Rc::new(Leave {
        tabs: all.iter().map(Entity::downgrade).collect(),
        ids,
        marks,
        marks_answered: Cell::new(false),
        leaving,
        quit,
        window: Cell::new(window.window_handle()),
        asks: Cell::new(false),
        is_over: Cell::new(false),
        discarded: RefCell::default(),
        saved: RefCell::default(),
    });
    cx.default_global::<Leaves>().0.push(Rc::downgrade(&leave));
    go_on(leave, window, cx);
}

/// The leaves of the process that are not over.
#[derive(Default)]
struct Leaves(Vec<Weak<Leave>>);

impl Global for Leaves {}

impl Leaves {
    fn open(cx: &mut App) -> Vec<Rc<Leave>> {
        let leaves = &mut cx.default_global::<Self>().0;
        leaves.retain(|leave| leave.upgrade().is_some_and(|leave| !leave.is_over.get()));
        leaves.iter().filter_map(Weak::upgrade).collect()
    }
}

/// Who is asked and what happens after.
struct Leave {
    /// The tabs of the projects whose documents are asked about.
    tabs: Vec<WeakEntity<EditorTabs>>,
    ids: HashSet<EntityId>,
    /// What the plugins of these projects would lose.
    marks: Vec<LeavingMarks>,
    /// The user answered about the marks: they are not asked about again.
    marks_answered: Cell<bool>,
    leaving: Leaving,
    quit: Quit,
    /// The window of the question.
    window: Cell<AnyWindowHandle>,
    /// The question is open.
    asks: Cell<bool>,
    /// The user kept working, or the application quits or the project closes.
    is_over: Cell<bool>,
    /// The documents the user said not to save.
    discarded: RefCell<HashSet<EntityId>>,
    /// The documents written in this leave: one that changed again is asked about, not written again.
    saved: RefCell<HashSet<EntityId>>,
}

impl Leave {
    /// Whether this leave does what is asked for too: the same documents or more, and quitting covers
    /// closing a project, never the other way round — a project that closes leaves the application running,
    /// also when it is the only one put together (docs/decisions/0044).
    fn covers(&self, ids: &HashSet<EntityId>, leaving: Leaving) -> bool {
        let wide_enough = self.leaving == Leaving::Quit || leaving == Leaving::CloseProject;
        wide_enough && self.ids.is_superset(ids)
    }

    fn end(&self) {
        self.asks.set(false);
        self.is_over.set(true);
    }

    /// The lines name the projects when the documents are of more than one.
    fn names_projects(&self) -> bool {
        self.tabs.len() > 1
    }

    /// What has changed now and is not discarded: the documents that save themselves, and the ones the
    /// user is asked about.
    fn pending(&self, cx: &App) -> (Vec<Entity<Document>>, Vec<Entity<Document>>) {
        let (mut by_themselves, mut asked) = (Vec::new(), Vec::new());
        let discarded = self.discarded.borrow();
        let saved = self.saved.borrow();
        for tabs in self.tabs.iter().filter_map(WeakEntity::upgrade) {
            let (saving, asking) = tabs.read(cx).before_quitting(cx);
            let kept = |document: &Entity<Document>| !discarded.contains(&document.entity_id());
            for document in saving.into_iter().filter(kept) {
                // Changed again after it was written in this leave: the user typed while it was written.
                match saved.contains(&document.entity_id()) {
                    true => asked.push(document),
                    false => by_themselves.push(document),
                }
            }
            asked.extend(asking.into_iter().filter(kept));
        }
        (by_themselves, asked)
    }

    fn finish(&self, cx: &mut App) {
        self.end();
        (self.quit)(cx);
    }

    /// The marks of the plugins the user is still to be asked about, as the user reads them.
    fn marks_to_ask(&self) -> Vec<ShownMark> {
        if self.marks_answered.get() {
            return Vec::new();
        }
        let locale = rust_i18n::locale();
        self.marks
            .iter()
            .flat_map(|marks| marks.shown(&locale))
            .collect()
    }
}

/// The lines of the marks, each with the name of its plugin.
fn mark_lines(marks: &[ShownMark]) -> String {
    let lines = marks
        .iter()
        .map(|mark| t!("quit.mark", plugin = mark.name, doing = mark.doing).into_owned());
    lines.collect::<Vec<_>>().join("\n")
}

/// Writes what saves itself, asks about the rest; quits when nothing is left.
fn go_on(leave: Rc<Leave>, window: &mut Window, cx: &mut App) {
    if leave.is_over.get() {
        return;
    }
    let (by_themselves, asked) = leave.pending(cx);
    if asked.is_empty() {
        let marks = leave.marks_to_ask();
        if !marks.is_empty() {
            return ask_about_marks(leave, &marks, window, cx);
        }
        let documents = by_themselves.into_iter().map(|document| (document, false));
        return save_then_go_on(leave, documents.collect(), window, cx);
    }
    let asked = asked.into_iter().map(|document| (document, None)).collect();
    ask(leave, asked, window, cx);
}

/// No document to ask about, but a plugin would lose something: go on, or keep working. Keep working is the
/// one Return presses, as in every question whose other answer cannot be taken back.
fn ask_about_marks(leave: Rc<Leave>, marks: &[ShownMark], window: &mut Window, cx: &mut App) {
    leave.asks.set(true);
    leave.window.set(window.window_handle());
    let title = match leave.leaving {
        Leaving::Quit => t!("quit.marks_title"),
        Leaving::CloseProject => t!("quit.close_marks_title"),
    };
    let title = SharedString::from(title.into_owned());
    let question = SharedString::from(t!("quit.marks_question").into_owned());
    let listed = SharedString::from(mark_lines(marks));
    let leave_label = match leave.leaving {
        Leaving::Quit => t!("quit.quit"),
        Leaving::CloseProject => t!("quit.close"),
    };
    let leave_label = leave_label.into_owned();
    let answered = Rc::new(Cell::new(false));
    window.open_dialog(cx, move |dialog, _, _| {
        let (stay, go, closed) = (leave.clone(), leave.clone(), leave.clone());
        let (answered_go, answered_close) = (answered.clone(), answered.clone());
        // Keep working first: the first Tab reaches it, Return presses it.
        let keep = Button::new(KEEP_WORKING_ID)
            .label(t!("quit.cancel").into_owned())
            .primary()
            .on_click(move |_, window, cx| {
                stay.end();
                window.close_dialog(cx);
            });
        let leave_anyway = Button::new(LEAVE_ANYWAY_ID)
            .label(leave_label.clone())
            .danger()
            .on_click(move |_, window, cx| {
                answered_go.set(true);
                window.close_dialog(cx);
                go.asks.set(false);
                go.marks_answered.set(true);
                go_on(go.clone(), window, cx);
            });
        dialog
            .title(
                div()
                    .id(QUIT_QUESTION_TITLE_ID)
                    .aria_label(title.clone())
                    .test_support()
                    .child(title.clone()),
            )
            .child(
                div()
                    .id(QUIT_MARKS_ID)
                    .aria_label(listed.clone())
                    .test_support()
                    .text_size(webcyclone_ui::look::TEXT_SIZE)
                    .child(question.clone())
                    .child(div().pt_2().whitespace_normal().child(listed.clone())),
            )
            .footer(DialogFooter::new().child(keep).child(leave_anyway))
            // Return, Escape or a click outside: the user keeps working.
            .on_close(move |_, _, _| {
                if !answered_close.get() {
                    closed.end();
                }
            })
    });
}

/// The question: `asked` are its lines, each with why its last write failed, if it did. What saves itself
/// is written after any answer but "Cancel": the answer gathers the documents again.
///
/// When a document cannot be written, the question says what is lost and how to keep it, and its buttons
/// name it: go back (and copy the text), try again, or quit — or close — and lose the changes
/// (docs/decisions/0047).
fn ask(
    leave: Rc<Leave>,
    asked: Vec<(Entity<Document>, Option<String>)>,
    window: &mut Window,
    cx: &mut App,
) {
    leave.asks.set(true);
    leave.window.set(window.window_handle());
    let asked: Vec<(Entity<Document>, Option<String>)> = asked
        .into_iter()
        .map(|(document, refused)| {
            let refused = refused.or_else(|| {
                let unwritten = document.read(cx).unwritten()?;
                Some(unwritten.reason.clone())
            });
            (document, refused)
        })
        .collect();
    let unwritten = asked.iter().any(|(_, refused)| refused.is_some());
    let names: Vec<String> = asked
        .iter()
        .map(|(document, refused)| {
            let document = document.read(cx);
            let line = quit_line(document, refused.as_deref());
            match leave.names_projects() {
                true => {
                    let root = document.services().paths.root();
                    let project = root.file_name().unwrap_or(root.as_os_str());
                    let project = project.to_string_lossy();
                    t!("quit.in_project", project = project, line = line).into_owned()
                }
                false => line,
            }
        })
        .collect();
    let listed = names.join("\n");
    let listed_documents: Vec<Entity<Document>> =
        asked.into_iter().map(|(document, _)| document).collect();
    let title = match (leave.leaving, unwritten) {
        (Leaving::Quit, false) => t!("quit.title"),
        (Leaving::CloseProject, false) => t!("quit.close_title"),
        (Leaving::Quit, true) => t!("quit.unwritten_title"),
        (Leaving::CloseProject, true) => t!("quit.close_unwritten_title"),
    };
    let title = SharedString::from(title.into_owned());
    let question = match unwritten {
        true => t!("quit.unwritten_question"),
        false => t!("quit.question"),
    };
    let question = SharedString::from(question.into_owned());
    // What the plugins would lose, under the documents; an answer about them is the answer about these too.
    let marks = leave.marks_to_ask();
    let marks = (!marks.is_empty()).then(|| {
        let lines = format!("{}\n{}", t!("quit.marks_also"), mark_lines(&marks));
        SharedString::from(lines)
    });
    let advice = unwritten.then(|| {
        let advice = match leave.leaving {
            Leaving::Quit => t!("quit.unwritten_advice"),
            Leaving::CloseProject => t!("quit.close_unwritten_advice"),
        };
        SharedString::from(advice.into_owned())
    });
    let [cancel_label, discard_label, save_label] = match (leave.leaving, unwritten) {
        (_, false) => [t!("quit.cancel"), t!("quit.discard"), t!("quit.save")],
        (Leaving::Quit, true) => [
            t!("quit.go_back"),
            t!("quit.discard_unwritten"),
            t!("quit.try_again"),
        ],
        (Leaving::CloseProject, true) => [
            t!("quit.go_back"),
            t!("quit.close_discard_unwritten"),
            t!("quit.try_again"),
        ],
    }
    .map(std::borrow::Cow::into_owned);
    // The answer was given: the dialog closes because of it, not because the user went back to work.
    let answered = Rc::new(Cell::new(false));
    window.open_dialog(cx, move |dialog, _, _| {
        let button = |id: &'static str, label: String| Button::new(id).label(label).tab_stop(false);
        let (stay, closed) = (leave.clone(), leave.clone());
        let (discard, save) = (leave.clone(), leave.clone());
        let (discarding, saving) = (listed_documents.clone(), listed_documents.clone());
        let (answered_discard, answered_save) = (answered.clone(), answered.clone());
        let answered_close = answered.clone();
        let footer = DialogFooter::new()
            .child(
                button(KEEP_WORKING_ID, cancel_label.clone())
                    .ghost()
                    .on_click(move |_, window, cx| {
                        stay.end();
                        window.close_dialog(cx);
                    }),
            )
            .child(
                button(QUIT_WITHOUT_SAVING_ID, discard_label.clone())
                    .outline()
                    .on_click(move |_, window, cx| {
                        answered_discard.set(true);
                        window.close_dialog(cx);
                        discard.asks.set(false);
                        discard.marks_answered.set(true);
                        let ids = discarding.iter().map(Entity::entity_id);
                        discard.discarded.borrow_mut().extend(ids);
                        go_on(discard.clone(), window, cx);
                    }),
            )
            .child(
                button(SAVE_AND_QUIT_ID, save_label.clone())
                    .primary()
                    .on_click(move |_, window, cx| {
                        answered_save.set(true);
                        window.close_dialog(cx);
                        save.asks.set(false);
                        save.marks_answered.set(true);
                        // Everything that is changed now: the listed ones over what the disk has, as the
                        // user saw them; what changed since the question as a save does it.
                        let (by_themselves, asked) = save.pending(cx);
                        let listed: HashSet<EntityId> =
                            saving.iter().map(Entity::entity_id).collect();
                        let mut documents: Vec<(Entity<Document>, bool)> = Vec::new();
                        for document in by_themselves.into_iter().chain(asked) {
                            let over = listed.contains(&document.entity_id());
                            documents.push((document, over));
                        }
                        for document in &saving {
                            let known = documents.iter().any(|(other, _)| other == document);
                            if !known && document.read(cx).is_modified() {
                                documents.push((document.clone(), true));
                            }
                        }
                        save_then_go_on(save.clone(), documents, window, cx);
                    }),
            );
        let question = question.clone();
        let listed = SharedString::from(listed.clone());
        let advice = advice.clone().map(|advice| {
            div()
                .id(QUIT_ADVICE_ID)
                .aria_label(advice.clone())
                .test_support()
                .text_size(webcyclone_ui::look::TEXT_SIZE)
                .pt_2()
                .whitespace_normal()
                .child(advice)
        });
        let marks = marks.clone().map(|marks| {
            div()
                .id(QUIT_MARKS_ID)
                .aria_label(marks.clone())
                .test_support()
                .text_size(webcyclone_ui::look::TEXT_SIZE)
                .pt_2()
                .whitespace_normal()
                .child(marks)
        });
        dialog
            .title(
                div()
                    .id(QUIT_QUESTION_TITLE_ID)
                    .aria_label(title.clone())
                    .test_support()
                    .child(title.clone()),
            )
            .child(
                div()
                    .id(QUIT_QUESTION_ID)
                    .aria_label(listed.clone())
                    .test_support()
                    .text_size(webcyclone_ui::look::TEXT_SIZE)
                    .child(question)
                    .child(div().pt_2().whitespace_normal().child(listed)),
            )
            .children(marks)
            .children(advice)
            .footer(footer)
            // Escape or a click outside: the user keeps working.
            .on_close(move |_, _, _| {
                if !answered_close.get() {
                    closed.end();
                }
            })
    });
}

/// Writes the documents, each over what the disk has if its flag says so, as after "Save All"; then looks
/// again at what is changed. What is not written is asked about, with why: the failure is told by the
/// document too.
fn save_then_go_on(
    leave: Rc<Leave>,
    documents: Vec<(Entity<Document>, bool)>,
    window: &mut Window,
    cx: &mut App,
) {
    if leave.is_over.get() {
        return;
    }
    if documents.is_empty() {
        return leave.finish(cx);
    }
    let saving: Vec<_> = documents
        .iter()
        .map(|(document, over)| {
            leave.saved.borrow_mut().insert(document.entity_id());
            // Tried once, a write that waits for its next try too: the question comes at once, quitting does not
            // wait for a pause (docs/decisions/0114).
            document.update(cx, |document, cx| match over {
                true => document.save_over_once(cx),
                false => document.save_once(cx),
            })
        })
        .collect();
    let _ = window;
    // Not a task of the window: another leave may close it meanwhile (Close Project of the same project),
    // and this one goes on in another window then (docs/decisions/0044).
    cx.spawn(async move |cx| {
        let mut not_written = Vec::new();
        for ((document, _), saving) in documents.into_iter().zip(saving) {
            match saving.await {
                Ok(()) => {}
                Err(NotSaved::Refused(why)) => not_written.push((document, Some(why))),
                Err(NotSaved::Unseen) => not_written.push((document, None)),
            }
        }
        cx.update(|cx| {
            for (document, _) in &not_written {
                leave.saved.borrow_mut().remove(&document.entity_id());
            }
            in_a_window(leave, cx, move |leave, window, cx| {
                match not_written.is_empty() {
                    // What changed meanwhile, in this window or another one.
                    true => go_on(leave, window, cx),
                    false => ask(leave, not_written, window, cx),
                }
            });
        });
    })
    .detach();
}

/// Goes on in the window of the leave, or, when it is gone, in the window in front, else in any other one.
/// Without any window there is no project, so nothing to write or ask about: the leave ends as answered.
fn in_a_window(
    leave: Rc<Leave>,
    cx: &mut App,
    then: impl FnOnce(Rc<Leave>, &mut Window, &mut App) + 'static,
) {
    let mut candidates = vec![leave.window.get()];
    candidates.extend(cx.active_window());
    candidates.extend(cx.windows());
    let then = RefCell::new(Some(then));
    for window in candidates {
        let leave = leave.clone();
        let done = window.update(cx, |_, window, cx| {
            leave.window.set(window.window_handle());
            if let Some(then) = then.borrow_mut().take() {
                then(leave, window, cx);
            }
        });
        if done.is_ok() {
            return;
        }
    }
    if !leave.is_over.get() {
        leave.finish(cx);
    }
}
