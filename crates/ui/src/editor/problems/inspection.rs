//! Inspect Code… (N44, NV-119, docs/decisions/0184): a person chooses what to look through — the whole project, the
//! files that are not committed, a scope (U50), a directory, a file —, the plugins that can look through code do it, and a tab of the
//! window Problems has what is wrong there. Run Again does the same once more.

use std::sync::Arc;

use rust_i18n::t;
use webcyclone_core::{
    ErrorCode,
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::Contribution,
        tool_windows::TreeNode,
        values::{Value, ValueKind},
        vcs::FileState,
    },
};

use super::{Tab, ask_plugins, refresh, row_of};
use crate::{
    editor::{
        Editor,
        bookmarks::plugin::text_of,
        code_view::menu::{Act, Item, Line, Menu, Place, command},
        language::windows::{PROBLEMS_WINDOW, Shared},
    },
    scopes::file,
    tool_windows::action_key,
    window::State,
};

/// Opens the menu of what can be inspected.
pub const INSPECT: &str = "editor.inspect-code";
pub const PROJECT: &str = "editor.inspect-project";
pub const UNCOMMITTED: &str = "editor.inspect-uncommitted";
/// The directory of the file in front.
pub const DIRECTORY: &str = "editor.inspect-directory";
/// The file in front.
pub const FILE: &str = "editor.inspect-file";
/// The files of a scope (U50): its argument [`NAME`] says which.
pub const SCOPE: &str = "editor.inspect-scope";
const NAME: &str = "name";
/// The tab that is shown is found out again.
pub const AGAIN: &str = "editor.inspect-again";

/// A plugin that can look through files has a command of this name, `<plugin>.inspect-code`: it starts and returns. Its
/// argument [`PATHS`] has the files and the directories, one in a line, and is empty for the whole project. Without
/// [`ANEW`] the command only says why there is nothing about these files, or starts if it never looked at them. The
/// problems are diagnostics of a provider of the plugin.
pub(super) const INSPECT_CODE: &str = ".inspect-code";
pub(super) const PATHS: &str = "paths";
pub(super) const ANEW: &str = "again";

/// The ids of the rows that say why something was not looked at begin with it.
const NOT_INSPECTED: &str = "not-inspected:";

/// What is inspected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Project,
    /// The files that are not committed, as they were when the inspection began.
    Uncommitted(Vec<String>),
    Directory(String),
    File(String),
    Named(Arc<file::Scope>),
}

impl Scope {
    /// The files and the directories of it, one in a line; empty for the whole project.
    fn paths(&self) -> String {
        match self {
            Self::Project => String::new(),
            Self::Uncommitted(paths) => paths.join("\n"),
            Self::Directory(path) | Self::File(path) => path.clone(),
            // The window shows of the whole project what is in the scope.
            Self::Named(scope) => scope.paths().unwrap_or_default().join("\n"),
        }
    }

    pub fn has(&self, path: &str) -> bool {
        let is_in = |directory: &str| {
            let rest = path.strip_prefix(directory);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        match self {
            Self::Project => true,
            // A directory that is new as a whole is one path.
            Self::Uncommitted(paths) => paths.iter().any(|of| is_in(of)),
            Self::Directory(of) => is_in(of),
            Self::File(of) => path == of,
            Self::Named(scope) => scope.has(path),
        }
    }

    /// The title of the tab.
    pub fn title(&self) -> String {
        let name = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
        let of = match self {
            Self::Project => t!("editor.problems.inspect.project").into_owned(),
            Self::Uncommitted(_) => t!("editor.problems.inspect.uncommitted").into_owned(),
            Self::Directory(path) | Self::File(path) => name(path),
            Self::Named(scope) => scope.name.clone(),
        };
        t!("editor.problems.inspection", scope = of).into_owned()
    }
}

/// What the tab of the inspection shows.
#[derive(Default)]
pub struct Inspection {
    pub scope: Option<Scope>,
    /// Somebody asked for a run, and it was not begun yet.
    is_asked: bool,
}

pub fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str, condition: Option<String>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition,
            parameters: Vec::new(),
        }
        .into()
    };
    let scope = Command {
        id: SCOPE.into(),
        title_key: "editor.problems.commands.inspect_scope".into(),
        condition: None,
        parameters: vec![Parameter {
            name: NAME.into(),
            kind: ValueKind::Text,
            required: true,
        }],
    };
    vec![
        scope.into(),
        command(INSPECT, "editor.problems.commands.inspect", None),
        command(PROJECT, "editor.problems.commands.inspect_project", None),
        command(
            UNCOMMITTED,
            "editor.problems.commands.inspect_uncommitted",
            None,
        ),
        command(
            DIRECTORY,
            "editor.problems.commands.inspect_directory",
            None,
        ),
        command(FILE, "editor.problems.commands.inspect_file", None),
        command(
            AGAIN,
            "editor.problems.commands.inspect_again",
            Some(format!("tool-window == {PROBLEMS_WINDOW}")),
        ),
    ]
}

