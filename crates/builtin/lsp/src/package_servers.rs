//! Biome and Oxlint of the project (L46, LG-101, LG-102, docs/decisions/0209): their packages have a language server, so each
//! is a client of the kind of [`crate::described`], a built-in plugin of its own, that runs the program of the nearest
//! `node_modules` through Node.js. It is there for a project that uses it: one with the package and with a
//! configuration above a file that is open, or, for Oxlint, which needs none, with its name in a `package.json`. Nobody is told of it
//! anywhere else, and no process starts. Programs of the project run only when it is trusted (SEC-2).
//!
//! What they find comes beside what ESLint and TypeScript say. Their quick fixes and the comments that turn a rule off are
//! theirs; the correction of the whole file is asked for by its own name, since they give it only then. Biome formats
//! too, before Prettier and TypeScript, as far as its configuration says.

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    Host, Plugin,
    documents::{Document, DocumentEdits, DocumentEvent},
    errors::ApiError,
    languages::{CodeAction, CodeActionKind, Feature},
    project::FileChange,
    settings::{Setting, SettingChoice},
    text::{Position, Range, TextEdit},
    values::{Value as SettingValue, ValueKind},
};

use crate::{
    Lsp,
    described::{self, Client},
    live,
    locate::{Origin, Program, directories_above, join},
    status::Shown,
};

/// The keys of the settings: whether it runs where a project uses it.
pub const BIOME: &str = "biome.run";
pub const OXLINT: &str = "oxlint.run";

/// The data of the actions that no server gave.
const WHOLE_FILE: &str = "file";
const IN_ORDER: &str = "in-order";

const CODE: [&str; 4] = [
    "javascript",
    "javascriptreact",
    "typescript",
    "typescriptreact",
];
const CODE_AND_DATA: [&str; 7] = [
    "javascript",
    "javascriptreact",
    "typescript",
    "typescriptreact",
    "json",
    "jsonc",
    "css",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Own {
    Biome,
    Oxlint,
}

impl Own {
    /// The id of the plugin.
    fn plugin(self) -> &'static str {
        match self {
            Self::Biome => "biome",
            Self::Oxlint => "oxlint",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Biome => "Biome",
            Self::Oxlint => "Oxlint",
        }
    }

    pub(crate) fn setting(self) -> &'static str {
        match self {
            Self::Biome => BIOME,
            Self::Oxlint => OXLINT,
        }
    }

    fn package(self) -> &'static str {
        match self {
            Self::Biome => "@biomejs/biome",
            Self::Oxlint => "oxlint",
        }
    }

    /// The name of its program in `bin` of its `package.json`, and the file when that does not say it.
    fn program(self) -> (&'static str, &'static str) {
        match self {
            Self::Biome => ("biome", "bin/biome"),
            Self::Oxlint => ("oxlint", "bin/oxlint"),
        }
    }

    /// What makes a server of the program. The one of Biome starts another process for itself, which ends with its last client.
    fn argument(self) -> &'static str {
        match self {
            Self::Biome => "lsp-proxy",
            Self::Oxlint => "--lsp",
        }
    }

    pub(crate) fn languages(self) -> &'static [&'static str] {
        match self {
            Self::Biome => &CODE_AND_DATA,
            Self::Oxlint => &CODE,
        }
    }

    fn features(self) -> Vec<Feature> {
        let mut features = vec![Feature::CodeActions, Feature::CodeActionPreviews];
        if self == Self::Biome {
            features.push(Feature::Formatting);
        }
        features
    }

    fn configurations(self) -> &'static [&'static str] {
        match self {
            Self::Biome => &["biome.json", "biome.jsonc", ".biome.json", ".biome.jsonc"],
            Self::Oxlint => &[
                ".oxlintrc.json",
                ".oxlintrc.jsonc",
                "oxlint.config.ts",
                "oxlint.config.mts",
            ],
        }
    }

    /// The first version whose program is a server, by its first two numbers.
    fn oldest(self) -> [u32; 2] {
        match self {
            Self::Biome => [1, 0],
            Self::Oxlint => [1, 29],
        }
    }

    /// The kind of the action that corrects the whole file.
    fn fix_all(self) -> &'static str {
        match self {
            Self::Biome => "source.fixAll.biome",
            Self::Oxlint => "source.fixAll.oxc",
        }
    }

    /// What the server asks for with `workspace/configuration`.
    pub(crate) fn settings(self) -> Option<Value> {
        match self {
            // The same rule as here: a file without a configuration above it is not of Biome.
            Self::Biome => Some(json!({"biome": {"requireConfiguration": true}})),
            Self::Oxlint => None,
        }
    }

    /// `initializationOptions`, for the root as `initialize` names it.
    pub(crate) fn options(self, root: &Value) -> Option<Value> {
        match self {
            Self::Biome => None,
            Self::Oxlint => Some(json!([{"workspaceUri": root, "options": {"run": "onType"}}])),
        }
    }
}

