//! ESLint of the project while a person types (L6, LG-090, LG-091, LG-093, NV-110, docs/decisions/0209): every open document
//! is looked at after a pause by the [`crate::service`], with the package and the configuration that are the nearest to
//! its file. What it finds goes where the problems of an inspection go ([`crate::eslint`]), for the text of its version.
//! A project without ESLint, or without a configuration of it, has none: nobody is told of it. Stylelint looks at the
//! style sheets the same way, and where there is no ESLint, the linters of the time before it (L46, [`Tool`]).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    future::poll_fn,
    task::{Poll, Waker},
};

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    diagnostics::{Diagnostic, Severity},
    documents::{Document, DocumentEdits, DocumentEvent},
    errors::ApiError,
    languages::{CodeAction, CodeActionKind},
    project::FileChange,
    text::{Position, Range},
    values::Value as SettingValue,
};

use crate::{
    Lsp,
    checkers::{Tool, is_of_styles},
    eslint::{self, Problem},
    prettier,
};

pub(crate) const TASK: &str = "lsp.eslint-live";

/// The settings: whether ESLint looks at the open files, its package and its configuration when they are not the nearest
/// ones, which files, and how strong its problems are.
pub const ESLINT: &str = "lsp.eslint";
pub const AUTOMATIC: &str = "automatic";
pub const OFF: &str = "off";
pub const PACKAGE: &str = "lsp.eslint-package";
pub const CONFIG: &str = "lsp.eslint-config";
pub const FILES: &str = "lsp.eslint-files";
pub const SEVERITY: &str = "lsp.eslint-severity";
pub const STYLELINT: &str = "lsp.stylelint";
pub const STYLELINT_PACKAGE: &str = "lsp.stylelint-package";
pub const STYLELINT_CONFIG: &str = "lsp.stylelint-config";
pub const STYLELINT_FILES: &str = "lsp.stylelint-files";
/// Standard, TSLint and JSHint, of a project without ESLint.
pub const OLD_LINTERS: &str = "lsp.old-linters";
pub const OF_THE_RULE: &str = "rule";
pub const ALWAYS_WARNING: &str = "warning";

/// The setting of the window: what works by itself while a person types waits (U57).
const POWER_SAVE: &str = "ui.power-save";
/// How long nothing is typed before ESLint is asked, in milliseconds.
const PAUSE: u32 = 350;
/// The files whose change is another configuration.
const CONFIGURATIONS: [&str; 9] = [
    "eslint.config.",
    ".eslintrc",
    ".eslintignore",
    ".prettier",
    "prettier.config.",
    ".stylelint",
    "stylelint.config.",
    "tslint.json",
    ".jshint",
];

/// The data of the actions that are not about one problem.
const WHOLE_FILE: &str = "file";
const ABOUT: &str = "about:";

#[derive(Default)]
pub(crate) struct Live {
    /// The documents to look at.
    wanted: BTreeSet<String>,
    /// The wishes, counted.
    wishes: u64,
    waker: Option<Waker>,
    is_running: bool,
    /// The version of the text that the problems of a document are of.
    pub(crate) versions: BTreeMap<String, u32>,
    /// Who found them.
    tools: BTreeMap<String, Tool>,
    /// Where a rule is described, by its name.
    urls: HashMap<String, String>,
}

impl Live {
    /// Whose problems a document has: of an inspection they are the ones of ESLint.
    pub(crate) fn checker_of(&self, path: &str) -> &'static str {
        let tool = self.tools.get(path).copied();
        tool.unwrap_or(Tool::Eslint).title()
    }
}

impl Lsp {
    pub(crate) fn text_setting(&self, key: &str) -> Option<String> {
        match self.host.settings.get(key.into()) {
            Ok(SettingValue::Text(text)) => {
                Some(text.trim().to_owned()).filter(|it| !it.is_empty())
            }
            _ => None,
        }
    }

    fn is_live(&self) -> bool {
        self.described().is_none() && self.host.project.is_trusted()
    }

