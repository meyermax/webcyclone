//! `code.rename` and `code.format` (L13, LG-146, docs/decisions/0212, section 10): what the agent wants is found, the person
//! is asked ([`super::asking`]), and it is done in one step of undo, only while the texts are the ones the person agreed to.
//!
//! All of it is the agent's ([`ForAgent`], docs/decisions/0102): a file that is shown to the servers for a while and a text
//! that changes are events that the code of third-party plugins hears.

use std::{path::PathBuf, sync::Arc};

use rust_i18n::t;
use webcyclone_control_api::{
    Handlers,
    code::{
        ChangedFile, CodeCheck, CodeCheckAnswer, CodeCheckInput, CodeFormat, CodeFormatAnswer,
        CodeFormatInput, CodeRename, CodeRenameAnswer, CodeRenameInput, MOST_FILES, NotChecked,
        NotFormatted, new_name, refusals,
    },
    errors::invalid_params,
    project::opening,
    question,
    table::Spec,
};
use webcyclone_core::{
    DiagnosticsStore, ErrorCode, ForAgent, ProjectPaths,
    api::{errors::ApiError, secret_files::is_secret},
    documents::DocumentService,
};
use webcyclone_ui::{
    State,
    editor::{
        problems::by_an_agent::Checks,
        refactor::plan::Plan,
        source::by_an_agent::{Changes, Made, difference},
    },
};

use super::{
    asking::{Asking, trusted},
    code::{Asked, answered, asked},
    diagnostics, inside,
};
use crate::projects::Application;

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<CodeRename>(|cx, call, input: CodeRenameInput| {
        let method = CodeRename::METHOD.name;
        let wanted = trusted(cx, &call, method).and_then(|(app, asking)| {
            let to = new_name(method, &input.to)?;
            let place = (input.path, input.line, input.name, input.character);
            let asked = asked(cx, &call, method, place)?;
            let changes = changes(cx, &app)?;
            Ok((Here::from(&app), asking, asked, changes, to))
        });
        answered(cx, call, wanted, |(here, asking, asked, changes, to)| {
            ForAgent::new(async move { rename(&here, &asking, asked, &changes, to).await })
        })
    });
    handlers.long::<CodeCheck>(|cx, call, input: CodeCheckInput| {
        let method = CodeCheck::METHOD.name;
        let wanted = trusted(cx, &call, method).and_then(|(app, asking)| {
            let paths = files_of(&app, method, &input.paths)?;
            let checks = Checks::of(&app.project).ok_or_else(|| opening(&app.root))?;
            let store = app.services.diagnostics.clone();
            Ok((Here::from(&app), asking, checks, store, paths))
        });
        answered(
            cx,
            call,
            wanted,
            |(here, asking, checks, store, paths)| async move {
                check(&here, &asking, &checks, store, paths).await
            },
        )
    });
    handlers.long::<CodeFormat>(|cx, call, input: CodeFormatInput| {
        let method = CodeFormat::METHOD.name;
        let wanted = trusted(cx, &call, method).and_then(|(app, asking)| {
            let paths = files_of(&app, method, &input.paths)?;
            let changes = changes(cx, &app)?;
            Ok((Here::from(&app), asking, changes, paths))
        });
        answered(cx, call, wanted, |(here, asking, changes, paths)| {
            ForAgent::new(async move { format(&here, &asking, &changes, paths).await })
        })
    });
}

/// What the work needs of the project, off the main thread.
struct Here {
    paths: Arc<ProjectPaths>,
    documents: DocumentService,
    root: PathBuf,
}

impl From<&Application> for Here {
    fn from(app: &Application) -> Self {
        Self {
            paths: app.paths.clone(),
            documents: app.documents.clone(),
            root: app.root.clone(),
        }
    }
}

/// The linters look through the files after the person agreed; the answer has what is known of them then.
async fn check(
    here: &Here,
    asking: &Asking,
    checks: &Checks,
    store: DiagnosticsStore,
    paths: Vec<String>,
) -> Result<CodeCheckAnswer, ApiError> {
    let method = CodeCheck::METHOD;
    are_ours(&here.paths, method.name, &paths)?;
    let what = t!("agent_asks.check", files = paths.len());
    asking.allowed(&what, paths.clone(), None).await?;
    let failed = checks.check(&paths).await.into_iter();
    let failed = failed.map(|(by, reason)| NotChecked { by, reason });
    // The reasons need some room too.
    let most = method.limits.output / 2;
    let known = diagnostics::of_files(store, here.paths.clone(), paths, most);
    Ok(CodeCheckAnswer {
        files: known.files,
        truncated: known.truncated,
        failed: failed.collect(),
    })
}

fn changes(cx: &State, app: &Application) -> Result<Changes, ApiError> {
    Changes::of(&app.project, &cx.editor).ok_or_else(|| opening(&app.root))
}

