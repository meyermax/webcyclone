//! The rows of the window Services (R20, RN-35, RN-36, docs/decisions/0202): the runs of the project by their folders, each with
//! how its last start went, what Docker has, the agents and the other programs that plugins run in the terminal.

use std::collections::BTreeSet;

use rust_i18n::t;
use webcyclone_core::{
    KnownProgram,
    api::{
        icons::{ActionIcon, Icon},
        tool_windows::TreeNode,
    },
    run_configurations::{Configuration, Kind, List},
};

use crate::editor::{
    docker::things::IN_SERVICES,
    runs::{
        launch::{Launch, Phase, Program},
        widget::icon_of,
    },
};

/// The plugin of Claude Code.
const AGENT: &str = "agent";

/// What a row is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Row {
    /// All the runs.
    Runs,
    /// The runs of a folder, by its name.
    Folder(String),
    /// A run of the list, by its name.
    Run(String),
    /// A start of what is in no list, such as the file in front, by its number.
    Launch(u64),
    Docker,
    /// A thing of Docker by the id that it has in its own window.
    OfDocker(String),
    Agents,
    Programs,
    /// A program of the terminal, by the number of its run.
    Program(u32),
}

impl Row {
    /// Its id in the tree; no name of a run has a line break.
    pub fn id(&self) -> String {
        match self {
            Self::Runs => "runs".into(),
            Self::Folder(name) => format!("folder\n{name}"),
            Self::Run(name) => format!("run\n{name}"),
            Self::Launch(id) => format!("launch\n{id}"),
            Self::Docker => "docker".into(),
            Self::OfDocker(id) => format!("{IN_SERVICES}{id}"),
            Self::Agents => "agents".into(),
            Self::Programs => "programs".into(),
            Self::Program(run) => format!("program\n{run}"),
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        let Some((kind, own)) = id.split_once('\n') else {
            return Some(match id {
                "runs" => Self::Runs,
                "docker" => Self::Docker,
                "agents" => Self::Agents,
                "programs" => Self::Programs,
                _ => return None,
            });
        };
        Some(match kind {
            "folder" => Self::Folder(own.to_owned()),
            "run" => Self::Run(own.to_owned()),
            "launch" => Self::Launch(own.parse().ok()?),
            "docker" => Self::OfDocker(own.to_owned()),
            "program" => Self::Program(own.parse().ok()?),
            _ => return None,
        })
    }
}

/// How something goes, or went the last time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Starting,
    Running,
    Finished,
    /// With the code of the program; without one it did not start, or was killed.
    Failed(Option<i32>),
    /// The person stopped it.
    Stopped,
}

impl State {
    pub fn of(launch: &Launch) -> Self {
        match launch.phase {
            Phase::Starting => Self::Starting,
            Phase::Running => Self::Running,
            Phase::Over(_) if launch.is_stopped => Self::Stopped,
            Phase::Over(Some(0)) => Self::Finished,
            Phase::Over(code) => Self::Failed(code),
        }
    }

    fn of_a_program(program: &KnownProgram) -> Self {
        match program.ended {
            None => Self::Running,
            Some(Some(0)) => Self::Finished,
            // A person closes the tab of an agent or ends its program in it.
            Some(None) => Self::Stopped,
            Some(code) => Self::Failed(code),
        }
    }

    fn goes_on(self) -> bool {
        matches!(self, Self::Starting | Self::Running)
    }

    fn says(self) -> String {
        match self {
            Self::Starting => t!("editor.services.states.starting"),
            Self::Running => t!("editor.services.states.running"),
            Self::Finished => t!("editor.services.states.finished"),
            Self::Failed(Some(code)) => t!("editor.services.states.failed", code = code),
            Self::Failed(None) => t!("editor.services.states.killed"),
            Self::Stopped => t!("editor.services.states.stopped"),
        }
        .into_owned()
    }
}

/// What the rows are made of, as it is at one moment.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub list: List,
    /// The oldest first.
    pub launches: Vec<Launch>,
    pub programs: Vec<KnownProgram>,
}

