//! The latest versions of the packages of the project (N29, NV-26, docs/decisions/0186): once soon after the project opens,
//! then once a day by the clock while it is open. The package manager of the project is asked, with the settings the
//! project has for its registries: a name goes only where an install of it goes. Without trust, without an answer and with
//! the setting off the documentation has the installed version, as it is. Nothing is asked when a person points at a name:
//! they see what is known, and since when.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime},
};

use rust_i18n::t;
use webcyclone_core::{
    ProjectTrust, Runtime, SettingsStore, SystemProcesses,
    api::{
        manifest::Contribution,
        processes::{EnvironmentVariable, Process, ProcessCommand, ProcessOutput, Processes as _},
        settings::Setting,
        values::{Value, ValueKind},
    },
    package_versions::{Manager, names},
};

use crate::{
    editor::{
        code_view::settings::is_on,
        language::ask::{Question, Questions, Say},
    },
    shell::history::ago,
    window::State,
};

pub const SETTING: &str = "editor.package-versions";
/// The contribution of the process of the package manager.
const PROCESS: &str = "editor.package-manager";

/// So long a package manager may ask.
const LONGEST: Duration = Duration::from_secs(120);
/// More of its answer is not read.
const MOST: usize = 8 * 1024 * 1024;

/// When the package manager is asked.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// So long after the project opened: its start is not the time for it.
    pub first: Duration,
    /// How often the clock is looked at. A timer stands while the computer sleeps, the clock does not.
    pub look: Duration,
    /// The time from a check to the next one.
    pub every: Duration,
}

impl Pace {
    const OF_THE_PROGRAM: Self = Self {
        first: Duration::from_secs(20),
        look: Duration::from_secs(60),
        every: Duration::from_secs(24 * 60 * 60),
    };
}

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Checked {
    at: SystemTime,
    latest: BTreeMap<String, String>,
    /// The packages that were asked about and are not in `latest`: the installed version is the latest.
    others: BTreeSet<String>,
}

/// What the part keeps for the window.
pub struct InWindow {
    /// `None`: nobody is asked. So it is in the tests, but for the ones of this.
    pub pace: Option<Pace>,
    questions: Option<Questions<Checked>>,
    /// The checks go on while it is kept.
    watching: Option<Question>,
    checked: Option<Checked>,
}

impl Default for InWindow {
    fn default() -> Self {
        let is_a_test = cfg!(any(test, feature = "testing"));
        Self {
            pace: (!is_a_test).then_some(Pace::OF_THE_PROGRAM),
            questions: None,
            watching: None,
            checked: None,
        }
    }
}

pub fn contributions() -> Vec<Contribution> {
    let setting = Setting {
        key: SETTING.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(true),
        description_key: "editor.packages.settings.package_versions".into(),
        choices: Vec::new(),
        program: false,
    };
    let process = Process { id: PROCESS.into() };
    vec![setting.into(), process.into()]
}

/// The start of a frame. Nothing is drawn for it: what is known is in the documentation that is asked for next.
pub fn poll(s: &mut State) {
    let Some(project) = &s.project else {
        return;
    };
    let own = &mut s.editor.parts.packages;
    let heard = own.questions.as_ref().map(Questions::drain);
    if let Some((_, checked)) = heard.and_then(|mut heard| heard.pop()) {
        // For the fixes of `package.json` (R26).
        project.packages.learn_the_latest(checked.latest.clone());
        own.checked = Some(checked);
    }
    if own.checked.is_some() && !is_on(&project.settings, SETTING) {
        project.packages.learn_the_latest(BTreeMap::new());
        own.checked = None;
    }
    let (Some(pace), None) = (own.pace, &own.watching) else {
        return;
    };
    let watch = Watch {
        root: project.root.clone(),
        settings: project.settings.clone(),
        trust: project.trust.clone(),
        processes: project.processes.clone(),
        runtime: project.runtime.clone(),
        pace,
    };
    let runtime = project.runtime.clone();
    let questions = own
        .questions
        .get_or_insert_with(|| Questions::new(runtime, &s.bell));
    own.watching = Some(questions.ask(|say| watch.run(say)));
}

/// What is known of a package beside its own file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    /// `None`: the installed version is the latest.
    latest: Option<String>,
    at: SystemTime,
}

impl InWindow {
    pub fn of(&self, name: &str) -> Option<Known> {
        let checked = self.checked.as_ref()?;
        let latest = checked.latest.get(name).cloned();
        let is_known = latest.is_some() || checked.others.contains(name);
        is_known.then_some(Known {
            latest,
            at: checked.at,
        })
    }
}

impl Known {
    /// Whether there is something to say of a package that is not installed.
    pub fn has_a_version(&self) -> bool {
        self.latest.is_some()
    }

    /// The line of the documentation, with the installed version if there is one.
    pub fn words(&self, installed: Option<&str>) -> Option<String> {
        let when = ago(self.at, SystemTime::now());
        let other = self.latest.as_deref();
        let words = match other.filter(|latest| installed != Some(*latest)) {
            Some(latest) => t!("editor.packages.latest", version = latest, when = when),
            None => {
                installed?;
                t!("editor.packages.is_the_latest", when = when)
            }
        };
        Some(words.into_owned())
    }
}