/// The names of the files that an agent names, each once.
fn files_of(
    app: &Application,
    method: &'static str,
    given: &[String],
) -> Result<Vec<String>, ApiError> {
    if given.is_empty() || given.len() > MOST_FILES {
        let count = given.len();
        return Err(invalid_params(
            method,
            format!("`paths` has {count} files, not 1 to {MOST_FILES}"),
        ));
    }
    let mut paths: Vec<String> = Vec::new();
    for given in given {
        let path = app.paths.name(given)?;
        if !inside::by_name(&path) || is_secret(&path) {
            return Err(refusals::outside_root(method, given));
        }
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    Ok(paths)
}

/// Every file of a change is one of the project, by its real path too, and none has passwords or keys.
fn are_ours(paths: &ProjectPaths, method: &'static str, files: &[String]) -> Result<(), ApiError> {
    let is_ours = |path: &&String| {
        inside::by_name(path) && !is_secret(path) && inside::by_real_path(paths, path)
    };
    match files.iter().find(|path| !is_ours(path)) {
        Some(path) => Err(refusals::outside_root(method, path)),
        None => Ok(()),
    }
}

fn names_of(plan: &Plan) -> Vec<String> {
    let documents = plan.documents.iter();
    documents.map(|document| document.name.clone()).collect()
}

/// Does what the person agreed to; a text that is another one by now stops it before anything is written.
async fn make(changes: &Changes, method: &'static str, plan: Plan) -> Result<Made, ApiError> {
    changes.make(plan).await.map_err(|error| {
        match error.code == ErrorCode::DocumentsStale.as_str() {
            true => question::changed(method, &error.place),
            false => error,
        }
    })
}

async fn rename(
    here: &Here,
    asking: &Asking,
    mut asked: Asked,
    changes: &Changes,
    to: String,
) -> Result<CodeRenameAnswer, ApiError> {
    let method = CodeRename::METHOD.name;
    let (document, at) = asked.place().await?;
    let path = document.path.clone();
    let pending = changes.renaming(document, at, to.clone()).await;
    let pending = pending.map_err(|error| match error.code.as_str() {
        "editor.not-renamed" => refusals::not_renamed(method, &path, &error),
        _ => asked.refused(error),
    })?;
    if !pending.conflicts.is_empty() {
        let places = pending.conflicts.iter();
        let places = places.map(|conflict| format!("{}: {}", conflict.place(), conflict.what));
        let places: Vec<String> = places.collect();
        return Err(refusals::name_taken(method, &to, &places));
    }
    let plan = pending.plan;
    let made = match plan.is_empty() {
        // It has this name already.
        true => Made::default(),
        false => {
            are_ours(&here.paths, method, &names_of(&plan))?;
            let (places, files) = plan.count();
            let what = t!(
                "agent_asks.rename",
                old = pending.from,
                new = pending.to,
                places = places,
                files = files
            );
            let lines = plan.documents.iter().map(|document| {
                let places = document.changes.len();
                t!("agent_asks.file", path = document.name, places = places).into_owned()
            });
            let difference = difference(&plan, &here.documents);
            asking.allowed(&what, lines.collect(), difference).await?;
            make(changes, method, plan).await?
        }
    };
    let files = made.files.into_iter().map(|(path, places)| ChangedFile {
        path,
        places: u32::try_from(places).unwrap_or(u32::MAX),
    });
    Ok(CodeRenameAnswer {
        files: files.collect(),
        unsaved: made.unsaved,
    })
}

async fn format(
    here: &Here,
    asking: &Asking,
    changes: &Changes,
    paths: Vec<String>,
) -> Result<CodeFormatAnswer, ApiError> {
    let method = CodeFormat::METHOD.name;
    are_ours(&here.paths, method, &paths)?;
    // How each file is formatted is known on the main thread.
    let ways = |paths: Vec<String>| {
        let (changes, root) = (changes.clone(), here.root.clone());
        let found = asking
            .main
            .update(move |s, _| changes.files(&s.editor, paths));
        async move {
            found
                .await
                .map_err(|_| webcyclone_control_api::project::closed(&root))
        }
    };
    let (can, mut failed) = ways(paths).await?.apart();
    let mut made = Made::default();
    if !can.is_empty() {
        let what = t!("agent_asks.format", files = can.len());
        // The formatter is a program of the project: it runs after the answer.
        asking.allowed(&what, can.clone(), None).await?;
        let (plan, not_done) = changes.formatting(ways(can).await?).await;
        failed.extend(not_done);
        if !plan.is_empty() {
            made = make(changes, method, plan).await?;
        }
    }
    let failed = failed.into_iter();
    Ok(CodeFormatAnswer {
        changed: made.files.into_iter().map(|(path, _)| path).collect(),
        unsaved: made.unsaved,
        failed: failed
            .map(|(path, reason)| NotFormatted { path, reason })
            .collect(),
    })
}
