//! The commands of the window Merge Requests (G27, docs/decisions/0200).
//!
//! - `git.reviews-toggle` shows and hides the window, `git.reviews-refresh` asks the server again.
//! - The lists of the filters: `git.reviews-choose-state`, `-author`, `-assignee`, `-reviewer`, `-label`; a row of them runs
//!   `git.reviews-filter` with what is filtered by and the value; `git.reviews-clear-filters` takes all of them off.
//! - The quick filters: `git.reviews-to-review`, `git.reviews-assigned`, `git.reviews-own`.
//! - `git.review-browse` opens the page of the selected row, `git.review-copy-url` copies its address.
//! - `git.review-accounts` lists the accounts of the person (GT-181): a row runs `git.review-use-account`, which makes one
//!   the first for its server; `git.review-log-in` shows the fields of a login over the list, `git.review-make-token` opens
//!   the page of the server where a token is made, `git.review-log-out` forgets the account and its token.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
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
    gitlab, http,
    model::{Label, Mine, Person, Stage},
    said,
    server::Trouble,
};
use crate::{Git, diff::commands::no_views};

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
const VALUE: &str = "value";
const SERVER: &str = "server";
const LOGIN: &str = "login";

/// What the commands of the window ask for.
const IN_THE_WINDOW: &str = "tool-window == git.merge-requests";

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
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let there = Some(IN_THE_WINDOW);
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
            actions: vec![action(REFRESH, ActionIcon::Refresh)],
        }
        .into(),
        command(TOGGLE, "commands.reviews-toggle", None),
        command(REFRESH, "commands.reviews-refresh", there),
        command(FOCUS_SEARCH, "commands.reviews-focus-search", there),
        command(CLEAR, "commands.reviews-clear-filters", there),
        command(BROWSE, "commands.review-browse", there),
        command(COPY_ADDRESS, "commands.review-copy-url", there),
        command(ACCOUNTS, "commands.review-accounts", there),
        command(LOG_IN, "commands.review-log-in", there),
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
        match command {
            TOGGLE => return Some(self.host.tool_windows.toggle(WINDOW.into())),
            REFRESH => self.reviews.reload(),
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
            FOCUS_SEARCH => {
                return Some(match &self.main_thread {
                    Some(window) => window.run(command.to_owned(), arguments.to_vec()).await,
                    None => Err(no_views(command)),
                });
            }
            // Without a selected row there is nothing to open.
            BROWSE => {
                let Some(review) = self.reviews.selected() else {
                    return Some(Ok(()));
                };
                self.opened_review(&review.project, review.number, review.updated);
                return Some(self.host.system.open_url(review.address).await);
            }
            COPY_ADDRESS => {
                let Some(review) = self.reviews.selected() else {
                    return Some(Ok(()));
                };
                return Some(self.host.clipboard.write_text(review.address).await);
            }
            ACCOUNTS => return Some(show(ACCOUNTS_LIST)),
            LOG_IN => self.reviews.ask_to_log_in(),
            LOG_OUT => return Some(self.log_out().await),
            USE_ACCOUNT => {
                let server = text(arguments, SERVER).unwrap_or_default();
                let login = text(arguments, LOGIN).unwrap_or_default();
                let used = self.accounts.make_first(&server, &login);
                self.reviews.place_changed();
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

    /// The rows of a list of a filter; `None`: it is not one of them.
    pub(crate) async fn review_items(&self, list: &str) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list == ACCOUNTS_LIST {
            return Some(Ok(self.account_items()));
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
        }
        Ok(())
    }

    async fn people_of_the_project(&self) -> Result<Vec<Person>, Trouble> {
        let (server, project) = self.server_of_the_project().await?;
        gitlab::people(&server, &project.path).await
    }

    async fn labels_of_the_project(&self) -> Result<Vec<Label>, Trouble> {
        let (server, project) = self.server_of_the_project().await?;
        gitlab::labels(&server, &project.path).await
    }
}
