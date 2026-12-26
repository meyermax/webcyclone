//! The tool window Git and its commands (GIT-6, UI-2): the window at the bottom with the log, Refresh, the
//! filters by branch and by author as lists of the core, and the command of a click on an annotation of the
//! editor, which shows its commit in the log. No GPUI: the commands tell the view through [`LogState`].
//!
//! The bar of the filters (UI-26, docs/decisions/0151): the buttons `.*` and `Cc` of the field "Text or hash", the
//! filters Branch, User, Date and Paths — each a list of the core and a "×" that resets it —, and the commands of the
//! panel of the commit: Show Diff, Expand All, Collapse All, Jump to Source, Copy Path, Copy Revision. Each button is a
//! command of the registry (UI-4); what acts on the view — the focus, the files, the clipboard — goes to the view on
//! the main thread, as the commands of the console do.
//!
//! [`LogState`]: super::LogState

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    dialogs::TextPrompt,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    settings::{Setting, SettingChoice},
    texts::{Label, Message},
    tool_windows::{ContentKind, Dock, NativeContent, ToolWindow, WindowAction},
    values::{Value, ValueKind},
};

use super::{DateFilter, look::Part, select};
use crate::{
    Git,
    branch_tree::{HEAD, TAG},
    branches::{LOCAL, REMOTE},
    history::{file::OF_A_FILE, part::OF_FILES, rewrite::OF_THE_PLAN, show::OF_THE_TAB},
    run::{Access, GitRun},
};

/// The tool window and the id of the factory of its view.
pub const WINDOW: &str = "git.log";
/// Actions: commands without required parameters.
pub const TOGGLE: &str = "git.toggle-log";
pub const REFRESH: &str = "git.refresh-log";
/// The `annotation-command` of the provider: the commit of an annotation in the log.
pub const SHOW_COMMIT: &str = "git.show-commit";
/// The commands of the lists of the filters, with what was chosen; an empty text is "all".
pub const FILTER_BRANCH: &str = "git.log-branch";
pub const FILTER_AUTHOR: &str = "git.log-author";
/// The filter of the repositories (G51): `root` is `/` and the directory in the project, `/` alone for the one its root
/// is in, or empty for all of them.
pub const FILTER_ROOT: &str = "git.log-root";
pub const CHOOSE_ROOT: &str = "git.log-choose-root";
pub const RESET_ROOT: &str = "git.log-reset-root";
pub const LOG_ROOTS: &str = "git.log-roots";
pub const ROOT_CHOSEN: &str = "git-log-root";
/// The lists of the filters.
pub const LOG_BRANCHES: &str = "git.log-branches";
pub const LOG_AUTHORS: &str = "git.log-authors";

/// The bar of the filters (UI-26). Where its commands work: the focus in the window Git with the log in front.
pub const IN_THE_LOG: &str = "tool-window == git.log && tool-window-tab == log";
/// A selected file of a commit of the log; in the history of a file the one of the selected commit (G15).
pub const ON_A_FILE: &str = "tool-window == git.log && git-log-file";
/// The commits of the log and of the history of a file.
pub(crate) const ON_COMMITS: &str =
    "tool-window == git.log && (tool-window-tab == log || tool-window-tab == history)";
