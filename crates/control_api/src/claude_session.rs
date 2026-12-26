//! The plugin of a session of Claude Code that WebCyclone starts in a tab of its terminal (AG-18; docs/decisions/0111,
//! 0112): a folder Claude Code loads with `--plugin-dir` for that session only, written anew at every start in the
//! data directory of WebCyclone, never in the settings of the agent of the person nor in the project.
//!
//! - `.claude-plugin/plugin.json`: the plugin [`PLUGIN`], so the names of its parts do not depend on the folder.
//! - `skills/plugins/SKILL.md`: the skill `webcyclone:plugins` ([`SKILL_TEXT`], a resource of this crate), a pointer to
//!   the pages, not a second documentation; a test checks that every method, page and code it names exists.
//! - `docs/`: every file of the documentation for agents of this build, the bytes `docs.get` gives.
//! - `.mcp.json`: the server [`SERVER`], the bridge of MCP of this binary for this project and agent.
//! - `hooks/hooks.json`: with each message of the person Claude Code hears where they are in the editor, and WebCyclone hears
//!   how the session is ([`crate::hook`]; L10, L38, docs/decisions/0212).
//! - `bin/webcyclone`: the command `webcyclone` of this binary. Claude Code puts `bin/` of a plugin on the `PATH` of
//!   its Bash, the tab gets it first in its `PATH` too.
//!
//! A session started earlier never sees the folder half written: the new one is written next to it and exchanged
//! with it in one step of the system ([`replace`]); the old content is removed after. Nothing here watches or wakes:
//! the folder is written when a person starts an agent, on the thread of the call (AR-4).
//!
//! [`launch`] is what the command of the person starts with the folder: `--allowedTools` with [`rules`] — the tools
//! of WebCyclone only, without a question —, `--plugin-dir` with the folder, then the arguments of the person; `PATH`
//! with `bin/` first, `WEBCYCLONE_AGENT`, and `WEBCYCLONE_CONFIG_DIR` when the process has one. Nothing changes how
//! Claude Code logs in: no flag and no variable of keys or of a way to log in is added, and
//! `--dangerously-skip-permissions` is never given (docs/decisions/0112).

use std::{
    ffi::OsStr,
    fs, io,
    io::Write as _,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};

use serde_json::{Map, Value, json};
use webcyclone_core::{ErrorCode, api::errors::ApiError, writes};

use crate::{documentation, hook, other_sessions};

/// The name of the plugin in Claude Code: its skill is `webcyclone:plugins`, the server of MCP
/// `plugin:webcyclone:webcyclone`, its tools `mcp__plugin_webcyclone_webcyclone__<method>`.
pub const PLUGIN: &str = "webcyclone";

/// The key of the server of MCP in `.mcp.json`.
pub const SERVER: &str = "webcyclone";

/// The folder of the skill under `skills/`.
pub const SKILL: &str = "plugins";

/// The text of the skill: a resource of the repository (`crates/control_api/claude/SKILL.md`).
pub const SKILL_TEXT: &str = include_str!("../claude/SKILL.md");

/// Where the pages are in the folder.
pub const DOCS: &str = "docs";

/// Where the command `webcyclone` is in the folder.
pub const BIN: &str = "bin";

/// The name of the command in [`BIN`].
pub const COMMAND: &str = "webcyclone";

/// Where the folders of the sessions are, under the data directory: one a project.
pub const FOLDER: &str = "agent/claude";
/// The same of the other agents, each in a folder of its own ([`crate::other_sessions`]).
const FOLDER_OF_OTHERS: &str = "agent";

/// A folder written by a start that did not end — a crash, a refused write — is removed by a later start after this.
const LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

/// A folder a start replaced is removed by a later start after this: a session that looks up a path in it at the
/// moment of the exchange still finds every file.
pub const RETIRED: Duration = Duration::from_secs(60);

/// What the folder of a session is made of.
#[derive(Clone, Debug)]
pub struct Session<'a> {
    /// The data directory of the process: the folders go under [`FOLDER`] there.
    pub data_dir: &'a Path,
    /// The root of the project, as the project is open: the bridge chooses it (`ctl --project`).
    pub project: &'a Path,
    /// The name of the agent in the history of changes (`ctl --agent`, `WEBCYCLONE_AGENT`).
    pub agent: &'a str,
    /// The binary of WebCyclone that answers `ctl`: the one of this process.
    pub executable: &'a Path,
    /// `WEBCYCLONE_CONFIG_DIR` of this process, when it has one: `ctl` and the bridge get the same, or they would
    /// look for another process.
    pub config_dir_variable: Option<&'a Path>,
    /// The version of WebCyclone, for the manifest.
    pub version: &'a str,
}

