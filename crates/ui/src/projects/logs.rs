//! Show Log in Finder and Collect Logs and Diagnostic Data of the menu Help (U41, docs/decisions/0191): the log of the
//! program ([`webcyclone_core::program_log`]) in the file manager, or packed with the facts about the build into an
//! archive next to it. The archive stays on the computer: the person sends it where they want.

use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime},
};

use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Registry, TrustLevel,
    api::errors::ApiError,
    program_log::{self, Level},
    reveal_with_the_system, writes,
};

use super::{News, Program, aside};
use crate::messages::{Message, MessageKind};

/// How long the log may take to write what was said last.
const WRITTEN: Duration = Duration::from_secs(1);
/// The file of the archive with the facts.
const ABOUT: &str = "about.txt";

/// Shows the log in the file manager.
pub(super) fn show(program: &Program) {
    reveal(program, |directory| {
        let file = directory.join(program_log::FILE);
        // Nothing was said yet, or the disk took nothing.
        Ok(if file.exists() { file } else { directory })
    });
}

/// Packs the logs with the facts about what runs, and shows the archive.
pub(super) fn collect(program: &Program, registry: &Registry) {
    let about = about(registry);
    reveal(program, move |directory| {
        collected(&directory, &about, SystemTime::now()).map_err(|error| error.to_string())
    });
}

/// What the program told the person goes into the log too.
pub(crate) fn said(message: &Message) {
    let level = match message.kind {
        MessageKind::NotTrue => Level::Info,
        MessageKind::NotUsed => Level::Warning,
        MessageKind::CommandRefused | MessageKind::CommandFailed => Level::Error,
    };
    for error in &message.errors {
        program_log::say(level, &line_of(message, error));
    }
}

fn line_of(message: &Message, error: &ApiError) -> String {
    let title = match message.kind {
        MessageKind::NotTrue => t!("logs.not_any_more").into_owned(),
        _ => message.title(),
    };
    format!(
        "{title}: {}: {}: {}",
        error.code, error.place, error.message
    )
}

/// A project opened in a window, or its window closed.
pub(super) fn project(root: &Path, opened: bool) {
    let what = if opened { "opened" } else { "closed" };
    program_log::say(Level::Info, &format!("Project {what}: {}", root.display()));
}

/// Shows what `find` finds in the directory of the logs, on a thread that may wait; why it did not, in a card.
fn reveal(
    program: &Program,
    find: impl FnOnce(PathBuf) -> Result<PathBuf, String> + Send + 'static,
) {
    let (say, rings) = (program.0.say.clone(), program.0.rings.clone());
    aside(move || {
        program_log::flush(WRITTEN);
        let directory = program_log::directory();
        let shown = directory
            .ok_or_else(|| t!("logs.none").into_owned())
            .and_then(find)
            .and_then(|found| reveal_with_the_system(&found, None));
        if let Err(reason) = shown {
            let _ = say.try_send(News::Told(not_shown(&reason)));
            rings.ring_all();
        }
    });
}

fn not_shown(reason: &str) -> ApiError {
    ErrorCode::SystemCannotOpen.error(
        t!("logs.place"),
        t!("logs.not_shown", reason = reason),
        t!("logs.expected"),
        t!("logs.fix"),
    )
}

