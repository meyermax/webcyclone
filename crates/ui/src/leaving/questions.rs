//! What the window asks after its documents, before it closes or the program quits: what the plugins would lose (`leaving`,
//! docs/decisions/0073) — a program that runs in the terminal —, and the wait for what changes the files of the project
//! (`processes.finish-before-leaving`, `background.finish-before-leaving`, docs/decisions/0062, 0064) — a `git checkout`,
//! a commit of several processes: cut in the middle it would leave them half-changed. [`LIMIT`] at most, and the person
//! may not wait. Escape keeps the project open: the work goes on.

use async_channel::Receiver;
use futures_lite::future;
use rune::El;
use rust_i18n::t;
use webcyclone_core::{SHOWN_DOING, shown_line};

use super::{After, Leaving};
use crate::{
    bell::Bell,
    dialog::{self, Words, button},
    editor::code_view::settings::is_on,
    project::Project,
    projects::{self, plugin},
    window::State,
};

/// How long a window waits for what changes the files, in seconds.
pub const LIMIT: f64 = 30.;

/// The question about what the plugins would lose, for the tests and the screen reader; its label is the question.
pub const MARKS_ID: &str = "leaving-marks";
/// What they would lose, a line each.
pub const MARKS_LIST_ID: &str = "leaving-marks-list";
/// The button that keeps the window.
pub const KEEP_WORKING_ID: &str = "leaving-keep-working";
/// The button that leaves all the same.
pub const LEAVE_ANYWAY_ID: &str = "leaving-anyway";
/// The question whether the program quits at all (UI-128), and the button that quits.
pub const CONFIRM_ID: &str = "leaving-confirm";
pub const QUIT_ID: &str = "leaving-quit";
/// The wait for what changes the files.
pub const FINISHING_ID: &str = "leaving-finishing";
/// What it waits for.
pub const FINISHING_LIST_ID: &str = "leaving-finishing-list";
/// The button that does not wait.
pub const NOW_ID: &str = "leaving-now";

/// What the person said to a question of this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Stay,
    Go,
}

/// What the window is at.
#[derive(Debug)]
pub(super) enum Step {
    /// Its documents: written, or asked about in their tabs.
    Documents,
    /// The plugins would lose these.
    Marks(Lines),
    /// The person wants to be asked each time.
    Confirm,
    Finishing(Waiting),
}

/// What plugins say of their work, a line each.
#[derive(Debug, Default)]
pub(super) struct Lines {
    pub text: String,
    /// One of the plugins may show the person what no agent reads (docs/decisions/0165).
    pub is_private: bool,
}

/// Something changes the files until `over` is closed; not waited for after `until`, by the clock of the window.
#[derive(Debug)]
pub(super) struct Waiting {
    doing: Lines,
    over: Receiver<()>,
    until: f64,
}

impl Waiting {
    pub(super) fn is_over(&self, now: f64) -> bool {
        self.over.is_closed() || now >= self.until
    }

    pub(super) fn until(&self) -> f64 {
        self.until
    }
}

/// Whether the person wants to be asked before the program quits, and nobody asked them yet (UI-128).
pub(super) fn confirms(s: &State) -> bool {
    let wants = |project: &Project| is_on(&project.settings, plugin::CONFIRM_QUIT);
    s.project.as_ref().is_some_and(wants) && !projects::is_confirmed(s)
}

/// Whether what runs is stopped without a question (UI-128).
fn stops_without_a_word(project: &Project) -> bool {
    is_on(&project.settings, plugin::STOP_PROGRAMS)
}

/// What the plugins would lose now, a line each; `None` when nothing, or when the person wants no question about it.
pub(super) fn marks(project: &Project) -> Option<Lines> {
    if stops_without_a_word(project) {
        return None;
    }
    let marks = project.own.leaving.shown(&rust_i18n::locale());
    let lines = marks
        .iter()
        .map(|mark| t!("leaving.mark", plugin = mark.name, doing = mark.doing).into_owned());
    let lines: Vec<String> = lines.collect();
    let mut plugins = marks.iter().map(|mark| mark.plugin.as_str());
    (!lines.is_empty()).then(|| Lines {
        text: lines.join("\n"),
        is_private: plugins.any(|plugin| project.registry.may_show_private(plugin)),
    })
}

/// Whether something of the project asks or is waited for before the window leaves it.
pub(super) fn has_any(project: &Project) -> bool {
    !(project.own.leaving.is_empty() || stops_without_a_word(project))
        || !project.services.background.finishing().0.is_empty()
        || !project.processes.finishing().0.is_empty()
}