/// Whether a day has gone. A clock that was put back by more than one counts as well: else nobody would be asked for as
/// long.
fn is_due(last: Option<SystemTime>, now: SystemTime, every: Duration) -> bool {
    last.is_none_or(|last| match now.duration_since(last) {
        Ok(past) => past >= every,
        Err(ahead) => ahead.duration() >= every,
    })
}

/// The checks of a project, one after another, until the window drops them.
struct Watch {
    root: PathBuf,
    settings: SettingsStore,
    trust: ProjectTrust,
    processes: SystemProcesses,
    runtime: Arc<dyn Runtime>,
    pace: Pace,
}

impl Watch {
    async fn run(self, say: Say<Checked>) -> Checked {
        self.runtime.timer(self.pace.first).await;
        let mut last = None;
        loop {
            let now = SystemTime::now();
            // A project that is trusted later has its first check then.
            let may_ask = self.trust.is_trusted() && is_on(&self.settings, SETTING);
            if may_ask && is_due(last, now, self.pace.every) {
                // One that failed is not asked again on the same day.
                last = Some(now);
                if let Some(checked) = self.check(now).await {
                    say.say(checked);
                }
            }
            self.runtime.timer(self.pace.look).await;
        }
    }

    async fn check(&self, at: SystemTime) -> Option<Checked> {
        let json = fs::read_to_string(self.root.join("package.json")).ok()?;
        let names = names(&json);
        let manager = Manager::of(&json, |file| self.root.join(file).is_file())?;
        if names.is_empty() {
            return None;
        }
        let (program, arguments) = manager.command(&names);
        // A program that was started from the Dock has not the `PATH` of the shell, where the package managers are.
        let path = self.processes.user_path().get().await;
        let environment = [
            ("PATH", path.path.as_str()),
            // Corepack stands for pnpm and Yarn: it is not to bring one that the person has not.
            ("COREPACK_ENABLE_NETWORK", "0"),
            ("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0"),
            ("NO_UPDATE_NOTIFIER", "1"),
        ];
        let command = ProcessCommand {
            environment: environment
                .map(|(name, value)| EnvironmentVariable::set(name, value))
                .into(),
            ..ProcessCommand::new(program, arguments)
        };
        let (output, code) = self.output_of(command).await?;
        let latest = manager.latest(&output, code)?;
        let others = match manager.leaves_out_the_latest() {
            true => names,
            false => BTreeSet::new(),
        };
        Some(Checked { at, latest, others })
    }

    /// What a program wrote, and its code; `None`: it did not start, or took too long.
    async fn output_of(&self, command: ProcessCommand) -> Option<(String, Option<i32>)> {
        let started = self.processes.start(PROCESS.into(), command).await;
        let number = started.ok()?;
        let _ = self.processes.close_input(number);
        let ended = async {
            let mut output = Vec::new();
            loop {
                match self.processes.read(number).await.ok()? {
                    ProcessOutput::Standard(bytes) if output.len() < MOST => output.extend(bytes),
                    ProcessOutput::Standard(_) | ProcessOutput::Error(_) => {}
                    ProcessOutput::Exited(code) => {
                        return Some((String::from_utf8_lossy(&output).into_owned(), code));
                    }
                }
            }
        };
        let late = async {
            self.runtime.timer(LONGEST).await;
            let _ = self.processes.kill(number);
            None
        };
        futures_lite::future::or(ended, late).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N29: a day after the last check, by the clock, whatever happened to it.
    #[test]
    fn n29_nv26_a_check_is_due_once_a_day() {
        let day = Pace::OF_THE_PROGRAM.every;
        let hour = Duration::from_secs(60 * 60);
        let last = SystemTime::UNIX_EPOCH + 400 * day;
        assert!(is_due(None, last, day));
        assert!(!is_due(Some(last), last, day));
        assert!(!is_due(Some(last), last + day - hour, day));
        assert!(is_due(Some(last), last + day, day));
        assert!(is_due(Some(last), last + 9 * day, day), "it slept");
        assert!(!is_due(Some(last), last - hour, day), "it was put back");
        assert!(is_due(Some(last), last - 2 * day, day));
    }

    /// N29, NV-26: the words of the documentation: another version, the same one, a package that is not installed.
    #[test]
    fn n29_nv26_the_words_of_the_latest_version() {
        let known = |latest: Option<&str>| Known {
            latest: latest.map(str::to_owned),
            at: SystemTime::now(),
        };
        let words = |latest, installed| known(latest).words(installed);
        let newer = "Latest version: 19.1.0. Checked: Just now";
        assert_eq!(
            words(Some("19.1.0"), Some("18.2.0")).as_deref(),
            Some(newer)
        );
        assert_eq!(words(Some("19.1.0"), None).as_deref(), Some(newer));
        let same = "This is the latest version. Checked: Just now";
        assert_eq!(words(Some("19.1.0"), Some("19.1.0")).as_deref(), Some(same));
        assert_eq!(words(None, Some("1.0.0")).as_deref(), Some(same));
        assert_eq!(words(None, None), None);
    }
}
