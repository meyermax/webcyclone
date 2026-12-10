//! The file of a recording (AG-9, docs/decisions/0095): `recordings/<name>.json` in the folder of the plugin, JSON
//! that a person and an agent read and edit. The keys in a fixed order, a call into the plugin over several lines,
//! each call of a service on one line: a diff of two recordings shows the calls that changed.
//!
//! Where the recordings are is decided here and only here ([`recordings_folder`]); the name of a recording is a name
//! of a file ([`check_name`]), and a recording that is there is never written over.

use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::Value as Json;
use webcyclone_core::{ErrorCode, api::errors::ApiError, writes};

/// The version of the format of a recording.
pub const FORMAT: &str = "webcyclone-recording/1";

/// The folder of the recordings in the folder of a plugin.
pub const RECORDINGS: &str = "recordings";

/// The longest name of a recording, in characters.
pub const LONGEST_NAME: usize = 64;

/// The file of the key of the fingerprints of marked values in the data of the application: a secret of the
/// installation, never in a recording and never in the configuration (AG-10).
pub const KEY_FILE: &str = "recording.key";

/// Where the recordings of a plugin are: `recordings/` of its folder (AG-9, question 4 of docs/decisions/0091).
pub fn recordings_folder(plugin_folder: &Path) -> PathBuf {
    plugin_folder.join(RECORDINGS)
}

/// The file of the recording `name` of a plugin.
pub fn recording_file(plugin_folder: &Path, name: &str) -> PathBuf {
    recordings_folder(plugin_folder).join(format!("{name}.json"))
}

/// Whether `path`, relative to the folder of a plugin, is in its recordings: what the watchers of plugins do not
/// look at — a recording is not the code of the plugin.
pub fn is_recording_path(relative: &Path) -> bool {
    relative
        .components()
        .next()
        .is_some_and(|first| first.as_os_str() == RECORDINGS)
}

/// A name of a recording is a name of a file that an agent and a person type: lowercase Latin letters, digits and
/// dashes, a letter or a digit first, at most [`LONGEST_NAME`] characters. So it is one printable line, without a
/// separator of a path, without a dot first, and the same on a disk that does not tell cases apart.
pub fn check_name(name: &str) -> Result<(), ApiError> {
    let problem = if name.is_empty() {
        Some("it is empty".to_owned())
    } else if name.chars().count() > LONGEST_NAME {
        Some(format!("it is longer than {LONGEST_NAME} characters"))
    } else if let Some(char) = name
        .chars()
        .find(|char| !(char.is_ascii_lowercase() || char.is_ascii_digit() || *char == '-'))
    {
        Some(match char {
            '/' | '\\' | ':' => format!("`{char}` separates the parts of a path"),
            '.' => "it has a dot: the name has no extension and no dot".to_owned(),
            char if char.is_control() => "it has a character that is not printed".to_owned(),
            char => format!("it has `{char}`"),
        })
    } else if name.starts_with('-') {
        Some("it begins with a dash".to_owned())
    } else {
        None
    };
    match problem {
        None => Ok(()),
        Some(problem) => Err(ErrorCode::RecordingInvalidName.error(
            "the name of the recording",
            format!("the name cannot be the name of the file of a recording: {problem}"),
            format!(
                "lowercase Latin letters, digits and dashes, a letter or a digit first, at most {LONGEST_NAME} characters"
            ),
            "name the recording like `count-words`, or leave the name out: one is made of the time",
        )),
    }
}

/// A name made of the time when no name is given: `2026-12-06-102000`.
pub fn name_of_time(time: SystemTime) -> String {
    let (date, clock) = utc(time);
    format!("{date}-{}", clock.replace(':', ""))
}

/// The time in UTC as RFC 3339 says it, to the second: `2026-12-06T10:20:00Z`.
pub fn rfc3339(time: SystemTime) -> String {
    let (date, clock) = utc(time);
    format!("{date}T{clock}Z")
}

fn utc(time: SystemTime) -> (String, String) {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let rest = seconds % 86_400;
    // Days since 1970 to a date of the proleptic Gregorian calendar (H. Hinnant, `civil_from_days`).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (
        format!("{year:04}-{month:02}-{day:02}"),
        format!("{:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60),
    )
}