/// The build, the system and the plugins: what a report about a mistake needs, and nothing about the projects.
fn about(registry: &Registry) -> String {
    let mut lines = vec![
        build(),
        format!(
            "System: {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    ];
    let mut plugins = registry.plugins();
    plugins.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    let plugins = plugins.iter().map(|plugin| {
        let kind = match plugin.trust {
            TrustLevel::BuiltIn => "built in",
            TrustLevel::ThirdParty => "third-party",
        };
        format!("Plugin: {} {} ({kind})", plugin.id, plugin.version)
    });
    lines.extend(plugins);
    lines.join("\n") + "\n"
}

/// The program and its version, the first line of the log and of the facts.
pub fn build() -> String {
    format!("WebCyclone {}", env!("CARGO_PKG_VERSION"))
}

/// The archive with the logs of `directory` and the facts, in the same directory.
fn collected(directory: &Path, about: &str, at: SystemTime) -> std::io::Result<PathBuf> {
    // `2026-12-25T09:41:07.123Z` without what a name of a file cannot have or need not.
    let moment = program_log::moment(at);
    let moment = moment.split('.').next().unwrap_or(&moment).replace(':', "");
    let name = format!("webcyclone-logs-{moment}");
    let folder = directory.join(&name);
    writes::create_dir_all(&folder, None)?;
    let packed = (|| {
        writes::create(&folder.join(ABOUT))?.write_all(about.as_bytes())?;
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let file = entry.file_name();
            // The log and the older ones; not the archives of the last times.
            if file.to_string_lossy().starts_with(program_log::FILE) {
                let mut copy = writes::create(&folder.join(file))?;
                std::io::copy(&mut fs::File::open(entry.path())?, &mut copy)?;
            }
        }
        pack(directory, &name)
    })();
    // Only the archive stays.
    let _ = fs::remove_dir_all(&folder);
    packed
}

/// Packs a folder of `directory` with a program of the system.
fn pack(directory: &Path, folder: &str) -> std::io::Result<PathBuf> {
    let (program, arguments, archive): (_, &[&str], _) = if cfg!(target_os = "macos") {
        (
            "/usr/bin/ditto",
            &["-c", "-k", "--keepParent"],
            format!("{folder}.zip"),
        )
    } else {
        ("/usr/bin/tar", &["-czf"], format!("{folder}.tar.gz"))
    };
    let mut command = Command::new(program);
    command.args(arguments);
    match cfg!(target_os = "macos") {
        true => command.args([folder, &archive]),
        false => command.args([&archive, folder]),
    };
    let done = command
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()?;
    match done.status.success() {
        true => Ok(directory.join(archive)),
        false => {
            let told = String::from_utf8_lossy(&done.stderr);
            Err(std::io::Error::other(told.trim().to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U41: the log has what the cards say, with the code and the place.
    #[test]
    fn u41_the_log_has_what_the_person_was_told() {
        let error = not_shown("no Finder");
        let line = |kind| {
            line_of(
                &Message {
                    kind,
                    errors: vec![error.clone()],
                },
                &error,
            )
        };
        let says =
            "system.cannot-open: the log of the program: the logs cannot be shown: no Finder";
        let failed = line(MessageKind::CommandFailed);
        assert_eq!(failed, format!("{}: {says}", t!("messages.command_failed")));
        assert_eq!(
            line(MessageKind::NotTrue),
            format!("Not true any more: {says}")
        );
    }

    /// U41: the archive has the logs and the facts about the build and its plugins, not the archives of the last times;
    /// the folder it is packed from does not stay.
    #[cfg(target_os = "macos")]
    #[test]
    fn u41_the_logs_are_packed_with_the_facts() {
        let logs = tempfile::tempdir().unwrap();
        for (name, text) in [
            (program_log::FILE, "now\n"),
            ("webcyclone.log.1", "before\n"),
            ("webcyclone-logs-2026-01-01T000000.zip", "an old archive"),
        ] {
            fs::write(logs.path().join(name), text).unwrap();
        }
        let registry = Registry::new();
        let (app, _requests) =
            crate::projects::plugin::plugin(crate::projects::plugin::Scope::Process);
        registry.register(app, TrustLevel::BuiltIn).unwrap();
        let about = about(&registry);
        let version = env!("CARGO_PKG_VERSION");
        assert!(
            about.starts_with(&format!("WebCyclone {version}\nSystem: macos ")),
            "{about}"
        );
        assert!(
            about.ends_with(&format!("Plugin: app {version} (built in)\n")),
            "{about}"
        );

        let at = std::time::UNIX_EPOCH + Duration::from_secs(1_798_191_667);
        let archive = collected(logs.path(), &about, at).unwrap();
        let name = "webcyclone-logs-2026-12-25T094107";
        assert_eq!(archive, logs.path().join(format!("{name}.zip")));
        assert!(!logs.path().join(name).exists());

        let out = tempfile::tempdir().unwrap();
        let unpacked = Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .args([&archive, out.path()])
            .status();
        assert!(unpacked.unwrap().success());
        let read = |file: &str| fs::read_to_string(out.path().join(name).join(file)).unwrap();
        assert_eq!(read(program_log::FILE), "now\n");
        assert_eq!(read("webcyclone.log.1"), "before\n");
        assert_eq!(read(ABOUT), about);
        assert_eq!(fs::read_dir(out.path().join(name)).unwrap().count(), 3);
    }
}
