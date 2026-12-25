//! `search.results` (docs/decisions/0107; review B of stage 5, finding A3): what a search source of a third-party
//! plugin gives Search Everywhere. The source is asked by the service of the project the palette asks
//! (`SearchResults::start_source`: the query, the limit and the cut of labels of a search of every source of its
//! kind), on the main thread in the area of the agent; its results are read and put in the order of the palette on the
//! thread of the server, up to the time the agent gave. Nothing opens: what a result opens is data.

use std::{cmp::Reverse, future::Future, time::Duration};

use webcyclone_control_api::{
    Call, Handlers, Pending,
    search::{
        Argument, SearchKind, SearchResult, SearchResults, SearchResultsAnswer, SearchResultsInput,
        Target, TargetKind, refusals,
    },
    tool_windows::Span,
    types::{Error, Range},
};
use webcyclone_core::{
    ErrorCode, SearchUpdate,
    api::{
        errors::ApiError,
        search::{self as contract, SearchOptions, SearchSource, SearchTarget},
        secret_files::is_secret,
    },
};
use webcyclone_ui::State;

use super::{acting, inside, project, shown};

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<SearchResults>(|cx, call, input| match start(cx, &call, input) {
        Ok(answer) => Pending::new(answer),
        Err(error) => Pending::ready(Err(error)),
    });
}

fn start(
    cx: &mut State,
    call: &Call,
    input: SearchResultsInput,
) -> Result<impl Future<Output = Result<SearchResultsAnswer, ApiError>> + Send + use<>, ApiError> {
    let app = project::of_call(cx, call)?;
    let source = input.source.clone();
    let Some(entry) = app.registry.find::<SearchSource>(&source) else {
        let sources = app.registry.all::<SearchSource>();
        let theirs = sources.iter().filter(|entry| {
            let is_of_the_code = entry.value.kind != contract::SearchKind::Actions;
            is_of_the_code || shown::is_theirs(&app, entry.plugin.as_str())
        });
        let known: Vec<&str> = theirs.map(|entry| entry.value.id.as_str()).collect();
        let unknown = refusals::unknown(&source, known.iter().copied());
        return Err(acting::unless_not_registered(
            &app,
            "search source",
            &source,
            "plugins.list",
            unknown,
        ));
    };
    let plugin = entry.plugin.to_string();
    let kind = entry.value.kind;
    let is_theirs = shown::is_theirs(&app, &plugin);
    // The files, the symbols and the text of the project are the agent's to look for (L12, docs/decisions/0212).
    if !is_theirs && kind == contract::SearchKind::Actions {
        return Err(refusals::built_in(&source, &plugin));
    }
    // What nobody types is nothing to look for; two spaces in a text are something (`SearchResults::start`).
    let is_nothing = match kind {
        contract::SearchKind::Text => input.text.is_empty(),
        _ => input.text.trim().is_empty(),
    };
    if is_nothing {
        return Err(refusals::nothing_typed(&source));
    }
    let options = SearchOptions {
        directory: input.directory.clone(),
        match_case: input.match_case.unwrap_or(false),
        whole_word: input.whole_word.unwrap_or(false),
        regular_expression: input.regular_expression.unwrap_or(false),
        files: input.files.clone().unwrap_or_default(),
    };
    // The limit of the call of the source is the time the agent waits: the core ends it then, no timer here.
    let within = Duration::from_secs(u64::from(input.seconds()));
    let run =
        app.services
            .search
            .start_source(&source, &input.text, input.limit(), &options, within)?;
    let Some(mut run) = run else {
        return Err(refusals::unknown(&source, std::iter::empty()));
    };
    let plugins = app.plugins_service.clone();
    Ok(async move {
        let mut results: Vec<contract::SearchResult> = Vec::new();
        let ended = loop {
            match run.next().await {
                Some(SearchUpdate::Results { results: added, .. }) => {
                    let added = added.into_iter();
                    results.extend(added.filter(|result| is_theirs || is_given(&result.target)));
                    // Stable: of equal ranks the earlier one stays first, as the palette shows them.
                    results.sort_by_key(|result| Reverse(result.rank));
                }
                Some(SearchUpdate::Ended { result, .. }) => break result,
                None => break Ok(()),
            }
        };
        let (has_ended, plugin_error) = match ended {
            Ok(()) => (true, None),
            // Its code still searched when the time the agent waits ran out: the core ended it, as typing on does.
            Err(error) if error.code == ErrorCode::CallTimeout.as_str() => (false, None),
            Err(error) if shown::is_unanswered(&error.code) && results.is_empty() => {
                return Err(shown::with_state(error, &plugins, &plugin));
            }
            Err(error) => (true, Some(Error::from(error))),
        };
        Ok(SearchResultsAnswer {
            source,
            plugin,
            kind: match kind {
                contract::SearchKind::Files => SearchKind::Files,
                contract::SearchKind::Symbols => SearchKind::Symbols,
                contract::SearchKind::Actions => SearchKind::Actions,
                contract::SearchKind::Text => SearchKind::Text,
            },
            results: results.into_iter().map(result).collect(),
            ended: has_ended,
            plugin_error,
        })
    })
}

/// Of a search of WebCyclone: a file outside of the project, or with passwords and keys, is no answer for an agent.
fn is_given(target: &SearchTarget) -> bool {
    let path = match target {
        SearchTarget::File(path) => path,
        SearchTarget::Location(location) => &location.path,
        SearchTarget::Command(_) => return false,
    };
    inside::by_name(path) && !is_secret(path)
}

fn result(result: contract::SearchResult) -> SearchResult {
    // In UTF-16 code units of the label as the core cut it (`labels::bound` in `search.add`).
    let matches = result.matches.iter().map(|span| Span {
        start: span.start,
        end: span.end,
    });
    SearchResult {
        label: result.label,
        matches: matches.collect(),
        detail: result.detail,
        icon: result.icon.as_ref().map(webcyclone_ui::reading::icon_name),
        rank: result.rank,
        target: match result.target {
            SearchTarget::File(path) => Target {
                kind: TargetKind::File,
                path: Some(path),
                range: None,
                command: None,
                arguments: Vec::new(),
            },
            SearchTarget::Location(location) => Target {
                kind: TargetKind::Location,
                path: Some(location.path),
                range: Some(Range::from(location.range)),
                command: None,
                arguments: Vec::new(),
            },
            SearchTarget::Command(command) => Target {
                kind: TargetKind::Command,
                path: None,
                range: None,
                command: Some(command.command),
                arguments: command
                    .arguments
                    .into_iter()
                    .map(|argument| Argument {
                        name: argument.name,
                        value: argument.value.into(),
                    })
                    .collect(),
            },
        },
    }
}