/// The text of a recording.
pub(crate) fn text(recording: &Json) -> String {
    let Json::Object(map) = recording else {
        return format!("{recording}\n");
    };
    let mut text = String::from("{\n");
    let mut first = true;
    for (key, value) in map {
        if !first {
            text.push_str(",\n");
        }
        first = false;
        text.push_str(&format!("  {}: ", Json::String(key.clone())));
        match (key.as_str(), value) {
            ("calls", Json::Array(calls)) if !calls.is_empty() => {
                text.push_str("[\n");
                for (index, call) in calls.iter().enumerate() {
                    write_call(call, &mut text);
                    text.push_str(if index + 1 < calls.len() { ",\n" } else { "\n" });
                }
                text.push_str("  ]");
            }
            _ => text.push_str(&value.to_string()),
        }
    }
    text.push_str("\n}\n");
    text
}

fn write_call(call: &Json, text: &mut String) {
    let Json::Object(map) = call else {
        text.push_str(&format!("    {call}"));
        return;
    };
    text.push_str("    {\n");
    for (index, (key, value)) in map.iter().enumerate() {
        text.push_str(&format!("      {}: ", Json::String(key.clone())));
        match (key.as_str(), value) {
            ("host", Json::Array(hosts)) if !hosts.is_empty() => {
                text.push_str("[\n");
                for (at, host) in hosts.iter().enumerate() {
                    text.push_str(&format!("        {host}"));
                    text.push_str(if at + 1 < hosts.len() { ",\n" } else { "\n" });
                }
                text.push_str("      ]");
            }
            _ => text.push_str(&value.to_string()),
        }
        text.push_str(if index + 1 < map.len() { ",\n" } else { "\n" });
    }
    text.push_str("    }");
}

/// Writes the recording `name` into the folder of a plugin; a recording of that name that is there already is
/// kept, and the new one gets the first free name `<name>-2`, `<name>-3`…: the name it got, its file and its size.
/// `text` is the text of the file with a name.
///
/// The file is whole or not there: the text goes into a hidden file of the folder first, which then gets the name of
/// the recording as a hard link — that fails, and writes over nothing, when a file of that name came meanwhile. A
/// process that ends in the middle (the application quits, docs/decisions/0101) leaves no recording cut short; only
/// the hidden file, which no list shows and the next write of the folder removes.
///
/// Waits for the disk, and for the tries of a write the system refused this process (docs/decisions/0114): on a thread
/// of its own.
pub(crate) fn write(
    plugin_folder: &Path,
    name: &str,
    mut text: impl FnMut(&str) -> String + Send + 'static,
) -> Result<(String, PathBuf, u64), ApiError> {
    let folder = recordings_folder(plugin_folder);
    let (into, wanted) = (folder.clone(), name.to_owned());
    let written = writes::write(
        &folder.join(format!("{name}.json")),
        writes::Place::Data,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || write_now(&into, &wanted, &mut text),
    );
    futures_lite::future::block_on(written).map_err(|error| {
        let fix = match writes::Failure::found_in(&error) {
            Some(writes::Failure::RefusedToProcess) => writes::refused_fix(
                "record again in a minute",
                "quit WebCyclone, start it again and record again",
            ),
            _ => {
                "check the permissions and the free space of the disk, then record again".to_owned()
            }
        };
        ErrorCode::RecordingUnwritable.error(
            folder.display().to_string(),
            format!("the recording cannot be written: {error}"),
            "a folder of the plugin that can be written",
            fix,
        )
    })
}

/// One try of [`write`]: an error carries why it failed.
fn write_now(
    folder: &Path,
    name: &str,
    text: &mut impl FnMut(&str) -> String,
) -> std::io::Result<(String, PathBuf, u64)> {
    let failed = |error: std::io::Error, path: &Path| {
        writes::failed_to_write(writes::Place::Data, path, error)
    };
    writes::create_dir_all(folder, None).map_err(|error| failed(error, folder))?;
    remove_cut(folder);
    for number in 1..=1000 {
        let candidate = match number {
            1 => name.to_owned(),
            number => format!("{name}-{number}"),
        };
        let path = folder.join(format!("{candidate}.json"));
        if fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        let text = text(&candidate);
        let hidden = folder.join(format!(
            ".{candidate}-{}-{}{WRITING}",
            std::process::id(),
            hex(&random_bytes()[..4])
        ));
        let written = writes::create_new(&hidden).and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        });
        if let Err(error) = written {
            let _ = fs::remove_file(&hidden);
            return Err(failed(error, &hidden));
        }
        // A hard link writes over nothing: what is there is kept, also when it came a moment ago.
        let named = writes::hard_link(&hidden, &path);
        let _ = fs::remove_file(&hidden);
        match named {
            Ok(()) => return Ok((candidate, path, text.len() as u64)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) if matches!(error.raw_os_error(), Some(1 | 13)) => {
                return Err(failed(error, &path));
            }
            // A disk without hard links: the file itself, made new.
            Err(_) => match writes::create_new(&path) {
                Ok(mut file) => {
                    file.write_all(text.as_bytes())
                        .and_then(|()| file.sync_all())
                        .map_err(|error| failed(error, &path))?;
                    return Ok((candidate, path, text.len() as u64));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(failed(error, &path)),
            },
        }
    }
    Err(std::io::Error::other(
        "a thousand recordings with this name",
    ))
}