pub fn run(s: &mut State, command: &str, args: &[Argument]) -> Option<Result<(), ApiError>> {
    let front = || s.editor.current().map(|tab| tab.name.clone());
    let scope = match command {
        INSPECT => {
            open_menu(s);
            return Some(Ok(()));
        }
        AGAIN => {
            again(&s.editor);
            return Some(Ok(()));
        }
        PROJECT => Some(Scope::Project),
        UNCOMMITTED => Some(Scope::Uncommitted(uncommitted(&s.editor))),
        DIRECTORY => front().map(|path| match path.rsplit_once('/') {
            Some((directory, _)) => Scope::Directory(directory.to_owned()),
            None => Scope::Project,
        }),
        FILE => front().map(Scope::File),
        SCOPE => {
            let name = text_of(args, NAME).unwrap_or_default();
            let Some(of) = s.editor.parts.scopes.find(name) else {
                return Some(Err(no_scope(s, name)));
            };
            Some(Scope::Named(of.clone()))
        }
        _ => return None,
    };
    if let Some(scope) = scope {
        inspect(&s.editor, scope);
    }
    Some(Ok(()))
}

/// The menu chose the scope with this name.
pub fn scope(s: &mut State, name: &str) {
    if let Some(of) = s.editor.parts.scopes.find(name) {
        inspect(&s.editor, Scope::Named(of.clone()));
    }
}

fn no_scope(s: &State, name: &str) -> ApiError {
    let scopes = s.editor.parts.scopes.all().iter();
    let known: Vec<_> = scopes.map(|scope| format!("`{}`", scope.name)).collect();
    let expected = match known.is_empty() {
        true => "a scope of the file `scopes.toml`, which has none yet".to_owned(),
        false => format!("one of {}", known.join(", ")),
    };
    ErrorCode::CommandsInvalidArguments.error(
        format!("command {SCOPE}"),
        format!("there is no scope `{name}`"),
        expected,
        "give the name of a scope that is there, or write it into `.webcyclone/scopes.toml` of the project",
    )
}

/// The menu hangs under its button, so the window comes with it.
fn open_menu(s: &mut State) {
    let shared = s
        .editor
        .link
        .as_ref()
        .and_then(|link| link.windows.shared());
    if let Some(shared) = shared {
        let _ = shared.tool_windows.show(PROBLEMS_WINDOW.into(), true);
    }
    let mut lines = vec![
        command(t!("editor.problems.inspect.project").into_owned(), PROJECT),
        command(
            t!("editor.problems.inspect.uncommitted").into_owned(),
            UNCOMMITTED,
        ),
    ];
    let scopes = s.editor.parts.scopes.all();
    if !scopes.is_empty() {
        lines.push(Line::Separator);
    }
    lines.extend(scopes.iter().map(|scope| {
        Line::Item(Item {
            title: scope.name.clone(),
            is_checked: false,
            act: Act::Inspect(scope.name.clone()),
        })
    }));
    if let Some(tab) = s.editor.current() {
        let mut parts = tab.name.rsplit('/');
        let file = parts.next().unwrap_or_default();
        lines.push(Line::Separator);
        lines.push(command(
            t!("editor.problems.inspect.file", name = file).into_owned(),
            FILE,
        ));
        if let Some(directory) = parts.next() {
            let title = t!("editor.problems.inspect.directory", name = directory);
            lines.push(command(title.into_owned(), DIRECTORY));
        }
    }
    let place = Place::Under(action_key(PROBLEMS_WINDOW, INSPECT));
    s.editor.parts.code_view.menu = Some(Menu::new(place, lines));
}