    /// The checkers that may look at a file, the first one first.
    fn checkers_of(&self, path: &str, language: &str) -> Vec<Tool> {
        // The declarations of others have no style of the project.
        if !self.is_live() || path.contains("node_modules/") {
            return Vec::new();
        }
        let is_wanted = |tool: &Tool| {
            let keys = tool.keys();
            self.text_setting(keys.when).as_deref() != Some(OFF)
                && keys.files.is_none_or(|files| self.is_among(files, path))
        };
        let checkers = Tool::of(language).iter().copied();
        checkers.filter(is_wanted).collect()
    }

    /// Whether ESLint looks at an open document by itself: an inspection says nothing about it then.
    pub(crate) fn is_looked_at(&self, path: &str) -> bool {
        self.state().live.versions.contains_key(path)
    }

    /// Whether an event is of a style sheet: only the checkers look at it, TypeScript does not know it.
    pub(crate) fn takes(&self, event: &DocumentEvent) -> bool {
        if self.described().is_some() {
            return false;
        }
        let language = |path: &String| self.host.documents.language_of(path.clone());
        let (path, language) = match event {
            DocumentEvent::Opened(document)
            | DocumentEvent::Saved(document)
            | DocumentEvent::IndentationChanged(document) => {
                (&document.path, document.language.clone())
            }
            DocumentEvent::Changed(change) => (&change.path, language(&change.path)),
            DocumentEvent::Closed(path) => (path, language(path)),
            DocumentEvent::SelectionChanged(_) | DocumentEvent::Lost => return false,
        };
        if !is_of_styles(&language) {
            return false;
        }
        match event {
            DocumentEvent::Opened(_) => self.check_soon([path.clone()]),
            DocumentEvent::Changed(_) if !self.saves_power() => self.check_soon([path.clone()]),
            DocumentEvent::Saved(_) if self.saves_power() => self.check_soon([path.clone()]),
            DocumentEvent::Closed(path) => self.forget_the_check(path),
            _ => {}
        }
        true
    }

    /// Whether the person wants the linters to wait for a save: Power Save Mode of the window (U57).
    pub(crate) fn saves_power(&self) -> bool {
        self.host.settings.get(POWER_SAVE.into()) == Ok(SettingValue::Boolean(true))
    }

    /// A document was opened or changed: its checker looks at it after a pause.
    pub(crate) fn check_soon(&self, paths: impl IntoIterator<Item = String>) {
        if !self.is_live() {
            return;
        }
        let starts = {
            let live = &mut self.state().live;
            live.wanted.extend(paths);
            if live.wanted.is_empty() {
                return;
            }
            live.wishes += 1;
            if let Some(waker) = live.waker.take() {
                waker.wake();
            }
            !std::mem::replace(&mut live.is_running, true)
        };
        if starts && self.host.background.start(TASK.into()).is_err() {
            self.state().live.is_running = false;
        }
    }

    /// Everything that is open is looked at again: the configuration is another one, or the project is trusted now.
    pub(crate) fn check_everything(&self) {
        let open = self.host.documents.open_documents().into_iter();
        let open = open.filter(|document| !Tool::of(&document.language).is_empty());
        self.check_soon(open.map(|document| document.path));
    }

    /// Files were written, some of them may be a configuration or the package itself.
    pub(crate) fn checks_changed(&self, changes: &[FileChange]) {
        let is_of_them = |change: &FileChange| {
            let name = change.path.rsplit('/').next().unwrap_or_default();
            name == "package.json" || CONFIGURATIONS.iter().any(|start| name.starts_with(start))
        };
        if changes.iter().any(is_of_them) {
            self.restart_the_service();
            self.check_everything();
        }
    }

    pub(crate) fn forget_the_check(&self, path: &str) {
        let was_there = {
            let live = &mut self.state().live;
            live.wanted.remove(path);
            live.tools.remove(path);
            live.versions.remove(path).is_some()
        };
        if was_there {
            self.lose_problems(path);
        }
    }

