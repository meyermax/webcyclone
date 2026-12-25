//! ESLint of the project while a person types (L6, LG-090, LG-091, LG-093, NV-110, docs/decisions/0209): every open document
//! is looked at after a pause by the [`crate::service`], with the package and the configuration that are the nearest to
//! its file. What it finds goes where the problems of an inspection go ([`crate::eslint`]), for the text of its version.
//! A project without ESLint, or without a configuration of it, has none: nobody is told of it.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    future::poll_fn,
    task::{Poll, Waker},
};

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    diagnostics::{Diagnostic, Severity},
    documents::{Document, DocumentEdits},
    errors::ApiError,
    languages::{CodeAction, CodeActionKind},
    project::FileChange,
    text::{Position, Range},
    values::Value as SettingValue,
};

use crate::{
    LANGUAGES, Lsp,
    eslint::{self, Problem, SOURCE},
    glob::Glob,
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
pub const OF_THE_RULE: &str = "rule";
pub const ALWAYS_WARNING: &str = "warning";

/// How long nothing is typed before ESLint is asked, in milliseconds.
const PAUSE: u32 = 350;
/// The files whose change is another configuration.
const CONFIGURATIONS: [&str; 5] = [
    "eslint.config.",
    ".eslintrc",
    ".eslintignore",
    ".prettier",
    "prettier.config.",
];

/// The data of the actions that are not about one problem.
const WHOLE_FILE: &str = "file";
const FIX_THE_FILE: &str = "ESLint: Fix current file";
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
    /// Where a rule is described, by its name.
    urls: HashMap<String, String>,
    /// Why ESLint did not answer last, for the state of the service.
    pub(crate) failed: Option<String>,
    pub(crate) version: Option<String>,
}

impl Lsp {
    fn text_setting(&self, key: &str) -> Option<String> {
        match self.host.settings.get(key.into()) {
            Ok(SettingValue::Text(text)) => {
                Some(text.trim().to_owned()).filter(|it| !it.is_empty())
            }
            _ => None,
        }
    }

    fn is_live(&self) -> bool {
        self.described().is_none()
            && self.text_setting(ESLINT).as_deref() != Some(OFF)
            && self.host.project.is_trusted()
    }

    /// Whether ESLint looks at an open document by itself: an inspection says nothing about it then.
    pub(crate) fn is_looked_at(&self, path: &str) -> bool {
        self.state().live.versions.contains_key(path)
    }

