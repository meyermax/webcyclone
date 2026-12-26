//! A Dockerfile for the editor (R31, RN-109, LG-071): completion, Structure and what is wrong in it. The rules are in
//! `webcyclone_core::docker`; the images that the computer has come from the program `docker`, in a project that the
//! person trusts.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use rust_i18n::t;
use webcyclone_core::{
    Runtime,
    api::{
        BoxFuture, Host,
        diagnostics::{Diagnostic, DiagnosticTag, Severity},
        documents::Document,
        languages::{DocumentSymbol, Language, SymbolKind},
        manifest::Contribution,
    },
    docker::{self, Dockerfile, Wrong},
    offers::Offers,
};

use super::{LONGEST, cli};
use crate::editor::language::simple::{self, Rules, range_of};

/// The language and its provider, which publishes the problems too.
pub const DOCKERFILE: &str = "dockerfile";
const PROVIDER: &str = "docker.dockerfile";
const TRIGGERS: [&str; 7] = ["-", "/", ":", "=", "$", "{", " "];
/// Names that are usual beside `Dockerfile` itself; any other one is `name.dockerfile`.
const FILE_NAMES: [&str; 9] = [
    "Dockerfile",
    "Containerfile",
    "Dockerfile.ci",
    "Dockerfile.dev",
    "Dockerfile.development",
    "Dockerfile.local",
    "Dockerfile.prod",
    "Dockerfile.production",
    "Dockerfile.test",
];

/// So long the images of the computer are taken for the same.
const FRESH: Duration = Duration::from_secs(30);

pub fn contributions() -> [Contribution; 2] {
    let language = Language {
        id: DOCKERFILE.into(),
        name_key: "editor.docker.dockerfile".into(),
        extensions: vec!["dockerfile".into()],
        file_names: FILE_NAMES.map(str::to_owned).into(),
        comment: Some("#".into()),
        block_comment: None,
        brackets: [("{", "}"), ("[", "]"), ("(", ")")].map(pair).into(),
        auto_closing: [("{", "}"), ("[", "]"), ("(", ")"), ("\"", "\"")]
            .map(pair)
            .into(),
        grammar: None,
    };
    [
        language.into(),
        simple::provider(PROVIDER, DOCKERFILE, &TRIGGERS),
    ]
}

fn pair((open, close): (&str, &str)) -> webcyclone_core::api::languages::Delimiters {
    webcyclone_core::api::languages::Delimiters {
        open: open.into(),
        close: close.into(),
    }
}

/// The images that the computer has, and when it said so.
#[derive(Default)]
struct Images {
    names: BTreeSet<String>,
    said: Option<Instant>,
    /// The program is asked now: closed when it has answered.
    asking: Option<Receiver<()>>,
}

pub struct DockerfileRules {
    pub host: Host,
    pub runtime: Arc<dyn Runtime>,
    images: Arc<Mutex<Images>>,
}

fn lock(images: &Mutex<Images>) -> MutexGuard<'_, Images> {
    images.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DockerfileRules {
    pub fn new(host: Host, runtime: Arc<dyn Runtime>) -> Self {
        Self {
            host,
            runtime,
            images: Arc::default(),
        }
    }

    /// The images of the computer with their tags. Without the program, or without trust, there are none. The next letter
    /// that is typed drops the question about the list, and not the one to the program: its answer is for all of them.
    async fn images(&self) -> BTreeSet<String> {
        let asking = {
            let mut images = lock(&self.images);
            let is_fresh = images.said.is_some_and(|said| said.elapsed() < FRESH);
            if is_fresh || !self.host.project.is_trusted() {
                return images.names.clone();
            }
            match &images.asking {
                Some(asking) => asking.clone(),
                None => {
                    let (answered, asking) = async_channel::bounded::<()>(1);
                    images.asking = Some(asking.clone());
                    self.ask(answered);
                    asking
                }
            }
        };
        // Nothing is ever sent.
        let _ = asking.recv().await;
        lock(&self.images).names.clone()
    }

    fn ask(&self, answered: Sender<()>) {
        let (host, runtime, images) =
            (self.host.clone(), self.runtime.clone(), self.images.clone());
        self.runtime.spawn(Box::pin(async move {
            let arguments = ["image", "ls", "--format", "{{.Repository}}:{{.Tag}}"];
            let said = cli::ask(&host, &runtime, &arguments).await;
            let said = said.unwrap_or_default();
            let names = said.lines().map(str::trim);
            let names = names.filter(|name| !name.is_empty() && !name.contains("<none>"));
            let mut images = lock(&images);
            images.names = names.map(str::to_owned).collect();
            (images.said, images.asking) = (Some(Instant::now()), None);
            drop(answered);
        }));
    }
}

impl Rules for DockerfileRules {
    fn text_of(&self, path: &str) -> Option<String> {
        let text = self.host.documents.text(path.to_owned())?.text;
        (text.len() <= LONGEST).then_some(text)
    }

    fn offers<'a>(
        &'a self,
        _path: &'a str,
        text: &'a str,
        at: usize,
    ) -> BoxFuture<'a, Option<Offers>> {
        Box::pin(async move {
            // Only the line of an image waits for the program.
            let line = text[..at].rsplit('\n').next().unwrap_or_default();
            let is_an_image = line.trim_start().to_ascii_uppercase().starts_with("FROM ");
            let images = match is_an_image {
                true => self.images().await,
                false => BTreeSet::new(),
            };
            docker::offers(text, &docker::parse(text), at, &images)
        })
    }

    fn symbols(&self, _path: &str, text: &str) -> Vec<DocumentSymbol> {
        symbols(text, &docker::parse(text))
    }
}

