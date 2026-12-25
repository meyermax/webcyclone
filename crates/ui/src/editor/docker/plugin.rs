//! The plugin `docker` (R31, docs/decisions/0205): the language of a Dockerfile and the build of an image. What runs on the
//! computer runs in a tab of the terminal, where a person sees and ends it, and only in a project that they trust.

use std::sync::Arc;

use webcyclone_core::{
    Calls, Runtime,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        document_handler::DocumentHandler,
        documents::DocumentEvent,
        errors::ApiError,
        listeners::DocumentListener,
        manifest::{Contribution, Manifest, StringResource},
        processes::{Process, ProcessCommand},
        settings::Setting,
        values::ValueKind,
    },
};

use super::{
    cli,
    language::{self, DOCKERFILE, DockerfileRules},
};
use crate::editor::{bookmarks::plugin::text_of, language::simple::Simple, plugin::SAVE_ALL};

pub const PLUGIN: &str = "docker";
/// Builds the image of the Dockerfile in front, or of the one of the argument, up to a stage.
pub const BUILD_IMAGE: &str = "docker.build-image";
pub const FILE: &str = "file";
pub const STAGE: &str = "stage";
const IN_A_DOCKERFILE: &str = "editor && editor-language == dockerfile";

struct Handler {
    host: Host,
    calls: Calls,
}

pub fn plugin(host: Host, calls: Calls, runtime: &Arc<dyn Runtime>) -> Plugin {
    let rules = DockerfileRules::new(host.clone(), runtime.clone());
    let handler = Arc::new(Handler { host, calls });
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.docker.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/editor/docker.en.toml").into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            document_handler: Some(handler),
            language_handler: Some(Arc::new(Simple(rules))),
            ..Handlers::default()
        },
    }
}

fn contributions() -> Vec<Contribution> {
    let parameter = |name: &str| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required: false,
    };
    let mut all: Vec<Contribution> = language::contributions().into();
    all.extend([
        Command {
            id: BUILD_IMAGE.into(),
            title_key: "editor.docker.commands.build_image".into(),
            condition: Some(IN_A_DOCKERFILE.into()),
            parameters: vec![parameter(FILE), parameter(STAGE)],
        }
        .into(),
        Setting {
            key: cli::PATH.into(),
            kind: ValueKind::Text,
            default: "".into(),
            description_key: "editor.docker.settings.path".into(),
            choices: Vec::new(),
            program: true,
        }
        .into(),
        Process {
            id: cli::PROCESS.into(),
        }
        .into(),
        DocumentListener {
            languages: vec![DOCKERFILE.into()],
            selections: false,
        }
        .into(),
    ]);
    all
}

/// The name of the image of a file: the one of its directory, or of the project, in the letters that a name may have.
fn image_of(file: &str, project: &str) -> String {
    let directory = file.rsplit_once('/').map(|(directory, _)| directory);
    let name = directory.and_then(|directory| directory.rsplit('/').next());
    let name = name.filter(|name| !name.is_empty()).unwrap_or(project);
    let letters = name.to_lowercase();
    let letters = letters.chars().map(|letter| match letter {
        'a'..='z' | '0'..='9' | '.' | '_' | '-' => letter,
        _ => '-',
    });
    let name: String = letters.collect();
    match name.trim_matches(['.', '_', '-']) {
        "" => "image".to_owned(),
        name => name.to_owned(),
    }
}

/// `docker build` of a file, in the directory of the file.
fn build(program: String, file: &str, stage: Option<&str>, project: &str) -> ProcessCommand {
    let directory = match file.rsplit_once('/') {
        Some(("", _)) => "/",
        Some((directory, _)) => directory,
        None => ".",
    };
    let mut arguments = vec!["build", "--file", file];
    if let Some(stage) = stage {
        arguments.extend(["--target", stage]);
    }
    let image = image_of(file, project);
    arguments.extend(["--tag", &image, directory]);
    ProcessCommand::new(program, arguments)
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if command != BUILD_IMAGE {
                return Err(unexpected(&command));
            }
            let host = &self.host;
            let front = host.documents.active().map(|active| active.path);
            let Some(file) = text_of(&args, FILE).map(str::to_owned).or(front) else {
                return Ok(());
            };
            // The program reads the disk.
            if let Ok(saved) = self.calls.run_command_by_person(SAVE_ALL, Vec::new()) {
                saved.await?;
            }
            let root = host.project.root().await;
            let project = root.rsplit('/').next().unwrap_or_default();
            let command = build(cli::program(host), &file, text_of(&args, STAGE), project);
            let title = rust_i18n::t!("editor.docker.build_tab").into_owned();
            host.terminals.run(title, command).await.map(drop)
        })
    }
}

impl DocumentHandler for Handler {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match event {
            DocumentEvent::Opened(document) => language::publish(&self.host, &document),
            DocumentEvent::Changed(change) => {
                let mut open = self.host.documents.open_documents().into_iter();
                if let Some(document) = open.find(|document| document.path == change.path) {
                    language::publish(&self.host, &document);
                }
            }
            DocumentEvent::Closed(path) => language::take_back(&self.host, &path),
            _ => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

fn unexpected(command: &str) -> ApiError {
    ApiError {
        code: "docker.unexpected-call".into(),
        place: command.into(),
        message: "the plugin has no such command".into(),
        expected: "a command of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    /// R31, RN-109: the image has the name of its directory in the letters that Docker takes; a stage is a target.
    #[test]
    fn r31_rn109_the_command_of_a_build() {
        let said = |file: &str, stage| {
            let command = build("docker".into(), file, stage, "My Shop");
            command.arguments.join(" ")
        };
        assert_eq!(
            said("Dockerfile", None),
            "build --file Dockerfile --tag my-shop ."
        );
        assert_eq!(
            said("apps/API/Dockerfile.dev", Some("deps")),
            "build --file apps/API/Dockerfile.dev --target deps --tag api apps/API"
        );
        assert_eq!(
            said("/tmp/x/Dockerfile", None),
            "build --file /tmp/x/Dockerfile --tag x /tmp/x"
        );
        assert_eq!(image_of("Dockerfile", "Магазин"), "image");
    }
}
