//! The linters of the project over files, for an agent that the person agreed with (L13, LG-146, docs/decisions/0212, section
//! 10): the same command of the plugins as of Inspect Code, waited for to its end. What is wrong they publish as the
//! diagnostics of the files.

use std::{sync::Arc, time::Duration};

use webcyclone_core::{
    BackgroundTasks, Runtime, TrustLevel,
    api::{
        commands::{Argument, Command},
        errors::ApiError,
        values::Value,
    },
    for_agent,
};

use super::inspection::{ANEW, INSPECT_CODE, PATHS};
use crate::{editor::language::windows::Shared, project::Project};

/// The task of a plugin that looks through files has such a name, `<plugin>.inspection`.
const TASK: &str = ".inspection";
/// How often its end is looked for.
const OFTEN: Duration = Duration::from_millis(100);

#[derive(Clone)]
pub struct Checks {
    shared: Arc<Shared>,
    background: BackgroundTasks,
    runtime: Arc<dyn Runtime>,
}

impl Checks {
    /// `None`: the services of the language are not there yet.
    pub fn of(project: &Project) -> Option<Self> {
        Some(Self {
            shared: project.language.shared()?,
            background: project.services.background.clone(),
            runtime: project.runtime.clone(),
        })
    }

    /// Looks through the files, and waits. The linters that did not, by their commands, with the reason.
    pub async fn check(&self, paths: &[String]) -> Vec<(String, String)> {
        let paths = Argument::new(PATHS, paths.join("\n"));
        let anew = Argument::new(ANEW, Value::Boolean(true));
        // Who cannot begin says so again below.
        self.ask(vec![paths.clone(), anew]).await;
        while self.background.is_running(|task| task.ends_with(TASK)) {
            self.runtime.timer(OFTEN).await;
        }
        let refused = self.ask(vec![paths]).await.into_iter();
        refused.map(|(by, error)| (by, error.message)).collect()
    }

    /// Runs the command of every plugin that looks through files. The person agreed to the linters of the project, which the
    /// plugin of the core runs; what the code of a third-party plugin does then is the agent's (docs/decisions/0102).
    async fn ask(&self, args: Vec<Argument>) -> Vec<(String, ApiError)> {
        let calls = &self.shared.calls;
        let registry = calls.registry();
        let mut refused = Vec::new();
        for command in registry.all::<Command>() {
            let id = command.value.id.as_str();
            if !id.ends_with(INSPECT_CODE) || id.starts_with("editor.") {
                continue;
            }
            let plugin = registry.plugin(command.plugin.as_str());
            let run = || calls.run_command(id, args.clone());
            let started = match plugin.is_some_and(|it| it.trust == TrustLevel::BuiltIn) {
                true => run(),
                false => for_agent(run),
            };
            let answer = match started {
                Ok(call) => call.await,
                Err(error) => Err(error),
            };
            if let Err(error) = answer {
                refused.push((id.to_owned(), error));
            }
        }
        refused
    }
}