/// Begins to wait for what changes the files now; `None` when nothing does. Rings when it is over.
pub(super) fn finishing(project: &Project, bell: &Bell, now: f64) -> Option<Waiting> {
    // A work of several processes, which the task of a plugin marks whole, and the processes marked one by one.
    let (tasks, tasks_end) = project.services.background.finishing();
    let (processes, processes_end) = project.processes.finishing();
    let locale = rust_i18n::locale();
    let mut doing: Vec<String> = Vec::new();
    let mut is_private = false;
    for marked in tasks.into_iter().chain(processes) {
        is_private |= project.registry.may_show_private(marked.plugin.as_str());
        // One line as it reads: the dialog is the core's, the words are the plugin's (docs/decisions/0087).
        let text = project
            .registry
            .message(&marked.plugin, &marked.doing, &locale);
        let text = shown_line(&text, SHOWN_DOING);
        if !doing.contains(&text) {
            doing.push(text);
        }
    }
    if doing.is_empty() {
        return None;
    }
    let (ends, over) = async_channel::bounded(1);
    let bell = bell.clone();
    project.runtime.spawn(Box::pin(async move {
        future::zip(tasks_end, processes_end).await;
        drop(ends);
        bell.ring();
    }));
    Some(Waiting {
        doing: Lines {
            text: doing.join("\n"),
            is_private,
        },
        over,
        until: now + LIMIT,
    })
}

fn answer(s: &mut State, answer: Answer) {
    if let Some(leaving) = &mut s.leaving {
        leaving.answer = Some(answer);
    }
}

fn stay(s: &mut State) {
    answer(s, Answer::Stay);
}

pub(crate) fn overlay(s: &State) -> Option<El> {
    let Leaving { after, step, .. } = s.leaving.as_ref()?;
    let look = &s.look;
    match step {
        Step::Documents => None,
        Step::Marks(marks) => {
            let (title, go) = match after {
                After::Quit => (t!("leaving.marks_quit_title"), t!("leaving.quit")),
                After::Close => (t!("leaving.marks_close_title"), t!("leaving.close")),
            };
            let detail = format!("{}\n\n{}", t!("leaving.marks_question"), marks.text);
            let words = Words {
                key: "leaving-marks-dialog",
                title_key: MARKS_ID,
                title: &title,
                detail_key: MARKS_LIST_ID,
                detail: &detail,
                is_private: marks.is_private,
            };
            // Keep working first: the first Tab reaches it, Return is the same (`return_closes`).
            let keep = t!("leaving.cancel").into_owned();
            let buttons = [
                button(look, KEEP_WORKING_ID, keep, true, |s, _| stay(s)),
                button(look, LEAVE_ANYWAY_ID, go.into_owned(), false, |s, _| {
                    answer(s, Answer::Go)
                })
                .no_press_on_return(),
            ];
            let card = dialog::card(look, words, stay, buttons);
            let card = dialog::return_closes(card, stay);
            Some(dialog::layer("leaving-marks-layer", look, card))
        }
        Step::Confirm => {
            let title = t!("leaving.confirm_title", name = crate::t_app_name());
            let detail = t!("leaving.confirm");
            let words = Words {
                key: "leaving-confirm-dialog",
                title_key: CONFIRM_ID,
                title: &title,
                detail_key: "leaving-confirm-detail",
                detail: &detail,
                is_private: false,
            };
            let keep = t!("leaving.cancel").into_owned();
            let quit = t!("leaving.quit").into_owned();
            let buttons = [
                button(look, KEEP_WORKING_ID, keep, false, |s, _| stay(s)),
                button(look, QUIT_ID, quit, true, |s, _| answer(s, Answer::Go)),
            ];
            let card = dialog::card(look, words, stay, buttons);
            Some(dialog::layer("leaving-confirm-layer", look, card))
        }
        Step::Finishing(waiting) => {
            let (title, now) = match after {
                After::Quit => (t!("leaving.finishing_quit_title"), t!("leaving.quit_now")),
                After::Close => (t!("leaving.finishing_close_title"), t!("leaving.close_now")),
            };
            let doing = &waiting.doing.text;
            let detail = t!("leaving.finishing", doing = doing, seconds = LIMIT as u32);
            let words = Words {
                key: "leaving-finishing-dialog",
                title_key: FINISHING_ID,
                title: &title,
                detail_key: FINISHING_LIST_ID,
                detail: &detail,
                is_private: waiting.doing.is_private,
            };
            let now = button(look, NOW_ID, now.into_owned(), false, |s, _| {
                answer(s, Answer::Go)
            });
            let card = dialog::card(look, words, stay, [now]);
            Some(dialog::layer("leaving-finishing-layer", look, card))
        }
    }
}
