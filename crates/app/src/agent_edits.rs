//! The edits that Claude Code asks the person about (L11, LG-135, docs/decisions/0212): the hook of its session gives the file
//! as it would be, the window shows how it differs and asks, and the hook takes the answer back. Nothing is written here:
//! Claude Code writes the file itself when the person agreed.
//!
//! The hook asks several times a second whether there is an answer ([`Edits::look`]). One that stopped asking is over — the
//! person interrupted Claude Code — and so is its question.

use std::{
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use webcyclone_control_api::person::{Answered, EditAnswer, ProposeEditInput};
use webcyclone_core::api::{commands::Argument, texts::MessageArgument, values::Value};
use webcyclone_ui::State;

use crate::projects;

pub(crate) const ACCEPT: &str = "app.accept-agent-edit";
pub(crate) const REJECT: &str = "app.reject-agent-edit";
/// Rejects it with words for the agent: the field, and its answer.
pub(crate) const REJECT_WITH: &str = "app.reject-agent-edit-with";
pub(crate) const REJECT_SAYING: &str = "app.reject-agent-edit-saying";
pub(crate) const SHOW: &str = "app.show-agent-edit";
/// The question.
pub(crate) const ASKS: &str = "app.agent-asks-to-edit";
/// The field for the words.
pub(crate) const WORDS: &str = "app.reject-agent-edit-words";
/// The argument with them.
pub(crate) const TEXT: &str = "text";

/// The command of the plugin git that draws how two texts differ.
const COMPARE_TEXT: &str = "git.compare-text";

/// A hook that did not ask for so long is gone.
const GONE_AFTER: Duration = Duration::from_secs(3);

/// An edit that waits for the person.
#[derive(Clone, Debug)]
struct Edit {
    number: u64,
    root: PathBuf,
    /// From the root of the project.
    path: String,
    old: String,
    new: String,
    answer: Option<(bool, String)>,
    asked: Instant,
}

/// The edits of every project of the process, the oldest first: Claude Code may ask about several at once.
#[derive(Default)]
pub(crate) struct Edits(Mutex<(u64, Vec<Edit>)>);

/// The control API and the windows are of one process.
pub(crate) static EDITS: LazyLock<Edits> = LazyLock::new(Edits::default);

impl Edits {
    fn lock(&self) -> MutexGuard<'_, (u64, Vec<Edit>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, root: &Path, path: String, old: String, new: String, now: Instant) -> u64 {
        let mut edits = self.lock();
        edits.0 += 1;
        let number = edits.0;
        edits.1.push(Edit {
            number,
            root: root.to_owned(),
            path,
            old,
            new,
            answer: None,
            asked: now,
        });
        number
    }

    /// What the hook hears. An answer is told once.
    pub(crate) fn look(&self, number: u64, now: Instant) -> EditAnswer {
        let mut edits = self.lock();
        let Some(at) = edits.1.iter().position(|edit| edit.number == number) else {
            return EditAnswer::default();
        };
        let edit = &mut edits.1[at];
        edit.asked = now;
        let Some((is_accepted, words)) = edit.answer.take() else {
            return EditAnswer {
                answered: Some(Answered::NotYet),
                words: String::new(),
            };
        };
        edits.1.remove(at);
        let answered = match is_accepted {
            true => Answered::Accepted,
            false => Answered::Rejected,
        };
        EditAnswer {
            answered: Some(answered),
            words,
        }
    }

    /// The edit that the project is asked about: the first one without an answer whose hook still waits.
    fn front(&self, root: &Path, now: Instant) -> Option<Edit> {
        let mut edits = self.lock();
        edits
            .1
            .retain(|edit| now.saturating_duration_since(edit.asked) < GONE_AFTER);
        let mut of_the_project = edits.1.iter().filter(|edit| edit.root == root);
        of_the_project.find(|edit| edit.answer.is_none()).cloned()
    }

    fn answer(&self, number: u64, is_accepted: bool, words: &str) {
        let mut edits = self.lock();
        if let Some(edit) = edits.1.iter_mut().find(|edit| edit.number == number) {
            edit.answer = Some((is_accepted, words.trim().to_owned()));
        }
    }
}

/// The hook asks about an edit; `None`: no window has its project.
pub(crate) fn propose(cx: &mut State, input: ProposeEditInput) -> Option<u64> {
    let root = PathBuf::from(&input.project);
    let project = projects::project_of(&root, cx)?;
    let was_asked = EDITS.front(&root, Instant::now()).is_some();
    let number = EDITS.begin(&root, input.path, input.old, input.new, Instant::now());
    // The ones after it come when it is answered.
    if !was_asked {
        ask(&project, &root);
    }
    Some(number)
}

