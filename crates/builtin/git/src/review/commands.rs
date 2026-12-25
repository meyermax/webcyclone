//! The commands of the window Merge Requests (G27, docs/decisions/0200).
//!
//! - `git.reviews-toggle` shows and hides the window, `git.reviews-refresh` asks the server again.
//! - The lists of the filters: `git.reviews-choose-state`, `-author`, `-assignee`, `-reviewer`, `-label`; a row of them runs
//!   `git.reviews-filter` with what is filtered by and the value; `git.reviews-clear-filters` takes all of them off.
//! - The quick filters: `git.reviews-to-review`, `git.reviews-assigned`, `git.reviews-own`.
//! - `git.review-open` shows the page of a merge request in a tab (G28): the one of the selected row, or of a `number`.
//!   `git.review-open-current` shows the one of the current branch.
//! - Of the selected row or of the page in front: `git.review-browse` opens it in the browser, `git.review-copy-url` copies
//!   its address, `git.review-checkout` fetches its branch and checks it out, `git.review-show-in-log` shows it in the log.
//! - On the page only: `git.review-approve` and `git.review-take-approval-back`, `git.review-merge`, `git.review-rebase`,
//!   `git.review-close`, `git.review-reopen`, `git.review-post`; `git.review-open-pipeline`, `git.review-toggle-viewed`;
//!   `git.review-choose-commit` lists the commits, a row runs `git.review-show-commit`; `git.review-request` lists the
//!   people, a row runs `git.review-toggle-reviewer`; `git.review-myself`, `git.review-ask-again`,
//!   `git.review-resolve-conflicts`.
//! - `git.review-accounts` lists the accounts of the person (GT-181): a row runs `git.review-use-account`, which makes one
//!   the first for its server; `git.review-log-in` shows the fields of a login over the list, `git.review-make-token` opens
//!   the page of the server where a token is made, `git.review-log-out` forgets the account and its token.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    dialogs::TextPrompt,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    native_views::EditorView,
    pick_lists::{PickAnchor, PickItem, PickList},
    processes::Process,
    search::CommandTarget,
    texts::{Label as Shown, Message},
    tool_windows::{ContentKind, Dock, NativeContent, ToolWindow, WindowAction},
    values::{Value, ValueKind},
};

use super::{
    Place, Project,
    accounts::page_of_tokens,
    branch::{ReviewBranch, Then},
    either, http,
    model::{Label, Mine, Person, Stage},
    said,
    server::Trouble,
};
use crate::{Git, diff::commands::no_views, operations::Operation};