/// The key of the key context of the log, and the ones it adds while a filter is chosen: Reset is there only then.
pub const KEY: &str = "git-log";
pub const BRANCH_CHOSEN: &str = "git-log-branch";
pub const USER_CHOSEN: &str = "git-log-user";
pub const DATE_CHOSEN: &str = "git-log-date";
pub const PATHS_CHOSEN: &str = "git-log-paths";
/// The key of the files of the commit while they have the focus, and the one it adds while a file is selected.
pub const FILES_KEY: &str = "git-log-files";
pub const FILE_SELECTED: &str = "git-log-file";
/// Actions of the bar: the focus into the field, its two buttons, the lists of the filters, the resets.
pub const FOCUS_SEARCH: &str = "git.log-focus-search";
pub const TOGGLE_REGEX: &str = "git.log-toggle-regex";
pub const TOGGLE_MATCH_CASE: &str = "git.log-toggle-match-case";
pub const CHOOSE_BRANCH: &str = "git.log-choose-branch";
pub const CHOOSE_USER: &str = "git.log-choose-user";
/// View Options (G45): the list of what the log may look like.
pub const VIEW_OPTIONS: &str = "git.log-view-options";
pub const LOG_LOOK: &str = "git.log-look";
pub const CHOOSE_DATE: &str = "git.log-choose-date";
pub const CHOOSE_PATHS: &str = "git.log-choose-paths";
pub const RESET_BRANCH: &str = "git.log-reset-branch";
pub const RESET_USER: &str = "git.log-reset-user";
pub const RESET_DATE: &str = "git.log-reset-date";
pub const RESET_PATHS: &str = "git.log-reset-paths";
/// What the lists of the date and the paths run: `date` is `24h`, `7d`, `30d`, `select` (the field of two days) or
/// empty (every time); `path` a path from the root of the repository or empty (all).
pub const FILTER_DATE: &str = "git.log-date";
pub const FILTER_PATH: &str = "git.log-path";
/// What the field "Text or hash" has: `text`, empty for none. An agent cannot type into the field.
pub const FILTER_TEXT: &str = "git.log-text";
/// The field of Select… of the date, and the command it runs with what was typed.
pub const DATE_PROMPT: &str = "git.log-date-prompt";
pub const FILTER_DATE_RANGE: &str = "git.log-date-range";
/// The fields of Select… of the other filters (G44, docs/decisions/0197): what opens each, and the command it runs with
/// what was typed.
pub const SELECT_BRANCHES: &str = "git.log-select-branches";
pub const BRANCHES_PROMPT: &str = "git.log-branches-prompt";
pub const FILTER_BRANCHES: &str = "git.log-branches-typed";
pub const SELECT_USERS: &str = "git.log-select-users";
pub const USERS_PROMPT: &str = "git.log-users-prompt";
pub const FILTER_AUTHORS: &str = "git.log-authors-typed";
pub const SELECT_PATHS: &str = "git.log-select-paths";
pub const PATHS_PROMPT: &str = "git.log-paths-prompt";
pub const FILTER_PATHS: &str = "git.log-paths-typed";
/// Go to Hash/Branch/Tag (G44): its field, and the command it runs.
pub const GO_TO: &str = "git.log-go-to";
pub const GO_TO_PROMPT: &str = "git.log-go-to-prompt";
pub const GO_TO_REVISION: &str = "git.log-go-to-revision";
/// What a press on a branch of the tree does (G44): the log shows its commits only, or goes to its last one.
pub const BRANCH_CLICK_SETTING: &str = "git.log-branch-click";
const CLICK_FILTERS: &str = "filter";
pub const CLICK_GOES: &str = "go";
pub const LOG_DATES: &str = "git.log-dates";
pub const LOG_PATHS: &str = "git.log-paths";
/// The panel of the commit (decision 50 of docs/plans/stage-6b.md): its bar and the menu of a file.
pub const SHOW_DIFF: &str = "git.log-show-diff";
pub const EXPAND_ALL: &str = "git.log-expand-all";
pub const COLLAPSE_ALL: &str = "git.log-collapse-all";
pub const JUMP_TO_SOURCE: &str = "git.log-jump-to-source";
pub const COPY_PATH: &str = "git.log-copy-path";
pub const COPY_REVISION: &str = "git.log-copy-revision";
/// Show Changes to Parents of a merge (G43): the files against each of them, or only what the merge itself has.
pub const TO_PARENTS: &str = "git.log-changes-to-parents";
/// The commands the view does: they go to it on the main thread.
pub const OF_THE_VIEW: [&str; 8] = [
    TO_PARENTS,
    FOCUS_SEARCH,
    SHOW_DIFF,
    EXPAND_ALL,
    COLLAPSE_ALL,
    JUMP_TO_SOURCE,
    COPY_PATH,
    COPY_REVISION,
];
/// How many folders and files the list of Paths offers at most: a person types to find one.
pub const MAX_PATHS: usize = 50_000;

fn prompt(id: &str, (title, placeholder): (&str, &str), command: &str) -> Contribution {
    TextPrompt {
        id: id.into(),
        title_key: title.into(),
        placeholder_key: Some(placeholder.into()),
        command: command.into(),
    }
    .into()
}

