//! The notifications of the system (U40, UI-88, docs/decisions/0188): work that went on for a while ended, and the person
//! is in another window.
//!
//! A window that the screen does not draw gets no frame, so nothing here waits for one: the store of the operations calls
//! on the thread the work ended on, and the window only says whether it is in front. The words are what the work is called
//! and the name of the project: no output, no text of a file, no reason of a failure, which may have a path or a secret.
//!
//! The system asks the person for the permission at the first notification, not at the start. Without it nothing is shown
//! and nothing is said: the window Notifications has what the work had to say.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    EndedOperation, HearsEnds, Operations, SettingsLayer, SettingsStore, ShownText,
    api::{
        manifest::Contribution,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

/// Whether the system says that work ended.
pub const SETTING: &str = "ui.system-notifications";
/// Shorter work is not worth a person's coming back.
pub const LONG: Duration = Duration::from_secs(10);

/// What the system shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// Another one with the same id takes its place.
    pub id: String,
    pub title: String,
    pub body: String,
}

/// Gives it to the system, from any thread.
pub type Signal = Arc<dyn Fn(Said) + Send + Sync>;

/// The notifications of the system itself. Outside a bundle of macOS there are none.
pub fn of_the_system() -> Signal {
    Arc::new(|said| {
        if !rune_notify::available() {
            return;
        }
        // Asks the person once; later it answers what they said then.
        rune_notify::request_permission(move |permission| {
            use rune_notify::Permission::{Allowed, Provisional};
            if matches!(permission, Allowed | Provisional) {
                let said = rune_notify::Notification::new(said.id, said.title).body(said.body);
                rune_notify::post(&said);
            }
        });
    })
}

pub(super) fn contribution() -> Contribution {
    Setting {
        key: SETTING.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(true),
        description_key: "settings.system_notifications".into(),
        choices: Vec::new(),
        program: false,
    }
    .into()
}

/// What a project has for the notifications of the system: they end with it.
pub struct Signals {
    is_in_front: Arc<AtomicBool>,
    /// The store of the operations keeps it no longer than this does.
    _hears: Arc<HearsEnds>,
}

impl Signals {
    pub(crate) fn follow(
        operations: &Operations,
        root: &Path,
        settings: SettingsStore,
        signal: Signal,
    ) -> Self {
        let is_in_front = Arc::new(AtomicBool::new(true));
        let (seen, own) = (is_in_front.clone(), root.to_owned());
        let hears: Arc<HearsEnds> = Arc::new(move |ended: &EndedOperation| {
            if ended.project.as_deref() != Some(&*own)
                || ended.lasted < LONG
                || seen.load(Ordering::SeqCst)
                || !is_wanted(&settings)
            {
                return;
            }
            if let Some(said) = of_ended(ended, &own) {
                signal(said);
            }
        });
        operations.hear_ends(&hears);
        Self {
            is_in_front,
            _hears: hears,
        }
    }

    #[cfg(test)]
    pub(super) fn is_in_front(&self) -> bool {
        self.is_in_front.load(Ordering::SeqCst)
    }

    /// One of the windows of the project is in front of the ones of other programs, or none is.
    pub(super) fn set_in_front(&self, is_in_front: bool) {
        self.is_in_front.store(is_in_front, Ordering::SeqCst);
    }
}

/// The person did not turn them off; a project, which comes with somebody's repository, cannot.
fn is_wanted(settings: &SettingsStore) -> bool {
    let is_off = matches!(settings.get(SETTING.into()), Ok(Value::Boolean(false)));
    !(is_off && matches!(settings.origin(SETTING), Ok(Some(SettingsLayer::User))))
}

