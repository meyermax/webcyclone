//! Copy Path/Reference… and the commands of its list (E9, ED-37, docs/decisions/0177): the place of the caret on the
//! clipboard, written in one of the ways of [`references`], or as the page of the lines on the hosting of the
//! repository. What the repository says is read on a thread of the core, and the command ends when it is there.

use std::path::{Path, PathBuf};

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::api::{
    commands::{Argument, Command},
    errors::ApiError,
    hosting::Hosting,
    manifest::Contribution,
};

use super::{
    references::{self, Kind, Place},
    repository::{self, Repository},
    view,
};
use crate::{
    bell::{Inbox, forward},
    editor::{Tab, data, language, no_editor, text},
    menus::{Item, Line},
    tool_windows::shown_keys,
    window::State,
};

pub const COPY_PATH_OR_REFERENCE: &str = "editor.copy-path-or-reference";
pub const COPY_PATH: &str = "editor.copy-path";
pub const COPY_FILE_NAME: &str = "editor.copy-file-name";
pub const COPY_PATH_FROM_CONTENT_ROOT: &str = "editor.copy-path-from-content-root";
pub const COPY_PATH_FROM_REPOSITORY_ROOT: &str = "editor.copy-path-from-repository-root";
pub const COPY_REFERENCE: &str = "editor.copy-reference";
pub const COPY_HOSTING_LINK: &str = "editor.copy-hosting-link";
/// The command of the plugin git that opens the page of a place.
const PAGE_OF_GIT: &str = "git.open-on-hosting";

/// What a command copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    /// Nothing yet: the list of the ways.
    List,
    Written(Kind),
    Link,
    /// The page opens in the browser, nothing is copied (U35).
    Page,
}

/// The commands in the order of the list, with their titles for Find Action.
const COMMANDS: [(&str, &str, What); 7] = [
    (
        COPY_PATH_OR_REFERENCE,
        "editor.menu.commands.copy_path_or_reference",
        What::List,
    ),
    (
        COPY_PATH,
        "editor.menu.commands.copy_path",
        What::Written(Kind::AbsolutePath),
    ),
    (
        COPY_FILE_NAME,
        "editor.menu.commands.copy_file_name",
        What::Written(Kind::FileName),
    ),
    (
        COPY_PATH_FROM_CONTENT_ROOT,
        "editor.menu.commands.copy_path_from_content_root",
        What::Written(Kind::ContentRoot),
    ),
    (
        COPY_PATH_FROM_REPOSITORY_ROOT,
        "editor.menu.commands.copy_path_from_repository_root",
        What::Written(Kind::RepositoryRoot),
    ),
    (
        COPY_REFERENCE,
        "editor.menu.commands.copy_reference",
        What::Written(Kind::Reference),
    ),
    (
        COPY_HOSTING_LINK,
        "editor.menu.commands.copy_hosting_link",
        What::Link,
    ),
];

pub(in crate::editor) fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.iter().map(|(id, title_key, _)| {
        Command {
            id: (*id).into(),
            title_key: (*title_key).into(),
            condition: Some(crate::key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        }
        .into()
    });
    commands.collect()
}

/// The place of the caret when the command was given: the person may go on while the repository is read.
struct Here {
    file: PathBuf,
    name: String,
    /// The line of the caret, and the first and the last line of the selection, from one.
    line: usize,
    /// `None`: it is about the whole file.
    lines: Option<(usize, usize)>,
    /// The way to the key of JSON or of YAML at the caret (L22).
    way: Option<String>,
}

impl Here {
    fn of(tab: &Tab) -> Self {
        let edit = &tab.edit;
        let line = |at: usize| text::position(&edit.text, at).line as usize + 1;
        let (start, end) = edit.range();
        let first = line(start);
        // A selection of whole lines ends at the start of the next one, which is not in it.
        let is_whole = end > start && edit.text[..end].ends_with('\n');
        let last = line(end) - usize::from(is_whole);
        Self {
            file: tab.file.clone(),
            name: tab.name.clone(),
            line: line(edit.focus),
            lines: Some((first, last.max(first))),
            way: data::way_in(tab),
        }
    }

    fn written(&self, kind: Kind, repository: Option<&Repository>) -> Option<String> {
        if let (Kind::Reference, Some(way)) = (kind, &self.way) {
            return Some(way.clone());
        }
        let place = Place {
            file: &self.file,
            name: &self.name,
            repository: repository.map(|repository| &*repository.root),
            line: self.line,
        };
        references::written(&place, kind)
    }

    /// The name of the hosting and the page of the lines there.
    fn link(&self, repository: Option<&Repository>) -> Option<(&'static str, String)> {
        let repository = repository?;
        let hosting = Hosting::guessed(repository.remote.as_deref()?).ok()?;
        let revision = repository.revision.as_deref()?;
        let path = self.written(Kind::RepositoryRoot, Some(repository))?;
        let link = match self.lines {
            Some((first, last)) => hosting.link(revision, &path, first, last),
            None => hosting.file(revision, &path),
        };
        Some((hosting.kind.name(), link))
    }

    /// What the command [`PAGE_OF_GIT`] takes.
    fn arguments(&self) -> Vec<Argument> {
        let mut arguments = vec![Argument::new("element", self.name.as_str())];
        if let Some((first, last)) = self.lines {
            arguments.push(Argument::new("first-line", first as i64));
            arguments.push(Argument::new("last-line", last as i64));
        }
        arguments
    }