/// The client of Biome.
pub fn biome(host: Host) -> Plugin {
    plugin(host, Own::Biome)
}

/// The client of Oxlint.
pub fn oxlint(host: Host) -> Plugin {
    plugin(host, Own::Oxlint)
}

fn plugin(host: Host, own: Own) -> Plugin {
    let choice = |value: &str, title: &str| SettingChoice {
        value: SettingValue::Text(value.into()),
        title_key: title.into(),
    };
    let setting = Setting {
        key: own.setting().into(),
        kind: ValueKind::Text,
        default: SettingValue::Text(live::AUTOMATIC.into()),
        description_key: "settings.run".into(),
        choices: vec![
            choice(live::AUTOMATIC, "choices.automatic"),
            choice(live::OFF, "choices.off"),
        ],
        // Whether a program of the project runs: only a person says it (docs/decisions/0102, 0209).
        program: true,
    };
    described::client(
        host,
        Client {
            plugin: own.plugin(),
            title: own.title(),
            texts: include_str!("../locales/package_server.toml"),
            own,
            features: own.features(),
            setting,
        },
    )
}

/// What the client keeps about the project.
#[derive(Default)]
pub(crate) struct Kept {
    /// A document was opened since the last look whether the project uses it.
    pub(crate) is_opened: bool,
    /// The person was told that the package is too old.
    is_told: bool,
    /// The configuration leaves the order of the imports to Biome.
    sorts_imports: bool,
}

/// The package of the project for a file that is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    /// The program, absolute, and as the tooltip shows it.
    script: String,
    shown: String,
    version: String,
    /// The text of the nearest configuration.
    configuration: String,
}

pub(crate) enum Look {
    /// The project does not use it.
    Nothing,
    TooOld(String),
    Found(Found),
}

impl Lsp {
    /// Which package the server is of; `None`: it is TypeScript or one that a plugin describes.
    pub(crate) fn own(&self) -> Option<Own> {
        self.described().and_then(|server| server.own())
    }

    /// Looks for the package above the open documents, the one in front first. Only reads: nothing of it runs.
    pub(crate) async fn look_for(&self, own: Own) -> Look {
        self.state().package.is_opened = false;
        if !self.host.project.is_trusted() {
            return Look::Nothing;
        }
        let active = self.host.documents.active().map(|active| active.path);
        let open = self.host.documents.open_documents().into_iter();
        let is_of_it = |document: &Document| {
            let path = &document.path;
            let is_of_the_project = !path.starts_with('/') && !path.contains("node_modules/");
            is_of_the_project && self.serves(&document.language)
        };
        let mut open: Vec<Document> = open.filter(is_of_it).collect();
        open.sort_by_key(|document| Some(&document.path) != active.as_ref());
        for document in open {
            let Some(found) = self.of_a_file(own, &document.path).await else {
                continue;
            };
            if is_older(&found.version, own.oldest()) {
                return Look::TooOld(found.version);
            }
            self.state().package.sorts_imports = sorts_imports(&found.configuration);
            return Look::Found(found);
        }
        Look::Nothing
    }

    async fn of_a_file(&self, own: Own, path: &str) -> Option<Found> {
        // Most projects have none of these packages, so this is asked first.
        let folder = self.package(own.package(), path, None).await?;
        let configuration = self.configuration_of(own, path).await?;
        let read = |path: String| self.host.documents.read(path);
        let package = read(format!("{folder}/package.json")).await.ok()?;
        let package: Value = serde_json::from_str(&package).ok()?;
        let (name, otherwise) = own.program();
        let bin = &package["bin"];
        let program = bin.as_str().or_else(|| bin[name].as_str());
        let program = program.unwrap_or(otherwise).trim_start_matches("./");
        let script = format!("{folder}/{program}");
        let root = format!("{}/", self.host.project.root().await);
        Some(Found {
            shown: script.strip_prefix(&root).unwrap_or(&script).to_owned(),
            script,
            version: package["version"].as_str().unwrap_or_default().to_owned(),
            configuration,
        })
    }

    /// The text of the nearest configuration above a file. Oxlint works without one, so a `package.json` that names it says
    /// too that the project uses it.
    async fn configuration_of(&self, own: Own, path: &str) -> Option<String> {
        for directory in directories_above(path) {
            for name in own.configurations() {
                if let Ok(text) = self.host.documents.read(join(directory, name)).await {
                    return Some(text);
                }
            }
            if own == Own::Oxlint
                && let Ok(text) = self
                    .host
                    .documents
                    .read(join(directory, "package.json"))
                    .await
                && names(&text, own.package())
            {
                return Some(String::new());
            }
        }
        None
    }