/// The contributions of the window Git, a block of their own in the manifest.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, parameters: &[&str]| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: parameters
                .iter()
                .map(|name| Parameter {
                    name: (*name).into(),
                    kind: ValueKind::Text,
                    required: true,
                })
                .collect(),
        }
        .into()
    };
    // The actions of the bar and the panel (UI-26): with the focus in the log, some only while what they act on is
    // there.
    let action = |id: &str, title: &str, extra: Option<&str>| -> Contribution {
        let condition = match extra {
            Some(extra) => format!("{IN_THE_LOG} && {extra}"),
            None => IN_THE_LOG.to_owned(),
        };
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(condition),
            parameters: Vec::new(),
        }
        .into()
    };
    // The same for the history of a file (G15), whose commits have one file each.
    let anywhere = |id: &str, title: &str, condition: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(condition.to_owned()),
            parameters: Vec::new(),
        }
        .into()
    };
    let on_a_file = |id: &str, title: &str| anywhere(id, title, ON_A_FILE);
    vec![
        ToolWindow {
            id: WINDOW.into(),
            title_key: "tool_windows.git".into(),
            location: Dock::Bottom,
            // Its own picture (step 11 of stage 3): the branch is the one of the status item and the lists.
            icon: Some(Icon::Action(ActionIcon::History)),
            toggle_command: TOGGLE.into(),
            // The plugin draws it; the keys of the lists are the ones of every tool window.
            content: ContentKind::Native(NativeContent { key_context: None }),
            open_at_start: false,
            actions: vec![WindowAction {
                command: REFRESH.into(),
                icon: Icon::Action(ActionIcon::Refresh),
            }],
        }
        .into(),
        command(TOGGLE, "commands.toggle-log", &[]),
        command(REFRESH, "commands.refresh-log", &[]),
        command(SHOW_COMMIT, "commands.show-commit", &["path", "revision"]),
        command(FILTER_BRANCH, "commands.log-branch", &["branch"]),
        command(FILTER_AUTHOR, "commands.log-author", &["author"]),
        command(FILTER_ROOT, "commands.log-root", &["root"]),
        action(CHOOSE_ROOT, "commands.log-choose-root", None),
        action(RESET_ROOT, "commands.log-reset-root", Some(ROOT_CHOSEN)),
        PickList {
            id: LOG_ROOTS.into(),
            title_key: "log.filter.root-title".into(),
            placeholder_key: Some("log.filter.root-placeholder".into()),
        }
        .into(),
        PickList {
            id: LOG_BRANCHES.into(),
            title_key: "log.filter.branch-title".into(),
            placeholder_key: Some("log.filter.branch-placeholder".into()),
        }
        .into(),
        PickList {
            id: LOG_AUTHORS.into(),
            title_key: "log.filter.author-title".into(),
            placeholder_key: Some("log.filter.author-placeholder".into()),
        }
        .into(),
        // The bar of the filters and the panel of the commit (UI-26, docs/decisions/0151).
        action(FOCUS_SEARCH, "commands.log-focus-search", None),
        action(TOGGLE_REGEX, "commands.log-toggle-regex", None),
        action(TOGGLE_MATCH_CASE, "commands.log-toggle-match-case", None),
        action(CHOOSE_BRANCH, "commands.log-choose-branch", None),
        action(CHOOSE_USER, "commands.log-choose-user", None),
        action(CHOOSE_DATE, "commands.log-choose-date", None),
        action(CHOOSE_PATHS, "commands.log-choose-paths", None),
        action(
            RESET_BRANCH,
            "commands.log-reset-branch",
            Some(BRANCH_CHOSEN),
        ),
        action(RESET_USER, "commands.log-reset-user", Some(USER_CHOSEN)),
        action(RESET_DATE, "commands.log-reset-date", Some(DATE_CHOSEN)),
        action(RESET_PATHS, "commands.log-reset-paths", Some(PATHS_CHOSEN)),
        on_a_file(SHOW_DIFF, "commands.log-show-diff"),
        action(EXPAND_ALL, "commands.log-expand-all", Some(FILES_KEY)),
        action(COLLAPSE_ALL, "commands.log-collapse-all", Some(FILES_KEY)),
        action(TO_PARENTS, "commands.log-changes-to-parents", None),
        on_a_file(JUMP_TO_SOURCE, "commands.log-jump-to-source"),
        on_a_file(COPY_PATH, "commands.log-copy-path"),
        anywhere(COPY_REVISION, "commands.log-copy-revision", ON_COMMITS),
        action(VIEW_OPTIONS, "commands.log-view-options", None),
        PickList {
            id: LOG_LOOK.into(),
            title_key: "log.look.title".into(),
            placeholder_key: Some("log.look.placeholder".into()),
        }
        .into(),
        action(SELECT_BRANCHES, "commands.log-select-branches", None),
        action(SELECT_USERS, "commands.log-select-users", None),
        action(SELECT_PATHS, "commands.log-select-paths", None),
        command(FILTER_BRANCHES, "commands.log-branches-typed", &["text"]),
        command(FILTER_AUTHORS, "commands.log-authors-typed", &["text"]),
        command(FILTER_PATHS, "commands.log-paths-typed", &["text"]),
        command(GO_TO, "commands.log-go-to", &[]),
        command(GO_TO_REVISION, "commands.log-go-to-revision", &["text"]),
        prompt(
            BRANCHES_PROMPT,
            (
                "log.filter.branches-prompt-title",
                "log.filter.branches-prompt-placeholder",
            ),
            FILTER_BRANCHES,
        ),
        prompt(
            USERS_PROMPT,
            (
                "log.filter.users-prompt-title",
                "log.filter.users-prompt-placeholder",
            ),
            FILTER_AUTHORS,
        ),
        prompt(
            PATHS_PROMPT,
            (
                "log.filter.paths-prompt-title",
                "log.filter.paths-prompt-placeholder",
            ),
            FILTER_PATHS,
        ),
        prompt(
            GO_TO_PROMPT,
            ("log.go-to.title", "log.go-to.placeholder"),
            GO_TO_REVISION,
        ),
        Setting {
            key: BRANCH_CLICK_SETTING.into(),
            kind: ValueKind::Text,
            default: Value::Text(CLICK_FILTERS.into()),
            description_key: "settings.log-branch-click".into(),
            choices: [
                (CLICK_FILTERS, "settings.log-branch-click-filter"),
                (CLICK_GOES, "settings.log-branch-click-go"),
            ]
            .map(|(value, title)| SettingChoice {
                value: Value::Text(value.into()),
                title_key: title.into(),
            })
            .to_vec(),
            program: false,
        }
        .into(),
        command(FILTER_DATE, "commands.log-date", &["date"]),
        command(FILTER_PATH, "commands.log-path", &["path"]),
        command(FILTER_TEXT, "commands.log-text", &["text"]),
        command(FILTER_DATE_RANGE, "commands.log-date-range", &["text"]),
        PickList {
            id: LOG_DATES.into(),
            title_key: "log.filter.date-title".into(),
            placeholder_key: Some("log.filter.date-placeholder".into()),
        }
        .into(),
        PickList {
            id: LOG_PATHS.into(),
            title_key: "log.filter.paths-title".into(),
            placeholder_key: Some("log.filter.paths-placeholder".into()),
        }
        .into(),
        prompt(
            DATE_PROMPT,
            (
                "log.filter.date-prompt-title",
                "log.filter.date-prompt-placeholder",
            ),
            FILTER_DATE_RANGE,
        ),
    ]
}