/// The tool window and its view.
pub const WINDOW: &str = "git.merge-requests";
pub const TOGGLE: &str = "git.reviews-toggle";
pub const REFRESH: &str = "git.reviews-refresh";
pub const FOCUS_SEARCH: &str = "git.reviews-focus-search";
pub const CLEAR: &str = "git.reviews-clear-filters";
/// What a row of a list of a filter runs.
pub const FILTER: &str = "git.reviews-filter";
pub const BROWSE: &str = "git.review-browse";
pub const COPY_ADDRESS: &str = "git.review-copy-url";
pub const CHECKOUT: &str = "git.review-checkout";
pub const SHOW_IN_LOG: &str = "git.review-show-in-log";
/// The page of a merge request: the `editor-view` and its factory, whose key is the number.
pub const PAGE: &str = "git.review";
pub const OPEN: &str = "git.review-open";
/// The page of the merge request of the current branch, whose number is in the status bar.
pub const OPEN_CURRENT: &str = "git.review-open-current";
pub const APPROVE: &str = "git.review-approve";
pub const TAKE_APPROVAL_BACK: &str = "git.review-take-approval-back";
/// Shows the fields of the merge; a button there merges.
pub const MERGE: &str = "git.review-merge";
pub const REBASE: &str = "git.review-rebase";
pub const CLOSE: &str = "git.review-close";
pub const REOPEN: &str = "git.review-reopen";
/// Takes the mark of a draft off.
pub const POST: &str = "git.review-post";
pub const OPEN_PIPELINE: &str = "git.review-open-pipeline";
/// Opens the page of the issue of Jira that was pressed.
pub const OPEN_ISSUE: &str = "git.review-open-issue";
pub const TOGGLE_VIEWED: &str = "git.review-toggle-viewed";
pub const CHOOSE_COMMIT: &str = "git.review-choose-commit";
/// What a row of the commits runs; without a `commit` all the files are shown.
pub const SHOW_COMMIT: &str = "git.review-show-commit";
const COMMITS: &str = "git.review-commits";
/// Lists the people of the project; a row makes one a reviewer, or none any more.
pub const REQUEST: &str = "git.review-request";
pub const TOGGLE_REVIEWER: &str = "git.review-toggle-reviewer";
const REVIEWERS: &str = "git.review-reviewers";
/// What the conditions of the keys of the files of the page ask for.
pub const FILES_KEY: &str = "git-review-files";
/// The person becomes a reviewer themself.
pub const REVIEW_MYSELF: &str = "git.review-myself";
/// The tab of a new merge request (G30): the `editor-view` and its factory; its only tab has an empty key.
pub const NEW: &str = "git.review-new";
/// Shows the tab, and a button there creates.
pub const CREATE: &str = "git.review-create";
pub const CREATE_NOW: &str = "git.review-create-now";
/// What a row of its lists runs: which list, the value, and how it is shown.
pub const NEW_SET: &str = "git.review-new-set";
pub const WHAT: &str = "what";
pub const TITLE: &str = "title";
/// Begins a comment about the whole merge request, and sends all the drafts (G29).
pub const WRITE: &str = "git.review-comment";
pub const SEND_DRAFTS: &str = "git.review-send-drafts";
/// Asks for the path of a file; the answer runs the second one, which gives the file to the project on the server.
pub const ATTACH: &str = "git.review-attach";
pub const ATTACH_FILE: &str = "git.review-attach-file";
const ATTACH_PROMPT: &str = "git.review-attach-path";
/// What a prompt gives its command.
pub const TEXT: &str = "text";
/// Asks a reviewer who said something to look again.
pub const ASK_AGAIN: &str = "git.review-ask-again";
/// Begins the words of a review that asks for changes (G54).
pub const ASK_FOR_CHANGES: &str = "git.review-ask-for-changes";
/// Checks the branch out and merges the target into it: the conflicts are resolved in the window of the conflicts.
pub const RESOLVE: &str = "git.review-resolve-conflicts";
pub const LOG_IN: &str = "git.review-log-in";
pub const LOG_OUT: &str = "git.review-log-out";
pub const MAKE_TOKEN: &str = "git.review-make-token";
/// Shows the accounts, and their list.
pub const ACCOUNTS: &str = "git.review-accounts";
const ACCOUNTS_LIST: &str = "git.review-accounts-list";
/// What a row of the accounts runs.
pub const USE_ACCOUNT: &str = "git.review-use-account";

/// The parameters of [`FILTER`] and of [`USE_ACCOUNT`].
const BY: &str = "by";
pub const VALUE: &str = "value";
const SERVER: &str = "server";
pub const LOGIN: &str = "login";
/// The parameters of [`OPEN`] and of [`SHOW_COMMIT`].
const NUMBER: &str = "number";
pub const COMMIT: &str = "commit";
/// The id of a person on the server.
pub const PERSON: &str = "person";

/// What the commands of the window ask for, the ones of the page, and the ones of both.
const IN_THE_WINDOW: &str = "tool-window == git.merge-requests";
const ON_THE_PAGE: &str = "view == git.review";
const ON_A_NEW_ONE: &str = "view == git.review-new";
const IN_EITHER: &str = "tool-window == git.merge-requests || view == git.review";

/// What a view does on the main thread, or first says which merge request it is about.
const OF_THE_VIEW: [&str; 30] = [
    FOCUS_SEARCH,
    REFRESH,
    BROWSE,
    COPY_ADDRESS,
    CHECKOUT,
    SHOW_IN_LOG,
    OPEN,
    APPROVE,
    TAKE_APPROVAL_BACK,
    MERGE,
    REBASE,
    CLOSE,
    REOPEN,
    POST,
    OPEN_PIPELINE,
    TOGGLE_VIEWED,
    CHOOSE_COMMIT,
    SHOW_COMMIT,
    REQUEST,
    TOGGLE_REVIEWER,
    REVIEW_MYSELF,
    ASK_AGAIN,
    RESOLVE,
    WRITE,
    SEND_DRAFTS,
    ATTACH,
    ATTACH_FILE,
    CREATE_NOW,
    NEW_SET,
    ASK_FOR_CHANGES,
];

/// The lists of the tab of a new merge request (G30).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Source,
    Target,
    Assignees,
    Reviewers,
    Labels,
    Template,
}