    /// The program of the package, for the conversation.
    pub(crate) async fn package_program(&self, own: Own) -> Result<Option<Program>, ApiError> {
        match self.look_for(own).await {
            Look::Found(found) => Ok(Some(Program::new(
                self.node(),
                vec![found.script, own.argument().into()],
                found.version,
                Origin::Project(found.shown),
            ))),
            Look::Nothing => {
                self.show(Shown::Nothing)?;
                Ok(None)
            }
            Look::TooOld(version) => {
                self.tell_too_old(own, &version)?;
                Ok(None)
            }
        }
    }

    /// Once for a project: the item of the status bar says it from then on.
    pub(crate) fn tell_too_old(&self, own: Own, version: &str) -> Result<(), ApiError> {
        if std::mem::replace(&mut self.state().package.is_told, true) {
            return self.show(Shown::Missing);
        }
        let [major, minor] = own.oldest();
        let title = own.title();
        self.tell_cannot_start(&ApiError {
            code: "lsp.too-old".into(),
            place: format!("plugin {}, package {}", own.plugin(), own.package()),
            message: format!("{title} {version} is not a language server yet, {major}.{minor} is"),
            expected: format!("{title} {major}.{minor} or newer"),
            fix: format!("update the package {} of the project", own.package()),
            source: None,
        })
    }

    /// Whether the client leaves an event out: the project does not use the package, and only a document that opens may
    /// say something else.
    pub(crate) fn is_idle(&self, event: &DocumentEvent) -> bool {
        if self.own().is_none() {
            return false;
        }
        let mut state = self.state();
        match event {
            DocumentEvent::Opened(_) => {
                state.package.is_opened = true;
                false
            }
            _ => !state.is_talking,
        }
    }

    /// A configuration or the package itself is another one: the project may use it now, or a newer one.
    pub(crate) fn package_changed(&self, changes: &[FileChange]) -> Result<(), ApiError> {
        let Some(own) = self.own() else {
            return Ok(());
        };
        let installed = format!("node_modules/{}/package.json", own.package());
        let name = |change: &FileChange| {
            let path = change.path.as_str();
            path.rsplit_once('/')
                .map_or(path, |(_, name)| name)
                .to_owned()
        };
        let is_another = changes
            .iter()
            .any(|change| change.path.ends_with(&installed));
        let may_be_used = changes.iter().map(name);
        let may_be_used = may_be_used
            .into_iter()
            .any(|name| name == "package.json" || own.configurations().contains(&name.as_str()));
        let is_running = self.state().process.is_some();
        match (is_another || may_be_used, is_running) {
            (true, false) if self.wants_server() => {
                self.state().package.is_opened = true;
                self.talk()
            }
            (true, true) if is_another => self.restart(),
            _ => Ok(()),
        }
    }

    /// The person turned it on or off.
    pub(crate) fn package_switched(&self) -> Result<(), ApiError> {
        self.state().failures = 0;
        self.restart()
    }

    /// Nothing of what it said is true any more: it does not run.
    pub(crate) fn take_back_the_problems(&self) {
        let said = std::mem::take(&mut self.state().diagnostics);
        for path in said.into_keys() {
            self.forget_own(&path);
            let provider = self.ids.provider.clone();
            let publish = &self.host.diagnostics;
            let _ = publish.publish(provider, path, None, Vec::new());
        }
    }

    pub(crate) async fn package_actions(
        &self,
        own: Own,
        document: Document,
        at: Range,
        kind: Option<CodeActionKind>,
    ) -> Result<Vec<CodeAction>, ApiError> {
        // The project does not use it, or it is starting: the others answer.
        if self.state().ready.is_none() {
            return Ok(Vec::new());
        }
        if kind == Some(CodeActionKind::Source) {
            return Ok(vec![fix_the_file(own, true)]);
        }
        let sorts = own == Own::Biome && self.state().package.sorts_imports;
        if kind == Some(CodeActionKind::OrganizeImports) && !sorts {
            return Ok(Vec::new());
        }
        let has_problems = {
            let state = self.state();
            let said = state.diagnostics.get(&document.path);
            said.is_some_and(|(_, items)| !items.is_empty())
        };
        let mut actions = self.actions_at(document, at, kind).await?;
        match kind {
            // Its order is the order: TypeScript has another one.
            Some(CodeActionKind::OrganizeImports) if actions.is_empty() => {
                actions.push(CodeAction {
                    title: format!("{}: The imports are in order", own.title()),
                    kind: CodeActionKind::OrganizeImports,
                    preferred: true,
                    data: IN_ORDER.into(),
                });
            }
            None if has_problems => actions.push(fix_the_file(own, false)),
            _ => {}
        }
        Ok(actions)
    }