fn of_ended(ended: &EndedOperation, root: &Path) -> Option<Said> {
    let shown = ended.shown(&rust_i18n::locale());
    // What the core does by itself, such as loading plugins, nobody waits for.
    let ShownText::Text(title) = shown.title else {
        return None;
    };
    let title = title.trim_end_matches(['…', '.', ' ']).to_owned();
    let project = root.file_name().unwrap_or(root.as_os_str());
    let project = project.to_string_lossy();
    let body = match ended.has_failed {
        true => t!("signals.failed", project = project),
        false => t!("signals.finished", project = project),
    };
    // A plugin does not speak as WebCyclone (docs/decisions/0084).
    let body = match &shown.from {
        Some(from) => t!("signals.from", said = body, plugin = from),
        None => body,
    };
    Some(Said {
        id: format!("operation:{}", ended.id),
        title,
        body: body.into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, PoisonError};

    use webcyclone_core::{Operation, OperationText, api::texts::Label, testing::ManualRuntime};

    use super::*;
    use crate::{
        testing::{TestProject, headless, wait_until},
        window::State,
    };

    type Shown = Arc<Mutex<Vec<Said>>>;

    /// A signal that writes down what the system would show.
    fn written() -> (Shown, Signal) {
        let shown = Shown::default();
        let into = shown.clone();
        let signal = move |said| {
            into.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(said);
        };
        (shown, Arc::new(signal))
    }

    fn taken(shown: &Shown) -> Vec<(String, String)> {
        let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
        let shown = std::mem::take(&mut *shown).into_iter();
        shown.map(|said| (said.title, said.body)).collect()
    }

    fn work(operations: &Operations, title: &str) -> Operation {
        let registry = webcyclone_core::Registry::new();
        let title = Label::Data(title.to_owned());
        operations.begin(OperationText::of_plugin(&registry, "git", title))
    }

    /// U40, UI-88: the system says that work of the project ended when it went on for ten seconds and nobody was at the
    /// window: what it was and where, no more.
    #[test]
    fn u40_the_system_tells_of_long_work_to_a_person_who_is_elsewhere() {
        let project = TestProject::new();
        let mut rt = headless(State::opening(project.startup(), None), false);
        wait_until(&mut rt, "the project", |s| s.project.is_some());
        let settings = rt.state.project.as_ref().unwrap().settings.clone();
        let runtime = ManualRuntime::new();
        let all = Operations::new(runtime.clone());
        let root = Path::new("/work/shop");
        let operations = all.of_project(root);
        let (shown, signal) = written();
        let signals = Signals::follow(&all, root, settings.clone(), signal);
        let ends_after = |operations: &Operations, title: &str, lasted: Duration| {
            let work = work(operations, title);
            runtime.advance(lasted);
            work
        };
        let is = |title: &str, body: &str| vec![(title.to_owned(), body.to_owned())];

        drop(ends_after(&operations, "Updating the project…", LONG));
        assert!(taken(&shown).is_empty(), "the window is in front");
        signals.set_in_front(false);
        drop(ends_after(&operations, "Updating the project…", LONG));
        assert_eq!(
            taken(&shown),
            is("Updating the project", "Finished in shop")
        );
        ends_after(&operations, "Pushing…", LONG).fail();
        assert_eq!(taken(&shown), is("Pushing", "Failed in shop"));

        let short = LONG - Duration::from_millis(1);
        drop(ends_after(&operations, "Fetching…", short));
        let other = all.of_project(Path::new("/work/other"));
        drop(ends_after(&other, "Fetching…", LONG));
        drop(ends_after(&all, "Fetching…", LONG));
        assert!(
            taken(&shown).is_empty(),
            "short, of another project, of none"
        );

        let mut turn = |is_on: bool| {
            let call = settings.set(SettingsLayer::User, SETTING, Value::Boolean(is_on));
            call.unwrap().detach();
            wait_until(&mut rt, "the setting", |_| is_wanted(&settings) == is_on);
        };
        turn(false);
        drop(ends_after(&operations, "Fetching…", LONG));
        assert!(taken(&shown).is_empty(), "the person turned them off");

        turn(true);
        drop(ends_after(&operations, "Fetching…", LONG));
        assert_eq!(taken(&shown), is("Fetching", "Finished in shop"));
        drop(signals);
        drop(ends_after(&operations, "Fetching…", LONG));
        assert!(taken(&shown).is_empty(), "the project closed");
    }

    /// U40, SEC-2: a project cannot turn them off: its settings come with somebody's repository.
    #[test]
    fn u40_a_project_cannot_turn_the_notifications_of_the_system_off() {
        let project = TestProject::new();
        let mut rt = headless(State::opening(project.startup(), None), false);
        wait_until(&mut rt, "the project", |s| s.project.is_some());
        let settings = rt.state.project.as_ref().unwrap().settings.clone();
        let off = Value::Boolean(false);
        let call = settings.set(SettingsLayer::Project, SETTING, off.clone());
        call.unwrap().detach();
        wait_until(&mut rt, "the setting of the project", |_| {
            settings.origin(SETTING) == Ok(Some(SettingsLayer::Project))
        });
        assert_eq!(settings.get(SETTING.into()), Ok(off));
        assert!(is_wanted(&settings));
    }

    /// U40, U25: the window tells whether it is in front; one of its tool windows in a window of its own counts too.
    #[test]
    fn u40_the_window_says_whether_it_is_in_front() {
        let project = TestProject::new();
        let mut rt = headless(State::opening(project.startup(), None), false);
        wait_until(&mut rt, "the project", |s| s.project.is_some());
        let is_in_front =
            |rt: &rune::Runtime<State>| rt.state.project.as_ref().unwrap().signals.is_in_front();
        rt.window_focus(true);
        assert!(is_in_front(&rt));
        // Before any frame: a window that is hidden with the program gets none.
        rt.window_focus(false);
        assert!(!is_in_front(&rt));
        rt.window_focus(true);
        assert!(is_in_front(&rt));
    }

    /// U40: the words are in the resources.
    #[test]
    fn u40_the_words_name_the_project_and_the_plugin() {
        let of = |from: Option<&str>| {
            let said = t!("signals.finished", project = "shop");
            match from {
                Some(from) => t!("signals.from", said = said, plugin = from).into_owned(),
                None => said.into_owned(),
            }
        };
        assert_eq!(of(None), "Finished in shop");
        assert_eq!(of(Some("Acme (acme)")), "Finished in shop — Acme (acme)");
    }
}
