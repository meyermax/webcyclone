//! `diagnostics.list` (step 4 of stage 5, AG-2; docs/decisions/0096): what the language providers of a project
//! published, as the window Problems and the editor show it (`core::DiagnosticsStore`).
//!
//! The main thread only finds the project and checks the parameters (AR-4). The store keeps the diagnostics of
//! every provider behind its own lock and is read on a thread of the executor: one look, one snapshot of everything
//! published; there the files outside of the project are left out — by their names, and by their real paths, as for
//! plugins — and the answer is cut at `limit` and at the size the method may give, which `truncated` says.
//!
//! Language servers start one at a time in the process, and by themselves only for a project on the screen
//! (docs/decisions/0119): an empty answer of a project whose servers wait would read as «no errors». The call starts
//! them as if the project were shown and answers once their start is over, within [`SERVERS_WAIT`]; else, and while the
//! tabs of a project of the last run are opening again, it is `project.opening`, and the agent calls again.

use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use webcyclone_control_api::{
    Call, Handlers, Pending,
    diagnostics::{
        Diagnostic, DiagnosticsList, DiagnosticsListAnswer, DiagnosticsListInput, FileDiagnostics,
        Related, Severity, Tag, refusals,
    },
    table::Spec,
};
use webcyclone_core::{
    DiagnosticsStore, ProjectPaths, ProjectTurns,
    api::{diagnostics as core, errors::ApiError},
};
use webcyclone_ui::State;

/// How long the call waits for the language servers of its project to start: within the 5 s of the method, a second
/// left for the answer.
pub const SERVERS_WAIT: Duration = Duration::from_secs(4);
/// The provider of the plugin git whose notes are the comments of a merge request (G52, docs/decisions/0200).
const COMMENTS_OF_A_REVIEW: &str = "git.review-comments";

use super::{inside, project};
use crate::program;

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<DiagnosticsList>(list);
}

/// What the main thread hands over: where to look and what to give.
struct Asked {
    store: DiagnosticsStore,
    paths: std::sync::Arc<ProjectPaths>,
    /// The names the core gives the files that are asked about; `None`: every file.
    only: Option<Vec<String>>,
    severity: Severity,
    limit: usize,
    /// The most bytes of the answer.
    most: usize,
    /// The turns of the starts of the language servers of the project, and its root for the refusal.
    turns: Option<(ProjectTurns, PathBuf)>,
}

fn list(cx: &mut State, call: Call, input: DiagnosticsListInput) -> Pending<DiagnosticsListAnswer> {
    match asked(cx, &call, &input) {
        Ok(mut asked) => {
            let (reply, pending) = Pending::reply();
            // From the start of the call: its timer goes with the wait, nothing of the read stays.
            let waiting = asked
                .turns
                .take()
                .map(|(turns, root)| (turns.settled_within(SERVERS_WAIT), root));
            program::spawn(cx, async move {
                if let Some((settled, root)) = waiting {
                    let gone = async {
                        call.cancelled().await;
                        false
                    };
                    if !futures_lite::future::or(settled, gone).await {
                        if call.may_start() {
                            reply.send(Err(webcyclone_control_api::project::starting(&root)));
                        }
                        return;
                    }
                }
                if call.may_start() {
                    reply.send(Ok(answer(asked)));
                }
            });
            pending
        }
        Err(error) => Pending::ready(Err(error)),
    }
}

fn asked(cx: &mut State, call: &Call, input: &DiagnosticsListInput) -> Result<Asked, ApiError> {
    let limit = input.limit()?;
    // The tabs of a project of the last run that are opening again have not told the language servers yet.
    let app = project::with_documents(cx, call)?;
    let only = match &input.path {
        Some(path) => {
            let name = app.paths.name(path)?;
            if !inside::by_name(&name) {
                return Err(refusals::outside_root(path));
            }
            Some(vec![name])
        }
        None => None,
    };
    // The servers of the project that wait start as if it were shown (docs/decisions/0119).
    let turns = app.services.background.turns();
    let turns = turns.filter(ProjectTurns::is_starting).map(|turns| {
        turns.want_all();
        let root = call.project().unwrap_or(std::path::Path::new(""));
        (turns, root.to_path_buf())
    });
    Ok(Asked {
        store: app.services.diagnostics.clone(),
        paths: app.paths.clone(),
        only,
        severity: input.severity(),
        limit,
        most: DiagnosticsList::METHOD.limits.output,
        turns,
    })
}