    /// A document was opened or changed: ESLint looks at it after a pause.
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
        let open = open.filter(|document| LANGUAGES.contains(&document.language.as_str()));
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
        if !self.is_of_eslint(path) {
            return self.forget_the_check(path);
        }
        let answer = self.ask_eslint(path, &text.text, false).await;
        let problems = match self.said(answer) {
            Ok(Some(answer)) => self.problems_of(&answer),
            // Neither a package nor a configuration: the project does not use it.
            Ok(None) => return self.forget_the_check(path),
            Err(why) => vec![Problem::new(whole(&why))],
        };
        // The person has typed on: the next look says it for the new text.
        let now = self.host.documents.text(path.clone());
        if now.is_none_or(|now| now.version != document.version) {
            return;
        }
        {
            let state = &mut *self.state();
            state.live.versions.insert(path.clone(), document.version);
            state.inspection.put(path, problems.clone());
        }
        self.publish_problems(path, Some(document.version), &problems);
    }

    fn is_of_eslint(&self, path: &str) -> bool {
        let masks = match self.host.settings.get(FILES.into()) {
            Ok(SettingValue::Texts(masks)) => masks,
            _ => Vec::new(),
        };
        let is_one = |mask: &String| Glob::new(mask).matches(path);
        // The declarations of others have no style of the project.
        !path.contains("node_modules/") && (masks.is_empty() || masks.iter().any(is_one))
    }

    async fn ask_eslint(&self, path: &str, text: &str, fixes: bool) -> Result<Value, ApiError> {
        let root = self.host.project.root().await;
        let absolute = |path: &str| match path.starts_with('/') {
            true => path.to_owned(),
            false => format!("{root}/{path}"),
        };
        let own = |key: &str| self.text_setting(key).map(|path| absolute(&path));
        self.ask_the_service(json!({
            "tool": "eslint", "file": absolute(path), "text": text, "fix": fixes,
            "package": own(PACKAGE), "config": own(CONFIG),
        }))
        .await
    }

    /// `None`: the project has no ESLint, or no configuration of it.
    fn said(&self, answer: Result<Value, ApiError>) -> Result<Option<Value>, String> {
        let said = match answer {
            Err(error) => Err(error.message),
            Ok(answer) => match (answer["code"].as_str(), answer["error"].as_str()) {
                (Some("no-package" | "no-config"), _) => Ok(None),
                (_, Some(error)) => Err(error.to_owned()),
                _ => Ok(Some(answer)),
            },
        };
        let live = &mut self.state().live;
        live.failed = said.as_ref().err().cloned();
        if let Ok(Some(answer)) = &said {
            live.version = answer["version"].as_str().map(str::to_owned);
        }
        said
    }

    fn problems_of(&self, answer: &Value) -> Vec<Problem> {
        let urls = answer["urls"].as_object().into_iter().flatten();
        let urls = urls.filter_map(|(rule, url)| Some((rule.clone(), url.as_str()?.to_owned())));
        self.state().live.urls.extend(urls);
        let is_weak = self.text_setting(SEVERITY).as_deref() == Some(ALWAYS_WARNING);
        let messages = answer["messages"].as_array().into_iter().flatten();
        let mut problems: Vec<Problem> = messages.filter_map(eslint::problem).collect();
        if is_weak {
            for problem in &mut problems {
                problem.of.severity = Severity::Warning;
            }
        }
        problems
    }

    /// What a save does with a file (L7, LG-092): its fixes, also of a text that ESLint has not looked at yet.
    pub(crate) fn fixes_of_the_file(&self, path: &str) -> Option<CodeAction> {
        (self.is_live() && self.is_of_eslint(path)).then(|| CodeAction {
            title: FIX_THE_FILE.into(),
            kind: CodeActionKind::Source,
            preferred: true,
            data: WHOLE_FILE.into(),
        })
    }

    /// What is done with the whole file and with the rules at a place, besides the fixes of the problems.
    pub(crate) fn actions_about(&self, path: &str, at: Range) -> Vec<CodeAction> {
        let state = self.state();
        if !state.live.versions.contains_key(path) {
            return Vec::new();
        }
        let problems = state.inspection.of(path);
        let action = |title: String, kind: CodeActionKind, data: String| CodeAction {
            title,
            kind,
            preferred: false,
            data,
        };
        let mut actions = Vec::new();
        if problems.iter().any(Problem::has_a_fix) {
            actions.push(action(
                FIX_THE_FILE.into(),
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
                format!("ESLint: Show the description of '{rule}'"),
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
        let answer = self.ask_eslint(path, &text, true).await?;
        let answer = self
            .said(Ok(answer))
            .map_err(|why| eslint::not_inspected(why, "ESLint that fixes the file"))?;
        let fixed = answer.as_ref().and_then(|answer| answer["output"].as_str());
        let edits = fixed.map(|fixed| prettier::edits(&text, fixed));
        Ok(vec![DocumentEdits {
            path: path.clone(),
            version: Some(document.version),
            edits: edits.unwrap_or_default(),
        }])
    }
}

/// A failure of ESLint itself, such as over its configuration, stands at the start of the file.
fn whole(why: &str) -> Diagnostic {
    let first = why.lines().next().unwrap_or_default();
    Diagnostic {
        range: Range::at(Position::new(0, 0)),
        severity: Severity::Warning,
        message: format!("ESLint failed: {first}"),
        code: None,
        source: Some(SOURCE.into()),
        tags: Vec::new(),
        related: Vec::new(),
    }
}