/// The files with changes that are on the disk.
pub(in crate::editor) fn uncommitted(editor: &Editor) -> Vec<String> {
    let Some(link) = &editor.link else {
        return Vec::new();
    };
    let statuses = link.vcs.statuses();
    let changed = statuses
        .own()
        .filter(|(_, state)| !matches!(state, FileState::Deleted | FileState::Ignored));
    let mut paths: Vec<String> = changed.map(|(path, _)| path.to_owned()).collect();
    paths.sort_unstable();
    paths
}

/// The window comes to the front with the tab of the inspection; the plugins are asked once its rows are.
fn inspect(editor: &Editor, scope: Scope) {
    let Some(link) = &editor.link else {
        return;
    };
    {
        let mut state = link.windows.problems.state();
        state.inspection = Inspection {
            scope: Some(scope),
            is_asked: true,
        };
        state.tab = Tab::Inspection;
    }
    if let Some(shared) = link.windows.shared() {
        let _ = shared.tool_windows.show(PROBLEMS_WINDOW.into(), true);
    }
    refresh(&link.windows);
}

/// Run Again: the inspection, with the files that are not committed now. The other tabs follow what is found by
/// themselves.
fn again(editor: &Editor) {
    let Some(link) = &editor.link else {
        return;
    };
    let scope = {
        let state = link.windows.problems.state();
        let is_shown = state.tab == Tab::Inspection;
        state.inspection.scope.clone().filter(|_| is_shown)
    };
    match scope {
        Some(Scope::Uncommitted(_)) => inspect(editor, Scope::Uncommitted(uncommitted(editor))),
        // As it is written now.
        Some(Scope::Named(of)) => {
            let now = editor.parts.scopes.find(&of.name).cloned();
            inspect(editor, Scope::Named(now.unwrap_or(of)));
        }
        Some(scope) => inspect(editor, scope),
        None => refresh(&link.windows),
    }
}

impl super::ProblemsWindow {
    /// Asks the plugins to look through the files; a row for each one that did not, and why.
    pub(super) async fn inspect(&self, shared: &Shared) -> Vec<TreeNode> {
        let (scope, is_asked) = {
            let inspection = &mut self.state().inspection;
            let is_asked = std::mem::take(&mut inspection.is_asked);
            (inspection.scope.clone(), is_asked)
        };
        let Some(scope) = scope else {
            return Vec::new();
        };
        if scope == Scope::Uncommitted(Vec::new()) {
            let nothing = t!("editor.problems.inspect.nothing").into_owned();
            return vec![TreeNode::new(NOT_INSPECTED, nothing)];
        }
        let mut args = vec![Argument::new(PATHS, scope.paths().as_str())];
        if is_asked {
            args.push(Argument {
                name: ANEW.into(),
                value: Value::Boolean(true),
            });
        }
        let refused = ask_plugins(shared, INSPECT_CODE, args).await;
        let rows = refused.iter().map(|(plugin, error)| {
            let reason = error.message.lines().next().unwrap_or_default();
            let said = t!("editor.problems.inspect.not_inspected", reason = reason);
            row_of(format!("{NOT_INSPECTED}{plugin}"), said.into_owned())
        });
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n44_what_a_scope_has() {
        assert!(Scope::Project.has("a.ts"));
        let directory = Scope::Directory("src/a".into());
        assert!(directory.has("src/a/b/c.ts") && !directory.has("src/ab.ts"));
        let file = Scope::File("src/a.ts".into());
        assert!(file.has("src/a.ts") && !file.has("src/a.tsx") && !file.has("src/a.ts/b"));
        let changed = Scope::Uncommitted(vec!["a.ts".into(), "new".into()]);
        assert!(changed.has("a.ts") && changed.has("new/b.ts") && !changed.has("newer.ts"));
        assert_eq!(changed.paths(), "a.ts\nnew");
        assert_eq!(Scope::Project.paths(), "");
    }
}
