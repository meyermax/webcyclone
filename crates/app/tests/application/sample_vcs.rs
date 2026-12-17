//! A provider of version control for the tests of the application (GIT-1, GIT-6): the bases and the
//! annotations are what the test gives it, the statuses the test sets through the service, as the provider
//! does. The real one is the built-in plugin `git` of step 3; the core does not know which one it talks to.

use std::{
    collections::HashMap,
    future::pending,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use webcyclone_core::{
    TrustLevel, VcsStore,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        text::{Position, Range},
        values::{Value, ValueKind},
        vcs::{Annotation, FileBase, FileState, FileStatus, VcsEvent, VcsProvider},
        vcs_handler::VcsHandler,
    },
};

use crate::support::Running;

pub const PLUGIN: &str = "samplevcs";
pub const PROVIDER: &str = "samplevcs.repository";
pub const SHOW_COMMIT: &str = "samplevcs.show-commit";
pub const SHOW_DIFF: &str = "samplevcs.show-diff";
pub const REVISION: &str = "c0ffee1";

/// What the provider has and what it was asked.
#[derive(Clone, Default)]
pub struct SampleVcs {
    bases: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    annotations: Arc<Mutex<HashMap<String, Vec<Annotation>>>>,
    /// `base src/a.ts`, `annotations src/a.ts`, `samplevcs.show-diff path=src/a.ts line=3`.
    log: Arc<Mutex<Vec<String>>>,
    hangs: Arc<AtomicBool>,
    refuses_annotations: Arc<AtomicBool>,
}

impl SampleVcs {
    pub fn new() -> Self {
        Self::default()
    }

    /// The base of a file from now on.
    pub fn set_base(&self, path: &str, bytes: impl Into<Vec<u8>>) {
        let bases = &mut self.bases.lock().unwrap();
        bases.insert(path.into(), bytes.into());
    }

    /// The annotations of a file: who changed which lines of the base, `(first line, after the last,
    /// author, seconds since 1970)`.
    pub fn set_annotations(&self, path: &str, annotations: &[(u32, u32, &str, i64)]) {
        let annotations = annotations
            .iter()
            .map(|(start, end, author, time)| Annotation {
                lines: Range::new(Position::new(*start, 0), Position::new(*end, 0)),
                revision: format!("{REVISION}{start}"),
                author: (*author).into(),
                time: *time,
                summary: format!("Change of {author}\nThe body of the message"),
            });
        let all = &mut self.annotations.lock().unwrap();
        all.insert(path.into(), annotations.collect());
    }

    /// From now on the provider does not answer.
    pub fn hang(&self, hangs: bool) {
        self.hangs.store(hangs, Ordering::SeqCst);
    }

    /// From now on the provider answers the question of the annotations with an error.
    pub fn refuse_annotations(&self, refuses: bool) {
        self.refuses_annotations.store(refuses, Ordering::SeqCst);
    }

    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    /// With the commands of a click on an annotation and of "Show Diff", or without them.
    pub fn plugin(&self, with_commands: bool) -> Plugin {
        let parameter = |name: &str, kind| Parameter {
            name: name.into(),
            kind,
            required: true,
        };
        let command = |id: &str, title: &str, parameters| -> Command {
            Command {
                id: id.into(),
                title_key: title.into(),
                condition: None,
                parameters,
            }
        };
        let provider = VcsProvider {
            id: PROVIDER.into(),
            annotation_command: with_commands.then(|| SHOW_COMMIT.into()),
            diff_command: with_commands.then(|| SHOW_DIFF.into()),
            ignored: Vec::new(),
        };
        let mut contributions = vec![provider.into()];
        if with_commands {
            let text = |name| parameter(name, ValueKind::Text);
            contributions.push(
                command(
                    SHOW_COMMIT,
                    "show_commit",
                    vec![text("path"), text("revision")],
                )
                .into(),
            );
            let line = parameter("line", ValueKind::Integer);
            contributions.push(command(SHOW_DIFF, "show_diff", vec![text("path"), line]).into());
        }
        Plugin {
            manifest: Manifest {
                id: PLUGIN.into(),
                name_key: "name".into(),
                version: "0.1.0".into(),
                api_version: "0.4.0".into(),
                contributions,
                strings: vec![StringResource {
                    locale: "en".into(),
                    toml: "name = \"Sample VCS\"\nshow_commit = \"Show Commit\"\nshow_diff = \"Show the Difference\"\n"
                        .into(),
                }],
                implementation: None,
                main: None,
                activation: Vec::new(),
                permissions: None,
            },
            handlers: Handlers {
                command_handler: Some(Arc::new(self.clone())),
                vcs_handler: Some(Arc::new(self.clone())),
                ..Handlers::default()
            },
        }
    }

    /// Registers it as the built-in plugin of the project of `running`, in place of the provider the build
    /// may have: one provider in a registry.
    pub fn register(&self, running: &Running, with_commands: bool) {
        let registry = &running.app.registry;
        for entry in registry.all::<VcsProvider>() {
            registry.withdraw(entry.id).unwrap();
        }
        registry
            .register(self.plugin(with_commands), TrustLevel::BuiltIn)
            .unwrap();
        running.settle();
    }
}

/// Sets the statuses as the provider does.
pub fn set_statuses(store: &VcsStore, statuses: &[(&str, FileState)]) {
    let statuses = statuses.iter().map(|(path, state)| FileStatus {
        path: (*path).into(),
        state: *state,
    });
    store.set_statuses(PROVIDER, statuses.collect()).unwrap();
}

impl VcsHandler for SampleVcs {
    fn base(&self, _: String, path: String) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        self.log.lock().unwrap().push(format!("base {path}"));
        let hangs = self.hangs.load(Ordering::SeqCst);
        let content = self.bases.lock().unwrap().get(&path).cloned();
        Box::pin(async move {
            if hangs {
                pending::<()>().await;
            }
            Ok(content.map(|content| FileBase {
                content,
                revision: REVISION.into(),
            }))
        })
    }

    fn annotations(
        &self,
        _: String,
        path: String,
    ) -> BoxFuture<'_, Result<Vec<Annotation>, ApiError>> {
        self.log.lock().unwrap().push(format!("annotations {path}"));
        let annotations = self.annotations.lock().unwrap().get(&path).cloned();
        let refuses = self.refuses_annotations.load(Ordering::SeqCst);
        Box::pin(async move {
            if refuses {
                return Err(ApiError {
                    code: "samplevcs.no-history".into(),
                    place: format!("annotations of {path}"),
                    message: "the history of the file is not there".into(),
                    expected: "a file with a history".into(),
                    fix: "commit the file".into(),
                    source: None,
                });
            }
            Ok(annotations.unwrap_or_default())
        })
    }

    fn event(&self, _: String, _: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}

impl CommandHandler for SampleVcs {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let args = args.into_iter().map(|argument| match argument.value {
            Value::Text(text) => format!(" {}={text}", argument.name),
            Value::Integer(number) => format!(" {}={number}", argument.name),
            other => format!(" {}={other:?}", argument.name),
        });
        let line = format!("{command}{}", args.collect::<String>());
        self.log.lock().unwrap().push(line);
        Box::pin(async { Ok(()) })
    }
}