/// The filter of a date by the text of its argument; `None` for every time.
fn date_of(text: &str) -> Option<DateFilter> {
    match text {
        "24h" => Some(DateFilter::Last24Hours),
        "7d" => Some(DateFilter::Last7Days),
        "30d" => Some(DateFilter::Last30Days),
        _ => None,
    }
}

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

/// "Select…" of a list: the field for several values (G44).
fn select_item(title: &str, command: &str) -> PickItem {
    let mut select = item(
        Label::Message(Message::new(title)),
        command,
        ("", String::new()),
    );
    select.command.arguments.clear();
    select
}

fn item(label: Label, command: &str, argument: (&str, String)) -> PickItem {
    PickItem {
        label,
        detail: None,
        icon: None,
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments: vec![Argument::new(argument.0, argument.1)],
        },
    }
}

/// The full name of a branch, of a branch of a remote or of a tag, the first that there is; HEAD; else the id of what git
/// names so, such as `HEAD~3` or the start of a hash.
fn full_name(repository: &gix::Repository, name: &str) -> Option<String> {
    if name == HEAD {
        return Some(HEAD.to_owned());
    }
    let is_there = |full: &String| {
        let found = repository.try_find_reference(full.as_str());
        found.is_ok_and(|found| found.is_some())
    };
    let full = match name.starts_with("refs/") {
        true => Some(name.to_owned()).filter(is_there),
        false => [LOCAL, REMOTE, TAG]
            .map(|kind| format!("{kind}{name}"))
            .into_iter()
            .find(is_there),
    };
    full.or_else(|| {
        let id = repository.rev_parse_single(name).ok()?;
        let commit = id.object().ok()?.peel_to_commit().ok()?;
        Some(commit.id.to_string())
    })
}