impl Choice {
    pub const ALL: [Self; 6] = [
        Self::Source,
        Self::Target,
        Self::Assignees,
        Self::Reviewers,
        Self::Labels,
        Self::Template,
    ];

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.id() == id)
    }

    /// In the argument of [`NEW_SET`].
    pub fn id(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Target => "target",
            Self::Assignees => "assignees",
            Self::Reviewers => "reviewers",
            Self::Labels => "labels",
            Self::Template => "template",
        }
    }

    /// The command that shows the list, which has its id too.
    pub fn choose(self) -> &'static str {
        match self {
            Self::Source => "git.review-new-source",
            Self::Target => "git.review-new-target",
            Self::Assignees => "git.review-new-assignees",
            Self::Reviewers => "git.review-new-reviewers",
            Self::Labels => "git.review-new-labels",
            Self::Template => "git.review-new-template",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Source => "review.source",
            Self::Target => "review.target",
            Self::Assignees => "review.assignees",
            Self::Reviewers => "review.reviewers",
            Self::Labels => "review.labels",
            Self::Template => "review.template",
        }
    }

    fn command_title(self) -> &'static str {
        match self {
            Self::Source => "commands.review-new-source",
            Self::Target => "commands.review-new-target",
            Self::Assignees => "commands.review-new-assignees",
            Self::Reviewers => "commands.review-new-reviewers",
            Self::Labels => "commands.review-new-labels",
            Self::Template => "commands.review-new-template",
        }
    }
}

/// What the list is filtered by with a list of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    State,
    Author,
    Assignee,
    Reviewer,
    Label,
}

impl By {
    pub const ALL: [Self; 5] = [
        Self::State,
        Self::Author,
        Self::Assignee,
        Self::Reviewer,
        Self::Label,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::State => "state",
            Self::Author => "author",
            Self::Assignee => "assignee",
            Self::Reviewer => "reviewer",
            Self::Label => "label",
        }
    }

    /// The command that shows its list, the list, and the titles of the two: the keys of the resources stand here whole.
    pub fn choose(self) -> &'static str {
        match self {
            Self::State => "git.reviews-choose-state",
            Self::Author => "git.reviews-choose-author",
            Self::Assignee => "git.reviews-choose-assignee",
            Self::Reviewer => "git.reviews-choose-reviewer",
            Self::Label => "git.reviews-choose-label",
        }
    }

    fn list(self) -> &'static str {
        match self {
            Self::State => "git.reviews-states",
            Self::Author => "git.reviews-authors",
            Self::Assignee => "git.reviews-assignees",
            Self::Reviewer => "git.reviews-reviewers",
            Self::Label => "git.reviews-labels",
        }
    }

    fn command_title(self) -> &'static str {
        match self {
            Self::State => "commands.reviews-choose-state",
            Self::Author => "commands.reviews-choose-author",
            Self::Assignee => "commands.reviews-choose-assignee",
            Self::Reviewer => "commands.reviews-choose-reviewer",
            Self::Label => "commands.reviews-choose-label",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::State => "reviews.by-state",
            Self::Author => "reviews.by-author",
            Self::Assignee => "reviews.by-assignee",
            Self::Reviewer => "reviews.by-reviewer",
            Self::Label => "reviews.by-label",
        }
    }
}

/// The command of a quick filter and its title, which its button has.
pub fn of_mine(mine: Mine) -> (&'static str, &'static str) {
    match mine {
        Mine::ToReview => ("git.reviews-to-review", "commands.reviews-to-review"),
        Mine::Assigned => ("git.reviews-assigned", "commands.reviews-assigned"),
        Mine::Own => ("git.reviews-own", "commands.reviews-own"),
    }
}

/// The words for a stage, and its id in the argument of [`FILTER`].
pub fn of_stage(stage: Option<Stage>) -> (&'static str, &'static str) {
    match stage {
        Some(Stage::Open) => ("reviews.open", "open"),
        Some(Stage::Merged) => ("reviews.merged", "merged"),
        Some(Stage::Closed) => ("reviews.closed", "closed"),
        None => ("reviews.any-state", ""),
    }
}

