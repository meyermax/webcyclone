//! What the server of SonarQube of the company says about the code (L30, LG-103, LG-104, NV-113, docs/decisions/0209), the
//! way a person sees it in a merge request: the quality gate, the open issues with the rules and the exclusions of the
//! server, the places to review for safety. The issues stand at their lines in the editor ([`place`]) and in a window of
//! their own ([`window`]).
//!
//! The server looked at a commit, and the text of a person has gone on since: an issue goes to the line where its code is
//! now, and one whose lines were changed is not shown in the text until the next analysis. Nothing is looked at here: that
//! needs the analyzers of Sonar, programs in Java that a project does not have.
//!
//! The token is in the keychain of the system only, and only the server of the account gets it, whatever the files of a
//! project say. Nothing on the server is changed.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use serde_json::{Value, json};
use webcyclone_plugin_api::{BoxFuture, Host, errors::ApiError, storage::Store};
use webcyclone_view_api::WindowButtons;

use crate::{
    Git,
    repository::Head,
    review::{accounts::address_of, server::Trouble},
    run::{Access, GitRun},
};

pub mod commands;
mod place;
mod server;
pub mod window;

use server::Server;

/// The key of the account in the data of the plugin, and the one of the project that a person chose, in the ones of the
/// project.
const KEPT: &str = "sonar-account";
const CHOSEN: &str = "sonar-project";
/// The file that the scanner reads.
const PROPERTIES: &str = "sonar-project.properties";
/// The file that the plugins of Sonar for the editors share: it names the project for a whole team.
const SHARED: &str = ".sonarlint/connectedMode.json";
/// How long the issues of a file stay where they are while a person types, in milliseconds.
const PAUSE: u32 = 400;
/// A repository of many packages may have a project for each.
const MOST_PROJECTS: usize = 20;

/// Who the person is on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// `https://sonarqube.example.com`.
    pub address: String,
    pub name: String,
    /// How the server takes the token.
    is_bearer: bool,
}

impl Account {
    fn secret(&self) -> String {
        let host = self.address.split_once("://");
        let host = host.map_or(self.address.as_str(), |(_, host)| host);
        format!("sonar {host}")
    }
}

/// A project of the server and the directory of the repository that it is about; the root is empty.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Project {
    pub key: String,
    pub directory: String,
}

/// What an analysis is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
    /// The number of a merge request.
    Request(String),
    Branch(String),
    /// The main branch: the server knows nothing of the one of the person.
    Main(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Analysis {
    pub of: Of,
    /// The commit that was looked at; old servers do not say it.
    pub commit: Option<String>,
    /// As the server writes it: `2026-12-02T10:00:00+0000`.
    pub date: Option<String>,
}

/// A condition of the quality gate that is not met.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition {
    /// `new_coverage`.
    pub metric: String,
    /// The value has to be at least the wanted one, else at most.
    pub is_at_least: bool,
    pub wanted: String,
    pub actual: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    /// `None`: the project has none.
    pub is_passed: Option<bool>,
    pub failed: Vec<Condition>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bug,
    Vulnerability,
    Smell,
    /// A place that somebody has to look at.
    Hotspot,
}

/// A place in the text that was analysed: the lines from zero, the columns in UTF-16; `to`: absent for the whole line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub first: u32,
    pub from: u32,
    pub last: u32,
    pub to: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub key: String,
    /// `typescript:S1481`.
    pub rule: String,
    /// In the project of the server.
    pub path: String,
    /// `None`: it is about the whole file.
    pub spot: Option<Spot>,
    pub message: String,
    /// From 0, the worst, to 4.
    pub level: u8,
    pub kind: Kind,
}

/// What the server said about a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub project: Project,
    pub analysis: Analysis,
    pub gate: Gate,
    /// The worst first in each file.
    pub issues: Vec<Issue>,
    /// How many the server has, when it is more than were read.
    pub total: usize,
}

impl Report {
    /// The path of a file in the repository.
    pub fn in_repository(&self, issue: &Issue) -> String {
        match self.project.directory.as_str() {
            "" => issue.path.clone(),
            directory => format!("{directory}/{}", issue.path),
        }
    }
}

