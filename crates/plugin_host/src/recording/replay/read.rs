//! A recording read for a replay (AG-11, docs/decisions/0098). The file is untrusted: an agent may have written it.
//! It is read whole and checked before anything of it runs — its size, that it is a file of the folder of the plugin
//! and not a link out of it, its format and the version of the contract, that every call is one of the contract with
//! arguments and an answer of its types. A recording that is not one is refused with the place, and nothing runs.

use std::{
    fs,
    io::Read as _,
    os::unix::fs::MetadataExt as _,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value as Json};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use super::lines;
use crate::recording::{
    FORMAT, LONGEST_RECORDING, RECORDINGS, check_name,
    functions::{Function, function},
    generated, recording_file, recordings_folder,
};

/// The longest file of a recording a replay reads: a recording ends at about [`LONGEST_RECORDING`], and an agent who
/// turns it into a test may add a little.
pub const LONGEST_FILE: u64 = 2 * LONGEST_RECORDING as u64;

/// A recording, read and checked.
#[derive(Clone, Debug)]
pub struct Recorded {
    /// The name of the recording, of its file.
    pub name: String,
    /// The plugin it is of.
    pub plugin: String,
    /// Where it is, as an agent finds it: `recordings/<name>.json` in the folder of the plugin.
    pub(crate) file: String,
    /// What `wasi:random` repeats to every instance.
    pub(crate) seed: Vec<u8>,
    pub(crate) entries: Vec<Entry>,
    /// The size of its file.
    pub bytes: u64,
}

impl Recorded {
    /// The calls into the plugin it has: `activate` and `reload` too.
    pub fn calls(&self) -> usize {
        self.entries.len()
    }

    /// The handlers of the plugin it calls, as the contract names them: `command-handler.run`.
    pub fn handlers(&self) -> std::collections::BTreeSet<&'static str> {
        let handlers = self.entries.iter().filter_map(|entry| match entry.called {
            Called::Handler(function) => Some(function.name),
            Called::Activate | Called::Reload => None,
        });
        handlers.collect()
    }
}

/// What a recorded call into the plugin is.
#[derive(Clone, Debug)]
pub(crate) enum Called {
    /// The module of a new instance is loaded: what its top level does.
    Activate,
    /// A new instance of the same code; `after`: what ended the one before it.
    Reload,
    /// A handler of the contract.
    Handler(&'static Function),
}

/// A recorded call into the plugin.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub(crate) called: Called,
    /// `activate`, `reload` or the function of the handler.
    pub(crate) name: String,
    /// The calls in flight when it began, each with the call of a service it waited for: a replay starts it there.
    pub(crate) during: Vec<(usize, usize)>,
    /// Its arguments by their names, an object.
    pub(crate) args: Json,
    /// The readings of the clocks by its code, in order.
    pub(crate) time: Vec<(Reading, u64)>,
    pub(crate) host: Vec<Service>,
    pub(crate) answer: Answer,
    /// The line of the file where it starts, from 1.
    pub(crate) line: Option<u32>,
}

/// A recorded call of a service by the plugin.
#[derive(Clone, Debug)]
pub(crate) struct Service {
    pub(crate) function: &'static Function,
    pub(crate) args: Json,
    pub(crate) answer: Answer,
    /// Begun while a service that waits, called by the same call, had not answered: matched in any order.
    pub(crate) concurrent: bool,
    /// Made by the code of the call after its answer.
    pub(crate) late: bool,
    pub(crate) line: Option<u32>,
}

/// The answer of a recorded call.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Answer {
    /// `{ "ok": … }`, `{ "error": … }`, or the value of a function without an error.
    Given(Json),
    /// The one who waited stopped waiting.
    Cancelled,
    /// It was in flight when the recording ended.
    Unanswered,
}

/// A clock of WASI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    Wall,
    Monotonic,
}

/// Reads the recording `name` of the plugin `plugin` from its folder. Reads the disk: not on a thread that draws
/// (AR-4).
pub fn read(plugin_folder: &Path, plugin: &str, name: &str) -> Result<Recorded, ApiError> {
    check_name(name)?;
    let shown = format!("{RECORDINGS}/{name}.json");
    let folder = recordings_folder(plugin_folder);
    let path = recording_file(plugin_folder, name);
    match fs::symlink_metadata(&folder) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(outside(&shown, "the folder `recordings` is a link"));
        }
        Ok(metadata) if !metadata.is_dir() => return Err(not_found(plugin, name)),
        Ok(_) => {}
        Err(_) => return Err(not_found(plugin, name)),
    }
    let before = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(_) => return Err(not_found(plugin, name)),
    };
    if before.file_type().is_symlink() {
        return Err(outside(&shown, "the file is a link"));
    }
    if !before.is_file() {
        return Err(not_found(plugin, name));
    }
    if before.len() > LONGEST_FILE {
        return Err(too_large(&shown, before.len()));
    }
    let bytes = read_file(&path, &before, &shown)?;
    let text = String::from_utf8(bytes).map_err(|error| {
        let at = error.utf8_error().valid_up_to();
        invalid(
            &shown,
            None,
            format!("the file is not UTF-8 text at byte {at}"),
        )
    })?;
    parse(plugin, name, &shown, &text)
}

