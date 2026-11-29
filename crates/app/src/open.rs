//! A directory opens as a project (UI-8): by Open Project…, from Recent Projects and when the system sends it
//! — `open -a WebCyclone <directory>`, a directory dropped on the icon in the Dock, "Open With". The same
//! directory a second time brings its project to the front; a file is not opened, the user is told that
//! projects are directories. The disk is looked at in the background (AR-4).

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, PathPromptOptions};
use rust_i18n::t;
use webcyclone_core::{ErrorCode, api::errors::ApiError};
use webcyclone_ui::alive::Alive;

use crate::{
    Opened, active_project, open_project,
    projects::{self, process},
    tabs, welcome,
};

/// The command Open Project…: the system asks for one directory; nothing changes when the user cancels. Also
/// without a window, from the menu.
pub(crate) fn ask_for_directory(_window: Option<AnyWindowHandle>, cx: &mut App) {
    // One choice at a time: the system would open a second panel beside the first (docs/decisions/0044).
    if std::mem::replace(&mut cx.default_global::<Choosing>().0, true) {
        return;
    }
    let options = PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t!("open.prompt").into()),
    };
    let chosen = cx.prompt_for_paths(options);
    let alive = Alive::of(cx);
    cx.spawn(async move |cx| {
        let chosen = chosen.await;
        if !alive.is_alive() {
            return;
        }
        cx.update(|cx| cx.default_global::<Choosing>().0 = false);
        cx.update(|cx| match chosen {
            Ok(Ok(Some(paths))) => {
                if let Some(directory) = paths.into_iter().next() {
                    open_directory(directory, cx);
                }
            }
            // Cancelled.
            Ok(Ok(None)) | Err(_) => {}
            Ok(Err(error)) => tell(
                ErrorCode::ProjectUnreadable.error(
                    t!("open.place"),
                    t!("open.no_prompt", reason = format!("{error:#}")),
                    t!("open.expected"),
                    t!("open.no_prompt_fix"),
                ),
                cx,
            ),
        });
    })
    .detach();
}

/// The system asks for a directory now (Open Project…).
#[derive(Default)]
struct Choosing(bool);

impl gpui_kit::Global for Choosing {}

/// Opens the directory as a project, or brings its project to the front if it is open. What is not a
/// directory is not opened: the user is told why.
pub fn open_directory(directory: PathBuf, cx: &mut App) {
    if !projects::is_started(cx) {
        return;
    }
    let looked = cx.background_spawn(async move {
        let found = std::fs::metadata(&directory);
        (found.map(|found| found.is_dir()), directory)
    });
    let alive = Alive::of(cx);
    cx.spawn(async move |cx| {
        let (found, directory) = looked.await;
        if !alive.is_alive() {
            return;
        }
        let refused = match found {
            Ok(true) => None,
            Ok(false) => Some(t!("open.not_a_directory")),
            Err(error) => Some(t!("open.not_there", reason = error.to_string())),
        };
        if let Some(why) = refused {
            let error = not_a_directory(&directory, why.into_owned());
            cx.update(|cx| tell(error, cx));
            return;
        }
        let opening = cx.update(|cx| {
            let startup = (process(cx).opening)(directory);
            open_project(startup, cx)
        });
        let opened = opening.await;
        if !alive.is_alive() {
            return;
        }
        cx.update(|cx| match opened {
            Ok(Opened::New(app) | Opened::AlreadyOpen(app)) => tabs::activate(&app, cx),
            Err(error) => {
                let message = format!("{error:#}");
                let error = ErrorCode::ProjectUnreadable.error(
                    t!("open.place"),
                    message,
                    t!("open.expected"),
                    t!("open.fix"),
                );
                tell(error, cx);
            }
        });
    })
    .detach();
}

/// What the system sends to the application that runs (`on_open_urls` of GPUI): URLs of files. Each
/// directory opens as a project; anything else is not opened, and the user is told so.
pub fn open_from_system(urls: Vec<String>, cx: &mut App) {
    for url in urls {
        match file_path(&url) {
            Some(path) => open_directory(path, cx),
            None => tell(not_a_file_url(&url), cx),
        }
    }
}

/// What the user is told about a path that is not opened as a project, and why.
pub(crate) fn not_a_directory(directory: &Path, why: String) -> ApiError {
    let place = t!("open.project", path = directory.display().to_string());
    ErrorCode::ProjectNotADirectory.error(place, why, t!("open.expected"), t!("open.fix"))
}

/// Why a URL the system sent is not a directory, for the user.
pub(crate) fn not_a_file_url(url: &str) -> ApiError {
    ErrorCode::ProjectNotADirectory.error(
        t!("open.project", path = url),
        t!("open.not_a_file_url"),
        t!("open.expected"),
        t!("open.fix"),
    )
}

/// Why a directory the system sent at the start is not opened: it is a file, or it is not there.
pub(crate) fn not_opened(directory: &Path, error: Option<std::io::Error>) -> ApiError {
    let why = match error {
        None => t!("open.not_a_directory").into_owned(),
        Some(error) => t!("open.not_there", reason = error.to_string()).into_owned(),
    };
    not_a_directory(directory, why)
}

/// The path of a URL `file://`, as the system writes it: an empty host or `localhost`, the bytes of the
/// path escaped with `%`.
pub(crate) fn file_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let path = match rest.strip_prefix("localhost") {
        Some(path) => path,
        None => rest,
    };
    if !path.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut raw = path.bytes();
    while let Some(byte) = raw.next() {
        match byte {
            b'%' => {
                let high = raw.next().and_then(|digit| (digit as char).to_digit(16))?;
                let low = raw.next().and_then(|digit| (digit as char).to_digit(16))?;
                bytes.push((high * 16 + low) as u8);
            }
            byte => bytes.push(byte),
        }
    }
    // A directory ends with a slash; the root is only one.
    while bytes.len() > 1 && bytes.ends_with(b"/") {
        bytes.pop();
    }
    Some(path_of_bytes(bytes))
}

#[cfg(unix)]
fn path_of_bytes(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt as _;
    PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

#[cfg(not(unix))]
fn path_of_bytes(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
}

/// Tells the user in the window in front: the one of the project, else the window without a project, which
/// opens if it is not there (the system started the application with a file).
fn tell(error: ApiError, cx: &mut App) {
    match active_project(cx) {
        Some(app) => app.messages.command_refused(error),
        None => {
            welcome::open_without_project(cx);
            welcome::tell(error, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-8: the URLs the system sends for directories, with spaces, letters that are not Latin and a
    /// trailing slash; what is not a file URL is not a path.
    #[test]
    fn ui8_the_system_sends_file_urls_of_directories() {
        let path = |url: &str| file_path(url).map(|path| path.to_string_lossy().into_owned());
        assert_eq!(path("file:///work/app/").as_deref(), Some("/work/app"));
        assert_eq!(
            path("file:///work/my%20app/").as_deref(),
            Some("/work/my app")
        );
        assert_eq!(
            path("file:///work/%D0%BF%D1%80%D0%BE%D0%B5%D0%BA%D1%82").as_deref(),
            Some("/work/проект")
        );
        assert_eq!(path("file://localhost/work/a").as_deref(), Some("/work/a"));
        assert_eq!(path("file:///").as_deref(), Some("/"));
        assert_eq!(path("https://example.com/a"), None);
        assert_eq!(path("file://host/a"), None);
        assert_eq!(path("file:///a%2"), None);
        assert_eq!(path("file:///a%zz"), None);
    }
}
