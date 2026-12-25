//! The list Language Services over the item of the status bar (L17, LG-006, LG-098, NV-169, NV-189,
//! docs/decisions/0209): TypeScript, ESLint and Prettier of the file in front with their versions, what is wrong with
//! them, their restart, their configuration and their page of the settings. A trouble of ESLint or of Prettier shows at
//! the item itself.

use serde_json::Value;
use webcyclone_plugin_api::{
    BoxFuture,
    commands::Argument,
    errors::ApiError,
    pick_list_handler::PickListHandler,
    pick_lists::{PickAnchor, PickItem},
    search::CommandTarget,
    settings_handler::SettingsHandler,
    texts::{Label, Message},
    values::Value as SettingValue,
};

use crate::{
    Lsp, RESTART, STATUS, live, prettier, project_errors,
    status::{Shown, shorten},
};

/// The command and the list have one name.
pub const SERVICES: &str = "lsp.services";
/// Starts the process of ESLint and Prettier anew.
pub const RESTART_CHECKS: &str = "lsp.restart-checks";
/// The commands of the core.
const OPEN_SETTINGS: &str = "ui.open-settings";
const PAGE: &str = "page";
const OPEN_FILE: &str = "editor.open-file";
const PATH: &str = "path";

/// What a tool of the project said last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tool {
    pub(crate) version: Option<String>,
    /// The file of its configuration, absolute.
    config: Option<String>,
    /// Why it did not answer.
    failed: Option<String>,
}

#[derive(Default)]
pub(crate) struct Tools {
    eslint: Tool,
    prettier: Tool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Name {
    Eslint,
    Prettier,
}

impl Name {
    pub(crate) const ALL: [Self; 2] = [Self::Eslint, Self::Prettier];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Eslint => "ESLint",
            Self::Prettier => "Prettier",
        }
    }

    /// The name of its package, and of its page in the settings.
    fn package(self) -> &'static str {
        match self {
            Self::Eslint => "eslint",
            Self::Prettier => "prettier",
        }
    }

    /// The settings: whether it runs, and its package.
    fn settings(self) -> (&'static str, &'static str) {
        match self {
            Self::Eslint => (live::ESLINT, live::PACKAGE),
            Self::Prettier => (prettier::WHEN, prettier::PACKAGE),
        }
    }
}

impl Tools {
    fn of(&mut self, name: Name) -> &mut Tool {
        match name {
            Name::Eslint => &mut self.eslint,
            Name::Prettier => &mut self.prettier,
        }
    }

    /// The trouble that the item shows.
    pub(crate) fn trouble(&self) -> Option<(Name, &str)> {
        let eslint = self.eslint.failed.as_deref().map(|why| (Name::Eslint, why));
        let of_prettier = || self.prettier.failed.as_deref();
        eslint.or_else(|| of_prettier().map(|why| (Name::Prettier, why)))
    }

    /// Whether the project uses any of them.
    pub(crate) fn is_any(&self) -> bool {
        [&self.eslint, &self.prettier]
            .into_iter()
            .any(|tool| *tool != Tool::default())
    }
}

impl Lsp {
    /// Remembers an answer of the service, or why there is none.
    pub(crate) fn heard_of(&self, name: Name, answer: Result<&Value, &str>) {
        let is_other = {
            let mut state = self.state();
            let before = (state.tools.is_any(), state.tools.trouble().map(owned));
            let tool = state.tools.of(name);
            match answer {
                Ok(answer) => {
                    let text = |key: &str| answer[key].as_str().map(str::to_owned);
                    *tool = Tool {
                        version: text("version").or_else(|| tool.version.take()),
                        config: text("config"),
                        failed: None,
                    };
                }
                Err(why) => tool.failed = Some(why.to_owned()),
            }
            before != (state.tools.is_any(), state.tools.trouble().map(owned))
        };
        if is_other {
            let _ = self.draw_the_status();
        }
    }

    /// The person wants the process anew, or another setting makes the last answers old.
    pub(crate) fn restart_the_checks(&self) -> Result<(), ApiError> {
        self.restart_the_service();
        self.state().tools = Tools::default();
        self.draw_the_status()?;
        self.check_everything();
        Ok(())
    }

    pub(crate) fn show_the_services(&self) -> Result<(), ApiError> {
        let over = PickAnchor::StatusItem(STATUS.into());
        self.host.pick_lists.show(SERVICES.into(), None, over)
    }

    async fn services(&self) -> Vec<PickItem> {
        let mut items = self.typescript();
        let active = self.host.documents.active();
        let path = active.map(|active| active.path).unwrap_or_default();
        for name in Name::ALL {
            items.extend(self.tool(name, &path).await);
        }
        items
    }