/// A person in the arguments of a command: both hostings have what they know them by.
fn arguments_of(person: &Person) -> Vec<Argument> {
    vec![
        Argument::new(PERSON, person.id.to_string()),
        Argument::new(LOGIN, person.login.clone()),
        Argument::new(TITLE, person.name.clone()),
    ]
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: Vec::new(),
        }
        .into()
    };
    let of_a_row = |id: &str, title: &str, parameters: [&str; 2]| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: parameters
                .map(|name| Parameter {
                    name: name.into(),
                    kind: ValueKind::Text,
                    required: true,
                })
                .into(),
        }
        .into()
    };
    let with_one = |id: &str, title: &str, condition: Option<&str>, name: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: vec![Parameter {
                name: name.into(),
                kind: ValueKind::Text,
                required: false,
            }],
        }
        .into()
    };
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let (there, on_the_page) = (Some(IN_THE_WINDOW), Some(ON_THE_PAGE));
    let mut contributions = vec![
        Process {
            id: http::PROCESS.into(),
        }
        .into(),
        ToolWindow {
            id: WINDOW.into(),
            title_key: "tool_windows.merge-requests".into(),
            location: Dock::Left,
            icon: Some(Icon::Action(ActionIcon::Branch)),
            toggle_command: TOGGLE.into(),
            content: ContentKind::Native(NativeContent { key_context: None }),
            open_at_start: false,
            actions: vec![
                action(CREATE, ActionIcon::Add),
                action(REFRESH, ActionIcon::Refresh),
            ],
        }
        .into(),
        command(TOGGLE, "commands.reviews-toggle", None),
        command(REFRESH, "commands.reviews-refresh", Some(IN_EITHER)),
        command(FOCUS_SEARCH, "commands.reviews-focus-search", there),
        command(CLEAR, "commands.reviews-clear-filters", there),
        command(BROWSE, "commands.review-browse", Some(IN_EITHER)),
        command(COPY_ADDRESS, "commands.review-copy-url", Some(IN_EITHER)),
        command(CHECKOUT, "commands.review-checkout", Some(IN_EITHER)),
        command(SHOW_IN_LOG, "commands.review-show-in-log", Some(IN_EITHER)),
        EditorView { id: PAGE.into() }.into(),
        with_one(OPEN, "commands.review-open", there, NUMBER),
        command(OPEN_CURRENT, "commands.review-open-current", None),
        command(APPROVE, "commands.review-approve", on_the_page),
        command(
            TAKE_APPROVAL_BACK,
            "commands.review-take-approval-back",
            on_the_page,
        ),
        command(MERGE, "commands.review-merge", on_the_page),
        command(REBASE, "commands.review-rebase", on_the_page),
        command(CLOSE, "commands.review-close", on_the_page),
        command(REOPEN, "commands.review-reopen", on_the_page),
        command(POST, "commands.review-post", on_the_page),
        command(OPEN_PIPELINE, "commands.review-open-pipeline", on_the_page),
        command(OPEN_ISSUE, "commands.review-open-issue", on_the_page),
        command(TOGGLE_VIEWED, "commands.review-toggle-viewed", on_the_page),
        command(CHOOSE_COMMIT, "commands.review-choose-commit", on_the_page),
        with_one(
            SHOW_COMMIT,
            "commands.review-show-commit",
            on_the_page,
            COMMIT,
        ),
        PickList {
            id: COMMITS.into(),
            title_key: "review.commits".into(),
            placeholder_key: None,
        }
        .into(),
        command(REQUEST, "commands.review-request", on_the_page),
        Command {
            id: TOGGLE_REVIEWER.into(),
            title_key: "commands.review-toggle-reviewer".into(),
            condition: on_the_page.map(str::to_owned),
            parameters: [PERSON, LOGIN, TITLE]
                .map(|name| Parameter {
                    name: name.into(),
                    kind: ValueKind::Text,
                    required: false,
                })
                .into(),
        }
        .into(),
        PickList {
            id: REVIEWERS.into(),
            title_key: "review.reviewers".into(),
            placeholder_key: None,
        }
        .into(),
        command(REVIEW_MYSELF, "commands.review-myself", on_the_page),
        with_one(ASK_AGAIN, "commands.review-ask-again", on_the_page, PERSON),
        command(RESOLVE, "commands.review-resolve-conflicts", on_the_page),
        command(WRITE, "commands.review-comment", on_the_page),
        command(
            ASK_FOR_CHANGES,
            "commands.review-ask-for-changes",
            on_the_page,
        ),
        command(SEND_DRAFTS, "commands.review-send-drafts", on_the_page),
        command(ATTACH, "commands.review-attach", on_the_page),
        with_one(ATTACH_FILE, "commands.review-attach-file", None, TEXT),
        TextPrompt {
            id: ATTACH_PROMPT.into(),
            title_key: "review.attach-title".into(),
            placeholder_key: Some("review.attach-placeholder".into()),
            command: ATTACH_FILE.into(),
        }
        .into(),
        command(ACCOUNTS, "commands.review-accounts", there),
        command(LOG_IN, "commands.review-log-in", None),
        command(LOG_OUT, "commands.review-log-out", there),
        command(MAKE_TOKEN, "commands.review-make-token", there),
        of_a_row(FILTER, "commands.reviews-filter", [BY, VALUE]),
        of_a_row(USE_ACCOUNT, "commands.review-use-account", [SERVER, LOGIN]),
        PickList {
            id: ACCOUNTS_LIST.into(),
            title_key: "reviews.accounts".into(),
            placeholder_key: None,
        }
        .into(),
    ];
    let on_a_new_one = Some(ON_A_NEW_ONE);
    contributions.extend([
        EditorView { id: NEW.into() }.into(),
        command(CREATE, "commands.review-create", None),
        command(CREATE_NOW, "commands.review-create-now", on_a_new_one),
        Command {
            id: NEW_SET.into(),
            title_key: "commands.review-new-set".into(),
            condition: None,
            parameters: [WHAT, VALUE, TITLE, LOGIN]
                .map(|name| Parameter {
                    name: name.into(),
                    kind: ValueKind::Text,
                    required: false,
                })
                .into(),
        }
        .into(),
    ]);
    for choice in Choice::ALL {
        contributions.push(command(
            choice.choose(),
            choice.command_title(),
            on_a_new_one,
        ));
        contributions.push(
            PickList {
                id: choice.choose().into(),
                title_key: choice.title().into(),
                placeholder_key: None,
            }
            .into(),
        );
    }
    for mine in Mine::ALL {
        let (id, title) = of_mine(mine);
        contributions.push(command(id, title, there));
    }
    for by in By::ALL {
        contributions.push(command(by.choose(), by.command_title(), there));
        contributions.push(
            PickList {
                id: by.list().into(),
                title_key: by.title().into(),
                placeholder_key: None,
            }
            .into(),
        );
    }
    contributions.extend(super::current::contributions());
    contributions.extend(super::mode::contributions());
    contributions.extend(super::notes::contributions());
    contributions
}

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

