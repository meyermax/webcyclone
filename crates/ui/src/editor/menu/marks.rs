//! Mark Directory As ▸ of the window Project (U36, UI-73, UI-179, docs/decisions/0189): Excluded, Test Sources Root and
//! Resource Root. A mark is a line of a setting of the project, which a person may write in the window Settings too:
//! `search.excluded` has the masks of what the plugin of the search leaves out, the two settings of the editor the
//! directories. The same item takes the mark away again.

use std::sync::Arc;

use rust_i18n::t;
use webcyclone_core::{
    ELEMENT, ELEMENTS, SettingsLayer,
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::Contribution,
        menus::{Menu, MenuItem},
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use crate::{
    find_in_files::within::{Masks, Tests, escaped},
    project::Project,
    window::State,
};

/// The setting of the plugin of the search: masks as in `.gitignore`.
const EXCLUDED: &str = "search.excluded";
pub const TESTS: &str = "editor.test-directories";
pub const RESOURCES: &str = "editor.resource-directories";

const PROJECT: &str = "project-tree.project";
/// Directories and nothing else: the root of the project is no part of it.
const ON_DIRECTORIES: &str = "tool-window == project-tree.project && project-element == directory && project-element != file && project-element != root";
/// After Open In ▸.
const GROUP: i32 = 75;

/// What a directory is marked as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Not in the search, in the lists of files and in the refactorings.
    Excluded,
    /// What is in it are tests, whatever its name is.
    Tests,
    /// Resources: only the tree says so.
    Resources,
}

impl Mark {
    pub const ALL: [Self; 3] = [Self::Excluded, Self::Tests, Self::Resources];

    pub fn command(self) -> &'static str {
        match self {
            Self::Excluded => "editor.mark-directory-as-excluded",
            Self::Tests => "editor.mark-directory-as-tests",
            Self::Resources => "editor.mark-directory-as-resources",
        }
    }

    fn of_command(command: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|it| it.command() == command)
    }

    fn setting(self) -> &'static str {
        match self {
            Self::Excluded => EXCLUDED,
            Self::Tests => TESTS,
            Self::Resources => RESOURCES,
        }
    }

    /// What the tree says after the name of the directory.
    pub fn words(self) -> String {
        match self {
            Self::Excluded => t!("editor.menu.marks.is_excluded"),
            Self::Tests => t!("editor.menu.marks.is_of_tests"),
            Self::Resources => t!("editor.menu.marks.is_of_resources"),
        }
        .into_owned()
    }

    /// What the item says, for a directory that has the mark or has not.
    fn title(self, is_on: bool) -> String {
        match (self, is_on) {
            (Self::Excluded, false) => t!("editor.menu.marks.excluded"),
            (Self::Excluded, true) => t!("editor.menu.marks.cancel_exclusion"),
            (Self::Tests, false) => t!("editor.menu.marks.tests"),
            (Self::Tests, true) => t!("editor.menu.marks.not_tests"),
            (Self::Resources, false) => t!("editor.menu.marks.resources"),
            (Self::Resources, true) => t!("editor.menu.marks.not_resources"),
        }
        .into_owned()
    }

    /// The line of the setting for a directory.
    fn line(self, directory: &str) -> String {
        match self {
            Self::Excluded => format!("/{}/", escaped(directory)),
            Self::Tests | Self::Resources => directory.to_owned(),
        }
    }

    /// Whether a line is about this directory and no other. The mask `dist` is about every directory with that name.
    fn is_of(self, line: &str, directory: &str) -> bool {
        let line = line.trim();
        let line = line.strip_suffix('/').unwrap_or(line);
        let path = line.strip_prefix('/').unwrap_or(line);
        match self {
            Self::Excluded => line.contains('/') && path == escaped(directory),
            Self::Tests | Self::Resources => path == directory,
        }
    }
}

/// The marks of the directories, as the settings had them last.
#[derive(Debug, Default)]
pub struct Marks {
    lines: [Vec<String>; 3],
    excluded: Option<Masks>,
    /// The lines with `!` at the beginning: what stays all the same.
    kept: Option<Masks>,
    tests: Arc<Tests>,
}

impl Marks {
    /// As the settings have them now; `None`: as before.
    pub fn read(&self, project: &Project) -> Option<Self> {
        let lines = Mark::ALL.map(|mark| lines(project, mark));
        if lines == self.lines {
            return None;
        }
        let [excluded, tests, _] = &lines;
        let kept = excluded.iter().filter_map(|line| line.strip_prefix('!'));
        let kept: Vec<String> = kept.map(str::to_owned).collect();
        let is_left_out = |line: &&String| !line.starts_with(['!', '#']);
        let excluded: Vec<String> = excluded.iter().filter(is_left_out).cloned().collect();
        Some(Self {
            excluded: Masks::of(&excluded),
            kept: Masks::of(&kept),
            tests: Arc::new(Tests::with(tests)),
            lines,
        })
    }