/// A row of a state: a program that goes on and one that failed stand out by their picture, the others have their own.
fn node(row: &Row, label: &str, state: Option<State>, own: Icon) -> TreeNode {
    let icon = match state {
        Some(State::Starting | State::Running) => Icon::Action(ActionIcon::Run),
        Some(State::Failed(_)) => Icon::Action(ActionIcon::Problems),
        _ => own,
    };
    TreeNode {
        detail: state.map(State::says),
        icon: Some(icon),
        busy: state == Some(State::Starting),
        ..TreeNode::new(row.id(), label)
    }
}

/// So many of so many go on.
fn running_of(states: &[Option<State>]) -> Option<String> {
    let goes_on = |state: &&Option<State>| state.is_some_and(State::goes_on);
    let running = states.iter().filter(goes_on).count();
    let all = states.len();
    (running > 0).then(|| t!("editor.services.running_of", count = running, all = all).into_owned())
}

impl Known {
    /// The last start of a run of the list.
    pub fn last(&self, name: &str) -> Option<&Launch> {
        self.launches
            .iter()
            .rev()
            .find(|launch| launch.name == name)
    }

    /// How a run goes: a compound as the runs in it.
    pub fn state(&self, run: &Configuration) -> Option<State> {
        let Kind::Compound { .. } = run.kind else {
            return self.last(&run.name).map(State::of);
        };
        let own = self.list.started_by(&run.name).unwrap_or_default();
        let states: Vec<State> = own
            .iter()
            .filter_map(|run| self.last(&run.name).map(State::of))
            .collect();
        let first = |wanted: fn(&State) -> bool| states.iter().copied().find(wanted);
        // What failed is what a person looks for.
        first(|state| matches!(state, State::Failed(_)))
            .or(first(|state| state.goes_on()))
            .or(first(|_| true))
    }

    /// The last starts of what is in no list, one for each name.
    fn unlisted(&self) -> Vec<&Launch> {
        let mut seen = BTreeSet::new();
        let last = self.launches.iter().rev().filter(|launch| {
            self.list.get(&launch.name).is_none() && seen.insert(launch.name.as_str())
        });
        let mut last: Vec<&Launch> = last.collect();
        last.reverse();
        last
    }

    /// The programs of the terminal that are no start of a run: they have a row of their own.
    fn others(&self) -> impl Iterator<Item = &KnownProgram> {
        let of_a_run = |program: &KnownProgram| {
            let own = [
                Some(Program::Terminal(program.run)),
                Some(Program::Debugged(program.run)),
            ];
            self.launches.iter().any(|it| own.contains(&it.program))
        };
        self.programs.iter().filter(move |it| !of_a_run(it))
    }

    fn agents(&self) -> impl Iterator<Item = &KnownProgram> {
        self.others()
            .filter(|it| it.owner.as_deref() == Some(AGENT))
    }

    fn programs(&self) -> impl Iterator<Item = &KnownProgram> {
        self.others()
            .filter(|it| it.owner.as_deref() != Some(AGENT))
    }

    /// The first rows. `has_docker`: somebody has looked at Docker already, and its rows are open.
    pub fn top(&self, has_docker: bool) -> Vec<TreeNode> {
        let group = |row: Row, title: String, states: &[Option<State>], is_open| TreeNode {
            detail: running_of(states),
            icon: Some(Icon::Directory),
            expandable: true,
            expanded: is_open,
            ..TreeNode::new(row.id(), title)
        };
        let runs: Vec<Option<State>> = self.list.all.iter().map(|run| self.state(run)).collect();
        let mut rows = vec![
            group(
                Row::Runs,
                t!("editor.services.runs").into_owned(),
                &runs,
                true,
            ),
            group(
                Row::Docker,
                t!("editor.docker.title").into_owned(),
                &[],
                has_docker,
            ),
        ];
        let states = |programs: Vec<&KnownProgram>| -> Vec<Option<State>> {
            let programs = programs.into_iter();
            programs.map(|it| Some(State::of_a_program(it))).collect()
        };
        for (row, title, states) in [
            (
                Row::Agents,
                t!("editor.services.agents"),
                states(self.agents().collect()),
            ),
            (
                Row::Programs,
                t!("editor.services.programs"),
                states(self.programs().collect()),
            ),
        ] {
            if !states.is_empty() {
                rows.push(group(row, title.into_owned(), &states, true));
            }
        }
        rows
    }

    fn run(&self, run: &Configuration) -> TreeNode {
        let row = Row::Run(run.name.clone());
        node(&row, &run.name, self.state(run), icon_of(&run.kind))
    }