/// The folder of the session of `project`: `<data>/agent/claude/<key>`, the key made of the root.
pub fn folder_of(data_dir: &Path, project: &Path) -> PathBuf {
    data_dir.join(FOLDER).join(key_of(project))
}

/// The folder of `session`: of Claude Code, or of the agent that it names.
fn folder_for(session: &Session) -> PathBuf {
    match other_sessions::way_of(session.agent) {
        None => folder_of(session.data_dir, session.project),
        Some(_) => session
            .data_dir
            .join(FOLDER_OF_OTHERS)
            .join(session.agent)
            .join(key_of(session.project)),
    }
}

/// 16 hexadecimal digits of the root (FNV-1a of its bytes): the same for the same root in every build.
fn key_of(project: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in project.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// A file of the folder: its path in it, its bytes, whether it is a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub text: String,
    pub executable: bool,
}

/// Every file of the folder of `session`, in the order they are written.
pub fn files(session: &Session) -> Vec<File> {
    if other_sessions::way_of(session.agent).is_some() {
        return other_sessions::files(session);
    }
    let file = |path: String, text: String| File {
        path,
        text,
        executable: false,
    };
    let mut files = vec![
        file(".claude-plugin/plugin.json".into(), manifest(session)),
        file(format!("skills/{SKILL}/SKILL.md"), SKILL_TEXT.to_owned()),
        file(".mcp.json".into(), mcp_json(session)),
        file("hooks/hooks.json".into(), hooks_json(session)),
        File {
            path: format!("{BIN}/{COMMAND}"),
            text: command(session),
            executable: true,
        },
    ];
    files.extend(
        documentation::files().map(|(path, text)| file(format!("{DOCS}/{path}"), text.to_owned())),
    );
    files
}

/// The rules of `--allowedTools`: the tools of the server of MCP of the folder, `webcyclone ctl` in Bash, and reading
/// the pages of the folder. A folder whose path a rule could not name as it is — a character that a rule or a pattern
/// reads otherwise — gets no rule of reading: Claude Code then asks the person before it reads a page.
pub fn rules(folder: &Path) -> Vec<String> {
    let mut rules = vec![
        format!("mcp__plugin_{PLUGIN}_{SERVER}__*"),
        "Bash(webcyclone ctl *)".to_owned(),
    ];
    let docs = folder.join(DOCS);
    let text = docs.to_string_lossy();
    let plain = docs.is_absolute()
        && !text.contains(|c: char| c.is_control() || "()[]{}*?!#,\\\"'`$~".contains(c));
    if plain {
        rules.push(format!("Read(/{text}/**)"));
    }
    rules
}

/// What the command of a person starts: the arguments of Claude Code — the ones of the session, then the ones of the
/// person — and the changes of the environment of the tab, in this order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub folder: PathBuf,
    pub arguments: Vec<String>,
    pub environment: Vec<(String, String)>,
}

/// The directories of the system, when the application has no `PATH`.
const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// The command line and the environment of a session with the folder written for it. `path` is the `PATH` of the
/// application: `bin/` of the folder goes first, unless its path has the separator of `PATH` (Claude Code still puts
/// `bin/` of a plugin at the end of the `PATH` of its Bash).
pub fn launch(
    session: &Session,
    folder: &Path,
    arguments: &[String],
    path: Option<&OsStr>,
) -> Launch {
    let folder_text = folder.to_string_lossy().into_owned();
    let mut command = vec!["--allowedTools".to_owned()];
    command.extend(rules(folder));
    // A flag after the rules ends their list: the first argument of the person is never read as one.
    command.extend(["--plugin-dir".to_owned(), folder_text]);
    command.extend(arguments.iter().cloned());
    let mut environment = Vec::new();
    let bin = folder.join(BIN).to_string_lossy().into_owned();
    if !bin.contains(':') {
        let path = path
            .map(|path| path.to_string_lossy().into_owned())
            .filter(|path| !path.is_empty())
            .unwrap_or_else(|| SYSTEM_PATH.to_owned());
        environment.push(("PATH".to_owned(), format!("{bin}:{path}")));
    }
    environment.extend(self::environment(session));
    Launch {
        folder: folder.to_owned(),
        arguments: command,
        environment,
    }
}

