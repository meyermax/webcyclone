//! A file the application keeps for the user that cannot be written — the set of open projects, the recent
//! projects (docs/decisions/0047). Their writes come again by themselves, so the user is told once for each
//! reason until a write in the directory of the data works again, and what to do follows from the reason:
//! room on the disk is the answer to a full disk only. A refusal of the process has the message of the
//! window (`webcyclone_ui::follow_write_refusal`), which says it for every file at once.

use std::path::Path;

use gpui_kit::App;
use rust_i18n::t;
use webcyclone_core::{
    api::errors::ApiError,
    writes::{self, Failure, Place},
};

use crate::{active_project, welcome};

/// Tells the user, in the project in front or else in the window without a project, unless they know —
/// also from the message of the window about a refusal of the process, which a card would hide.
pub(crate) fn tell(error: ApiError, failure: Failure, cx: &mut App) {
    let refused = failure == Failure::RefusedToProcess || writes::is_refused();
    if refused || !writes::is_news(Place::Data, failure) {
        return;
    }
    match active_project(cx) {
        Some(app) => app.messages.not_used(vec![error]),
        None => welcome::tell(error, cx),
    }
}

/// What the user does about a file of the data that is not written.
pub(crate) fn fix(failure: Failure) -> String {
    let fix = match failure {
        Failure::NoRoom => t!("unwritten.fix_no_room"),
        Failure::ReadOnlyDisk => t!("unwritten.fix_read_only"),
        Failure::NotPermitted => t!("unwritten.fix_not_permitted"),
        Failure::RefusedToProcess => t!("unwritten.fix_refused"),
        Failure::Other => t!("unwritten.fix_other"),
    };
    fix.into_owned()
}

/// The error of a write of a file of the data with why it failed, if it does not carry it yet: the lock of
/// the list of recent projects is made without the core. Waits for the disk: in the background (AR-4).
pub(crate) fn why(file: Option<&Path>, error: std::io::Error) -> std::io::Error {
    match file {
        Some(file) => writes::failed_to_write(Place::Data, file, error),
        None => error,
    }
}

/// The list of recent projects (UI-8) is not written: the projects opened in this run are in the list of
/// this run only.
pub(crate) fn recent(file: Option<&Path>, error: &std::io::Error, cx: &mut App) {
    let failure = Failure::found_in(error).unwrap_or(Failure::Other);
    let place = match file {
        Some(file) => t!("session.place_file", path = file.display().to_string()),
        None => t!("unwritten.recent_place"),
    };
    let error = ApiError {
        code: "app.recent-unwritable".into(),
        place: place.into_owned(),
        message: t!("unwritten.recent", reason = error.to_string()).into_owned(),
        expected: t!("unwritten.expected").into_owned(),
        fix: fix(failure),
        source: None,
    };
    tell(error, failure, cx);
}