/// Reads the file that `before` describes: a file swapped for a link or another file between the look and the read
/// is refused, and no more than [`LONGEST_FILE`] is read.
fn read_file(path: &PathBuf, before: &fs::Metadata, shown: &str) -> Result<Vec<u8>, ApiError> {
    let unreadable =
        |error: std::io::Error| invalid(shown, None, format!("the file cannot be read: {error}"));
    let file = fs::File::open(path).map_err(unreadable)?;
    let opened = file.metadata().map_err(unreadable)?;
    if opened.dev() != before.dev() || opened.ino() != before.ino() || !opened.is_file() {
        return Err(outside(
            shown,
            "the file changed into another one while it was read",
        ));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(opened.len()).unwrap_or(0));
    file.take(LONGEST_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > LONGEST_FILE {
        return Err(too_large(shown, bytes.len() as u64));
    }
    Ok(bytes)
}

/// Reads the text of a recording: `shown` is where it is, for the errors.
pub(crate) fn parse(
    plugin: &str,
    name: &str,
    shown: &str,
    text: &str,
) -> Result<Recorded, ApiError> {
    if text.len() as u64 > LONGEST_FILE {
        return Err(too_large(shown, text.len() as u64));
    }
    let json: Json = serde_json::from_str(text).map_err(|error| {
        invalid(
            shown,
            u32::try_from(error.line()).ok(),
            format!("the file is not JSON: {error}"),
        )
    })?;
    let Json::Object(header) = &json else {
        return Err(invalid(
            shown,
            Some(1),
            "the file is not a JSON object".into(),
        ));
    };
    let format = header
        .get("format")
        .and_then(Json::as_str)
        .unwrap_or_default();
    if format != FORMAT {
        return Err(other_version(
            shown,
            format!("the format is `{format}`, this application reads `{FORMAT}`"),
        ));
    }
    let api = header.get("api").and_then(Json::as_str).unwrap_or_default();
    if !is_compatible(api, webcyclone_plugin_api::VERSION) {
        return Err(other_version(
            shown,
            format!(
                "it was recorded with the contract {api}, and this application has the contract {}",
                webcyclone_plugin_api::VERSION
            ),
        ));
    }
    let of = header
        .get("plugin")
        .and_then(Json::as_str)
        .unwrap_or_default();
    if of != plugin {
        return Err(invalid(
            shown,
            None,
            format!("`plugin` is `{of}`: it is a recording of another plugin than {plugin}"),
        ));
    }
    let seed = header
        .get("seed")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let seed =
        unhex(seed).ok_or_else(|| invalid(shown, None, "`seed` is not 32 bytes in hex".into()))?;
    let Some(Json::Array(calls)) = header.get("calls") else {
        return Err(invalid(shown, None, "`calls` is not an array".into()));
    };
    let lines = lines::of_calls(text);
    let line_of = |entry: usize| lines.get(entry).map(|(line, _)| *line);
    let host_line = |entry: usize, host: usize| {
        lines
            .get(entry)
            .and_then(|(_, hosts)| hosts.get(host).copied())
    };
    let mut entries = Vec::with_capacity(calls.len());
    for (index, call) in calls.iter().enumerate() {
        let at = format!("calls[{index}]");
        let problem = |line: Option<u32>, message: String| invalid(shown, line, message);
        // A problem of a call of a service is at its line, another one at the line of the call.
        let mut line = None;
        let entry = read_entry(call, &at, index, &host_line, &mut line)
            .map_err(|message| problem(line.or_else(|| line_of(index)), message))?;
        if index == 0 && !matches!(entry.called, Called::Activate) {
            return Err(problem(
                line_of(0),
                format!(
                    "{at}: a recording begins with `activate`, not with `{}`",
                    entry.name
                ),
            ));
        }
        entries.push(Entry {
            line: line_of(index),
            ..entry
        });
    }
    // A recording of a plugin that never woke while it was recorded has no calls: nothing to replay, and it passes.
    Ok(Recorded {
        name: name.to_owned(),
        plugin: plugin.to_owned(),
        file: shown.to_owned(),
        seed,
        entries,
        bytes: text.len() as u64,
    })
}

fn read_entry(
    call: &Json,
    at: &str,
    index: usize,
    host_line: &dyn Fn(usize, usize) -> Option<u32>,
    line: &mut Option<u32>,
) -> Result<Entry, String> {
    let Json::Object(map) = call else {
        return Err(format!("{at}: expected an object"));
    };
    let name = map
        .get("call")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{at}.call: expected the name of a call"))?
        .to_owned();
    let called = match name.as_str() {
        "activate" => Called::Activate,
        "reload" => Called::Reload,
        other => match function(other) {
            Some(function) if function.handler => Called::Handler(function),
            Some(_) => {
                return Err(format!(
                    "{at}.call: {other} is a service, which the plugin calls: a call into the plugin is a handler"
                ));
            }
            None => {
                return Err(format!(
                    "{at}.call: {other} is not a function of the contract"
                ));
            }
        },
    };
    if let Some(after) = map.get("after")
        && !after.is_string()
    {
        return Err(format!("{at}.after: expected the code of an error"));
    }
    let during = match map.get("during") {
        None => Vec::new(),
        Some(Json::Array(pairs)) => {
            let mut during = Vec::with_capacity(pairs.len());
            for (number, pair) in pairs.iter().enumerate() {
                let at = format!("{at}.during[{number}]");
                let numbers = pair.as_array().filter(|pair| pair.len() == 2);
                let read = numbers.and_then(|pair| {
                    let entry = usize::try_from(pair[0].as_u64()?).ok()?;
                    let host = usize::try_from(pair[1].as_u64()?).ok()?;
                    Some((entry, host))
                });
                let Some((entry, host)) = read else {
                    return Err(format!(
                        "{at}: expected [a call before it, the number of a call of a service of that call]"
                    ));
                };
                if entry >= index {
                    return Err(format!(
                        "{at}[0]: calls[{entry}] is not a call before calls[{index}]"
                    ));
                }
                during.push((entry, host));
            }
            during
        }
        Some(_) => return Err(format!("{at}.during: expected an array")),
    };
    let args = map
        .get("args")
        .cloned()
        .unwrap_or_else(|| Json::Object(Map::new()));
    let answer = match map.get("answer") {
        None if matches!(called, Called::Reload) => Answer::Given(Json::Null),
        None => return Err(format!("{at}.answer: missing")),
        Some(answer) => special(answer).unwrap_or_else(|| Answer::Given(answer.clone())),
    };
    match &called {
        Called::Handler(function) => {
            let given = match &answer {
                Answer::Given(answer) => Some(answer),
                _ => None,
            };
            generated::check_values(function.name, &args, given)
                .map_err(|problem| format!("{at}.{problem}"))?;
        }
        Called::Activate => {
            if let Answer::Given(answer) = &answer {
                let loaded: Result<Result<(), ApiError>, String> =
                    crate::recording::json::FromJson::from_json(answer, "answer");
                if let Err(problem) = loaded {
                    return Err(format!("{at}.{problem}"));
                }
            }
        }
        Called::Reload => {}
    }
    let time = match map.get("time") {
        None => Vec::new(),
        Some(Json::Array(readings)) => {
            let mut time = Vec::with_capacity(readings.len());
            for (number, reading) in readings.iter().enumerate() {
                let at = format!("{at}.time[{number}]");
                let pair = reading.as_array().filter(|pair| pair.len() == 2);
                let pair = pair.ok_or_else(|| {
                    format!("{at}: expected [\"wall\" or \"monotonic\", a number]")
                })?;
                let clock = match pair[0].as_str() {
                    Some("wall") => Reading::Wall,
                    Some("monotonic") => Reading::Monotonic,
                    _ => return Err(format!("{at}[0]: expected \"wall\" or \"monotonic\"")),
                };
                let value = pair[1]
                    .as_u64()
                    .ok_or_else(|| format!("{at}[1]: expected a whole number"))?;
                time.push((clock, value));
            }
            time
        }
        Some(_) => return Err(format!("{at}.time: expected an array")),
    };
    let host = match map.get("host") {
        None => Vec::new(),
        Some(Json::Array(calls)) => {
            let mut host = Vec::with_capacity(calls.len());
            for (number, service) in calls.iter().enumerate() {
                let at = format!("{at}.host[{number}]");
                let mut read = read_service(service, &at).inspect_err(|_| {
                    *line = host_line(index, number);
                })?;
                read.line = host_line(index, number);
                host.push(read);
            }
            host
        }
        Some(_) => return Err(format!("{at}.host: expected an array")),
    };
    Ok(Entry {
        called,
        name,
        during,
        args,
        time,
        host,
        answer,
        line: None,
    })
}

fn read_service(service: &Json, at: &str) -> Result<Service, String> {
    let Json::Object(map) = service else {
        return Err(format!("{at}: expected an object"));
    };
    let name = map
        .get("fn")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{at}.fn: expected the name of a function"))?;
    let function = match function(name) {
        Some(function) if !function.handler => function,
        Some(_) => {
            return Err(format!(
                "{at}.fn: {name} is a handler, which the core calls: a call of the plugin is a service"
            ));
        }
        None => return Err(format!("{at}.fn: {name} is not a function of the contract")),
    };
    let args = map
        .get("args")
        .cloned()
        .unwrap_or_else(|| Json::Object(Map::new()));
    let answer = match map.get("answer") {
        Some(answer) => special(answer).unwrap_or_else(|| Answer::Given(answer.clone())),
        // A call of a function without an answer may leave it out.
        None => Answer::Given(Json::Null),
    };
    let given = match &answer {
        Answer::Given(answer) => Some(answer),
        _ => None,
    };
    generated::check_values(name, &args, given).map_err(|problem| format!("{at}.{problem}"))?;
    let flag = |key: &str| -> Result<bool, String> {
        match map.get(key) {
            None => Ok(false),
            Some(Json::Bool(value)) => Ok(*value),
            Some(_) => Err(format!("{at}.{key}: expected true or false")),
        }
    };
    Ok(Service {
        function,
        args,
        answer,
        concurrent: flag("concurrent")?,
        late: flag("late")?,
        line: None,
    })
}

/// `{ "cancelled": true }` and `{ "unanswered": true }`.
fn special(answer: &Json) -> Option<Answer> {
    let map = answer.as_object().filter(|map| map.len() == 1)?;
    match (map.get("cancelled"), map.get("unanswered")) {
        (Some(Json::Bool(true)), None) => Some(Answer::Cancelled),
        (None, Some(Json::Bool(true))) => Some(Answer::Unanswered),
        _ => None,
    }
}

/// Whether a recording of the contract `recorded` replays against the contract `ours`: the same major version, and
/// before 1.0 the same minor one, as semantic versions say for what stays compatible.
pub(crate) fn is_compatible(recorded: &str, ours: &str) -> bool {
    let parts = |version: &str| -> Option<(u64, u64)> {
        let mut parts = version.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        parts.next()?.parse::<u64>().ok()?;
        Some((major, minor))
    };
    match (parts(recorded), parts(ours)) {
        (Some((0, a)), Some((0, b))) => a == b,
        (Some((a, _)), Some((b, _))) => a == b,
        _ => false,
    }
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

fn place(shown: &str, line: Option<u32>) -> String {
    match line {
        Some(line) => format!("{shown}:{line}"),
        None => shown.to_owned(),
    }
}

fn not_found(plugin: &str, name: &str) -> ApiError {
    ErrorCode::RecordingNotFound.error(
        format!("plugin {plugin}, recording {name}"),
        format!("the plugin has no recording `{name}`"),
        "the name of a recording of the plugin, as recording.list gives it",
        "call recording.list for the names, or record the scenario with recording.start and recording.stop",
    )
}

fn invalid(shown: &str, line: Option<u32>, message: String) -> ApiError {
    ErrorCode::RecordingInvalid.error(
        place(shown, line),
        format!("the recording cannot be replayed, nothing of it ran: {message}"),
        "a recording as WebCyclone writes it: the calls of the contract with values of their types \
         (webcyclone.d.ts)",
        "correct the place the message names, or record the scenario again",
    )
}

fn other_version(shown: &str, message: String) -> ApiError {
    ErrorCode::RecordingOtherVersion.error(
        shown,
        format!("the recording cannot be replayed, nothing of it ran: {message}"),
        format!(
            "a recording of the format {FORMAT} and of the contract {}",
            webcyclone_plugin_api::VERSION
        ),
        "record the scenario again with this version of the application",
    )
}

fn too_large(shown: &str, bytes: u64) -> ApiError {
    ErrorCode::RecordingTooLarge.error(
        shown,
        format!("the file has {bytes} bytes: nothing of it ran"),
        format!("a recording of at most {LONGEST_FILE} bytes"),
        "record a shorter scenario: a recording ends on its own at about 4 MiB",
    )
}

fn outside(shown: &str, why: &str) -> ApiError {
    ErrorCode::RecordingOutside.error(
        shown,
        format!("{why}: a recording is read only from a file of the folder of the plugin; nothing of it ran"),
        "a file in `recordings/` of the folder of the plugin, not a link",
        "put the recording itself into `recordings/` of the plugin",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ag11_a_recording_of_the_same_minor_version_of_the_contract_replays() {
        assert!(is_compatible("0.4.0", "0.4.0"));
        assert!(is_compatible("0.4.3", "0.4.0"));
        assert!(!is_compatible("0.3.9", "0.4.0"));
        assert!(!is_compatible("0.5.0", "0.4.0"));
        assert!(is_compatible("1.2.0", "1.0.1"));
        assert!(!is_compatible("2.0.0", "1.0.1"));
        assert!(!is_compatible("0.4", "0.4.0"));
        assert!(!is_compatible("", "0.4.0"));
    }
}