/// Who the agent is, and which WebCyclone `ctl` and the bridge look for.
fn environment(session: &Session) -> Vec<(String, String)> {
    let mut environment = vec![("WEBCYCLONE_AGENT".to_owned(), session.agent.to_owned())];
    if let Some(config) = session.config_dir_variable {
        environment.push((
            webcyclone_core::CONFIG_DIR_VARIABLE.to_owned(),
            config.to_string_lossy().into_owned(),
        ));
    }
    environment
}

/// Writes the folder of the session anew and answers what the command starts with it. Reads and writes the disk: not
/// on the thread that draws.
pub async fn start(
    session: &Session<'_>,
    arguments: &[String],
    path: Option<&OsStr>,
) -> Result<Launch, ApiError> {
    let folder = write(session).await?;
    // The real path: Claude Code compares the paths a tool reads with the rule of reading by it.
    let folder = folder.canonicalize().unwrap_or(folder);
    Ok(match other_sessions::way_of(session.agent) {
        None => launch(session, &folder, arguments, path),
        Some(way) => Launch {
            arguments: other_sessions::arguments(way, session, &folder)
                .into_iter()
                .chain(arguments.iter().cloned())
                .collect(),
            environment: environment(session),
            folder,
        },
    })
}

/// Where the refusals of the service are.
pub const PLACE: &str = "service plugins, agent-session";

/// `--safe-mode`: the control API only reads, an agent could not make or change anything.
pub fn safe_mode() -> ApiError {
    ErrorCode::ControlSafeMode.error(
        PLACE,
        "WebCyclone runs with --safe-mode, where the control API only reads: an agent could not make or change anything",
        "WebCyclone started without --safe-mode",
        "quit WebCyclone and start it without --safe-mode, then start the agent again",
    )
}

/// The control API of this process does not run: the agent could not reach it.
pub fn control_api_off() -> ApiError {
    ErrorCode::AgentControlApiOff.error(
        PLACE,
        "the control API of this WebCyclone does not run, so an agent could not reach it",
        "the setting app.control-api on, and the API started",
        "turn app.control-api on in the settings of WebCyclone, or act on the message about the control API, then \
         start the agent again",
    )
}

/// The application has no data directory.
pub fn no_data_directory() -> ApiError {
    ErrorCode::AgentSessionNotWritten.error(
        PLACE,
        "WebCyclone has no data directory: the home directory of the user is not known",
        "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
        "start WebCyclone with WEBCYCLONE_CONFIG_DIR set to a directory for its settings",
    )
}

/// The program of this process is not known: the session could not run it.
pub fn binary_unknown(error: &io::Error) -> ApiError {
    ErrorCode::AgentSessionNotWritten.error(
        PLACE,
        format!("the program of this WebCyclone is not known: {error}"),
        "the path of the running program",
        "start WebCyclone from its application again, then start the agent again",
    )
}

fn manifest(session: &Session) -> String {
    let manifest = json!({
        "name": PLUGIN,
        "version": session.version,
        "description": "WebCyclone, the IDE that started this session: the skill about its plugins, its pages for agents and its control API",
    });
    pretty(&manifest)
}

fn pretty(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    text
}

/// What Claude Code expands in `.mcp.json`: `${VAR}`. A value with it is left out where it can be, so it is never
/// read as a variable: a root without `--project` is found by the directory the session runs in, which is the root; a
/// configuration directory comes with the environment of the tab.
fn expandable(path: &Path) -> bool {
    path.to_string_lossy().contains("${")
}

/// The bridge of MCP of this binary for this project and agent (docs/decisions/0093, section 4).
fn mcp_json(session: &Session) -> String {
    pretty(&json!({ "mcpServers": { SERVER: mcp_server(session) } }))
}

/// The server as the settings of an agent have it: its program, its arguments, its environment.
pub(crate) fn mcp_server(session: &Session) -> Value {
    let mut args = vec![Value::from("ctl")];
    if !expandable(session.project) {
        args.extend([
            Value::from("--project"),
            Value::from(session.project.to_string_lossy()),
        ]);
    }
    args.extend([
        Value::from("--agent"),
        Value::from(session.agent),
        Value::from("mcp"),
    ]);
    let mut server = Map::new();
    server.insert(
        "command".into(),
        Value::from(session.executable.to_string_lossy()),
    );
    server.insert("args".into(), Value::Array(args));
    if let Some(config) = session.config_dir_variable.filter(|path| !expandable(path)) {
        server.insert(
            "env".into(),
            json!({ webcyclone_core::CONFIG_DIR_VARIABLE: config.to_string_lossy() }),
        );
    }
    Value::Object(server)
}