/// The end of the name of the hidden file a recording is written into before it gets its name.
const WRITING: &str = ".writing";

/// Removes the hidden files of writes a process did not finish: older than a minute, so not one being written now.
fn remove_cut(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(60));
        if name.starts_with('.') && name.ends_with(WRITING) && old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A recording kept in the folder of a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingFile {
    pub name: String,
    pub file: PathBuf,
    /// The calls into the plugin it has.
    pub calls: u32,
    pub bytes: u64,
    /// When it ended, RFC 3339 in UTC, as its header says; absent when it does not.
    pub ended: Option<String>,
}

/// The recordings in the folder of a plugin, by name. Reads the disk: not on a thread that draws (AR-4). A file
/// that is not a recording is left out.
pub fn list(plugin_folder: &Path) -> Vec<RecordingFile> {
    let Ok(entries) = fs::read_dir(recordings_folder(plugin_folder)) else {
        return Vec::new();
    };
    let mut recordings: Vec<RecordingFile> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = path
                .file_name()?
                .to_str()?
                .strip_suffix(".json")?
                .to_owned();
            check_name(&name).ok()?;
            let metadata = fs::symlink_metadata(&path)
                .ok()
                .filter(fs::Metadata::is_file)?;
            // The limit of a recording, and some: a file far bigger was not written by WebCyclone.
            if metadata.len() > 4 * super::LONGEST_RECORDING as u64 {
                return None;
            }
            let recording: Json = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
            if recording.get("format").and_then(Json::as_str) != Some(FORMAT) {
                return None;
            }
            let calls = recording
                .get("calls")
                .and_then(Json::as_array)
                .map_or(0, Vec::len);
            Some(RecordingFile {
                name,
                file: path,
                calls: u32::try_from(calls).unwrap_or(u32::MAX),
                bytes: metadata.len(),
                ended: recording
                    .get("ended")
                    .and_then(Json::as_str)
                    .map(str::to_owned),
            })
        })
        .collect();
    recordings.sort_by(|a, b| a.name.cmp(&b.name));
    recordings
}

/// The key of the fingerprints of marked values: read from the data of the application, made there the first
/// time; without the data of the user, one for the process. Reads the disk: not on a thread that draws (AR-4).
pub(crate) fn key(data: Option<&Path>) -> [u8; 32] {
    let Some(data) = data else {
        return *process_key();
    };
    let path = data.join(KEY_FILE);
    if let Ok(bytes) = fs::read(&path)
        && let Ok(key) = <[u8; 32]>::try_from(bytes.as_slice())
    {
        return key;
    }
    let key = random_bytes();
    // Tried once, also when the system refused it: the key of the process signs then (docs/decisions/0114).
    let written = writes::create_dir_all(data, None).and_then(|()| {
        let mut file = writes::create_new(&path)?;
        file.write_all(&key)?;
        file.sync_all()
    });
    match written {
        Ok(()) => key,
        // Another process made it a moment ago: its key.
        Err(_) => fs::read(&path)
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok())
            .unwrap_or_else(|| *process_key()),
    }
}

/// The key of the fingerprints of marked values when it is in the data of the application, else the one of the
/// process: never written — what a replay compares with (AG-11). Reads the disk: not on a thread that draws (AR-4).
pub fn existing_key(data: Option<&Path>) -> [u8; 32] {
    let read = data.and_then(|data| fs::read(data.join(KEY_FILE)).ok());
    read.and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok())
        .unwrap_or_else(|| *process_key())
}

fn process_key() -> &'static [u8; 32] {
    static KEY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    KEY.get_or_init(random_bytes)
}