/// The stages with their instructions; the ones over the first stage stand beside it.
fn symbols(text: &str, file: &Dockerfile) -> Vec<DocumentSymbol> {
    let mut symbols = Vec::with_capacity(file.instructions.len());
    for (at, instruction) in file.instructions.iter().enumerate() {
        let words = instruction.words.first().zip(instruction.words.last());
        let words = words.map(|(first, last)| &text[first.start..last.end]);
        // The first line says enough.
        let words = words.and_then(|words| words.lines().next());
        let words = words.map(|words| words.trim_end_matches(['\\', '`', ' ']).to_owned());
        let stage = instruction.stage.map(|number| &file.stages[number]);
        let stage = stage.filter(|stage| stage.from == at);
        let symbol = match stage {
            Some(stage) => {
                let own = stage.name.clone().unwrap_or(stage.image.clone());
                let next = file.stages.iter().find(|next| next.from > at);
                let end = next.map_or(text.len(), |next| file.instructions[next.from].range.start);
                DocumentSymbol {
                    name: text[own.clone()].to_owned(),
                    detail: words,
                    kind: SymbolKind::Module,
                    depth: 0,
                    range: range_of(text, &(instruction.range.start..end)),
                    selection: range_of(text, &own),
                }
            }
            None => DocumentSymbol {
                name: instruction.name.clone(),
                detail: words,
                kind: SymbolKind::Property,
                depth: u32::from(instruction.stage.is_some()),
                range: range_of(text, &instruction.range),
                selection: range_of(text, &instruction.keyword),
            },
        };
        // A stage whose image is still to be typed has no name yet.
        if !symbol.name.is_empty() {
            symbols.push(symbol);
        }
    }
    symbols
}

/// Looks at a document and says what is wrong in it.
pub fn publish(host: &Host, document: &Document) {
    let text = host.documents.text(document.path.clone());
    let Some(text) = text.filter(|text| text.text.len() <= LONGEST) else {
        return;
    };
    let _ = host.diagnostics.publish(
        PROVIDER.into(),
        document.path.clone(),
        Some(text.version),
        problems(&text.text),
    );
}

/// The document is closed: what was said of it goes.
pub fn take_back(host: &Host, path: &str) {
    let _ = host
        .diagnostics
        .publish(PROVIDER.into(), path.to_owned(), None, Vec::new());
}

fn problems(text: &str) -> Vec<Diagnostic> {
    let found = docker::check(text, &docker::parse(text)).into_iter();
    let problems = found.map(|problem| Diagnostic {
        range: range_of(text, &problem.range),
        severity: match problem.wrong.is_an_error() {
            true => Severity::Error,
            false => Severity::Warning,
        },
        message: words_of(&problem.wrong),
        code: None,
        source: Some("Dockerfile".into()),
        tags: match problem.wrong {
            Wrong::Maintainer => vec![DiagnosticTag::Deprecated],
            _ => Vec::new(),
        },
        related: Vec::new(),
    });
    problems.collect()
}

fn words_of(wrong: &Wrong) -> String {
    match wrong {
        Wrong::Unknown(name) => t!("editor.docker.wrong.unknown", name = name),
        Wrong::BeforeFrom => t!("editor.docker.wrong.before_from"),
        Wrong::Empty(name) => t!("editor.docker.wrong.empty", name = name),
        Wrong::NotTheLast(name) => t!("editor.docker.wrong.not_the_last", name = name),
        Wrong::SingleQuotes => t!("editor.docker.wrong.single_quotes"),
        Wrong::SameName(name) => t!("editor.docker.wrong.same_name", name = name),
        Wrong::NoSuchStage(name) => t!("editor.docker.wrong.no_such_stage", name = name),
        Wrong::Port(name) => t!("editor.docker.wrong.port", name = name),
        Wrong::RelativeDirectory => t!("editor.docker.wrong.relative_directory"),
        Wrong::Maintainer => t!("editor.docker.wrong.maintainer"),
    }
    .into_owned()
}

#[cfg(test)]
mod unit {
    use super::*;

    /// R31, LG-071: Structure has the stages with their instructions, a stage without a name by its image.
    #[test]
    fn r31_lg071_the_symbols_of_a_dockerfile() {
        let text =
            "ARG V=1\nFROM node AS build\nRUN npm ci \\\n  && npm test\nFROM nginx\nUSER x\n";
        let said: Vec<(String, Option<String>, u32)> = symbols(text, &docker::parse(text))
            .into_iter()
            .map(|symbol| (symbol.name, symbol.detail, symbol.depth))
            .collect();
        let expected = [
            ("ARG", "V=1", 0),
            ("build", "node AS build", 0),
            ("RUN", "npm ci", 1),
            ("nginx", "nginx", 0),
            ("USER", "x", 1),
        ];
        let expected =
            expected.map(|(name, detail, depth)| (name.into(), Some(detail.into()), depth));
        assert_eq!(said, expected);
        assert!(symbols("FROM ", &docker::parse("FROM ")).is_empty());
    }
}