/// The hooks of the session: `sh` runs them in the directory of the session.
fn hooks_json(session: &Session) -> String {
    let mut command = format!("\"${{CLAUDE_PLUGIN_ROOT}}/{BIN}/{COMMAND}\" ctl");
    if !expandable(session.project) {
        let project = quoted(&session.project.to_string_lossy());
        command.push_str(&format!(" --project {project}"));
    }
    let hooks = hook::HOOKS.iter().map(|(of_claude, kinds, event)| {
        let mut hook = json!({
            "type": "command",
            "command": format!("{command} hook {event}"),
            "timeout": hook::timeout_of(event),
        });
        if hook::is_in_the_background(event) {
            hook["async"] = true.into();
        }
        let mut group = json!({ "hooks": [hook] });
        if let Some(kinds) = kinds {
            group["matcher"] = (*kinds).into();
        }
        ((*of_claude).to_owned(), json!([group]))
    });
    let hooks: Map<String, Value> = hooks.collect();
    pretty(&json!({ "hooks": hooks }))
}

/// A word of `sh` that is the text as it is.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// `bin/webcyclone`: this binary, with the configuration directory of this process and the name of the agent when the
/// environment does not give another one.
fn command(session: &Session) -> String {
    let mut script = String::from(
        "#!/bin/sh\n# The command `webcyclone` of the WebCyclone that started this session: written anew at each start.\n",
    );
    if let Some(config) = session.config_dir_variable {
        script.push_str(&format!(
            "{}={}\nexport {0}\n",
            webcyclone_core::CONFIG_DIR_VARIABLE,
            quoted(&config.to_string_lossy())
        ));
    }
    script.push_str(&format!(
        ": \"${{WEBCYCLONE_AGENT:={}}}\"\nexport WEBCYCLONE_AGENT\nexec {} \"$@\"\n",
        session.agent.replace(['"', '$', '`', '\\'], ""),
        quoted(&session.executable.to_string_lossy())
    ));
    script
}

/// Writes the folder of the session anew and answers it: the first try now — it reads and writes the disk, so not on
/// the thread that draws —, and when the system refused this process, the whole folder again, the same way, until the
/// tries end (docs/decisions/0114).
pub fn write(session: &Session) -> impl Future<Output = Result<PathBuf, ApiError>> + Send + use<> {
    let target = folder_for(session);
    let base = target.parent().unwrap_or(session.data_dir).to_owned();
    let files = files(session);
    let (into, made) = (target.clone(), files);
    let written = writes::write(
        &target,
        writes::Place::Data,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || write_folder(&base, &into, &made),
    );
    async move {
        let folder = written.await.map_err(|error| not_written(error, &target))?;
        Ok(folder)
    }
}

/// One try of [`write`]: the folder next to the old one, then exchanged with it. An error carries why it failed
/// (`writes::Failure::found_in`).
fn write_folder(base: &Path, target: &Path, files: &[File]) -> io::Result<PathBuf> {
    let refused = |(error, file): (io::Error, PathBuf)| {
        writes::failed_to_write(writes::Place::Data, &file, error)
    };
    make_dir(base).map_err(|error| refused((error, base.to_owned())))?;
    let now = SystemTime::now();
    remove_left_behind(base, now);
    let fresh = base.join(hidden(WRITTEN, now));
    if let Err(failed) = write_files(&fresh, files) {
        let _ = fs::remove_dir_all(&fresh);
        return Err(refused(failed));
    }
    if let Err(error) = replace(&fresh, target, &base.join(hidden(RETIRED_NAME, now))) {
        let _ = fs::remove_dir_all(&fresh);
        return Err(refused((error, target.to_owned())));
    }
    writes::wrote(writes::Place::Data);
    Ok(target.to_owned())
}

/// The number of the next folder this process writes.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The names of the copies next to the folders: one being written, one replaced.
const WRITTEN: &str = "written";
const RETIRED_NAME: &str = "retired";