    /// The rows under one of them, but for the ones of Docker.
    pub fn under(&self, row: &Row) -> Vec<TreeNode> {
        let program = |it: &KnownProgram| {
            let own = Icon::Action(ActionIcon::Terminal);
            let state = Some(State::of_a_program(it));
            node(&Row::Program(it.run), &it.title, state, own)
        };
        match row {
            Row::Runs => {
                let folders = self.list.all.iter().map(|run| run.folder.as_str());
                let folders: BTreeSet<&str> = folders.filter(|it| !it.is_empty()).collect();
                let folders = folders.into_iter().map(|name| {
                    let own = self.list.all.iter().filter(|run| run.folder == name);
                    let states: Vec<Option<State>> = own.map(|run| self.state(run)).collect();
                    TreeNode {
                        detail: running_of(&states),
                        icon: Some(Icon::Directory),
                        expandable: true,
                        expanded: true,
                        ..TreeNode::new(Row::Folder(name.to_owned()).id(), name)
                    }
                });
                let alone = self.list.all.iter().filter(|run| run.folder.is_empty());
                let unlisted = self.unlisted().into_iter().map(|launch| {
                    let row = Row::Launch(launch.id);
                    let own = icon_of(&launch.run.kind);
                    node(&row, &launch.name, Some(State::of(launch)), own)
                });
                let alone = alone.map(|run| self.run(run));
                folders.chain(alone).chain(unlisted).collect()
            }
            Row::Folder(name) => {
                let own = self.list.all.iter().filter(|run| run.folder == *name);
                own.map(|run| self.run(run)).collect()
            }
            Row::Agents => self.agents().map(program).collect(),
            Row::Programs => self.programs().map(program).collect(),
            _ => Vec::new(),
        }
    }

    /// The rows that something is done with, each once: a group stands for everything in it. The ones of Docker are as they
    /// are: `docker compose` knows what is in a project.
    pub fn each(&self, rows: &[Row]) -> Vec<Row> {
        let mut found = Vec::new();
        for row in rows {
            let own = match row {
                Row::Runs => {
                    let all = self.list.all.iter();
                    let all = all.map(|run| Row::Run(run.name.clone()));
                    let unlisted = self.unlisted().into_iter();
                    all.chain(unlisted.map(|it| Row::Launch(it.id))).collect()
                }
                Row::Folder(name) => {
                    let own = self.list.all.iter().filter(|run| run.folder == *name);
                    own.map(|run| Row::Run(run.name.clone())).collect()
                }
                Row::Agents => self.agents().map(|it| Row::Program(it.run)).collect(),
                Row::Programs => self.programs().map(|it| Row::Program(it.run)).collect(),
                Row::Docker => Vec::new(),
                row => vec![row.clone()],
            };
            for row in own {
                if !found.contains(&row) {
                    found.push(row);
                }
            }
        }
        found
    }

    /// The starts that go on under this row.
    pub fn running(&self, row: &Row) -> Vec<u64> {
        let names: Vec<&str> = match row {
            Row::Run(name) => {
                let own = self.list.started_by(name).unwrap_or_default();
                own.iter().map(|run| run.name.as_str()).collect()
            }
            _ => Vec::new(),
        };
        let own = self.launches.iter().filter(|launch| {
            let is_it = match row {
                Row::Launch(id) => launch.id == *id,
                _ => names.contains(&launch.name.as_str()),
            };
            is_it && !launch.is_over()
        });
        own.map(|launch| launch.id).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Instant};

    use webcyclone_core::api::texts::Label;

    use super::*;
    use crate::editor::test_runs::runs::How;

    fn command(name: &str, folder: &str) -> Configuration {
        let line = String::new();
        Configuration {
            folder: folder.into(),
            ..Configuration::new(name, Kind::Command { line })
        }
    }