/// What is known, for the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Known {
    #[default]
    Nothing,
    /// Nobody is logged in.
    NoAccount,
    /// Nothing says which project of the server it is.
    NoProject,
    Reading,
    Failed(Trouble),
    Reports(Arc<Vec<Report>>),
}

/// Which files have their issues placed anew.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Places {
    #[default]
    None,
    /// The text of these changed.
    Of(BTreeSet<String>),
    All,
}

#[derive(Default)]
struct State {
    known: Known,
    /// The branch that the server was asked about last.
    branch: Option<Option<String>>,
    /// What the task has to do.
    looks: bool,
    reads: bool,
    places: Places,
    only_new: bool,
    /// A file of the project says that it is on a server.
    is_named: bool,
    /// The files that have issues in the editor, with the lines of them there by their keys.
    placed: BTreeMap<String, BTreeMap<String, u32>>,
}

/// The account and what the server said last.
pub struct Sonar {
    host: Host,
    /// Whether the window has its button; none without the views.
    buttons: Option<WindowButtons>,
    state: Mutex<State>,
}

/// The value of a line of a file of properties: `sonar.projectKey = shop`.
fn property(text: &str, name: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim_start);
    lines.find_map(|line| {
        let rest = line.strip_prefix(name)?.trim_start();
        let value = rest.strip_prefix(['=', ':'])?.trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

/// The project of a file `sonar-project.properties` in a directory. A key with a variable is made by a build, and nobody
/// here knows it.
fn project_of(directory: &str, text: &str) -> Option<Project> {
    let key = property(text, "sonar.projectKey").filter(|key| !key.contains("${"))?;
    let base = property(text, "sonar.projectBaseDir").unwrap_or_default();
    let base = base.trim_matches('/').trim_start_matches("./");
    let is_inside = base != "." && !base.split('/').any(|part| part == "..");
    let directory = match (directory, base) {
        (directory, _) if !is_inside => directory.to_owned(),
        (directory, "") => directory.to_owned(),
        ("", base) => base.to_owned(),
        (directory, base) => format!("{directory}/{base}"),
    };
    Some(Project { key, directory })
}

/// Whether a file, by its path, says which project of the server the repository is.
pub(crate) fn names_a_project(path: &str) -> bool {
    path == SHARED || path.rsplit('/').next() == Some(PROPERTIES)
}

impl Sonar {
    pub(crate) fn new(host: Host, buttons: Option<WindowButtons>) -> Arc<Self> {
        let sonar = Self {
            host,
            buttons,
            state: Mutex::default(),
        };
        sonar.show_the_button();
        Arc::new(sonar)
    }

    /// The window has a button at the edge where it says something: to whoever logged in to a server, and in a project that
    /// is on one. Elsewhere it is one more picture that means nothing.
    fn show_the_button(&self) {
        if let Some(buttons) = &self.buttons {
            let is_named = self.state().is_named;
            let is_wanted = is_named || self.account().is_some() || self.chosen().is_some();
            buttons.set(commands::WINDOW, is_wanted);
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is known now: for the window and the tests.
    pub fn known(&self) -> Known {
        self.state().known.clone()
    }

    pub fn account(&self) -> Option<Account> {
        let kept = self.host.storage.get(Store::Global, KEPT.into());
        let kept: Value = serde_json::from_str(&kept.ok().flatten()?).ok()?;
        Some(Account {
            address: kept["address"].as_str()?.to_owned(),
            name: kept["name"].as_str()?.to_owned(),
            is_bearer: kept["bearer"].as_bool()?,
        })
    }

    async fn server(&self) -> Result<Option<Server>, Trouble> {
        let Some(account) = self.account() else {
            return Ok(None);
        };
        let token = self.host.secrets.get(account.secret()).await;
        let token = token.map_err(|error| Trouble::NoProgram(error.message))?;
        let token = token.ok_or(Trouble::WrongToken)?;
        Ok(Some(Server::new(&account, token, &self.host)))
    }

    /// Asks the server who has the token, and keeps the account.
    async fn log_in(&self, address: &str, token: &str) -> Result<(), Trouble> {
        let address = address_of(address).ok_or(Trouble::AnotherServer)?;
        let token = token.trim().to_owned();
        let is_token = !token.is_empty() && token.chars().all(|sign| sign.is_ascii_graphic());
        if !is_token {
            return Err(Trouble::WrongToken);
        }
        let mut account = Account {
            address,
            name: String::new(),
            is_bearer: true,
        };
        let me = Server::new(&account, token.clone(), &self.host).me().await;
        account.name = match me {
            // The way of the servers before the version 10.
            Err(Trouble::WrongToken) => {
                account.is_bearer = false;
                Server::new(&account, token.clone(), &self.host)
                    .me()
                    .await?
            }
            me => me?,
        };
        let refused = |error: ApiError| Trouble::Refused {
            status: 0,
            words: error.message,
        };
        // The account before goes with its token: there is one.
        if let Some(before) = self.account()
            && before.secret() != account.secret()
        {
            let _ = self.host.secrets.delete(before.secret()).await;
        }
        let secrets = &self.host.secrets;
        let kept = secrets.set(account.secret(), token).await;
        kept.map_err(refused)?;
        let kept = json!({
            "address": account.address, "name": account.name, "bearer": account.is_bearer,
        });
        let kept = Some(kept.to_string());
        let written = self.host.storage.set(Store::Global, KEPT.into(), kept);
        written.map_err(refused)
    }

    async fn log_out(&self) -> Result<(), ApiError> {
        let Some(account) = self.account() else {
            return Ok(());
        };
        self.host.storage.set(Store::Global, KEPT.into(), None)?;
        self.host.secrets.delete(account.secret()).await
    }

    /// The project that a person chose for this one.
    fn chosen(&self) -> Option<Project> {
        let kept = self.host.storage.get(Store::Project, CHOSEN.into());
        let key = kept.ok().flatten().filter(|key| !key.is_empty())?;
        let directory = String::new();
        Some(Project { key, directory })
    }
}

impl Git {
    /// The files of the repository that the scanner reads: the path of each in the repository and in the project.
    async fn files_of_the_scanner(&self) -> Vec<(String, String)> {
        let (Some(target), Some(location)) = (self.target(), self.location()) else {
            return Vec::new();
        };
        // Git looks for them: the list of all the files of a big repository is long. Nobody asked for it.
        let anywhere = format!(":(glob)**/{PROPERTIES}");
        let list = ["ls-files", "-z", "--", anywhere.as_str()];
        let listed = self
            .queue
            .run(&target, GitRun::new(Access::Read, list).silently());
        let listed = listed.await.map(|done| done.stdout).unwrap_or_default();
        let files = listed.split(|byte| *byte == 0);
        let files = files.filter_map(|file| std::str::from_utf8(file).ok());
        // After the last one is an empty name.
        let files = files.filter(|file| names_a_project(file));
        let files = files.filter_map(|file| Some((file.to_owned(), location.in_project(file)?)));
        files.take(MOST_PROJECTS).collect()
    }

    /// Whether a file of the project says that it is on a server, for the button of the window: the task finds out.
    pub(crate) fn look_for_the_names_of_sonar(&self) {
        self.sonar().state().looks = true;
        // Without it the button stays as it is.
        let _ = self.host.background.start(commands::TASK.into());
    }

    /// The file is enough, also one whose key only a build knows: the project is analysed.
    async fn find_the_names_of_sonar(&self) {
        let documents = &self.host.documents;
        let mut is_named = false;
        // The ones at the root also before git knows them, and without git.
        for path in [PROPERTIES, SHARED] {
            is_named = is_named || documents.read(path.into()).await.is_ok();
        }
        let is_named = is_named || !self.files_of_the_scanner().await.is_empty();
        self.sonar().state().is_named = is_named;
        self.sonar().show_the_button();
    }

    /// The projects of the server that the repository is: the one that a person chose, else the ones that the files name.
    async fn projects_of_sonar(&self) -> Vec<Project> {
        if let Some(chosen) = self.sonar().chosen() {
            return vec![chosen];
        }
        let documents = &self.host.documents;
        let mut projects = Vec::new();
        for (file, path) in self.files_of_the_scanner().await {
            let Ok(text) = documents.read(path).await else {
                continue;
            };
            let directory = file.rsplit_once('/').map_or("", |(directory, _)| directory);
            projects.extend(project_of(directory, &text));
        }
        if projects.is_empty()
            && let Ok(shared) = documents.read(SHARED.into()).await
            && let Ok(shared) = serde_json::from_str::<Value>(&shared)
            && let Some(key) = shared["projectKey"].as_str()
        {
            projects.push(Project {
                key: key.to_owned(),
                directory: String::new(),
            });
        }
        projects.sort();
        projects.dedup();
        projects
    }

    /// The name of the branch on the server of the repository: the one that was pushed and analysed.
    fn branch_of_sonar(&self) -> Option<String> {
        let snapshot = self.snapshot()?;
        let Head::Branch { name, .. } = &snapshot.head else {
            return None;
        };
        let upstream = snapshot.upstream.as_ref();
        let pushed = upstream.and_then(|upstream| upstream.name.split_once('/'));
        Some(
            pushed
                .map_or(name.as_str(), |(_, branch)| branch)
                .to_owned(),
        )
    }

    /// Looks whether the branch is another one now; `again`: also when it is the same. Without an account nothing is asked.
    pub(crate) fn look_at_sonar(&self, again: bool) {
        let sonar = self.sonar();
        sonar.show_the_button();
        if sonar.account().is_none() {
            let had = std::mem::replace(&mut sonar.state().known, Known::NoAccount);
            // Whoever never logged in has nothing to forget, and a window that is shown asks by itself.
            if !matches!(had, Known::NoAccount | Known::Nothing) {
                self.forget_the_issues();
            }
            return;
        }
        let branch = self.branch_of_sonar();
        {
            let state = &mut *sonar.state();
            if state.branch.as_ref() == Some(&branch) && !again {
                return;
            }
            state.branch = Some(branch);
            state.reads = true;
            state.places = Places::All;
            state.known = Known::Reading;
        }
        self.start_with_sonar();
    }

    fn start_with_sonar(&self) {
        // Without it the issues stay the ones there are.
        let _ = self.host.background.start(commands::TASK.into());
        self.window_of_sonar_changed();
    }

    /// The task, until nothing more is wanted.
    pub(crate) async fn work_for_sonar(&self) -> Result<(), ApiError> {
        loop {
            let (looks, reads, places) = {
                let state = &mut *self.sonar().state();
                let looks = std::mem::take(&mut state.looks);
                let reads = std::mem::take(&mut state.reads);
                (looks, reads, std::mem::take(&mut state.places))
            };
            if looks {
                self.find_the_names_of_sonar().await;
            }
            if reads {
                self.read_sonar().await;
            }
            match places {
                Places::None => return Ok(()),
                Places::All => self.place_the_issues(None).await,
                // What is typed meanwhile is for the next round.
                Places::Of(files) => {
                    self.place_the_issues(Some(&files)).await;
                    self.host.background.sleep(PAUSE).await;
                }
            }
        }
    }

    async fn read_sonar(&self) {
        let branch = self.sonar().state().branch.clone().flatten();
        let known = match self.reports_of(branch.as_deref()).await {
            Ok(known) => known,
            Err(trouble) => Known::Failed(trouble),
        };
        {
            let state = &mut *self.sonar().state();
            // Another branch was checked out meanwhile: the next round is about it.
            if state.reads {
                return;
            }
            state.known = known;
        }
        self.window_of_sonar_changed();
    }

    async fn reports_of(&self, branch: Option<&str>) -> Result<Known, Trouble> {
        let sonar = self.sonar();
        let Some(server) = sonar.server().await? else {
            return Ok(Known::NoAccount);
        };
        let projects = self.projects_of_sonar().await;
        if projects.is_empty() {
            return Ok(Known::NoProject);
        }
        let request = self.reviews.of_the_branch();
        let only_new = sonar.state().only_new;
        let mut reports = Vec::new();
        for project in projects {
            let key = project.key.as_str();
            let analysis = server.analysis(key, branch, request).await?;
            let gate = server.gate(key, &analysis.of).await?;
            let found = server.issues(key, &analysis.of, only_new).await?;
            // A token may see the issues and not these.
            let places = match server.hotspots(key, &analysis.of, only_new).await {
                Err(Trouble::Forbidden(_) | Trouble::NotFound) => Default::default(),
                places => places?,
            };
            let mut issues = found.issues;
            issues.extend(places.issues);
            let line = |issue: &Issue| issue.spot.map(|spot| spot.first);
            issues.sort_by(|a, b| {
                let of = |issue: &Issue| (issue.level, line(issue));
                a.path.cmp(&b.path).then(of(a).cmp(&of(b)))
            });
            reports.push(Report {
                project,
                analysis,
                gate,
                issues,
                total: found.total + places.total,
            });
        }
        Ok(Known::Reports(Arc::new(reports)))
    }
}

/// What the tab of the login asks: the plugin, or a source of a test.
pub trait SonarSource: Send + Sync {
    fn account(&self) -> Option<Account>;

    fn log_in(&self, address: String, token: String) -> BoxFuture<'static, Result<(), Trouble>>;

    /// Closes the tab of the login.
    fn leave(&self);
}

struct OfThePlugin(Arc<Git>);

pub(crate) fn source(git: &Arc<Git>) -> Arc<dyn SonarSource> {
    Arc::new(OfThePlugin(git.clone()))
}

impl SonarSource for OfThePlugin {
    fn account(&self) -> Option<Account> {
        self.0.sonar().account()
    }

    fn log_in(&self, address: String, token: String) -> BoxFuture<'static, Result<(), Trouble>> {
        let git = self.0.clone();
        Box::pin(async move {
            git.sonar().log_in(&address, &token).await?;
            git.look_at_sonar(true);
            Ok(())
        })
    }

    fn leave(&self) {
        self.0.leave_the_login_of_sonar();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L30: the project of the server by the file that the scanner reads, also of a package in its directory.
    #[test]
    fn l30_the_project_that_a_file_names() {
        let project = |key: &str, directory: &str| {
            let (key, directory) = (key.to_owned(), directory.to_owned());
            Some(Project { key, directory })
        };
        let text = "# sonar.projectKey=old\nsonar.projectKey = shop:api\nsonar.sources=src\n";
        assert_eq!(project_of("", text), project("shop:api", ""));
        assert_eq!(
            project_of("packages/api", text),
            project("shop:api", "packages/api")
        );
        let based = |base: &str| format!("sonar.projectKey:shop\nsonar.projectBaseDir={base}\n");
        assert_eq!(project_of("", &based("api/")), project("shop", "api"));
        assert_eq!(project_of("a", &based("./b")), project("shop", "a/b"));
        assert_eq!(project_of("a", &based("..")), project("shop", "a"));
        assert_eq!(project_of("a", &based(".")), project("shop", "a"));
        for none in [
            "",
            "sonar.projectKey=",
            "sonar.projectKeys=x",
            "sonar.projectKey=${CI_NAME}",
        ] {
            assert_eq!(project_of("", none), None, "{none}");
        }
    }

    #[test]
    fn l30_the_path_of_an_issue_in_the_repository() {
        let issue = Issue {
            key: "a".into(),
            rule: "r".into(),
            path: "src/a.ts".into(),
            spot: None,
            message: "m".into(),
            level: 2,
            kind: Kind::Bug,
        };
        let report = |directory: &str| Report {
            project: Project {
                key: "shop".into(),
                directory: directory.into(),
            },
            analysis: Analysis {
                of: Of::Main("main".into()),
                commit: None,
                date: None,
            },
            gate: Gate::default(),
            issues: Vec::new(),
            total: 0,
        };
        assert_eq!(report("").in_repository(&issue), "src/a.ts");
        assert_eq!(
            report("packages/api").in_repository(&issue),
            "packages/api/src/a.ts"
        );
    }
}