/// 32 random bytes of the system.
pub(crate) fn random_bytes() -> [u8; 32] {
    use wasmtime_wasi::Rng as _;
    let mut bytes = [0u8; 32];
    wasmtime_wasi::thread_rng().fill_bytes(&mut bytes);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-9: the name of a recording is a name of a file; each problem is said.
    #[test]
    fn ag9_the_name_of_a_recording_is_a_name_of_a_file() {
        for good in [
            "count-words",
            "a",
            "2026-12-06-102000",
            &"x".repeat(LONGEST_NAME),
        ] {
            assert!(check_name(good).is_ok(), "{good}");
        }
        for (bad, says) in [
            ("", "it is empty"),
            ("../plugin", "has a dot"),
            ("a/b", "separates the parts of a path"),
            ("a\\b", "separates the parts of a path"),
            (".hidden", "has a dot"),
            ("Count", "has `C`"),
            ("two words", "has ` `"),
            ("line\nbreak", "not printed"),
            ("-x", "begins with a dash"),
            (&"x".repeat(LONGEST_NAME + 1), "longer than 64"),
        ] {
            let error = check_name(bad).expect_err(bad);
            assert_eq!(error.code, "recording.invalid-name");
            assert!(error.message.contains(says), "{bad:?}: {}", error.message);
        }
    }

    #[test]
    fn ag9_times_are_utc() {
        let time = UNIX_EPOCH + Duration::from_secs(1_796_552_400);
        assert_eq!(rfc3339(time), "2026-12-06T10:20:00Z");
        assert_eq!(name_of_time(time), "2026-12-06-102000");
        assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(
            rfc3339(UNIX_EPOCH + Duration::from_secs(951_782_400)),
            "2000-02-29T00:00:00Z"
        );
    }

    /// AG-9: a recording that is there is never written over; the new one gets another name.
    #[test]
    fn ag9_a_recording_is_never_written_over() {
        let folder = tempfile::tempdir().expect("a folder");
        let (name, file, _) = write(folder.path(), "greet", |_| "first".into()).expect("written");
        assert_eq!(
            (name.as_str(), file.clone()),
            ("greet", recording_file(folder.path(), "greet"))
        );
        let (name, other, bytes) =
            write(folder.path(), "greet", |name| format!("second, {name}")).expect("written");
        assert_eq!(name, "greet-2", "the recording that is there is kept");
        assert_eq!(bytes, 15);
        assert_eq!(fs::read_to_string(file).expect("kept"), "first");
        assert_eq!(
            fs::read_to_string(other).expect("written"),
            "second, greet-2"
        );
    }

    /// AG-9, REL-1 (docs/decisions/0101): a recording is written whole or not at all — a write cut by the end of the
    /// process leaves a hidden file, which no list shows and the next write removes once it is a minute old; one that
    /// is younger may be another process writing, and stays.
    #[test]
    fn ag9_rel1_a_recording_is_whole_or_not_there() {
        let folder = tempfile::tempdir().expect("a folder");
        let recordings = recordings_folder(folder.path());
        fs::create_dir_all(&recordings).expect("the folder");
        let cut = recordings.join(format!(".greet-1-00000000{WRITING}"));
        let fresh = recordings.join(format!(".other-2-00000000{WRITING}"));
        fs::write(
            &cut,
            "{\"format\": \"webcyclone-recording/1\", \"calls\": [",
        )
        .expect("a cut write");
        fs::write(&fresh, "{").expect("a write that goes on");
        let old = SystemTime::now() - Duration::from_secs(120);
        fs::File::options()
            .write(true)
            .open(&cut)
            .and_then(|file| file.set_modified(old))
            .expect("an old file");
        assert!(
            list(folder.path()).is_empty(),
            "a hidden file is no recording"
        );
        let (name, file, _) =
            write(folder.path(), "greet", |_| "{\"format\": 1}".into()).expect("written");
        assert_eq!(name, "greet");
        assert_eq!(fs::read_to_string(file).expect("whole"), "{\"format\": 1}");
        let mut left: Vec<String> = fs::read_dir(&recordings)
            .expect("the folder")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                format!(".other-2-00000000{WRITING}"),
                "greet.json".to_owned()
            ]
        );
    }

    /// AG-10: the key is made once in the data of the application and read back; it is 32 bytes.
    #[test]
    fn ag10_the_key_is_kept_in_the_data_of_the_application() {
        let data = tempfile::tempdir().expect("a folder");
        let first = key(Some(data.path()));
        assert_eq!(key(Some(data.path())), first);
        assert_eq!(
            fs::read(data.path().join(KEY_FILE)).expect("the key"),
            first
        );
        assert_ne!(first, random_bytes());
        assert!(is_recording_path(Path::new("recordings/greet.json")));
        assert!(!is_recording_path(Path::new("src/recordings.ts")));
    }
}