/// `.<kind>-<seconds>-<process>-<number>`: hidden, with the time it was made.
fn hidden(kind: &str, now: SystemTime) -> String {
    format!(
        ".{kind}-{}-{}-{}",
        seconds(now),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// A directory of the person only: the folder runs a program of the person.
fn make_dir(dir: &Path) -> io::Result<()> {
    writes::create_dir_all(dir, Some(0o700))
}

fn write_files(root: &Path, files: &[File]) -> Result<(), (io::Error, PathBuf)> {
    make_dir(root).map_err(|error| (error, root.to_owned()))?;
    for file in files {
        let path = root.join(&file.path);
        let parent = path.parent().unwrap_or(root);
        make_dir(parent).map_err(|error| (error, parent.to_owned()))?;
        let written = writes::create(&path).and_then(|mut out| out.write_all(file.text.as_bytes()));
        written.map_err(|error| (error, path.clone()))?;
        if file.executable {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                .map_err(|error| (error, path.clone()))?;
        }
    }
    Ok(())
}

/// Puts `fresh` where `target` is: exchanged with the old folder in one step, which goes to `retired` for a later
/// start to remove; renamed when there was none. Another start that put its folder there meanwhile is exchanged the
/// same way.
pub fn replace(fresh: &Path, target: &Path, retired: &Path) -> io::Result<()> {
    for _ in 0..3 {
        match exchange(fresh, target) {
            // `fresh` has the old folder now; left there, it is removed as a write that did not end.
            Ok(()) => {
                let _ = writes::rename(fresh, retired);
                return Ok(());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        match writes::rename(fresh, target) {
            Ok(()) => return Ok(()),
            // Another start put its folder there between the two: exchange with it.
            Err(error) if matches!(error.raw_os_error(), Some(ENOTEMPTY | EEXIST)) => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other(
        "other starts kept replacing the folder of the session",
    ))
}

const EEXIST: i32 = 17;
#[cfg(target_os = "linux")]
const ENOTEMPTY: i32 = 39;
#[cfg(not(target_os = "linux"))]
const ENOTEMPTY: i32 = 66;

/// Exchanges two paths in one step (`RENAME_SWAP` of macOS, `RENAME_EXCHANGE` of Linux).
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    writes::exchange(a, b)
}

/// Without an exchange of the system: the old folder is moved away first, so for a moment there is none.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    let old = a.with_extension("old");
    writes::rename(b, &old)?;
    writes::rename(a, b)?;
    writes::rename(&old, a)
}

/// Removes, by the time in their names, the folders a start replaced ([`RETIRED`] after) and the ones of starts that
/// did not end (an hour after): a start that writes now is younger. Nothing else of `base` is touched.
pub fn remove_left_behind(base: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((kind, rest)) = name.strip_prefix('.').and_then(|name| name.split_once('-'))
        else {
            continue;
        };
        let limit = match kind {
            WRITTEN => LEFT_BEHIND,
            RETIRED_NAME => RETIRED,
            _ => continue,
        };
        let made = rest
            .split('-')
            .next()
            .and_then(|made| made.parse::<u64>().ok());
        if made.is_some_and(|made| seconds(now).saturating_sub(made) > limit.as_secs()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// The refusal of a write, with what the disk said and what to do about it (docs/decisions/0047).
fn not_written(error: io::Error, file: &Path) -> ApiError {
    let error = writes::failed_to_write(writes::Place::Data, file, error);
    let failure = writes::Failure::found_in(&error).unwrap_or(writes::Failure::Other);
    ErrorCode::AgentSessionNotWritten.error(
        PLACE,
        format!("{} could not be written: {error}", file.display()),
        "a data directory of WebCyclone that it may write",
        fix_of(failure),
    )
}

/// What the person reads first when the system refused the folder until the tries ended (docs/decisions/0114): the
/// words of `writes::refused_fix`, which a test compares.
const REFUSED_FIX: &str = "a program that protects this computer, or the system, did not answer in time or refused \
    this running WebCyclone, and WebCyclone tried again by itself: start the agent again in a minute; only if it is \
    refused again and again, quit WebCyclone, start it again and start the agent again; if that does not help either, \
    ask the administrators of this computer to allow WebCyclone";

/// What the person does about a folder that was not written, then starts the agent again.
fn fix_of(failure: writes::Failure) -> &'static str {
    match failure {
        writes::Failure::NoRoom => "make room on the disk, then start the agent again",
        writes::Failure::ReadOnlyDisk => {
            "the disk of the data directory of WebCyclone can only be read: start WebCyclone with \
             WEBCYCLONE_CONFIG_DIR on a disk it may write"
        }
        writes::Failure::NotPermitted => {
            "let the user write the data directory of WebCyclone (its permissions), then start the agent again"
        }
        writes::Failure::RefusedToProcess => REFUSED_FIX,
        writes::Failure::Other => {
            "check the disk and the data directory of WebCyclone, then start the agent again"
        }
    }
}

#[cfg(test)]
mod tests;