    async fn check_after(&self, seen: u64) -> u64 {
        poll_fn(|cx| {
            let live = &mut self.state().live;
            if live.wishes != seen {
                return Poll::Ready(live.wishes);
            }
            live.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// The task [`TASK`].
    pub(crate) async fn check_while_typing(&self) -> Result<(), ApiError> {
        let mut seen = 0;
        loop {
            seen = self.check_after(seen).await;
            loop {
                self.host.background.sleep(PAUSE).await;
                let now = self.state().live.wishes;
                if now == seen {
                    break;
                }
                seen = now;
            }
            let wanted = std::mem::take(&mut self.state().live.wanted);
            let open = self.host.documents.open_documents().into_iter();
            for document in open.filter(|document| wanted.contains(&document.path)) {
                self.check(&document).await;
            }
        }
    }

    async fn check(&self, document: &Document) {
        let path = &document.path;
        let text = self.host.documents.text(path.clone());
        let Some(text) = text.filter(|text| text.version == document.version) else {
            // It has changed since, and is asked for again.
            return;
        };
        let mut found = None;
        for tool in self.checkers_of(path, &document.language) {
            let answer = self.ask_the_checker(tool, path, &text.text, false).await;
            let problems = match answer {
                Ok(Some(answer)) => self.problems_of(tool, &answer),
                // Neither a package nor a configuration: the project does not use it.
                Ok(None) => continue,
                Err(why) => vec![Problem::new(whole(tool, &why))],
            };
            found = Some((tool, problems));
            break;
        }
        let Some((tool, problems)) = found else {
            return self.forget_the_check(path);
        };
        // The person has typed on: the next look says it for the new text.
        let now = self.host.documents.text(path.clone());
        if now.is_none_or(|now| now.version != document.version) {
            return;
        }
        {
            let state = &mut *self.state();
            state.live.versions.insert(path.clone(), document.version);
            state.live.tools.insert(path.clone(), tool);
            state.inspection.put(path, problems.clone());
        }
        self.publish_problems(path, Some(document.version), &problems);
    }

    /// `None`: the project has no such checker, or no configuration of it.
    async fn ask_the_checker(
        &self,
        tool: Tool,
        path: &str,
        text: &str,
        fixes: bool,
    ) -> Result<Option<Value>, String> {
        let keys = tool.keys();
        let Some(package) = self.package(tool.package(), path, keys.package).await else {
            return Ok(None);
        };
        let config = match keys.config.and_then(|key| self.text_setting(key)) {
            Some(config) => Some(self.absolute(&config).await),
            None => None,
        };
        let answer = self.ask_the_service(json!({
            "tool": tool.package(), "file": self.absolute(path).await, "text": text, "fix": fixes,
            "package": package, "config": config,
        }));
        let answer = answer.await;
        let said = match answer {
            Err(error) => Err(error.message),
            Ok(answer) => match (answer["code"].as_str(), answer["error"].as_str()) {
                (Some("no-package" | "no-config"), _) => Ok(None),
                (_, Some(error)) => Err(error.to_owned()),
                _ => Ok(Some(answer)),
            },
        };
        match &said {
            Ok(Some(answer)) => self.heard_of(tool, Ok(answer)),
            Ok(None) => {}
            Err(why) => self.heard_of(tool, Err(why.as_str())),
        }
        said
    }

    fn problems_of(&self, tool: Tool, answer: &Value) -> Vec<Problem> {
        let urls = answer["urls"].as_object().into_iter().flatten();
        let urls = urls.filter_map(|(rule, url)| Some((rule.clone(), url.as_str()?.to_owned())));
        self.state().live.urls.extend(urls);
        let is_weak = self.text_setting(SEVERITY).as_deref() == Some(ALWAYS_WARNING);
        let messages = answer["messages"].as_array().into_iter().flatten();
        let problems = messages.filter_map(|message| eslint::problem(message, tool.package()));
        let mut problems: Vec<Problem> = problems.collect();
        if is_weak && tool == Tool::Eslint {
            for problem in &mut problems {
                problem.of.severity = Severity::Warning;
            }
        }
        problems
    }

    /// What a save does with a file (L7, LG-092): its fixes, also of a text that ESLint has not looked at yet.
    pub(crate) fn fixes_of_the_file(&self, document: &Document) -> Option<CodeAction> {
        let checkers = self.checkers_of(&document.path, &document.language);
        checkers.first().map(|tool| CodeAction {
            title: fix_the_file(*tool),
            kind: CodeActionKind::Source,
            preferred: true,
            data: WHOLE_FILE.into(),
        })
    }

    /// What is done with the whole file and with the rules at a place, besides the fixes of the problems.
    pub(crate) fn actions_about(&self, path: &str, at: Range) -> Vec<CodeAction> {
        let state = self.state();
        let Some(tool) = state.live.tools.get(path).copied() else {
            return Vec::new();
        };
        let problems = state.inspection.of(path);
        let action = |title: String, kind: CodeActionKind, data: String| CodeAction {
            title,
            kind,
            preferred: false,
            data,
        };
        let mut actions = Vec::new();
        if problems.iter().any(Problem::is_fixable) {
            actions.push(action(
                fix_the_file(tool),
                CodeActionKind::Source,
                WHOLE_FILE.into(),
            ));
        }
        let here = problems.iter().filter(|problem| problem.is_at(at));
        let rules: BTreeSet<&str> = here.filter_map(|it| it.of.code.as_deref()).collect();
        for rule in rules
            .into_iter()
            .filter(|rule| state.live.urls.contains_key(*rule))
        {
            actions.push(action(
                format!("{}: Show the description of '{rule}'", tool.title()),
                CodeActionKind::QuickFix,
                format!("{ABOUT}{rule}"),
            ));
        }
        actions
    }

    /// Does an action of [`Lsp::actions_about`]; `None`: the data is of a fix. `is_asked`: the person chose it, else its
    /// edits are only shown.
    pub(crate) async fn do_about(
        &self,
        document: &Document,
        data: &str,
        is_asked: bool,
    ) -> Option<Result<Vec<DocumentEdits>, ApiError>> {
        if let Some(rule) = data.strip_prefix(ABOUT) {
            let url = self.state().live.urls.get(rule).cloned();
            if let Some(url) = url.filter(|url| is_asked && url.starts_with("https://")) {
                return Some(self.host.system.open_url(url).await.map(|()| Vec::new()));
            }
            return Some(Ok(Vec::new()));
        }
        if data != WHOLE_FILE {
            return None;
        }
        Some(self.fix_the_file(document).await)
    }

    /// Every fix that ESLint makes by itself, as `eslint --fix` does.
    pub(crate) async fn fix_the_file(
        &self,
        document: &Document,
    ) -> Result<Vec<DocumentEdits>, ApiError> {
        let path = &document.path;
        let text = self.host.documents.text(path.clone());
        let text = text.filter(|text| text.version == document.version);
        let text = text.ok_or_else(|| self.stale(path))?.text;
        let mut answer = None;
        for tool in self.checkers_of(path, &document.language) {
            let said = self.ask_the_checker(tool, path, &text, true).await;
            let said = said.map_err(|why| {
                let why = format!("{}: {why}", tool.title());
                eslint::not_inspected(why, "a checker that corrects the file")
            })?;
            if said.is_some() {
                answer = said;
                break;
            }
        }
        let fixed = answer.as_ref().and_then(|answer| answer["output"].as_str());
        let edits = fixed.map(|fixed| prettier::edits(&text, fixed));
        Ok(vec![DocumentEdits {
            path: path.clone(),
            version: Some(document.version),
            edits: edits.unwrap_or_default(),
        }])
    }
}

fn fix_the_file(tool: Tool) -> String {
    format!("{}: Fix current file", tool.title())
}

/// A failure of a checker itself, such as over its configuration, stands at the start of the file.
fn whole(tool: Tool, why: &str) -> Diagnostic {
    let first = why.lines().next().unwrap_or_default();
    Diagnostic {
        range: Range::at(Position::new(0, 0)),
        severity: Severity::Warning,
        message: format!("{} failed: {first}", tool.title()),
        code: None,
        source: Some(tool.package().into()),
        tags: Vec::new(),
        related: Vec::new(),
    }
}