impl Git {
    /// Runs a command of the window Merge Requests; `None`: it is not one of them.
    pub(crate) async fn review_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let show = |list: &str| {
            let lists = &self.host.pick_lists;
            lists.show(list.into(), None, PickAnchor::Center)
        };
        if let Some(by) = By::ALL.into_iter().find(|by| by.choose() == command) {
            return Some(show(by.list()));
        }
        let mut quick = Mine::ALL.into_iter();
        if let Some(mine) = quick.find(|mine| of_mine(*mine).0 == command) {
            self.reviews.toggle(mine);
            return Some(Ok(()));
        }
        if command == OPEN
            && let Some(number) = text(arguments, NUMBER)
        {
            return Some(self.open_page(&number));
        }
        if let Some(done) = self.mode_command(command).await {
            return Some(done);
        }
        let choice = Choice::ALL.into_iter().find(|one| one.choose() == command);
        if OF_THE_VIEW.contains(&command) || choice.is_some() {
            let Some(window) = &self.main_thread else {
                return Some(Err(no_views(command)));
            };
            let ran = window.run(command.to_owned(), arguments.to_vec()).await;
            return Some(match ran {
                Ok(()) => self.after_the_view(command).await,
                Err(error) => Err(error),
            });
        }
        match command {
            TOGGLE => return Some(self.host.tool_windows.toggle(WINDOW.into())),
            CREATE => return Some(self.begin_to_create()),
            super::notes::SEND => return Some(self.send_the_notes().await),
            OPEN_ISSUE => {
                return Some(match self.reviews.take_the_page() {
                    Some(address) => self.host.system.open_url(address).await,
                    None => Ok(()),
                });
            }
            OPEN_CURRENT => {
                return Some(match self.reviews.of_the_branch() {
                    Some(number) => self.open_page(&number.to_string()),
                    None => Ok(()),
                });
            }
            CLEAR => self
                .reviews
                .set_filter(|filter| *filter = Default::default()),
            FILTER => {
                let value = text(arguments, VALUE).filter(|value| !value.is_empty());
                let by = text(arguments, BY).unwrap_or_default();
                let by = By::ALL.into_iter().find(|one| one.id() == by);
                self.reviews.set_filter(|filter| match by {
                    Some(By::State) => {
                        let mut stages = Stage::ALL.into_iter();
                        let id = value.as_deref();
                        filter.stage = stages.find(|stage| Some(of_stage(Some(*stage)).1) == id);
                    }
                    Some(By::Author) => filter.author = value,
                    Some(By::Assignee) => filter.assignee = value,
                    Some(By::Reviewer) => filter.reviewer = value,
                    Some(By::Label) => filter.label = value,
                    None => {}
                });
            }
            ACCOUNTS => return Some(show(ACCOUNTS_LIST)),
            LOG_IN => {
                self.reviews.ask_to_log_in();
                return Some(self.host.tool_windows.show(WINDOW.into(), true));
            }
            LOG_OUT => return Some(self.log_out().await),
            USE_ACCOUNT => {
                let server = text(arguments, SERVER).unwrap_or_default();
                let login = text(arguments, LOGIN).unwrap_or_default();
                let used = self.accounts.make_first(&server, &login);
                self.reviews.place_changed();
                self.look_for_the_review(true);
                return Some(used);
            }
            MAKE_TOKEN => {
                let page = match self.place_of_the_reviews().await {
                    Ok(Place::LoggedOut { kind, address }) => page_of_tokens(kind, &address),
                    Ok(Place::LoggedIn(Project { account, .. })) => {
                        page_of_tokens(account.kind, &account.address)
                    }
                    _ => return Some(Ok(())),
                };
                return Some(self.host.system.open_url(page).await);
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    /// The rest of a command, once the view with the focus said what it is about. Without a merge request there is nothing
    /// to do.
    async fn after_the_view(&self, command: &str) -> Result<(), ApiError> {
        if let Some(choice) = Choice::ALL.into_iter().find(|one| one.choose() == command) {
            let lists = &self.host.pick_lists;
            return lists.show(choice.choose().into(), None, PickAnchor::Center);
        }
        match command {
            CHOOSE_COMMIT => {
                let lists = &self.host.pick_lists;
                return lists.show(COMMITS.into(), None, PickAnchor::Center);
            }
            REQUEST => {
                let lists = &self.host.pick_lists;
                return lists.show(REVIEWERS.into(), None, PickAnchor::Center);
            }
            ATTACH => {
                let dialogs = &self.host.dialogs;
                return dialogs.ask_text(ATTACH_PROMPT.into(), String::new(), None, Vec::new());
            }
            OPEN_PIPELINE => {
                return match self.reviews.take_the_page() {
                    Some(address) => self.host.system.open_url(address).await,
                    None => Ok(()),
                };
            }
            _ => {}
        }
        let Some(review) = self.reviews.selected() else {
            return Ok(());
        };
        let branch = |then| Operation::Review(Box::new(ReviewBranch::new(&review, then)));
        match command {
            OPEN => self.open_page(&review.number.to_string()),
            BROWSE => {
                self.opened_review(&review.project, review.number, review.updated);
                self.host.system.open_url(review.address).await
            }
            COPY_ADDRESS => self.host.clipboard.write_text(review.address).await,
            CHECKOUT => self.enqueue(branch(Then::Checkout)),
            SHOW_IN_LOG => self.enqueue(branch(Then::ShowInLog)),
            RESOLVE => self.enqueue(branch(Then::MergeTarget)),
            _ => Ok(()),
        }
    }

    /// Shows the tab of a merge request; what is no number opens nothing.
    pub(super) fn open_page(&self, number: &str) -> Result<(), ApiError> {
        match number.trim_start_matches(['!', '#']).parse::<u64>() {
            Ok(number) => {
                let views = &self.host.native_views;
                views.open(PAGE.into(), number.to_string(), true)
            }
            Err(_) => Ok(()),
        }
    }

    /// The commits that the page in front offers, after all of them together.
    fn commit_items(&self) -> Vec<PickItem> {
        let item = |label: Shown, detail: Option<String>, commit: &str| PickItem {
            label,
            detail,
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: SHOW_COMMIT.into(),
                arguments: vec![Argument::new(COMMIT, commit.to_owned())],
            },
        };
        let all = item(Shown::Message(Message::new("review.all-commits")), None, "");
        let commits = self.reviews.offered().commits.into_iter();
        let commits = commits.map(|commit| {
            let short: String = commit.id.chars().take(8).collect();
            let detail = format!("{}  {short}", commit.author);
            item(Shown::Data(commit.subject), Some(detail), &commit.id)
        });
        std::iter::once(all).chain(commits).collect()
    }

    /// The people of the project; the ones who are reviewers are first and say so.
    async fn reviewer_items(&self) -> Vec<PickItem> {
        let now = self.reviews.offered().reviewers;
        let item =
            |label: Shown, detail: Option<String>, command: &str, person: Option<&Person>| {
                let arguments = person.map(arguments_of).unwrap_or_default();
                PickItem {
                    label,
                    detail,
                    icon: None,
                    group_key: None,
                    pinned: false,
                    command: CommandTarget {
                        command: command.into(),
                        arguments,
                    },
                }
            };
        let of = |person: &Person, is_there: bool| {
            let detail = match is_there {
                true => format!("✓ {}", person.login),
                false => person.login.clone(),
            };
            let label = Shown::Data(person.shown().to_owned());
            item(label, Some(detail), TOGGLE_REVIEWER, Some(person))
        };
        let mut rows: Vec<PickItem> = now.iter().map(|person| of(person, true)).collect();
        match self.people_of_the_project().await {
            Ok(people) => {
                let others = people.iter();
                let others = others.filter(|one| now.iter().all(|known| known.id != one.id));
                rows.extend(others.map(|person| of(person, false)));
            }
            // Why the server did not say it, in the place of the rows; a press asks again.
            Err(trouble) => rows.push(item(Shown::Message(said(&trouble)), None, REQUEST, None)),
        }
        rows
    }

    /// The rows of a list of a filter; `None`: it is not one of them.
    pub(crate) async fn review_items(&self, list: &str) -> Option<Result<Vec<PickItem>, ApiError>> {
        match list {
            ACCOUNTS_LIST => return Some(Ok(self.account_items())),
            COMMITS => return Some(Ok(self.commit_items())),
            REVIEWERS => return Some(Ok(self.reviewer_items().await)),
            _ => {}
        }
        if let Some(choice) = Choice::ALL.into_iter().find(|one| one.choose() == list) {
            return Some(Ok(self.items_for_a_new_one(choice).await));
        }
        let by = By::ALL.into_iter().find(|by| by.list() == list)?;
        let row = |label: Shown, detail: Option<String>, value: &str| PickItem {
            label,
            detail,
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: FILTER.into(),
                arguments: vec![
                    Argument::new(BY, by.id().to_owned()),
                    Argument::new(VALUE, value.to_owned()),
                ],
            },
        };
        if by == By::State {
            let stages = Stage::ALL.map(Some).into_iter().chain([None]);
            let rows = stages.map(|stage| {
                let (key, id) = of_stage(stage);
                row(Shown::Message(Message::new(key)), None, id)
            });
            return Some(Ok(rows.collect()));
        }
        let mut rows = vec![row(
            Shown::Message(Message::new("reviews.anyone")),
            None,
            "",
        )];
        let found = match by {
            By::Label => self.labels_of_the_project().await.map(|labels| {
                let labels = labels.into_iter();
                rows[0].label = Shown::Message(Message::new("reviews.any-label"));
                rows.extend(
                    labels.map(|label| row(Shown::Data(label.name.clone()), None, &label.name)),
                );
            }),
            _ => self.people_of_the_project().await.map(|people| {
                let people = people.into_iter();
                rows.extend(people.map(|person| {
                    let shown = Shown::Data(person.shown().to_owned());
                    row(shown, Some(person.login.clone()), &person.login)
                }));
            }),
        };
        if let Err(trouble) = found {
            // Why the server did not say it, in the place of the rows; a press asks again.
            let mut why = row(Shown::Message(said(&trouble)), None, "");
            why.command = CommandTarget {
                command: by.choose().into(),
                arguments: Vec::new(),
            };
            rows.push(why);
        }
        Some(Ok(rows))
    }

