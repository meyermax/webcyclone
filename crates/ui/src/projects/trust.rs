//! What a person trusts (SEC-2, docs/decisions/0025, U51, docs/decisions/0192). The marks are kept outside of the
//! projects, by the real paths of their roots and of the folders they are in (`TrustedProjects`); until there is one
//! nothing of the project runs: the service `processes` refuses its programs. The person gives the trust in the question
//! here, or to a folder on the page Trusted Locations of the settings ([`page`]), and takes it back there. The strip over
//! the editor tells of a project whose programs were refused.
//!
//! No key that the person types while the question appears trusts: Return and Escape close it, also when the button that
//! trusts has the focus, Space and typing do nothing. Only a click on that button, or Tab to it and Space, trusts. One
//! question at a time: a second command while it is open does nothing.

use std::path::{Path, PathBuf};

use async_channel::{Receiver, Sender};
use rune::{Cursor, El, TextStyle, Tx, TxHandler, row, text};
use rust_i18n::t;
use webcyclone_core::{
    ProjectTrust, TrustChange, Trusted, TrustedProjects, Updates, api::themes::ColorRole,
};
use webcyclone_view_api::Says as _;

use super::{titles::name_of, welcome::small_button};
use crate::{
    bell::Bell,
    dialog::{self, Words, button},
    look,
    project::Project,
    shell::title_bar::home_relative,
    surface::{self, Face},
    tool_windows::check_box,
    window::State as Window,
};

pub(crate) mod page;

/// The question, for the tests and the screen reader: its label is the question.
pub const TRUST_QUESTION_ID: &str = "trust-question";
/// The button that trusts the project.
pub const TRUST_ID: &str = "trust-question-trust";
/// The button that leaves the project as it is.
pub const KEEP_UNTRUSTED_ID: &str = "trust-question-cancel";
/// The check box that trusts every project of the folder the project is in.
pub const TRUST_FOLDER_ID: &str = "trust-question-folder";

/// The strip over the text of a tab, and its buttons: the one that asks the question, and the one that hides it.
pub fn strip_key(tab: u64) -> String {
    format!("trust-strip-{tab}")
}

pub fn strip_trust_key(tab: u64) -> String {
    format!("trust-strip-trust-{tab}")
}

pub fn strip_hide_key(tab: u64) -> String {
    format!("trust-strip-hide-{tab}")
}

const SMALL: TextStyle = TextStyle::new(12., 400.);
const BODY: TextStyle = TextStyle::new(13., 400.);

/// What the window keeps of the trust.
pub(crate) struct State {
    /// The question while it is asked.
    question: Option<Question>,
    /// The person hid the strip: it does not come back while the window is open.
    is_hidden: bool,
    /// What the process trusts, as the background said it last, and the real home of the person.
    listed: Vec<Trusted>,
    home: Option<PathBuf>,
    /// Why the folder the person chose on the page is not trusted.
    refused: Option<String>,
    is_followed: bool,
    news: (Sender<News>, Receiver<News>),
}

impl Default for State {
    fn default() -> Self {
        Self {
            question: None,
            is_hidden: false,
            listed: Vec::new(),
            home: None,
            refused: None,
            is_followed: false,
            news: async_channel::unbounded(),
        }
    }
}

enum News {
    Listed(Vec<Trusted>, Option<PathBuf>),
    /// The project is trusted now, or is not any more, or something of it was refused.
    Marked,
    Refused(String),
}

#[derive(Debug, PartialEq)]
struct Question {
    question: String,
    detail: String,
    /// The folder the project is in, when all of it may be trusted, and whether the person wants that.
    folder: Option<PathBuf>,
    is_of_the_folder: bool,
}

/// Whether trusting the folder would trust everything of the person: the home, what it is in, a whole disk.
fn is_too_wide(folder: &Path, home: &Path) -> bool {
    folder.parent().is_none() || home.starts_with(folder)
}