/// The commands the window does, the ones of a file of a commit and of the history of a file among them.
fn is_of_the_view(command: &str) -> bool {
    let of_the_view = [
        &OF_THE_VIEW[..],
        &OF_A_FILE,
        &OF_FILES,
        &OF_THE_TAB,
        &OF_THE_PLAN,
    ];
    let mut of_the_view = of_the_view.iter();
    of_the_view.any(|commands| commands.contains(&command)) || Part::of(command).is_some()
}

impl Git {
    /// Selects a commit in the log and shows the window with the focus.
    pub(crate) fn show_in_the_log(&self, revision: &str) -> Result<(), ApiError> {
        self.log.select(revision.to_owned());
        self.host.tool_windows.show(WINDOW.into(), true)
    }

    /// Runs a command of the window Git; `None` when it is not one.
    pub(crate) async fn log_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let windows = &self.host.tool_windows;
        Some(match command {
            TOGGLE => windows.toggle(WINDOW.into()),
            REFRESH => {
                self.log.reload();
                windows.show(WINDOW.into(), false)
            }
            SHOW_COMMIT => {
                // The commit of an annotation is one of the repository of the file (G51).
                match self.work_with_the_one_of(&text(arguments, "path").unwrap_or_default()) {
                    Ok(true) => {}
                    Ok(false) => return Some(Ok(())),
                    Err(error) => return Some(Err(error)),
                }
                self.show_in_the_log(&text(arguments, "revision").unwrap_or_default())
            }
            FILTER_BRANCH => {
                let branch = text(arguments, "branch").filter(|branch| !branch.is_empty());
                self.log.set_branch(branch);
                Ok(())
            }
            FILTER_AUTHOR => {
                let author = text(arguments, "author").filter(|author| !author.is_empty());
                self.log.set_author(author);
                Ok(())
            }
            FILTER_ROOT => {
                let root = text(arguments, "root").unwrap_or_default();
                self.log.set_root(root.strip_prefix('/').map(str::to_owned));
                Ok(())
            }
            CHOOSE_ROOT if self.locations().len() < 2 => self.say("git.one-repository"),
            CHOOSE_ROOT => self.show_log_list(LOG_ROOTS),
            RESET_ROOT => {
                self.log.set_root(None);
                Ok(())
            }
            // The bar of the filters (UI-26).
            TOGGLE_REGEX => {
                self.log.toggle_regex();
                Ok(())
            }
            TOGGLE_MATCH_CASE => {
                self.log.toggle_match_case();
                Ok(())
            }
            CHOOSE_BRANCH => self.show_log_list(LOG_BRANCHES),
            CHOOSE_USER => self.show_log_list(LOG_AUTHORS),
            CHOOSE_DATE => self.show_log_list(LOG_DATES),
            CHOOSE_PATHS => self.show_log_list(LOG_PATHS),
            RESET_BRANCH => {
                self.log.set_branch(None);
                Ok(())
            }
            RESET_USER => {
                self.log.set_author(None);
                Ok(())
            }
            RESET_DATE => {
                self.log.set_date(None);
                Ok(())
            }
            RESET_PATHS => {
                self.log.set_path(None);
                Ok(())
            }
            FILTER_DATE => match text(arguments, "date").unwrap_or_default().as_str() {
                "select" => self.ask_dates(String::new(), None),
                date => {
                    self.log.set_date(date_of(date));
                    Ok(())
                }
            },
            FILTER_DATE_RANGE => {
                let typed = text(arguments, "text").unwrap_or_default();
                match DateFilter::parse(&typed) {
                    Ok(date) => {
                        self.log.set_date(Some(date));
                        Ok(())
                    }
                    // The same field again, with what is wrong.
                    Err(reason) => self.ask_dates(typed, Some(Message::new(reason))),
                }
            }
            FILTER_PATH => {
                self.log.set_path(text(arguments, "path"));
                Ok(())
            }
            VIEW_OPTIONS => self.show_log_list(LOG_LOOK),
            SELECT_BRANCHES => {
                let typed = self.log.filter().branch.as_deref().map(select::shown);
                self.ask(BRANCHES_PROMPT, typed.unwrap_or_default(), None)
            }
            SELECT_USERS => {
                let typed = self
                    .log
                    .filter()
                    .author
                    .as_deref()
                    .map(select::shown_values);
                self.ask(USERS_PROMPT, typed.unwrap_or_default(), None)
            }
            SELECT_PATHS => {
                let typed = self.log.filter().path.as_deref().map(select::shown_values);
                self.ask(PATHS_PROMPT, typed.unwrap_or_default(), None)
            }
            FILTER_BRANCHES => {
                let typed = text(arguments, "text").unwrap_or_default();
                match self.full_names_of(typed.clone()).await {
                    Ok(branches) => {
                        self.log.set_branch(branches);
                        Ok(())
                    }
                    Err(unknown) => {
                        let error = Message::new("log.filter.branch-unknown").with("name", unknown);
                        self.ask(BRANCHES_PROMPT, typed, Some(error))
                    }
                }
            }
            FILTER_AUTHORS => {
                let typed = text(arguments, "text").unwrap_or_default();
                let me = self.me().await;
                match select::authors(&typed, &self.log.authors(), me.as_deref()) {
                    Ok(authors) => {
                        self.log.set_author(select::kept(&authors));
                        Ok(())
                    }
                    Err(error) => self.ask(USERS_PROMPT, typed, Some(error)),
                }
            }
            FILTER_PATHS => {
                let typed = text(arguments, "text").unwrap_or_default();
                self.log.set_path(select::kept(&select::paths(&typed)));
                Ok(())
            }
            GO_TO => self.ask(GO_TO_PROMPT, String::new(), None),
            GO_TO_REVISION => {
                let typed = text(arguments, "text").unwrap_or_default();
                let name = typed.trim().to_owned();
                match self.commit_named(name.clone()).await {
                    Some(commit) => {
                        self.log.select(commit);
                        windows.show(WINDOW.into(), true)
                    }
                    None => {
                        let error = Message::new("log.go-to.unknown").with("name", name);
                        self.ask(GO_TO_PROMPT, typed, Some(error))
                    }
                }
            }
            FILTER_TEXT => {
                self.log
                    .set_query(&text(arguments, "text").unwrap_or_default());
                Ok(())
            }
            // What the view does: on the main thread, as the commands of the console.
            command if is_of_the_view(command) => match &self.main_thread {
                Some(main_thread) => {
                    main_thread
                        .run(command.to_owned(), arguments.to_vec())
                        .await
                }
                None => Err(crate::diff::commands::no_views(command)),
            },
            _ => return None,
        })
    }

    fn show_log_list(&self, list: &str) -> Result<(), ApiError> {
        self.host
            .pick_lists
            .show(list.into(), None, PickAnchor::Center)
    }

    /// What a person typed for the branches, as the filter keeps it; `None` for nothing. `Err` has the name that is of no
    /// branch, no tag and no commit.
    async fn full_names_of(&self, typed: String) -> Result<Option<String>, String> {
        let Some(opened) = self.state().repository.clone() else {
            return Ok(None);
        };
        let read = self.read.run(move |_| {
            let repository = opened.repository.to_thread_local();
            let mut unknown = String::new();
            let parts: Option<Vec<String>> = select::typed_parts(&typed)
                .map(|part| {
                    part.with(|name| {
                        let full = full_name(&repository, name);
                        if full.is_none() {
                            name.clone_into(&mut unknown);
                        }
                        full
                    })
                })
                .collect();
            match parts {
                Some(parts) => Ok((!parts.is_empty()).then(|| parts.join(" "))),
                None => Err(unknown),
            }
        });
        read.await.unwrap_or(Ok(None))
    }

    /// The field of a prompt of the log with what is typed already, and what is wrong with it.
    fn ask(&self, prompt: &str, typed: String, error: Option<Message>) -> Result<(), ApiError> {
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(prompt.into(), typed, error, Vec::new())
    }

    /// The field of Select… of the date: two days, or one.
    fn ask_dates(&self, initial: String, error: Option<Message>) -> Result<(), ApiError> {
        self.ask(DATE_PROMPT, initial, error)
    }

    /// `user.name` of the configuration of git when it has one value: the author "me" of the filter User (UI-26).
    pub(crate) async fn me(&self) -> Option<String> {
        let target = self.target()?;
        let run = GitRun::new(Access::Read, ["config", "--get-all", "user.name"]).silently();
        let output = self.queue().run(&target, run).await.ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let mut names = text.lines().map(str::trim).filter(|name| !name.is_empty());
        match (names.next(), names.next()) {
            (Some(name), None) => Some(name.to_owned()),
            _ => None,
        }
    }

    /// The folders and the files of the project in the index of git, by their paths from the root of the repository:
    /// for the list of Paths (UI-26). At most [`MAX_PATHS`].
    async fn paths(&self) -> Vec<(String, bool)> {
        let Some(opened) = self.state().repository.clone() else {
            return Vec::new();
        };
        let read = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                let prefix = opened.location.prefix.clone();
                super::paths::of_the_index(&repository, &prefix, MAX_PATHS)
            })
            .await;
        read.ok().and_then(Result::ok).unwrap_or_default()
    }

    /// The items of a list of a filter; `None` when it is not one.
    pub(crate) async fn log_items(&self, list: &str) -> Option<Result<Vec<PickItem>, ApiError>> {
        let filter = self.log.filter();
        // "All" is the first item, found by typing as the others.
        let all = |key: &str, command: &str, argument: &str| PickItem {
            pinned: false,
            ..item(
                Label::Message(Message::new(key)),
                command,
                (argument, String::new()),
            )
        };
        let all_of = |key: &str, branches: String| PickItem {
            icon: Some(Icon::Action(ActionIcon::Branch)),
            ..item(
                Label::Message(Message::new(key)),
                FILTER_BRANCH,
                ("branch", branches),
            )
        };
        Some(Ok(match list {
            LOG_BRANCHES => {
                let mut items = vec![
                    all("log.filter.all-branches", FILTER_BRANCH, "branch"),
                    select_item("log.filter.select-branches", SELECT_BRANCHES),
                    PickItem {
                        icon: Some(Icon::Action(ActionIcon::Branch)),
                        ..item(
                            Label::Message(Message::new(match filter.branch.as_deref() {
                                Some(HEAD) => "log.filter.head-chosen",
                                _ => "log.filter.head",
                            })),
                            FILTER_BRANCH,
                            ("branch", HEAD.to_owned()),
                        )
                    },
                ];
                // Without a repository the list has "all" only.
                if let Ok(refs) = self.read_now(crate::branch_tree::read).await {
                    let branches = self.with_favorites(refs);
                    let chosen = filter.branch.as_deref();
                    // The filter takes several names with a space between them (G32, G44).
                    let favorites = branches.favorites.iter().map(String::as_str);
                    let favorites = favorites.collect::<Vec<_>>().join(" ");
                    if !favorites.is_empty() {
                        items.push(all_of("log.filter.favorites", favorites));
                    }
                    let local = branches.local.iter().map(|branch| {
                        (
                            format!("{LOCAL}{}", branch.name),
                            branch.name.clone(),
                            "branches.local",
                        )
                    });
                    let remote = branches.remote.iter().map(|branch| {
                        let full = format!("{REMOTE}{}", branch.name);
                        (full, branch.name.clone(), "branches.remote")
                    });
                    for (full, name, group) in local.chain(remote) {
                        let label = match chosen == Some(full.as_str()) {
                            true => {
                                Label::Message(Message::new("log.filter.chosen").with("name", name))
                            }
                            false => Label::Data(name),
                        };
                        items.push(PickItem {
                            icon: Some(Icon::Action(ActionIcon::Branch)),
                            group_key: Some(group.into()),
                            ..item(label, FILTER_BRANCH, ("branch", full))
                        });
                    }
                }
                items
            }
            LOG_LOOK => {
                let look = self.log.look();
                let parts = Part::GROUPS.iter().flat_map(|group| group.iter().copied());
                let (shown, hidden): (Vec<Part>, Vec<Part>) = parts.partition(|it| look.has(*it));
                let of = |parts: Vec<Part>, group: &'static str| {
                    parts.into_iter().map(move |part| PickItem {
                        group_key: Some(group.into()),
                        ..select_item(part.name(), part.command())
                    })
                };
                let shown = of(shown, "log.look.shown");
                shown.chain(of(hidden, "log.look.hidden")).collect()
            }
            LOG_ROOTS => {
                let mut items = vec![all("log.filter.all-roots", FILTER_ROOT, "root")];
                items.extend(self.locations().iter().map(|location| {
                    let name = crate::roots::name(location);
                    let label = match filter.root.as_ref() == Some(&location.inside) {
                        true => {
                            Label::Message(Message::new("log.filter.chosen").with("name", name))
                        }
                        false => Label::Data(name),
                    };
                    PickItem {
                        detail: Some(location.inside.clone()).filter(|it| !it.is_empty()),
                        ..item(
                            label,
                            FILTER_ROOT,
                            ("root", format!("/{}", location.inside)),
                        )
                    }
                }));
                items
            }
            LOG_AUTHORS => {
                let mut items = vec![
                    all("log.filter.all-authors", FILTER_AUTHOR, "author"),
                    select_item("log.filter.select-users", SELECT_USERS),
                ];
                // "me", above the others: the name of the configuration of git (UI-26).
                if let Some(me) = self.me().await {
                    let mut chosen = filter.author.iter().flat_map(|all| select::values(all));
                    let chosen = chosen.any(|chosen| chosen == me);
                    let key = match chosen {
                        true => "log.filter.me-chosen",
                        false => "log.filter.me",
                    };
                    items.push(PickItem {
                        pinned: true,
                        ..item(
                            Label::Message(Message::new(key).with("name", me.clone())),
                            FILTER_AUTHOR,
                            ("author", me),
                        )
                    });
                }
                for author in self.log.authors() {
                    let mut chosen = filter.author.iter().flat_map(|all| select::values(all));
                    let label = match chosen.any(|chosen| chosen == author) {
                        true => Label::Message(
                            Message::new("log.filter.chosen").with("name", author.clone()),
                        ),
                        false => Label::Data(author.clone()),
                    };
                    items.push(item(label, FILTER_AUTHOR, ("author", author)));
                }
                items
            }
            // The last days of the reference, and Select…: two days or one (UI-26).
            LOG_DATES => {
                let mut items = vec![all("log.filter.all-dates", FILTER_DATE, "date")];
                let chosen = filter.date;
                for (key, shown, argument, date) in [
                    (
                        "log.filter.last-24-hours",
                        "log.filter.last-24-hours-chosen",
                        "24h",
                        DateFilter::Last24Hours,
                    ),
                    (
                        "log.filter.last-7-days",
                        "log.filter.last-7-days-chosen",
                        "7d",
                        DateFilter::Last7Days,
                    ),
                    (
                        "log.filter.last-30-days",
                        "log.filter.last-30-days-chosen",
                        "30d",
                        DateFilter::Last30Days,
                    ),
                ] {
                    let key = match chosen == Some(date) {
                        true => shown,
                        false => key,
                    };
                    let label = Label::Message(Message::new(key));
                    items.push(item(label, FILTER_DATE, ("date", argument.into())));
                }
                items.push(item(
                    Label::Message(Message::new("log.filter.select-dates")),
                    FILTER_DATE,
                    ("date", "select".into()),
                ));
                items
            }
            LOG_PATHS => {
                let mut items = vec![
                    all("log.filter.all-paths", FILTER_PATH, "path"),
                    select_item("log.filter.select-paths", SELECT_PATHS),
                ];
                for (path, directory) in self.paths().await {
                    let mut chosen = filter.path.iter().flat_map(|all| select::values(all));
                    let label = match chosen.any(|chosen| chosen == path) {
                        true => Label::Message(
                            Message::new("log.filter.chosen").with("name", path.clone()),
                        ),
                        false => Label::Data(path.clone()),
                    };
                    let icon = match directory {
                        true => Icon::Directory,
                        false => Icon::File(path.clone()),
                    };
                    items.push(PickItem {
                        icon: Some(icon),
                        ..item(label, FILTER_PATH, ("path", path))
                    });
                }
                items
            }
            _ => return None,
        }))
    }
}
