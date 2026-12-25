//! Who last changed the lines of a text (G16, G17, GIT-6, GT-126..GT-128, docs/decisions/0198): the column before the
//! numbers of the lines ([`column`]) and the words after the end of the line of the caret ([`inline`]). Both are drawn
//! from one answer of the provider of version control for the base of the document ([`lines`]).
//!
//! The provider is asked in the background, once for a base: when the column opens, or when the tab is in front and the
//! words are wanted, so they are there before the caret comes to a line. A line that differs from the base has no author:
//! the changes of the document say which lines of the base are left ([`super::changes`]).

pub mod column;
pub mod inline;
pub mod lines;
pub mod shows;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use async_channel::{Receiver, Sender};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::{Argument, Command},
        errors::ApiError,
        manifest::Contribution,
        menus::{Menu, MenuItem},
        settings::Setting,
        values::{Value, ValueKind},
        vcs::{Annotation, VcsProvider},
    },
    line_changes::Base,
};

use self::{lines::Blamed, shows::Shows};
use super::{
    Editor, Tab,
    code_view::{
        menu::{Act, Item},
        settings::{self, is_on},
        vision,
    },
    no_editor,
};
use crate::window::State;

/// Shows the column of the text in front, or hides it.
pub const ANNOTATE: &str = "editor.annotate";
/// Turns the words after the line of the caret.
pub const TOGGLE_INLINE: &str = "editor.toggle-inline-blame";
/// Whether they are there.
pub const INLINE: &str = "editor.inline-blame";

/// The group of what is about the past of a file in Git ▸, which the plugin of git has too.
const GROUP: i32 = 71;

/// What the window keeps.
pub struct Window {
    came: (Sender<Came>, Receiver<Came>),
    /// Counts the questions: an answer to an older one is of no use.
    questions: u64,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            came: async_channel::unbounded(),
            questions: 0,
        }
    }
}

struct Came {
    tab: u64,
    question: u64,
    answer: Result<Vec<Annotation>, ApiError>,
}

/// What a tab keeps.
#[derive(Default)]
pub struct Blame {
    /// The person wants the column.
    pub is_open: bool,
    /// Code Vision says who wrote the declarations.
    has_authors: bool,
    /// What the column shows of a commit.
    shows: Shows,
    /// The base the question or the answer is about.
    of: Option<Arc<Base>>,
    asked: Asked,
}

#[derive(Default)]
enum Asked {
    #[default]
    No,
    /// The number of the question; dropping the sender cancels it.
    Asks(u64, #[allow(dead_code)] Sender<()>),
    Answered(Arc<Blamed>),
    /// The words say nothing of it, and the provider is not asked again for this base unless the person wants the column.
    Failed,
}

impl Blame {
    /// The answer for the base of now.
    pub fn blamed(&self) -> Option<&Arc<Blamed>> {
        match &self.asked {
            Asked::Answered(blamed) => Some(blamed),
            _ => None,
        }
    }

    pub fn is_asking(&self) -> bool {
        matches!(self.asked, Asked::Asks(..))
    }
}

/// The commands and the setting, for the plugin `editor`.
pub(super) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(Into::into),
            parameters: Vec::new(),
        }
        .into()
    };
    let setting = Setting {
        key: INLINE.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(true),
        description_key: "editor.blame.settings.inline".into(),
        choices: Vec::new(),
        program: false,
    };
    let mut contributions = vec![
        command(ANNOTATE, "editor.blame.commands.annotate", Some("editor")),
        command(TOGGLE_INLINE, "editor.blame.commands.toggle_inline", None),
        setting.into(),
        // In Git ▸, before the differences.
        MenuItem {
            command: ANNOTATE.into(),
            menu: Menu::Editor,
            group: GROUP,
            order: 10,
        }
        .into(),
    ];
    contributions.extend(shows::contributions());
    contributions
}

pub(super) fn run(s: &mut State, command: &str) -> Option<Result<(), ApiError>> {
    match command {
        ANNOTATE => {
            let Some(tab) = s.editor.front_mut() else {
                return Some(Err(no_editor(command)));
            };
            toggle(&mut tab.parts.blame);
        }
        TOGGLE_INLINE => settings::toggle(s, INLINE),
        _ => return None,
    }
    Some(Ok(()))
}

/// The item of the menu of the margin: there is nobody to ask of a text without a base.
pub(super) fn item(front: Option<&Tab>) -> Option<Item> {
    let tab = front.filter(|tab| tab.changes.has_base())?;
    let title = match tab.parts.blame.is_open {
        true => t!("editor.blame.close"),
        false => t!("editor.blame.commands.annotate"),
    };
    Some(Item {
        title: title.into_owned(),
        is_checked: false,
        act: Act::Command(ANNOTATE),
    })
}