/// The command `app.trust-project`: it only shows the question.
pub(super) fn ask(s: &mut Window, tx: &mut Tx) {
    let Some(project) = &s.project else {
        return;
    };
    if project.trust.is_trusted() || s.projects.trust.question.is_some() {
        return;
    }
    let real = project.paths.real_root();
    let root = real.unwrap_or(project.paths.root());
    // The real paths are the ones that count: a folder is offered once both are known.
    let folder = real.and_then(Path::parent);
    let folder = folder.zip(s.projects.trust.home.as_deref());
    let folder = folder.filter(|(folder, home)| !is_too_wide(folder, home));
    s.projects.trust.question = Some(Question {
        question: t!("trust.question", project = name_of(root)).into_owned(),
        detail: t!("trust.detail", path = root.display()).into_owned(),
        folder: folder.map(|(folder, _)| folder.to_owned()),
        is_of_the_folder: false,
    });
    crate::palettes::close(s, tx);
}

fn close(s: &mut Window) {
    s.projects.trust.question = None;
}

/// The person answered "Trust Project": trusted at once, whatever the disk says, and written in the background. A write
/// the system refused is done again (docs/decisions/0114); the person hears of it only when its tries end.
fn trust_now(project: &Project, folder: Option<PathBuf>) {
    let project = project.clone();
    project.runtime.clone().spawn(Box::pin(async move {
        project.paths.find_real_root();
        project.trust.set(true);
        let root = project.paths.real_root().unwrap_or(project.paths.root());
        let what = match folder {
            Some(folder) => Trusted::Folder(folder),
            None => Trusted::Project(root.to_owned()),
        };
        if let Err(error) = project.trusting.trust(what).await {
            project.messages.command_failed(error);
        }
    }));
}

/// Keeps the mark of an open project as the list says it while the person changes the list, here or in another window.
/// `changes` began before the list was read for the mark. A root that another program took out of the file stays trusted
/// until the project opens again, as before (docs/decisions/0108).
pub(crate) async fn follow_the_list(
    trust: &ProjectTrust,
    root: &Path,
    trusted: &TrustedProjects,
    mut changes: Updates<TrustChange>,
) {
    while let Some(changes) = changes.next().await {
        let listed = trusted.list();
        let is_new = |change: &TrustChange| match change {
            TrustChange::Added(what) => what.covers(root) && listed.contains(what),
            TrustChange::Removed(_) => false,
        };
        if !listed.iter().any(|line| line.covers(root)) {
            trust.set(false);
        } else if changes.iter().any(is_new) {
            trust.set(true);
        }
    }
}

/// Tells the window what is trusted and how the project is, now and whenever it changes.
fn follow(project: &Project, bell: &Bell, news: &Sender<News>) {
    let trusted = project.trusting.trusted().clone();
    let (to, rings) = (news.clone(), bell.clone());
    project.runtime.spawn(Box::pin(async move {
        let mut changes = trusted.subscribe();
        let home = std::env::home_dir();
        let home = home.map(|home| home.canonicalize().unwrap_or(home));
        loop {
            let listed = News::Listed(trusted.list(), home.clone());
            if to.send(listed).await.is_err() {
                return; // the window is gone
            }
            rings.ring();
            if changes.next().await.is_none() {
                return;
            }
        }
    }));
    let marks = [
        project.trust.subscribe(),
        project.trust.subscribe_to_the_miss(),
    ];
    for mut marks in marks {
        let (to, rings) = (news.clone(), bell.clone());
        project.runtime.spawn(Box::pin(async move {
            while marks.next().await.is_some() {
                if to.send(News::Marked).await.is_err() {
                    return;
                }
                rings.ring();
            }
        }));
    }
}

/// What the background said since the last frame. Whether the window changed.
pub(crate) fn poll(s: &mut Window) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let trust = &mut s.projects.trust;
    if !trust.is_followed {
        trust.is_followed = true;
        follow(project, &s.bell, &trust.news.0);
    }
    let mut changed = false;
    while let Ok(news) = trust.news.1.try_recv() {
        match news {
            News::Listed(listed, home) => {
                changed |= trust.listed != listed;
                (trust.listed, trust.home) = (listed, home);
            }
            News::Marked => changed = true,
            News::Refused(why) => {
                trust.refused = Some(why);
                changed = true;
            }
        }
    }
    changed
}