    /// The rows of a list of the tab of a new merge request; the chosen ones say so.
    async fn items_for_a_new_one(&self, choice: Choice) -> Vec<PickItem> {
        let now = self.reviews.offered().new;
        let item = |shown: &str, detail: String, value: &str, is_chosen: bool| {
            // Of a person it is the login, which GitHub knows them by.
            let login = Argument::new(LOGIN, detail.clone());
            let detail = match is_chosen {
                true => format!("✓ {detail}"),
                false => detail,
            };
            let argument = |name: &str, value: &str| Argument::new(name, value.to_owned());
            PickItem {
                label: Shown::Data(shown.to_owned()),
                detail: (!detail.is_empty()).then_some(detail),
                icon: None,
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: NEW_SET.into(),
                    arguments: vec![
                        argument(WHAT, choice.id()),
                        argument(VALUE, value),
                        argument(TITLE, shown),
                        login,
                    ],
                },
            }
        };
        let plain = |name: &String, chosen: &str| item(name, String::new(), name, name == chosen);
        let rows = match choice {
            Choice::Source | Choice::Target => {
                let Ok(branches) = self.read_branches().await else {
                    return Vec::new();
                };
                let names: Vec<String> = match choice {
                    Choice::Source => {
                        let local = branches.local.into_iter();
                        local.map(|branch| branch.name).collect()
                    }
                    _ => {
                        let mut names: Vec<String> = Vec::new();
                        // `origin/HEAD` is another name of the main one.
                        for branch in branches.remote {
                            if branch.branch != "HEAD" && !names.contains(&branch.branch) {
                                names.push(branch.branch);
                            }
                        }
                        names
                    }
                };
                let chosen = match choice {
                    Choice::Source => &now.source,
                    _ => &now.target,
                };
                return names.iter().map(|name| plain(name, chosen)).collect();
            }
            Choice::Assignees | Choice::Reviewers => {
                let chosen = match choice {
                    Choice::Assignees => &now.assignees,
                    _ => &now.reviewers,
                };
                self.people_of_the_project().await.map(|people| {
                    let rows = people.iter().map(|person| {
                        let is_chosen = chosen.iter().any(|one| one.id == person.id);
                        let id = person.id.to_string();
                        item(person.shown(), person.login.clone(), &id, is_chosen)
                    });
                    rows.collect::<Vec<_>>()
                })
            }
            Choice::Labels => self.labels_of_the_project().await.map(|labels| {
                let rows = labels.iter().map(|label| {
                    let is_chosen = now.labels.contains(&label.name);
                    item(&label.name, String::new(), &label.name, is_chosen)
                });
                rows.collect()
            }),
            Choice::Template => self
                .templates_of_the_project()
                .await
                .map(|names| names.iter().map(|name| plain(name, "")).collect()),
        };
        rows.unwrap_or_else(|trouble| {
            // Why the server did not say it, in the place of the rows; a press asks again.
            let mut why = item("", String::new(), "", false);
            why.label = Shown::Message(said(&trouble));
            why.command = CommandTarget {
                command: choice.choose().into(),
                arguments: Vec::new(),
            };
            vec![why]
        })
    }

    async fn templates_of_the_project(&self) -> Result<Vec<String>, Trouble> {
        let (server, project) = self.server_of_the_project().await?;
        either::templates(&server, &project.path).await
    }

    /// The accounts, the ones that are used first, and what is done with them.
    fn account_items(&self) -> Vec<PickItem> {
        let accounts = self.accounts.all().into_iter();
        let accounts = accounts.map(|account| PickItem {
            label: Shown::Data(account.person.shown().to_owned()),
            detail: Some(account.address.clone()),
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: USE_ACCOUNT.into(),
                arguments: vec![
                    Argument::new(SERVER, account.address),
                    Argument::new(LOGIN, account.person.login),
                ],
            },
        });
        let action = |command: &str, title: &str| PickItem {
            label: Shown::Message(Message::new(title)),
            detail: None,
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: command.into(),
                arguments: Vec::new(),
            },
        };
        let actions = [
            action(LOG_IN, "reviews.log-in-another"),
            action(LOG_OUT, "commands.review-log-out"),
        ];
        accounts.chain(actions).collect()
    }

    async fn log_out(&self) -> Result<(), ApiError> {
        if let Ok(Place::LoggedIn(project)) = self.place_of_the_reviews().await {
            self.accounts.forget(&project.account).await?;
            self.reviews.place_changed();
            self.look_for_the_review(true);
        }
        Ok(())
    }

    async fn people_of_the_project(&self) -> Result<Vec<Person>, Trouble> {
        let (server, project) = self.server_of_the_project().await?;
        either::people(&server, &project.path).await
    }

    async fn labels_of_the_project(&self) -> Result<Vec<Label>, Trouble> {
        let (server, project) = self.server_of_the_project().await?;
        either::labels(&server, &project.path).await
    }
}