/// The people who wrote some lines of a document, the one of the most lines first, for Code Vision.
pub(super) fn authors(tab: &Tab, lines: std::ops::Range<usize>) -> Vec<&str> {
    let is_shown = tab.parts.blame.has_authors;
    let blamed = tab.parts.blame.blamed().filter(|_| is_shown);
    blamed.map_or_else(Vec::new, |blamed| {
        blamed.authors(tab.changes.base_range(lines))
    })
}

/// Opens the column of a tab.
pub(super) fn open(editor: &mut Editor, id: u64) {
    if let Some(tab) = editor.tab_mut(id)
        && !tab.parts.blame.is_open
    {
        toggle(&mut tab.parts.blame);
    }
}

/// Opens the column, or closes it. A person who opens it after a failure asks again.
fn toggle(blame: &mut Blame) {
    blame.is_open = !blame.is_open;
    if blame.is_open && matches!(blame.asked, Asked::Failed) {
        blame.asked = Asked::No;
    }
}

/// What came since the last frame, and the questions about the bases that are new.
pub(super) fn poll(s: &mut State) -> bool {
    let mut is_new = false;
    while let Ok(came) = s.editor.parts.blame.came.1.try_recv() {
        is_new |= heard(s, came);
    }
    is_new | ask(s)
}

fn heard(s: &mut State, came: Came) -> bool {
    let Some(tab) = s.editor.tab_mut(came.tab) else {
        return false;
    };
    let blame = &mut tab.parts.blame;
    if !matches!(blame.asked, Asked::Asks(question, _) if question == came.question) {
        return false;
    }
    match came.answer {
        Ok(annotations) => blame.asked = Asked::Answered(Arc::new(Blamed::of(annotations))),
        Err(error) => {
            blame.asked = Asked::Failed;
            // The words after a line keep silent: nobody asked for them.
            if std::mem::take(&mut blame.is_open)
                && let Some(project) = &s.project
            {
                project.messages.command_failed(error);
            }
        }
    }
    true
}

/// Asks about the bases of the tabs that show who changed their lines.
fn ask(s: &mut State) -> bool {
    let editor = &mut s.editor;
    let Some(link) = &editor.link else {
        return false;
    };
    let has_authors = vision::has_authors(&link.settings);
    let shows = Shows::of(&link.settings);
    let is_inline = is_on(&link.settings, INLINE) || has_authors;
    let groups = editor.parts.splits.layout().groups();
    let fronts: Vec<u64> = groups.iter().filter_map(|group| group.front()).collect();
    let mut is_new = false;
    for tab in &mut editor.tabs {
        let base = tab.changes.base();
        let blame = &mut tab.parts.blame;
        is_new |= std::mem::replace(&mut blame.has_authors, has_authors) != has_authors;
        is_new |= std::mem::replace(&mut blame.shows, shows) != shows;
        let is_of_it = match (&blame.of, base) {
            (Some(known), Some(base)) => Arc::ptr_eq(known, base),
            (None, None) => true,
            _ => false,
        };
        if !is_of_it {
            is_new |= blame.blamed().is_some();
            blame.asked = Asked::No;
            blame.of = base.cloned();
        }
        let is_wanted = blame.is_open || is_inline && base.is_some() && fronts.contains(&tab.id);
        if !is_wanted || !matches!(blame.asked, Asked::No) || tab.changes.is_asking() {
            continue;
        }
        let Some(request) = link.calls.vcs_annotations(&tab.name) else {
            // Without version control there is nobody to ask.
            blame.is_open = false;
            continue;
        };
        let window = &mut editor.parts.blame;
        window.questions += 1;
        let (id, question) = (tab.id, window.questions);
        let (dropping, dropped) = async_channel::bounded::<()>(1);
        blame.asked = Asked::Asks(question, dropping);
        let (send, bell) = (window.came.0.clone(), s.bell.clone());
        link.runtime.spawn(Box::pin(async move {
            let cancelled = async {
                let _ = dropped.recv().await;
                None
            };
            let answered = async { Some(request.await) };
            let Some(answer) = futures_lite::future::or(answered, cancelled).await else {
                return;
            };
            let came = Came {
                tab: id,
                question,
                answer,
            };
            // The window may be gone.
            if send.try_send(came).is_ok() {
                bell.ring();
            }
        }));
    }
    is_new
}

/// A press on who changed a line: the command of the provider shows the commit.
fn show_the_commit(s: &mut State, id: u64, revision: &str) {
    let (Some(project), Some(tab)) = (&s.project, s.editor.tab(id)) else {
        return;
    };
    let providers = project.registry.all::<VcsProvider>();
    let command = providers
        .first()
        .and_then(|provider| provider.value.annotation_command.clone());
    if let Some(command) = command {
        let args = vec![
            Argument::new("path", tab.name.as_str()),
            Argument::new("revision", revision),
        ];
        project.runner.run_with(&command, args);
    }
}