/// The strip over the text of a tab: something of the project did not run because the person does not trust it.
pub(crate) fn strip(s: &Window, tab: u64) -> Option<El> {
    let project = s.project.as_ref()?;
    if s.projects.trust.is_hidden || !project.trust.is_missed() {
        return None;
    }
    let look = &s.look;
    let trust = small_button(
        s,
        &strip_trust_key(tab),
        t!("trust.strip_trust").into_owned(),
        Face::Plain,
        ask,
    );
    let hide = small_button(
        s,
        &strip_hide_key(tab),
        t!("trust.strip_hide").into_owned(),
        Face::Ghost,
        |s, _| s.projects.trust.is_hidden = true,
    );
    let bar = row()
        .key(strip_key(tab))
        .role("status")
        .w_full()
        .px(look::PADDING + 4.)
        .py(4.)
        .gap(8.)
        .center_y()
        .fill(look.color(ColorRole::MutedBackground))
        .child(
            text(t!("trust.strip").into_owned())
                .font(BODY)
                .color(look.text())
                .wrap()
                .grow(1.)
                .shrink(),
        )
        .child(trust)
        .child(hide);
    Some(bar)
}

pub(super) fn overlay(s: &Window) -> Option<El> {
    let asked = s.projects.trust.question.as_ref()?;
    let look = &s.look;
    let words = Words {
        key: "trust-dialog",
        title_key: TRUST_QUESTION_ID,
        title: &asked.question,
        detail_key: "trust-question-detail",
        detail: &asked.detail,
        is_private: false,
    };
    let (cancel, trust) = (t!("trust.cancel"), t!("trust.trust"));
    let buttons = [
        // Cancel first: Tab reaches it before the other one.
        button(
            look,
            KEEP_UNTRUSTED_ID,
            cancel.into_owned(),
            true,
            |s, _| close(s),
        ),
        button(look, TRUST_ID, trust.into_owned(), false, |s, _| {
            let asked = s.projects.trust.question.take();
            let folder = asked.and_then(|asked| asked.folder.filter(|_| asked.is_of_the_folder));
            if let Some(project) = &s.project {
                trust_now(project, folder);
            }
        })
        .no_press_on_return(),
    ];
    let folder = asked.folder.as_ref().map(|folder| {
        let label = t!("trust.folder", folder = home_relative(folder)).into_owned();
        let is_on = asked.is_of_the_folder;
        row()
            .key(TRUST_FOLDER_ID)
            .role("checkbox")
            .says_checked(is_on)
            .label(label.clone())
            .gap(8.)
            .center_y()
            .cursor(Cursor::Pointer)
            .focusable(true)
            .no_press_on_return()
            .on_press(TxHandler::new(|s: &mut Window, _: &mut Tx| {
                if let Some(asked) = &mut s.projects.trust.question {
                    asked.is_of_the_folder = !asked.is_of_the_folder;
                }
            }))
            .child(check_box(is_on, look).a11y_hidden())
            .child(
                text(label)
                    .font(BODY)
                    .color(look.text())
                    .wrap()
                    .shrink()
                    .a11y_hidden(),
            )
    });
    let card = dialog::card_with(look, words, close, folder, buttons);
    let card = dialog::return_closes(card, close);
    Some(dialog::layer("trust-layer", look, card))
}

/// The scene of the question.
pub(super) fn scene(s: &mut Window) {
    s.projects.trust.question = Some(Question {
        question: t!("trust.question", project = "sample").into_owned(),
        detail: t!("trust.detail", path = "/work/sample").into_owned(),
        folder: Some("/work".into()),
        is_of_the_folder: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U51: a folder that holds the home of the person is not trusted as a whole.
    #[test]
    fn u51_ui181_a_folder_over_the_home_is_too_wide() {
        let home = Path::new("/Users/one");
        for folder in ["/", "/Users", "/Users/one"] {
            assert!(is_too_wide(Path::new(folder), home), "{folder}");
        }
        for folder in ["/Users/one/work", "/Users/on", "/Users/two", "/work"] {
            assert!(!is_too_wide(Path::new(folder), home), "{folder}");
        }
    }
}
