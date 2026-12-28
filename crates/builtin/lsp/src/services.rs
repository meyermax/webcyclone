//! The list Language Services over the item of the status bar (L17, LG-006, LG-098, NV-169, NV-189,
//! docs/decisions/0209): TypeScript and the checkers and formatters of the file in front with their versions, what is wrong with
//! them, their restart, their configuration and their page of the settings. A trouble of one of them shows at
//! the item itself.

use std::collections::BTreeMap;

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
    Lsp, RESTART, STATUS,
    checkers::{Keys, Tool},
    live, prettier, project_errors,
    status::{CHOOSE_A_SERVER, Shown, shorten},
    style,
};

/// The command and the list have one name.
pub const SERVICES: &str = "lsp.services";
/// Starts the process of the checkers and Prettier anew.
pub const RESTART_CHECKS: &str = "lsp.restart-checks";
/// The commands of the core.
const OPEN_SETTINGS: &str = "ui.open-settings";
const PAGE: &str = "page";
const OPEN_FILE: &str = "editor.open-file";
const PATH: &str = "path";

/// What a tool of the project said last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Said {
    version: Option<String>,
    /// The file of its configuration, absolute.
    config: Option<String>,
    /// Why it did not answer.
    failed: Option<String>,
}

#[derive(Default)]
pub(crate) struct Tools(BTreeMap<Tool, Said>);

impl Tools {
    /// The trouble that the item shows.
    pub(crate) fn trouble(&self) -> Option<(Tool, &str)> {
        let mut said = self.0.iter();
        said.find_map(|(tool, said)| Some((*tool, said.failed.as_deref()?)))
    }

    /// Whether the project uses any of them.
    pub(crate) fn is_any(&self) -> bool {
        !self.0.is_empty()
    }
}

impl Lsp {
    /// Remembers an answer of the service, or why there is none.
    pub(crate) fn heard_of(&self, tool: Tool, answer: Result<&Value, &str>) {
        let is_other = {
            let mut state = self.state();
            let before = (state.tools.is_any(), state.tools.trouble().map(owned));
            let said = state.tools.0.entry(tool).or_default();
            match answer {
                Ok(answer) => {
                    let text = |key: &str| answer[key].as_str().map(str::to_owned);
                    *said = Said {
                        version: text("version").or_else(|| said.version.take()),
                        config: text("config"),
                        failed: None,
                    };
                }
                Err(why) => said.failed = Some(why.to_owned()),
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
        for tool in Tool::ALL {
            items.extend(self.items_of(tool, &path).await);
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
        let mut items = vec![
            restart,
            item(group, check, project_errors::CHECK, Vec::new()),
        ];
        // A plugin has a server for TypeScript too.
        if self.answering().beside {
            let choose = Message::new("services.who-answers");
            items.push(item(group, choose, CHOOSE_A_SERVER, Vec::new()));
        }
        items.push(settings(group, "typescript", shown == Shown::Off));
        items
    }

    /// Nothing about a tool that the project does not have, or that it has for another one, as ESLint is for Standard.
    async fn items_of(&self, tool: Tool, path: &str) -> Vec<PickItem> {
        let keys = tool.keys();
        let is_off = self.text_setting(keys.when).as_deref() == Some(live::OFF);
        let package = self.package(tool.package(), path, keys.package).await;
        let said = self.state().tools.0.get(&tool).cloned();
        let is_old = keys.config.is_none() && tool != Tool::Prettier;
        let (Some(package), true) = (package, !is_old || said.is_some()) else {
            return Vec::new();
        };
        let said = said.unwrap_or_default();
        let group = tool.group();
        let mut items = Vec::new();
        let root = self.host.project.root().await;
        let in_project = |path: &str| {
            let inside = path.strip_prefix(root.as_str())?.strip_prefix('/')?;
            Some(inside.to_owned())
        };
        let config = said.config.as_deref().and_then(in_project);
        let open = |config: &String| vec![Argument::new(PATH, config.clone())];
        if let Some(why) = &said.failed {
            let why = Message::new("services.failed").with("reason", shorten(why));
            // The configuration is what a person corrects then.
            items.push(match &config {
                Some(config) => item(group, why, OPEN_FILE, open(config)),
                None => item(group, why, RESTART_CHECKS, Vec::new()),
            });
        }
        if !is_off && self.host.project.is_trusted() {
            let version = match said.version {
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
        if tool == Tool::Eslint && !is_off && config.is_some() {
            let words = Message::new("services.take-code-style");
            items.push(item(group, words, style::TAKE, Vec::new()));
        }
        items.push(settings(group, keys.page, is_off));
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

fn owned((tool, why): (Tool, &str)) -> (Tool, String) {
    (tool, why.to_owned())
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
            let key = key.as_str();
            if self.own().is_some() {
                return self.package_switched();
            }
            if [crate::WHICH, crate::PACKAGE_FOLDER].contains(&key) {
                self.place_everything().await?;
            }
            let is_of = |tool: &Tool| {
                let Keys {
                    when,
                    package,
                    config,
                    files,
                    ..
                } = tool.keys();
                [Some(when), package, config, files].contains(&Some(key))
            };
            let tool = Tool::ALL.into_iter().find(is_of);
            let is_of_files = tool.is_some_and(|tool| tool.keys().files == Some(key));
            if (tool.is_some() && !is_of_files) || key == prettier::NODE {
                // What the tools said before is of other programs.
                self.restart_the_checks()?;
            } else if (is_of_files && tool != Some(Tool::Prettier)) || key == live::SEVERITY {
                self.check_everything();
            }
            Ok(())
        })
    }
}
