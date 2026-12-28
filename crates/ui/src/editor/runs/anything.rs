//! Run Anything (R15, RN-27, docs/decisions/0201): one field for the runs of the project, the scripts of its packages, the lines
//! that were typed before and any other line for the shell. Enter runs the chosen row, Shift+Enter debugs it. It is a palette
//! (`crate::palettes`), whose rows are made here; what a row does is a command of the plugin `runs`.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::Argument,
        icons::{ActionIcon, Icon},
        search::{CommandTarget, SearchTarget},
        values::Value,
    },
    run_configurations::{Kind, List},
};

use super::{code, plugin, widget::icon_of, word_of};
use crate::{
    bell::{Inbox, answer_of},
    editor::{
        code_view::settings::choice, follow_the_front, packages::installed, test_runs::runs::How,
    },
    palettes::{self, Decor, Row, Target, matched},
    window::State,
};

/// The scripts of a `package.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    /// From the root of the project; empty: the root.
    pub directory: String,
    /// The package manager that runs them.
    pub manager: String,
    pub scripts: Vec<String>,
}

/// What the window keeps for it.
#[derive(Default)]
pub struct Known {
    packages: Vec<Package>,
    /// The packages are read again, as the disk has them when it opens.
    asking: Option<Inbox<Vec<Package>>>,
}

/// The packages in these directories, each once. Reads the disk.
fn read(root: &Path, directories: BTreeSet<PathBuf>, chosen: &str) -> Vec<Package> {
    let packages = directories.into_iter().filter_map(|directory| {
        let text = installed::read(&directory.join("package.json"))?;
        let scripts = code::scripts(&text).into_iter();
        let own = directory.strip_prefix(root).unwrap_or(&directory);
        Some(Package {
            directory: own.to_string_lossy().into_owned(),
            manager: match chosen {
                "" => installed::install_of(&directory, root)
                    .manager
                    .program()
                    .to_owned(),
                chosen => chosen.to_owned(),
            },
            scripts: scripts.map(|script| script.name).collect(),
        })
    });
    packages.collect()
}

/// Opens it, with the scripts of the root, of the packages above the file in front and of the ones that the runs name.
pub fn open(s: &mut State, tx: &mut Tx) {
    follow_the_front(&mut s.editor);
    let Some(project) = &s.project else {
        return;
    };
    let root = project.root.clone();
    let front = s.editor.front().map(|tab| root.join(&tab.name));
    let above = front.iter().flat_map(|file| file.ancestors().skip(1));
    let above = above.take_while(|directory| directory.starts_with(&root));
    let mut directories: BTreeSet<PathBuf> = above.map(Path::to_owned).collect();
    directories.insert(root.clone());
    for run in &project.runs.runs.lock().list.all {
        if let Kind::Npm { package, .. } = &run.kind {
            directories.insert(root.join(package));
        }
    }
    let chosen = choice(&project.settings, plugin::MANAGER);
    let asked = async move { read(&root, directories, chosen.trim()) };
    s.editor.parts.runs.anything.asking = Some(answer_of(project, &s.bell, asked));
    palettes::open_palette(s, palettes::Kind::RunAnything, tx);
}

/// The packages came: the list that is open has them.
pub(super) fn poll(s: &mut State) -> bool {
    let own = &mut s.editor.parts.runs.anything;
    let answer = own.asking.as_ref().and_then(|inbox| inbox.drain().pop());
    let Some(packages) = answer else {
        return false;
    };
    own.packages = packages;
    own.asking = None;
    let is_open = palettes::is_open(s, palettes::Kind::RunAnything);
    if is_open {
        palettes::refresh(s, false);
    }
    is_open
}

fn row(
    label: String,
    detail: Option<String>,
    icon: Icon,
    command: &str,
    arguments: &[(&str, &str)],
) -> Row {
    let arguments = arguments
        .iter()
        .map(|(name, value)| Argument::new(*name, *value));
    let target = CommandTarget {
        command: command.into(),
        arguments: arguments.collect(),
    };
    Row {
        label,
        matches: Vec::new(),
        detail,
        keys: None,
        available: true,
        group: None,
        target: Target::Found(SearchTarget::Command(target)),
        decor: Decor {
            icon: Some(icon.into()),
            ..Decor::default()
        },
    }
}

fn line_row(line: &str, detail: Option<String>) -> Row {
    let icon = Icon::Action(ActionIcon::Terminal);
    let arguments = [(plugin::LINE, line)];
    row(line.to_owned(), detail, icon, plugin::RUN_LINE, &arguments)
}

/// How well a text answers a query: `None`: not at all, else whether one of its words begins so.
fn answers(text: &str, query: &str) -> Option<bool> {
    let text = text.to_lowercase();
    let at = text.find(&query.to_lowercase())?;
    let begins = |at: usize| {
        let before = text[..at].chars().next_back();
        before.is_none_or(|before| !before.is_alphanumeric())
    };
    Some(begins(at))
}