    /// The files of tests, the ones in the marked directories among them.
    pub fn tests(&self) -> &Arc<Tests> {
        &self.tests
    }

    /// The mark of a directory itself.
    pub fn of(&self, directory: &str) -> Option<Mark> {
        let mut marks = Mark::ALL.into_iter().zip(&self.lines);
        let found = marks.find(|(mark, lines)| lines.iter().any(|it| mark.is_of(it, directory)));
        found.map(|(mark, _)| mark)
    }

    /// Whether the person leaves a path out, by its mark, by the one of a directory above it or by a mask.
    pub fn is_excluded(&self, path: &str, is_directory: bool) -> bool {
        let has = |masks: &Option<Masks>| {
            let masks = masks.as_ref();
            // A mask with `/` at its end is about what is in a directory.
            masks.is_some_and(|it| it.has(path) || is_directory && it.has(&format!("{path}/")))
        };
        has(&self.excluded) && !has(&self.kept)
    }
}

fn lines(project: &Project, mark: Mark) -> Vec<String> {
    match project.settings.get(mark.setting().to_owned()) {
        Ok(Value::Texts(lines)) => lines,
        // A build without the search.
        _ => Vec::new(),
    }
}

pub(super) fn contributions() -> impl Iterator<Item = Contribution> {
    let titles = [
        "editor.menu.commands.mark_excluded",
        "editor.menu.commands.mark_tests",
        "editor.menu.commands.mark_resources",
    ];
    let commands = Mark::ALL.into_iter().zip(titles).map(|(mark, title_key)| {
        let parameter = |name: &str, kind| Parameter {
            name: name.into(),
            kind,
            required: false,
        };
        Command {
            id: mark.command().into(),
            title_key: title_key.into(),
            condition: Some(ON_DIRECTORIES.into()),
            parameters: vec![
                parameter(ELEMENT, ValueKind::Text),
                parameter(ELEMENTS, ValueKind::Texts),
            ],
        }
        .into()
    });
    let items = (0..).zip(Mark::ALL).map(|(order, mark)| {
        MenuItem {
            command: mark.command().into(),
            menu: Menu::ToolWindow(PROJECT.into()),
            group: GROUP,
            order,
        }
        .into()
    });
    let settings = [
        (TESTS, "editor.menu.settings.test_directories"),
        (RESOURCES, "editor.menu.settings.resource_directories"),
    ];
    let settings = settings.into_iter().map(|(key, description_key)| {
        Setting {
            key: key.into(),
            kind: ValueKind::Texts,
            default: Value::Texts(Vec::new()),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    });
    commands.chain(items).chain(settings)
}

/// Whether the item of a command is in the menu of a row: the marks are not in the one of a file.
pub fn is_shown(command: &str, is_available: bool) -> bool {
    is_available || Mark::of_command(command).is_none()
}

/// What the item of a command says for the directories that are selected, and whether it does something: what a mask or
/// a directory above leaves out is not taken back here. `None`: it is another command.
pub fn item(marks: &Marks, command: &str, directories: &[String]) -> Option<(String, bool)> {
    let mark = Mark::of_command(command)?;
    let is_on = have(marks, mark, directories);
    let is_out = |directory: &String| marks.is_excluded(directory, true);
    let is_done = mark == Mark::Excluded && directories.iter().all(is_out);
    Some((mark.title(is_on), is_on || !is_done))
}

/// Whether all the directories have the mark.
fn have(marks: &Marks, mark: Mark, directories: &[String]) -> bool {
    let has = |directory: &String| marks.of(directory) == Some(mark);
    !directories.is_empty() && directories.iter().all(has)
}

/// Marks the directories, or takes the mark away when all of them have it. A directory has one mark. It is written into
/// the settings of the project, with what other settings said till now.
pub(in crate::editor) fn run(
    s: &State,
    command: &str,
    args: &[Argument],
) -> Option<Result<(), ApiError>> {
    let mark = Mark::of_command(command)?;
    let project = s.project.as_ref()?;
    let mut directories = Vec::new();
    for argument in args {
        match &argument.value {
            Value::Text(one) if argument.name == ELEMENT => directories.push(one.clone()),
            Value::Texts(all) if argument.name == ELEMENTS => directories.extend_from_slice(all),
            _ => {}
        }
    }
    directories.retain(|directory| !directory.is_empty());
    directories.sort_unstable();
    directories.dedup();
    Some(change(s, project, mark, &directories))
}

fn change(
    s: &State,
    project: &Project,
    mark: Mark,
    directories: &[String],
) -> Result<(), ApiError> {
    for directory in directories {
        project.paths.absolute(directory)?;
    }
    let goes_away = have(s.tool_windows.marks(), mark, directories);
    for of in Mark::ALL {
        let before = lines(project, of);
        let mut now = before.clone();
        now.retain(|line| !directories.iter().any(|it| of.is_of(line, it)));
        if of == mark && !goes_away {
            now.extend(directories.iter().map(|it| of.line(it)));
        }
        if now != before {
            let set =
                project
                    .settings
                    .set(SettingsLayer::Project, of.setting(), Value::Texts(now))?;
            set.detach();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(excluded: &[&str], tests: &[&str]) -> Marks {
        let texts = |lines: &[&str]| lines.iter().map(|it| (*it).to_owned()).collect();
        let lines: [Vec<String>; 3] = [texts(excluded), texts(tests), Vec::new()];
        let is_kept = |line: &&String| line.starts_with('!');
        let (kept, out): (Vec<&String>, Vec<&String>) = lines[0].iter().partition(is_kept);
        let kept: Vec<String> = kept.iter().map(|line| line[1..].to_owned()).collect();
        let out: Vec<String> = out.into_iter().cloned().collect();
        Marks {
            excluded: Masks::of(&out),
            kept: Masks::of(&kept),
            tests: Arc::new(Tests::with(&lines[1])),
            lines,
        }
    }

    /// U36: a directory has the mark by its own line, with or without the slashes; a mask is about more than it.
    #[test]
    fn u36_a_line_is_about_a_directory_or_about_many() {
        let marks = marks(&["/dist/", "out", "/a\\[1\\]"], &["e2e", "/src/checks/"]);
        assert_eq!(marks.of("dist"), Some(Mark::Excluded));
        assert_eq!(marks.of("a[1]"), Some(Mark::Excluded));
        assert_eq!(marks.of("out"), None, "a mask");
        assert_eq!(marks.of("e2e"), Some(Mark::Tests));
        assert_eq!(marks.of("src/checks"), Some(Mark::Tests));
        assert_eq!(marks.of("src/e2e"), None);
        assert_eq!(Mark::Excluded.line("a[1]"), "/a\\[1\\]/");
    }

    /// U36: what is in an excluded directory is out too, but for the lines with an exclamation mark.
    #[test]
    fn u36_masks_leave_out_what_they_name() {
        let marks = marks(&["/dist/", "*.min.js", "!keep.min.js"], &[]);
        assert!(marks.is_excluded("dist", true) && marks.is_excluded("dist/a/b.ts", false));
        assert!(!marks.is_excluded("dist", false), "a file with the name");
        assert!(!marks.is_excluded("src/dist", true));
        assert!(marks.is_excluded("src/a.min.js", false));
        assert!(!marks.is_excluded("src/keep.min.js", false));
    }

    /// U36: the item takes a mark back only from the directories that have it themselves.
    #[test]
    fn u36_the_item_says_what_it_does() {
        let marks = marks(&["/dist/", "out"], &["e2e"]);
        let item = |mark: Mark, directories: &[&str]| {
            let directories: Vec<String> = directories.iter().map(|it| (*it).into()).collect();
            super::item(&marks, mark.command(), &directories).expect("a mark")
        };
        let said = |title: &str, does: bool| (title.to_owned(), does);
        assert_eq!(item(Mark::Excluded, &["src"]), said("Excluded", true));
        assert_eq!(
            item(Mark::Excluded, &["dist"]),
            said("Cancel Exclusion", true)
        );
        assert_eq!(
            item(Mark::Excluded, &["dist", "src"]),
            said("Excluded", true)
        );
        assert_eq!(item(Mark::Excluded, &["dist/js"]), said("Excluded", false));
        assert_eq!(item(Mark::Excluded, &["lib/out"]), said("Excluded", false));
        assert_eq!(
            item(Mark::Tests, &["e2e"]),
            said("Unmark as Test Sources Root", true)
        );
        assert_eq!(item(Mark::Resources, &["e2e"]), said("Resource Root", true));
        assert_eq!(super::item(&marks, "editor.find", &[]), None);
    }
}
