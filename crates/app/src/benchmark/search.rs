//! `webcyclone --benchmark search:QUERY` (NAV-6, the target of decision 2 of the plan of stage 2): how long
//! the list of files takes to build, then how soon Search Everywhere shows the first files once it is. The
//! numbers of the target are the second ones: from the last key of the query to the first frame with the
//! results of the whole query.

use std::time::{Duration, Instant};

use gpui_kit::{AsyncApp, Entity, Keystroke};
use webcyclone_core::{
    SearchResults,
    api::search::{SearchKind, SearchOptions},
};
use webcyclone_ui::{
    MainWindow,
    commands::{self, context_keys},
    search::{GO_TO_FILE, inspect},
};

use super::{Measurement, Run, Stopped, failed, keystroke};

/// A query that no name has: its search ends when the list is complete.
const NOTHING: &str = "\u{1}";

/// The last key of the query is pressed this many times, each after the results of the query without it.
pub(super) const SEARCHES: usize = 10;

/// Between the searches: what the previous one left is over.
const QUIET: Duration = Duration::from_millis(300);

/// The results of a query take longer than this: the measurement fails.
const LIMIT: Duration = Duration::from_secs(10);

impl Run {
    pub(super) async fn search(
        &self,
        query: &str,
        cx: &mut AsyncApp,
    ) -> Result<Vec<Measurement>, Stopped> {
        let mut measured = vec![Measurement::List(wait_for_list(&self.search).await?)];
        let Some(last) = query.chars().next_back() else {
            return Err(failed("the query is empty"));
        };
        let head = &query[..query.len() - last.len_utf8()];
        self.check_in_sight(cx)?;
        self.update(cx, |window, cx| {
            commands::run(GO_TO_FILE, &context_keys(window), window, cx);
            for character in head.chars() {
                window.dispatch_keystroke(keystroke(character), cx);
            }
        })?;
        for round in 0..SEARCHES {
            if round > 0 {
                self.update(cx, |window, cx| {
                    window.dispatch_keystroke(backspace(), cx);
                })?;
            }
            self.answered(head.is_empty(), cx).await?;
            cx.background_executor().timer(QUIET).await;
            self.check_in_sight(cx)?;
            let began = Instant::now();
            self.update(cx, |window, cx| {
                window.dispatch_keystroke(keystroke(last), cx);
            })?;
            self.answered(false, cx).await?;
            measured.push(Measurement::Search(began.elapsed()));
        }
        Ok(measured)
    }

    /// Waits for the first frame with the results of the last query. A query of nothing has none.
    async fn answered(&self, is_empty: bool, cx: &mut AsyncApp) -> Result<(), Stopped> {
        // The clock of the executor: the one a test moves.
        let clock = cx.background_executor().clone();
        let began = clock.now();
        loop {
            let (drawing, drawn) = async_channel::bounded(1);
            let main_window: Entity<MainWindow> = self.main_window.clone();
            self.update(cx, |window, _| {
                // Right before the frame is drawn: the frame has what is seen here.
                window.on_next_frame(move |_, cx| {
                    let is_open = inspect::search_everywhere_tab(&main_window, cx).is_some();
                    let shown =
                        inspect::search_everywhere_answered(&main_window, SearchKind::Files, cx);
                    let _ = drawing.try_send(is_open.then_some(shown));
                });
                window.refresh();
            })?;
            let Ok(shown) = drawn.recv().await else {
                return Err(failed("the window is closed"));
            };
            match shown {
                None => return Err(failed("Search Everywhere is closed")),
                Some(Some(found)) if found > 0 || is_empty => return Ok(()),
                Some(_) if clock.now() - began > LIMIT => {
                    return Err(failed("Search Everywhere shows no files"));
                }
                Some(_) => {}
            }
        }
    }
}

/// From the frame with the project to the end of a search for what no file has: the list was being built
/// since the plugin was registered, before the first frame.
async fn wait_for_list(search: &SearchResults) -> Result<Duration, Stopped> {
    let began = Instant::now();
    let options = SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    };
    let mut probe = search
        .start(SearchKind::Files, NOTHING, 1, &options)
        .map_err(|error| Measurement::Failed(error.message))?;
    while let Some(update) = probe.next().await {
        if let webcyclone_core::SearchUpdate::Ended {
            result: Err(error), ..
        } = update
        {
            return Err(Measurement::Failed(error.message));
        }
    }
    Ok(began.elapsed())
}

fn backspace() -> Keystroke {
    Keystroke {
        key: "backspace".into(),
        ..Keystroke::default()
    }
}
