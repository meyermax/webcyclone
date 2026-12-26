//! The linters of the project over files, for an agent that the person agreed with (L13, LG-146, docs/decisions/0212, section
//! 10): the same command of the plugins as of Inspect Code, waited for to its end. What is wrong they publish as the
//! diagnostics of the files.

use std::{sync::Arc, time::Duration};

use webcyclone_core::{
    BackgroundTasks, Runtime,
    api::{commands::Argument, values::Value},
};

use super::{
    ask_plugins,
    inspection::{ANEW, INSPECT_CODE, PATHS},
};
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
        ask_plugins(&self.shared, INSPECT_CODE, vec![paths.clone(), anew]).await;
        while self.background.is_running(|task| task.ends_with(TASK)) {
            self.runtime.timer(OFTEN).await;
        }
        let refused = ask_plugins(&self.shared, INSPECT_CODE, vec![paths]).await;
        let refused = refused.into_iter();
        refused.map(|(by, error)| (by, error.message)).collect()
    }
}