    fn known() -> Known {
        let compound = Kind::Compound {
            runs: vec!["api".into(), "db".into()],
        };
        let launch = |id, name: &str, phase, program| Launch {
            id,
            name: name.into(),
            run: Arc::new(command(name, "")),
            how: How::Run,
            phase,
            program,
            is_stopped: false,
            began: Instant::now(),
        };
        let program = |run, owner: &str, title: &str, ended| KnownProgram {
            run,
            owner: Some(owner.into()),
            title: title.into(),
            ended,
        };
        Known {
            list: List {
                all: vec![
                    command("web", ""),
                    command("api", "server"),
                    command("db", "server"),
                    Configuration::new("all", compound),
                ],
                ..List::default()
            },
            launches: vec![
                launch(1, "api", Phase::Over(Some(0)), Some(Program::Terminal(1))),
                launch(2, "api", Phase::Running, Some(Program::Terminal(2))),
                launch(3, "db", Phase::Over(Some(1)), Some(Program::Terminal(3))),
                launch(4, "main.js", Phase::Starting, None),
            ],
            programs: vec![
                program(1, "runs", "api", Some(Some(0))),
                program(2, "runs", "api", None),
                program(3, "runs", "db", Some(Some(1))),
                program(4, "agent", "Claude Code", None),
                program(5, "packages", "npm install", Some(None)),
            ],
        }
    }

    fn said(nodes: &[TreeNode]) -> Vec<String> {
        let nodes = nodes.iter().map(|node| {
            let Label::Data(label) = &node.label else {
                panic!("a text of the resources");
            };
            format!("{label} | {}", node.detail.as_deref().unwrap_or_default())
        });
        nodes.collect()
    }

    /// RN-35, RN-36: the runs by their folders with how each went the last time, a compound as the worst of its runs, what is
    /// in no list, the agents and the other programs; the program of a run has no second row.
    #[test]
    fn r20_rn35_the_rows() {
        let known = known();
        assert_eq!(
            said(&known.top(false)),
            [
                "Run Configurations | 1 of 4 running",
                "Docker | ",
                "Agents | 1 of 1 running",
                "Other Programs | "
            ]
        );
        assert_eq!(
            said(&known.under(&Row::Runs)),
            [
                "server | 1 of 2 running",
                "web | ",
                "all | failed with code 1",
                "main.js | starting"
            ]
        );
        assert_eq!(
            said(&known.under(&Row::Folder("server".into()))),
            ["api | running", "db | failed with code 1"]
        );
        assert_eq!(said(&known.under(&Row::Agents)), ["Claude Code | running"]);
        assert_eq!(
            said(&known.under(&Row::Programs)),
            ["npm install | stopped"]
        );
        let failed = &known.under(&Row::Folder("server".into()))[1];
        assert_eq!(failed.icon, Some(Icon::Action(ActionIcon::Problems)));
        assert!(known.under(&Row::Runs)[3].busy);
    }

    /// RN-36: what ended well is finished; what is in no list stands in the order it started.
    #[test]
    fn r20_rn36_the_starts_of_no_list() {
        let mut known = known();
        assert_eq!(State::of(&known.launches[0]), State::Finished);
        let later = Launch {
            id: 5,
            name: "a.js".into(),
            ..known.launches[3].clone()
        };
        known.launches.push(later);
        let rows = said(&known.under(&Row::Runs));
        assert_eq!(rows[3..], ["main.js | starting", "a.js | starting"]);
    }

    /// RN-36: a group stands for everything in it, each once; of a compound the runs in it are stopped.
    #[test]
    fn r20_rn36_what_is_done_with_several() {
        let known = known();
        let run = |name: &str| Row::Run(name.into());
        let folder = Row::Folder("server".into());
        assert_eq!(
            known.each(&[run("db"), folder, Row::Agents, Row::Docker]),
            [run("db"), run("api"), Row::Program(4)]
        );
        let all = known.each(&[Row::Runs]);
        assert_eq!(all.len(), 5);
        assert_eq!(all[4], Row::Launch(4));
        assert_eq!(known.running(&run("all")), [2]);
        assert_eq!(known.running(&run("db")), [0; 0]);
        assert_eq!(known.running(&Row::Launch(4)), [4]);
    }

    #[test]
    fn r20_the_id_of_a_row_says_what_it_is_about() {
        for row in [
            Row::Runs,
            Row::Folder("a b".into()),
            Row::Run("api".into()),
            Row::Launch(7),
            Row::Docker,
            Row::OfDocker("container\n1".into()),
            Row::Agents,
            Row::Programs,
            Row::Program(3),
        ] {
            assert_eq!(Row::of(&row.id()), Some(row));
        }
        assert_eq!(Row::of("note"), None);
        assert_eq!(Row::of("launch\nx"), None);
    }
}
