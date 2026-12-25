//! Who waits until the person is done with a tab (U49, UI-176, docs/decisions/0190): the command of a terminal
//! `webcyclone --wait`, which is the editor of `git commit`, and `webcyclone diff`, whose files `git difftool` deletes
//! when it ends. The tab keeps the visit, and so does a file on its way to one: the last one that goes ends it, however
//! it goes.

use std::sync::{Arc, OnceLock, Weak};

use webcyclone_core::api::{commands::Argument, errors::ApiError, text::Position};

use super::{Editor, News};
use crate::{
    commands::CommandRunner,
    palettes::open::{OPEN_FILE, open_arguments},
};

/// The commands of the plugin of git that show how two files and three of them differ, and a file in conflict in the
/// window of a merge (G21), with their parameters and their tabs.
const COMPARE_FILES: &str = "git.compare-files";
const OLD: &str = "old";
const NEW: &str = "new";
const DIFFERENCE: &str = "git.diff";
const COMPARE_THREE: &str = "git.compare-three";
const LEFT: &str = "left";
const MIDDLE: &str = "middle";
const RIGHT: &str = "right";
const THREE: &str = "git.three-sides";
const MERGE_OF_PATH: &str = "git.merge-of-path";
const PATH: &str = "path";
const MERGE: &str = "git.merge-of-file";

/// How a file opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum How {
    /// In an editor, with the caret there.
    Alone(Option<Position>),
    /// As the new text of a comparison with this old one.
    Against(String),
    /// As the right one of three.
    BesideTwo { left: String, middle: String },
    /// Its conflict in the window of a merge.
    InConflict,
}

/// Somebody waits while one of these is there.
#[derive(Clone, Debug)]
pub struct Visit(Arc<Token>);

#[derive(Debug)]
struct Token {
    failed: Arc<OnceLock<ApiError>>,
}

/// The end of a [`Visit`], for the one who waits.
#[derive(Debug)]
pub struct Watch {
    visit: Weak<Token>,
    failed: Arc<OnceLock<ApiError>>,
}

impl Visit {
    pub fn new() -> (Self, Watch) {
        let failed = Arc::new(OnceLock::new());
        let visit = Arc::new(Token {
            failed: failed.clone(),
        });
        let watch = Watch {
            visit: Arc::downgrade(&visit),
            failed,
        };
        (Self(visit), watch)
    }

    /// Something did not open: the one who waits hears the first reason, once the visit ends.
    pub fn failed(&self, error: &ApiError) {
        let _ = self.0.failed.set(error.clone());
    }
}

impl Watch {
    pub fn lasts(&self) -> bool {
        self.visit.strong_count() > 0
    }

    pub fn failed(&self) -> Option<&ApiError> {
        self.failed.get()
    }
}

/// The tab that a visit is about.
#[derive(Debug)]
pub(super) enum Visited {
    /// The document or the picture with this name.
    File(String),
    /// The tab of a view that the plugin of git asked for after so many requests of the plugins for tabs. The request and
    /// the end of the command come each their own way, so it is waited for, for so many frames.
    View {
        view: &'static str,
        after: u64,
        frames: u32,
    },
}

/// How many frames the tab of a difference may take after the command that asked for it ended.
const FRAMES: u32 = 120;

/// Opens a file; the tab keeps the visit.
pub(crate) fn open(
    editor: &Editor,
    runner: &CommandRunner,
    path: &str,
    how: How,
    visit: Option<Visit>,
) -> Result<(), ApiError> {
    let (command, arguments, view) = match how {
        How::Alone(place) => (OPEN_FILE, open_arguments(runner, path, place), None),
        How::Against(old) => {
            let arguments = vec![Argument::new(OLD, old), Argument::new(NEW, path)];
            (COMPARE_FILES, arguments, Some(DIFFERENCE))
        }
        How::BesideTwo { left, middle } => {
            let texts = [
                (LEFT, left.as_str()),
                (MIDDLE, middle.as_str()),
                (RIGHT, path),
            ];
            let arguments = texts.map(|(side, path)| Argument::new(side, path));
            (COMPARE_THREE, arguments.into(), Some(THREE))
        }
        How::InConflict => (MERGE_OF_PATH, vec![Argument::new(PATH, path)], Some(MERGE)),
    };
    let Some(visit) = visit else {
        return runner.execute_by_person(command.into(), arguments);
    };
    let link = editor.link.as_ref();
    let visited = match view {
        Some(view) => Some(Visited::View {
            view,
            after: editor.asked_for_views,
            frames: FRAMES,
        }),
        None => link.and_then(|link| link.paths.name(path).ok().map(Visited::File)),
    };
    let news = link.map(|link| link.send.clone());
    let waits = visit.clone();
    let ran = runner.execute_by_person_then(command.into(), arguments, move |error| match error {
        None => {
            if let (Some(news), Some(visited)) = (news, visited) {
                let _ = news.try_send(News::Visited(visited, waits));
            }
        }
        Some(error) => waits.failed(error),
    });
    if let Err(error) = &ran {
        visit.failed(error);
    }
    ran
}

/// The tabs that opened get their visits. A file whose tab is closed already has none: its visit ends here.
pub(super) fn settle(editor: &mut Editor) {
    for (visited, visit) in std::mem::take(&mut editor.visits) {
        match visited {
            Visited::File(name) => {
                if let Some(tab) = editor.tabs.iter_mut().find(|tab| tab.name == name) {
                    tab.parts.visits.push(visit);
                } else if let Some(tab) = editor.views.iter_mut().find(|tab| tab.key == name) {
                    tab.visits.push(visit);
                }
            }
            Visited::View {
                view,
                after,
                frames,
            } => {
                let mut tabs = editor.views.iter_mut();
                let tab = tabs.find(|tab| tab.view == view && tab.asked > after);
                if let Some(tab) = tab {
                    tab.visits.push(visit);
                } else if let Some(frames) = frames.checked_sub(1) {
                    let visited = Visited::View {
                        view,
                        after,
                        frames,
                    };
                    editor.visits.push((visited, visit));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U49: a visit lasts while any of its files is open, and tells the first thing that went wrong.
    #[test]
    fn u49_a_visit_lasts_until_its_last_tab_goes() {
        let (visit, watch) = Visit::new();
        let other = visit.clone();
        assert!(watch.lasts());
        drop(visit);
        assert!(watch.lasts(), "another file is open");
        let error = |code: &str| ApiError {
            code: code.into(),
            place: String::new(),
            message: String::new(),
            expected: String::new(),
            fix: String::new(),
            source: None,
        };
        assert_eq!(watch.failed(), None);
        other.failed(&error("first"));
        other.failed(&error("second"));
        assert!(watch.lasts());
        drop(other);
        assert!(!watch.lasts());
        assert_eq!(watch.failed().map(|error| &*error.code), Some("first"));
    }
}