/// Shows the first edit of the project and the question; without one the question goes.
fn ask(project: &projects::Application, root: &Path) {
    let notifications = &project.host.notifications;
    let _ = notifications.hide(ASKS.into());
    let Some(edit) = EDITS.front(root, Instant::now()) else {
        return;
    };
    show(project, &edit);
    let path = MessageArgument {
        name: "path".into(),
        value: edit.path,
    };
    let _ = notifications.show(ASKS.into(), vec![path]);
}

/// The difference, in a tab of its own.
fn show(project: &projects::Application, edit: &Edit) {
    let name = edit.path.rsplit('/').next().unwrap_or(&edit.path);
    let language = project.host.documents.language_of(edit.path.clone());
    let arguments = vec![
        Argument::new(
            "title",
            rust_i18n::t!("agent_edits.now", name = name).into_owned(),
        ),
        Argument::new("text", edit.old.clone()),
        Argument::new(
            "new-title",
            rust_i18n::t!("agent_edits.proposed", name = name).into_owned(),
        ),
        Argument::new("new-text", edit.new.clone()),
        Argument::new("language", language),
    ];
    // Without the plugin git the question is still there.
    let _ = project
        .host
        .commands
        .execute(COMPARE_TEXT.into(), arguments);
}

/// A command about the edit that the project is asked about; `None`: it is another command.
pub(crate) fn run(here: &Path, command: &str, args: &[Argument], s: &State) -> Option<()> {
    if ![ACCEPT, REJECT, REJECT_WITH, REJECT_SAYING, SHOW].contains(&command) {
        return None;
    }
    let project = projects::project_of(here, s)?;
    let Some(edit) = EDITS.front(here, Instant::now()) else {
        // Claude Code does not wait any more.
        ask(&project, here);
        return Some(());
    };
    let words = args.iter().find_map(|argument| match &argument.value {
        Value::Text(text) if argument.name == TEXT => Some(text.as_str()),
        _ => None,
    });
    match command {
        SHOW => {
            show(&project, &edit);
            return Some(());
        }
        REJECT_WITH => {
            let dialogs = &project.host.dialogs;
            let _ = dialogs.ask_text(WORDS.into(), String::new(), None, Vec::new());
            return Some(());
        }
        ACCEPT => EDITS.answer(edit.number, true, ""),
        _ => EDITS.answer(edit.number, false, words.unwrap_or_default()),
    }
    ask(&project, here);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LG-135: the edits of a project are asked about one after the other, and each hook hears its own answer once.
    #[test]
    fn l11_lg135_each_edit_has_its_answer() {
        let edits = Edits::default();
        let (shop, other) = (Path::new("/shop"), Path::new("/other"));
        let now = Instant::now();
        let begin = |root: &Path, path: &str| {
            edits.begin(root, path.into(), "old".into(), "new".into(), now)
        };
        let (first, second, third) = (
            begin(shop, "a.ts"),
            begin(other, "b.ts"),
            begin(shop, "c.ts"),
        );
        let front = |root: &Path| edits.front(root, now).map(|edit| edit.path);
        assert_eq!(front(shop).as_deref(), Some("a.ts"));
        assert_eq!(front(other).as_deref(), Some("b.ts"));
        let answered = |number: u64| {
            let answer = edits.look(number, now);
            (answer.answered, answer.words)
        };
        assert_eq!(answered(first), (Some(Answered::NotYet), String::new()));
        edits.answer(first, false, " Not so \n");
        assert_eq!(front(shop).as_deref(), Some("c.ts"));
        assert_eq!(
            answered(first),
            (Some(Answered::Rejected), "Not so".to_owned())
        );
        assert_eq!(answered(first), (None, String::new()), "once");
        edits.answer(third, true, "");
        assert_eq!(answered(third).0, Some(Answered::Accepted));
        assert_eq!(answered(second).0, Some(Answered::NotYet));
    }

    /// A hook that does not ask any more is gone with its question.
    #[test]
    fn l11_an_interrupted_edit_is_not_asked_about() {
        let edits = Edits::default();
        let root = Path::new("/shop");
        let now = Instant::now();
        let number = edits.begin(root, "a.ts".into(), String::new(), "new".into(), now);
        let later = now + GONE_AFTER / 2;
        assert_eq!(edits.look(number, later).answered, Some(Answered::NotYet));
        assert!(
            edits.front(root, now + GONE_AFTER).is_some(),
            "it still asks"
        );
        assert!(edits.front(root, later + GONE_AFTER).is_none());
        assert_eq!(edits.look(number, later).answered, None);
    }
}
