//! `webcyclone --benchmark server:…` (QA-1, decision 2 of the plan of stage 2): the scenario waits until the
//! language server answers for the file, as it does for a user who works in the project, and then goes on.
//! "Answers" is a list of completions with items in it at the caret: the server started, the project is
//! trusted and loaded. Why so: `docs/decisions/0034`.

use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, AsyncApp, Entity, Keystroke};
use webcyclone_editor::{Assist, COMPLETE, assist_of};
use webcyclone_ui::commands::{self, context_keys};

use super::{Measurement, Run, Stopped, failed};

/// The start of the server and the load of the project take this long at most.
pub(super) const SERVER_LIMIT: Duration = Duration::from_secs(90);

/// A question that got no list by then is asked again: the core gives up on it after 5 s.
const ASK_AGAIN: Duration = Duration::from_secs(5);

/// How often the scenario looks.
const POLL: Duration = Duration::from_millis(20);

impl Run {
    /// The assistant of the language of the open file.
    pub(super) fn assist(&self, path: &str, cx: &AsyncApp) -> Option<Entity<Assist>> {
        cx.read_entity(&self.tabs, |tabs, cx| assist_of(tabs.document(path)?, cx))
    }

    /// From now to the first list of completions at the caret of the file. The list is closed after that:
    /// what is typed later opens its own.
    pub(super) async fn wait_for_server(
        &self,
        path: &str,
        cx: &mut AsyncApp,
    ) -> Result<Duration, Stopped> {
        let began = Instant::now();
        let assist = self
            .assist(path, cx)
            .ok_or_else(|| failed("the file has no assistant of its language"))?;
        // The clock of the executor: the one a test moves.
        let clock = cx.background_executor().clone();
        let started = clock.now();
        let mut asked = None;
        loop {
            self.check_in_sight(cx)?;
            let is_trusted = self.trust.is_trusted();
            let has_list =
                cx.read_entity(&assist, |assist, _| !assist.completion_labels().is_empty());
            // Asked only once trusted, see below.
            if has_list {
                break;
            }
            let now = clock.now();
            if now - started > SERVER_LIMIT {
                return Err(self.no_answer(is_trusted));
            }
            let is_time = asked.is_none_or(|asked| now - asked > ASK_AGAIN);
            if is_trusted && is_time {
                self.update(cx, |window, cx| {
                    commands::run(COMPLETE, &context_keys(window), window, cx);
                })?;
                asked = Some(now);
            }
            clock.timer(POLL).await;
        }
        let answered = began.elapsed();
        self.update(cx, |window, cx| {
            window.dispatch_keystroke(escape(), cx);
        })?;
        if cx.read_entity(&assist, |assist, _| assist.is_completion_shown()) {
            return Err(failed("the list of completions does not close"));
        }
        Ok(answered)
    }

    /// Why the server did not answer, with what the status bar says.
    fn no_answer(&self, is_trusted: bool) -> Stopped {
        if !is_trusted {
            return failed(
                "the project is not trusted: the benchmark writes trusted-projects.toml into the \
                 directory of the user it gives the application",
            );
        }
        let texts: Vec<String> = self
            .status_items
            .items("en")
            .into_iter()
            .map(|item| item.text)
            .collect();
        Measurement::Failed(format!(
            "the language server gave no list of completions within {} s; the status bar says: {}",
            SERVER_LIMIT.as_secs(),
            texts.join(" | ")
        ))
    }
}

fn escape() -> Keystroke {
    Keystroke {
        key: "escape".into(),
        ..Keystroke::default()
    }
}