/// All that is known of some files now, within so many bytes: what `code.check` answers (L13).
pub(super) fn of_files(
    store: DiagnosticsStore,
    paths: std::sync::Arc<ProjectPaths>,
    files: Vec<String>,
    most: usize,
) -> DiagnosticsListAnswer {
    answer(Asked {
        store,
        paths,
        only: Some(files),
        severity: Severity::Hint,
        limit: usize::MAX,
        most,
        turns: None,
    })
}

/// On a thread of the executor.
fn answer(asked: Asked) -> DiagnosticsListAnswer {
    let Asked {
        store,
        paths,
        only,
        severity,
        limit,
        most,
        turns: _,
    } = asked;
    let files: BTreeMap<String, Vec<webcyclone_core::Published>> = match &only {
        Some(names) => {
            let files = names.iter().map(|name| (name.clone(), store.of(name)));
            files.collect()
        }
        None => store.files(),
    };
    // `{"files":[],"truncated":false}` and a margin.
    let mut bytes = 64;
    let mut given = 0;
    let mut truncated = false;
    let mut answered = Vec::new();
    'files: for (path, mut published) in files {
        if !inside::by_name(&path) || !inside::by_real_path(&paths, &path) {
            continue;
        }
        published.sort_by(|a, b| a.provider.cmp(&b.provider));
        // What other people say in a review is for the person (G52): an agent would take it for a task.
        published.retain(|published| published.provider != COMMENTS_OF_A_REVIEW);
        for published in published {
            let wanted = published
                .diagnostics
                .iter()
                .filter(|diagnostic| of(diagnostic.severity) <= severity);
            let mut file = FileDiagnostics {
                path: path.clone(),
                provider: published.provider.clone(),
                version: published.version,
                diagnostics: Vec::new(),
            };
            let mut file_bytes =
                96 + inside::json_length(&path) + inside::json_length(&published.provider);
            for diagnostic in wanted {
                let length = length_at_most(diagnostic);
                if given == limit || bytes + file_bytes + length > most {
                    truncated = true;
                    if !file.diagnostics.is_empty() {
                        answered.push(file);
                    }
                    break 'files;
                }
                given += 1;
                file_bytes += length;
                file.diagnostics.push(converted(diagnostic));
            }
            if !file.diagnostics.is_empty() {
                bytes += file_bytes + 1;
                answered.push(file);
            }
        }
    }
    DiagnosticsListAnswer {
        files: answered,
        truncated,
    }
}

/// At least as many bytes as a diagnostic takes in the answer, with the comma after it: the ranges with numbers of
/// ten digits, every field there.
fn length_at_most(diagnostic: &core::Diagnostic) -> usize {
    const RANGE: usize = 110;
    let text = |text: &Option<String>| text.as_deref().map_or(0, inside::json_length);
    let related = diagnostic.related.iter().map(|related| {
        40 + RANGE
            + inside::json_length(&related.location.path)
            + inside::json_length(&related.message)
    });
    100 + RANGE
        + inside::json_length(&diagnostic.message)
        + text(&diagnostic.code)
        + text(&diagnostic.source)
        + 40
        + related.sum::<usize>()
}

fn of(severity: core::Severity) -> Severity {
    match severity {
        core::Severity::Error => Severity::Error,
        core::Severity::Warning => Severity::Warning,
        core::Severity::Information => Severity::Information,
        core::Severity::Hint => Severity::Hint,
    }
}

fn converted(diagnostic: &core::Diagnostic) -> Diagnostic {
    Diagnostic {
        range: diagnostic.range.into(),
        severity: of(diagnostic.severity),
        message: diagnostic.message.clone(),
        code: diagnostic.code.clone(),
        source: diagnostic.source.clone(),
        tags: diagnostic
            .tags
            .iter()
            .map(|tag| match tag {
                core::DiagnosticTag::Unnecessary => Tag::Unnecessary,
                core::DiagnosticTag::Deprecated => Tag::Deprecated,
            })
            .collect(),
        related: diagnostic
            .related
            .iter()
            .map(|related| Related {
                path: related.location.path.clone(),
                range: related.location.range.into(),
                message: related.message.clone(),
            })
            .collect(),
    }
}