    fn typescript(&self) -> Vec<PickItem> {
        let (shown, version, has_failed) = {
            let state = self.state();
            let version = state.ready.as_ref().map(|ready| ready.version.clone());
            (state.shown.clone(), version, state.failures > 0)
        };
        if shown == Shown::Nothing {
            return Vec::new();
        }
        let group = "services.typescript";
        let restart = match version.filter(|version| !version.is_empty()) {
            Some(version) => Message::new("services.restart-version").with("version", version),
            None => Message::new("services.restart"),
        };
        let mut restart = item(group, restart, RESTART, Vec::new());
        restart.detail = has_failed
            .then(|| self.reason())
            .filter(|it| !it.is_empty());
        let check = Message::new("commands.check-project");
        vec![
            restart,
            item(group, check, project_errors::CHECK, Vec::new()),
            settings(group, "typescript", shown == Shown::Off),
        ]
    }

    /// Nothing about a tool that the project does not have.
    async fn tool(&self, name: Name, path: &str) -> Vec<PickItem> {
        let (when, own) = name.settings();
        let is_off = self.text_setting(when).as_deref() == Some(live::OFF);
        let package = self.package(name.package(), path, own).await;
        let tool = self.state().tools.of(name).clone();
        let Some(package) = package else {
            return Vec::new();
        };
        let group = match name {
            Name::Eslint => "services.eslint",
            Name::Prettier => "services.prettier",
        };
        let mut items = Vec::new();
        let root = self.host.project.root().await;
        let in_project = |path: &str| {
            let inside = path.strip_prefix(root.as_str())?.strip_prefix('/')?;
            Some(inside.to_owned())
        };
        let config = tool.config.as_deref().and_then(in_project);
        let open = |config: &String| vec![Argument::new(PATH, config.clone())];
        if let Some(why) = &tool.failed {
            let why = Message::new("services.failed").with("reason", shorten(why));
            // The configuration is what a person corrects then.
            items.push(match &config {
                Some(config) => item(group, why, OPEN_FILE, open(config)),
                None => item(group, why, RESTART_CHECKS, Vec::new()),
            });
        }
        if !is_off && self.host.project.is_trusted() {
            let version = match tool.version {
                Some(version) => Some(version),
                None => self.version_of(&package).await,
            };
            let restart = match version {
                Some(version) => Message::new("services.restart-version").with("version", version),
                None => Message::new("services.restart"),
            };
            let mut restart = item(group, restart, RESTART_CHECKS, Vec::new());
            restart.detail = Some(in_project(&package).unwrap_or(package));
            items.push(restart);
        }
        if let Some(config) = &config {
            let name = config.rsplit('/').next().unwrap_or(config);
            let words = Message::new("services.open").with("file", name);
            let mut row = item(group, words, OPEN_FILE, open(config));
            row.detail = Some(config.clone()).filter(|config| config != name);
            items.push(row);
        }
        items.push(settings(group, name.package(), is_off));
        items
    }

    /// The version of a package that nobody has loaded yet.
    async fn version_of(&self, package: &str) -> Option<String> {
        let file = format!("{package}/package.json");
        let text = self.host.documents.read(file).await.ok()?;
        let package: Value = serde_json::from_str(&text).ok()?;
        package["version"].as_str().map(str::to_owned)
    }
}

fn owned((name, why): (Name, &str)) -> (Name, String) {
    (name, why.to_owned())
}

fn item(group: &str, words: Message, command: &str, arguments: Vec<Argument>) -> PickItem {
    PickItem {
        label: Label::Message(words),
        detail: None,
        icon: None,
        group_key: Some(group.into()),
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments,
        },
    }
}

fn settings(group: &str, page: &str, is_off: bool) -> PickItem {
    let page = vec![Argument::new(PAGE, page)];
    let words = match is_off {
        true => "services.settings-off",
        false => "services.settings",
    };
    item(group, Message::new(words), OPEN_SETTINGS, page)
}

impl PickListHandler for Lsp {
    fn items(
        &self,
        list: String,
        _context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            match list == SERVICES {
                true => Ok(self.services().await),
                false => Err(self.unexpected(&list)),
            }
        })
    }
}

impl SettingsHandler for Lsp {
    /// Another setting of ESLint or of Prettier is one from now on, not after the next letter.
    fn changed(&self, key: String, _value: SettingValue) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let of_eslint = [
                live::ESLINT,
                live::PACKAGE,
                live::CONFIG,
                live::FILES,
                live::SEVERITY,
            ];
            let of_both = [prettier::NODE, prettier::WHEN, prettier::PACKAGE];
            if of_eslint.contains(&key.as_str()) {
                self.eslint_is_another();
            }
            if of_both.contains(&key.as_str()) || of_eslint[..3].contains(&key.as_str()) {
                self.restart_the_checks()?;
            }
            Ok(())
        })
    }
}