/// The rows for a query. The typed line is among them: under the rows that begin so, else above all of them, so that Enter
/// does not run something that only looks like it.
pub fn rows(query: &str, list: &List, known: &Known) -> Vec<Row> {
    let query = query.trim();
    let mut found: Vec<Row> = Vec::new();
    let mut is_known = false;
    let mut add = |title: String, rows: Vec<Row>| {
        let rows = rows.into_iter().filter_map(|row| {
            let answer = answers(&row.label, query)?;
            is_known |= answer;
            let matches = matched(query, &row.label);
            Some(Row { matches, ..row })
        });
        let mut rows: Vec<Row> = rows.collect();
        if let Some(first) = rows.first_mut() {
            first.group = Some(title);
        }
        found.extend(rows);
    };
    let recent = list.recent.iter().map(|line| line_row(line, None));
    add(
        t!("editor.runs.anything.recent").into_owned(),
        recent.collect(),
    );
    let runs = list.all.iter().map(|run| {
        let folder = (!run.folder.is_empty()).then(|| run.folder.clone());
        let arguments = [(plugin::NAME, run.name.as_str())];
        let icon = icon_of(&run.kind);
        row(run.name.clone(), folder, icon, plugin::START, &arguments)
    });
    add(t!("editor.runs.anything.runs").into_owned(), runs.collect());
    let scripts = known.packages.iter().flat_map(|package| {
        package.scripts.iter().map(|script| {
            let arguments = [
                (plugin::PACKAGE, package.directory.as_str()),
                (plugin::SCRIPT, script.as_str()),
            ];
            let label = format!("{} run {script}", package.manager);
            let directory = (!package.directory.is_empty()).then(|| package.directory.clone());
            let icon = Icon::Action(ActionIcon::Package);
            row(label, directory, icon, plugin::RUN_SCRIPT, &arguments)
        })
    });
    add(
        t!("editor.runs.anything.scripts").into_owned(),
        scripts.collect(),
    );
    let is_there = |row: &Row| row.label == query;
    if !query.is_empty() && !found.iter().any(is_there) {
        let detail = t!("editor.runs.anything.line").into_owned();
        let typed = line_row(query, Some(detail));
        let place = if is_known { found.len() } else { 0 };
        found.insert(place, typed);
    }
    found
}

/// The command of a chosen row; `is_debugged`: with Shift.
pub fn command_of(target: &CommandTarget, is_debugged: bool) -> (String, Vec<Argument>) {
    let how = match is_debugged {
        true => How::Debug,
        false => How::Run,
    };
    let mut arguments = target.arguments.clone();
    arguments.push(Argument::new(plugin::HOW, Value::Text(word_of(how).into())));
    (target.command.clone(), arguments)
}

#[cfg(test)]
mod tests {
    use webcyclone_core::run_configurations::Configuration;

    use super::*;

    fn labels(query: &str) -> Vec<String> {
        let run = |name: &str| {
            let line = String::new();
            Configuration::new(name, Kind::Command { line })
        };
        let list = List {
            all: vec![run("api"), run("Web Tests")],
            recent: vec!["ls -la".into()],
            ..List::default()
        };
        let package = |directory: &str, scripts: &[&str]| Package {
            directory: directory.into(),
            manager: "pnpm".into(),
            scripts: scripts.iter().map(|script| (*script).to_owned()).collect(),
        };
        let known = Known {
            packages: vec![package("", &["build"]), package("apps/api", &["test:e2e"])],
            asking: None,
        };
        let rows = rows(query, &list, &known).into_iter();
        let labels = rows.map(|row| match row.group {
            Some(group) => format!("{group}: {}", row.label),
            None => row.label,
        });
        labels.collect()
    }

    /// RN-27: everything without a query; with one what has it, and the typed line under what begins so, else above.
    #[test]
    fn r15_rn27_the_rows_of_a_query() {
        assert_eq!(
            labels(""),
            [
                "Recent: ls -la",
                "Run Configurations: api",
                "Web Tests",
                "Scripts: pnpm run build",
                "pnpm run test:e2e"
            ]
        );
        assert_eq!(
            labels("test"),
            [
                "Run Configurations: Web Tests",
                "Scripts: pnpm run test:e2e",
                "test"
            ]
        );
        assert_eq!(labels("uil"), ["uil", "Scripts: pnpm run build"]);
        assert_eq!(labels("ls"), ["Recent: ls -la", "ls"]);
        assert_eq!(labels("ls -la "), ["Recent: ls -la"]);
        assert_eq!(labels("git status"), ["git status"]);
    }
}