    /// The edits of an action of [`Lsp::package_actions`]; `None`: the server gave the action itself.
    pub(crate) async fn package_action(
        &self,
        own: Own,
        document: &Document,
        data: &str,
    ) -> Option<Result<Vec<DocumentEdits>, ApiError>> {
        match data {
            IN_ORDER => Some(Ok(Vec::new())),
            WHOLE_FILE => Some(self.fixed_by_the_package(own, document).await),
            _ => None,
        }
    }

    async fn fixed_by_the_package(
        &self,
        own: Own,
        document: &Document,
    ) -> Result<Vec<DocumentEdits>, ApiError> {
        let start = Range::at(Position::new(0, 0));
        let found = self.actions_of(document.clone(), start, Some(own.fix_all()), false);
        let Some(all) = found.await?.into_iter().next() else {
            return Ok(Vec::new());
        };
        self.resolve_action(document.clone(), all.data).await
    }

    /// The formatting of Biome; `None`: another one formats the file.
    pub(crate) async fn package_format(
        &self,
        document: Document,
        part: Option<Range>,
    ) -> Result<Option<Vec<TextEdit>>, ApiError> {
        let is_used = {
            let state = self.state();
            state.is_talking && state.shown != Shown::Nothing
        };
        // While it starts it is waited for: another one would write the file in another style.
        if !is_used || self.server(false).await.is_err() || !self.can("documentFormattingProvider")
        {
            return Ok(None);
        }
        match self.format_of(document, part).await {
            Err(error) if error.code == "lsp.not-running" => Ok(None),
            // The configuration leaves the file out, or its text is not whole: nobody formats it in another style.
            Err(error) if error.code == "lsp.server-error" => Ok(Some(Vec::new())),
            answer => answer,
        }
    }
}

fn fix_the_file(own: Own, is_preferred: bool) -> CodeAction {
    CodeAction {
        title: format!("{}: Fix current file", own.title()),
        kind: CodeActionKind::Source,
        preferred: is_preferred,
        data: WHOLE_FILE.into(),
    }
}

/// Whether a `package.json` names a package among the ones it needs.
fn names(package: &str, name: &str) -> bool {
    let Ok(package) = serde_json::from_str::<Value>(package) else {
        return false;
    };
    let mut lists = ["dependencies", "devDependencies"].into_iter();
    lists.any(|list| package[list].get(name).is_some())
}

/// Whether a version is before the one with these first two numbers; one that says nothing is new enough.
fn is_older(version: &str, oldest: [u32; 2]) -> bool {
    let mut numbers = version.split(['.', '-', '+']).map(str::parse::<u32>);
    let (Some(Ok(major)), Some(Ok(minor))) = (numbers.next(), numbers.next()) else {
        return false;
    };
    [major, minor] < oldest
}

/// Whether a configuration of Biome leaves the order of the imports to it, as it does without a word: of the version 1
/// (`organizeImports`) and of the later ones (`assist`).
fn sorts_imports(configuration: &str) -> bool {
    let words: String = configuration.split_whitespace().collect();
    let turned_off = [
        "\"organizeImports\":\"off\"",
        "\"organizeImports\":{\"enabled\":false",
        "\"organizeImports\":{\"level\":\"off\"",
        "\"assist\":{\"enabled\":false",
    ];
    !turned_off.iter().any(|off| words.contains(off))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L46: Oxlint has a language server since 1.29.
    #[test]
    fn l46_a_version_is_new_enough() {
        for (version, is_old) in [
            ("1.28.0", true),
            ("0.16.11", true),
            ("1.29.0", false),
            ("1.99.0-beta.1", false),
            ("2.0.0", false),
            ("", false),
        ] {
            assert_eq!(is_older(version, [1, 29]), is_old, "{version}");
        }
        assert!(!is_older("2.6.12", Own::Biome.oldest()));
    }

    #[test]
    fn l46_a_package_that_is_needed() {
        let package = r#"{"devDependencies": {"oxlint": "^1.40.0"}, "scripts": {"lint": "biome"}}"#;
        assert!(names(package, "oxlint"));
        assert!(!names(package, "biome"));
        assert!(!names("{", "oxlint"));
    }

    /// L46: Biome puts the imports in order unless its configuration says otherwise, in the words of each version.
    #[test]
    fn l46_whose_order_the_imports_have() {
        for (configuration, sorts) in [
            ("{}", true),
            (
                r#"{"assist": {"actions": {"source": {"organizeImports": "on"}}}}"#,
                true,
            ),
            (
                r#"{"assist": {"actions": {"source": {"organizeImports": "off"}}}}"#,
                false,
            ),
            (r#"{"assist": { "enabled": false }}"#, false),
            (
                "{\n  \"organizeImports\": {\n    \"enabled\": false\n  }\n}",
                false,
            ),
            (r#"{"organizeImports": {"enabled": true}}"#, true),
        ] {
            assert_eq!(sorts_imports(configuration), sorts, "{configuration}");
        }
    }
}
