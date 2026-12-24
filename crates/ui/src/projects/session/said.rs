//! What the person is told about the set of projects, about a project of it that does not open and about a file of their
//! data that is not written (REL-3, docs/decisions/0044, 0047). The texts are resources (QA-4).

use std::path::Path;

use rust_i18n::t;
use webcyclone_core::{api::errors::ApiError, writes::Failure};

use super::file;

/// What the person is told about the set and its projects (QA-4: the texts are resources).
fn told(code: &str, place: String, texts: [std::borrow::Cow<'_, str>; 3]) -> ApiError {
    let [message, expected, fix] = texts.map(std::borrow::Cow::into_owned);
    ApiError {
        code: code.into(),
        place,
        message,
        expected,
        fix,
        source: None,
    }
}

pub(crate) fn place_of_file(file: &Path) -> String {
    t!("session.place_file", path = file.display().to_string()).into_owned()
}

pub(crate) fn place_of_project(root: &Path) -> String {
    t!("session.place_project", path = root.display().to_string()).into_owned()
}

pub(crate) fn project_gone(root: &Path) -> ApiError {
    let texts = [
        t!("session.gone"),
        t!("session.gone_expected"),
        t!("session.gone_fix"),
    ];
    told("app.project-gone", place_of_project(root), texts)
}

pub(crate) fn unreadable_file(file: &Path, reason: &str) -> ApiError {
    let texts = [
        t!("session.unreadable_file", reason = reason),
        t!("session.unreadable_file_expected"),
        t!("session.unreadable_file_fix"),
    ];
    told("app.session-unreadable", place_of_file(file), texts)
}

pub(crate) fn newer_file(file: &Path, version: i64) -> ApiError {
    let texts = [
        t!("session.newer", version = version.to_string()),
        t!(
            "session.newer_expected",
            version = file::VERSION.to_string()
        ),
        t!("session.newer_fix"),
    ];
    told("app.session-newer", place_of_file(file), texts)
}

pub(crate) fn unwritable_file(file: &Path, reason: &str, failure: Failure) -> ApiError {
    let texts = [
        t!("session.unwritable", reason = reason),
        t!("session.unwritable_expected"),
        fix(failure).into(),
    ];
    told("app.session-unwritable", place_of_file(file), texts)
}

pub(crate) fn kept_by_another(lock: &Path) -> ApiError {
    let texts = [
        t!("session.kept_by_another"),
        t!("session.kept_by_another_expected"),
        t!("session.kept_by_another_fix"),
    ];
    told("app.session-kept", place_of_file(lock), texts)
}

pub(crate) fn late_file(file: &Path, seconds: &str) -> ApiError {
    let texts = [
        t!("session.late_file", seconds = seconds),
        t!("session.late_file_expected"),
        t!("session.late_file_fix"),
    ];
    told("app.session-late", place_of_file(file), texts)
}

pub(crate) fn late_settings(seconds: &str) -> ApiError {
    let texts = [
        t!("session.late_settings", seconds = seconds),
        t!("session.late_settings_expected"),
        t!("session.late_settings_fix"),
    ];
    told(
        "app.settings-late",
        t!("session.place_settings").into_owned(),
        texts,
    )
}

pub(crate) fn late_project(root: &Path, seconds: &str) -> ApiError {
    let texts = [
        t!("session.late_project", seconds = seconds),
        t!("session.late_project_expected"),
        t!("session.late_project_fix"),
    ];
    told("app.project-late", place_of_project(root), texts)
}

/// What the person does about a file of the data that is not written.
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

/// The list of recent projects (UI-8) is not written: the projects opened in this run are in the list of this run only.
pub(crate) fn recent(file: Option<&Path>, reason: &str, failure: Failure) -> ApiError {
    let place = match file {
        Some(file) => place_of_file(file),
        None => t!("unwritten.recent_place").into_owned(),
    };
    let texts = [
        t!("unwritten.recent", reason = reason),
        t!("unwritten.expected"),
        fix(failure).into(),
    ];
    told("app.recent-unwritable", place, texts)
}

/// The directory is an open project that was renamed or moved while it is open (docs/decisions/0044).
pub(crate) fn renamed(path: &Path, old: &Path) -> ApiError {
    let texts = [
        t!("projects.renamed", old = old.display().to_string()),
        t!("projects.renamed_expected"),
        t!("projects.renamed_fix"),
    ];
    let place = t!("open.project", path = path.display().to_string());
    told("app.project-renamed", place.into_owned(), texts)
}