    /// What goes on the clipboard, when there is such a way for this file.
    fn text(&self, what: What, repository: Option<&Repository>) -> Option<String> {
        match what {
            What::List => None,
            What::Written(kind) => self.written(kind, repository),
            What::Link | What::Page => self.link(repository).map(|(_, link)| link),
        }
    }
}

/// A command that waits for the repository.
pub struct Waiting {
    what: What,
    here: Here,
    read: Inbox<Option<Repository>>,
}

/// Runs a command of the list; `None`: it is not one of them.
pub(in crate::editor) fn run(
    s: &mut State,
    command: &str,
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    let (_, _, what) = COMMANDS.iter().find(|(id, ..)| *id == command)?;
    let what = *what;
    let Some(tab) = s.editor.front() else {
        return Some(Err(no_editor(command)));
    };
    let here = Here::of(tab);
    starts(s, what, here, tx);
    Some(Ok(()))
}

/// Opens the page of a file on the hosting of its repository, of the lines of the caret when the text is in front.
pub(super) fn open_the_page(
    s: &mut State,
    file: PathBuf,
    name: String,
    of_the_text: bool,
    tx: &mut Tx,
) {
    let front = s.editor.front().filter(|_| of_the_text);
    let here = front.map(Here::of).unwrap_or(Here {
        file,
        name,
        line: 1,
        lines: None,
        way: None,
    });
    if !asks_the_plugin(s, &here) {
        starts(s, What::Page, here, tx);
    }
}

/// The plugin git knows more of the repository: the pages of directories, and what is not on the server yet (G31,
/// docs/decisions/0199). `false`: the build is without it, or the file is of no project.
fn asks_the_plugin(s: &State, here: &Here) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let registry = project.runner.catalog().registry();
    if Path::new(&here.name).is_absolute() || registry.find::<Command>(PAGE_OF_GIT).is_none() {
        return false;
    }
    project.runner.run_with(PAGE_OF_GIT, here.arguments());
    true
}

fn starts(s: &mut State, what: What, here: Here, tx: &mut Tx) {
    let needs_the_repository = !matches!(
        what,
        What::Written(Kind::AbsolutePath | Kind::FileName | Kind::ContentRoot | Kind::Reference)
    );
    match (&s.project, needs_the_repository) {
        (Some(project), true) => {
            let (sent, read) = async_channel::bounded(1);
            let file = here.file.clone();
            project.runtime.spawn(Box::pin(async move {
                let _ = sent.send(repository::of(&file)).await;
            }));
            let read = forward(&*project.runtime, &s.bell, read, |read| {
                Box::pin(async move { read.recv().await.ok() })
            });
            s.editor.parts.menu.waiting = Some(Waiting { what, here, read });
        }
        _ => ends(s, what, &here, None, tx),
    }
}

/// What was read of the repository ends the command that waits for it. Whether the window looks another way.
pub(in crate::editor) fn poll(s: &mut State, _now: f64, tx: &mut Tx) -> bool {
    let menu = &mut s.editor.parts.menu;
    let read = menu.waiting.as_ref().map(|waiting| waiting.read.drain());
    let Some(repository) = read.and_then(|read| read.into_iter().next()) else {
        return false;
    };
    if let Some(Waiting { what, here, .. }) = menu.waiting.take() {
        ends(s, what, &here, repository.as_ref(), tx);
    }
    true
}

fn ends(s: &mut State, what: What, here: &Here, repository: Option<&Repository>, tx: &mut Tx) {
    if what == What::List {
        // The person went on to another file: the list would be about the one that is gone.
        if s.editor.front().is_some_and(|tab| tab.name == here.name) {
            let items = items(s, here, repository);
            view::open_list(s, view::List::of_commands(items));
        }
        return;
    }
    match here.text(what, repository) {
        Some(page) if what == What::Page => language::link::open_address(s, &page, tx),
        Some(text) => tx.copy(text),
        None => {
            let why = match what {
                What::Link | What::Page => t!("editor.menu.references.no_hosting"),
                _ => t!("editor.menu.references.not_there"),
            };
            language::tools::say(&mut s.editor, why.into_owned());
        }
    }
}

/// The ways there are for this file, each with what it puts on the clipboard.
fn items(s: &State, here: &Here, repository: Option<&Repository>) -> Vec<Line> {
    let keymap = s.project.as_ref().map(|project| project.keymap.keymap());
    let ways = COMMANDS.iter().filter_map(|(command, _, what)| {
        let title = match what {
            What::List | What::Page => return None,
            What::Written(kind) => kind.title(),
            What::Link => {
                let (name, _) = here.link(repository)?;
                t!("editor.menu.references.link", hosting = name).into_owned()
            }
        };
        let shortcuts = keymap.as_ref().map(|keymap| keymap.shortcuts(command));
        Some(Line::Item(Item {
            detail: Some(here.text(*what, repository)?),
            keys: shortcuts.and_then(|keys| keys.first().map(shown_keys)),
            ..Item::new(*command, title)
        }))
    });
    ways.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G31, U35: the page is of the lines of the text, and of the whole file from the window Project.
    #[test]
    fn g31_u35_git_is_told_the_file_and_its_lines() {
        let mut here = Here {
            file: "/project/src/a.ts".into(),
            name: "src/a.ts".into(),
            line: 7,
            lines: Some((7, 9)),
            way: None,
        };
        let element = Argument::new("element", "src/a.ts");
        let first = Argument::new("first-line", 7);
        let last = Argument::new("last-line", 9);
        assert_eq!(here.arguments(), [element.clone(), first, last]);
        here.lines = None;
        assert_eq!(here.arguments(), [element]);
    }
}
