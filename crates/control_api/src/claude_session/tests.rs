//! The folder of a session of Claude Code (AG-18, docs/decisions/0112): what it has, how it is replaced, and the guard
//! of the text of the skill.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::Value;

use super::*;
use crate::{codes, documentation, table};

/// The folder written, waited for: the tests below are not refused.
fn write(session: &Session) -> Result<PathBuf, ApiError> {
    futures_lite::future::block_on(super::write(session))
}

const AGENT: &str = "claude-code";

struct Fixture {
    _dir: tempfile::TempDir,
    data: PathBuf,
    project: PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("данные с пробелом");
    let project = dir.path().join("проект 'x'");
    std::fs::create_dir_all(&project).unwrap();
    Fixture {
        data,
        project,
        _dir: dir,
    }
}

fn session<'a>(
    fixture: &'a Fixture,
    executable: &'a Path,
    config: Option<&'a Path>,
) -> Session<'a> {
    Session {
        data_dir: &fixture.data,
        project: &fixture.project,
        agent: AGENT,
        executable,
        config_dir_variable: config,
        version: "0.0.1",
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn json_of(path: &Path) -> Value {
    serde_json::from_str(&read(path)).unwrap()
}

/// AG-18: the folder is in the data directory, one a project, with the plugin, its skill, every page of this build
/// as `docs.get` gives it, the bridge of MCP of this binary for this project and agent, and the command `webcyclone`.
#[test]
fn ag18_the_folder_has_the_skill_the_pages_the_bridge_and_the_command() {
    let f = fixture();
    let config = f.data.join("config");
    let executable = Path::new("/opt/WebCyclone.app/Contents/MacOS/webcyclone-bin");
    let folder = write(&session(&f, executable, Some(&config))).unwrap();
    assert_eq!(folder, folder_of(&f.data, &f.project));
    assert!(
        folder.starts_with(f.data.join("agent/claude")),
        "{}",
        folder.display()
    );

    let manifest = json_of(&folder.join(".claude-plugin/plugin.json"));
    assert_eq!(manifest["name"], PLUGIN);
    assert_eq!(read(&folder.join("skills/plugins/SKILL.md")), SKILL_TEXT);

    let mut pages = 0;
    for (path, text) in documentation::files() {
        assert_eq!(read(&folder.join(DOCS).join(path)), text, "{path}");
        pages += 1;
    }
    assert!(pages > 60, "{pages} files of the documentation");
    assert!(folder.join("docs/README.md").is_file());

    let mcp = json_of(&folder.join(".mcp.json"));
    let server = &mcp["mcpServers"][SERVER];
    assert_eq!(server["command"], executable.to_str().unwrap());
    let args: Vec<&str> = server["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    let root = f.project.to_str().unwrap();
    assert_eq!(args, ["ctl", "--project", root, "--agent", AGENT, "mcp"]);
    assert_eq!(
        server["env"]["WEBCYCLONE_CONFIG_DIR"],
        config.to_str().unwrap()
    );

    let command = folder.join("bin/webcyclone");
    let mode = std::fs::metadata(&command).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755, "{mode:o}");
    // Only the person reaches the folders: they run a program of the person.
    let base = std::fs::metadata(f.data.join("agent/claude"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(base & 0o777, 0o700, "{base:o}");
}

/// AG-18: two projects have two folders, each with its own root; the configuration directory is left out of
/// `.mcp.json` when this process has none.
#[test]
fn ag18_each_project_has_its_folder_with_its_root() {
    let f = fixture();
    let other = f._dir.path().join("второй");
    std::fs::create_dir_all(&other).unwrap();
    let executable = Path::new("/usr/local/bin/webcyclone");
    let first = write(&session(&f, executable, None)).unwrap();
    let second = write(&Session {
        project: &other,
        ..session(&f, executable, None)
    })
    .unwrap();
    assert_ne!(first, second);
    for (folder, root) in [(&first, &f.project), (&second, &other)] {
        let server = json_of(&folder.join(".mcp.json"))["mcpServers"][SERVER].clone();
        assert_eq!(server["args"][2], root.to_str().unwrap());
        assert!(server.get("env").is_none(), "{server}");
    }
    // The same root has the same folder in every build: the key is not of a hasher of the standard library.
    assert_eq!(key_of(Path::new("/work/shop")), "55b59e8ddb35f8b8");
}

/// LG-133 (L10, docs/decisions/0212): with each message of the person Claude Code runs the command of the folder, for this
/// project; a path is one word of `sh` whatever is in it, and one that Claude Code would expand is left out.
#[test]
fn l10_lg133_the_folder_has_the_hook_of_the_messages() {
    let f = fixture();
    let executable = Path::new("/usr/local/bin/webcyclone");
    let folder = write(&session(&f, executable, None)).unwrap();
    let hooks = json_of(&folder.join("hooks/hooks.json"));
    let hook = hooks["hooks"]["UserPromptSubmit"][0]["hooks"][0].clone();
    assert_eq!(
        (&hook["type"], &hook["timeout"]),
        (&"command".into(), &5.into())
    );
    let command = hook["command"].as_str().unwrap().to_owned();
    let printed = Command::new("/bin/sh")
        .arg("-c")
        .arg(command.replacen(
            "\"${CLAUDE_PLUGIN_ROOT}/bin/webcyclone\"",
            "printf '%s|'",
            1,
        ))
        .output()
        .unwrap();
    let words = String::from_utf8(printed.stdout).unwrap();
    let project = f.project.display();
    assert_eq!(words, format!("ctl|--project|{project}|hook|user-prompt|"));
    // L38: how the session is; of the notifications only the ones that ask.
    let asks = &hooks["hooks"]["Notification"][0];
    assert_eq!(asks["matcher"], "permission_prompt|elicitation_dialog");
    for (hook, event) in [
        ("SessionStart", "session-start"),
        ("Notification", "asks"),
        ("PermissionRequest", "edit"),
        ("PostToolBatch", "goes-on"),
        ("Stop", "stop"),
        ("StopFailure", "stop"),
        ("Interrupt", "stop"),
        ("SessionEnd", "session-end"),
    ] {
        let of_the_event = &hooks["hooks"][hook][0]["hooks"][0];
        let command = of_the_event["command"].as_str().unwrap_or_default();
        // Claude Code waits for all of them but the one that comes with everything it does.
        let is_waited_for = of_the_event.get("async").is_none();
        assert_eq!(is_waited_for, hook != "PostToolBatch", "{hook}");
        assert!(
            command.ends_with(&format!(" hook {event}")),
            "{hook}: {command}"
        );
    }

    let expanded = f.project.with_file_name("a ${HOME} b");
    let of_another = Session {
        project: &expanded,
        ..session(&f, executable, None)
    };
    let folder = write(&of_another).unwrap();
    let text = read(&folder.join("hooks/hooks.json"));
    assert!(
        !text.contains("--project") && text.contains("hook user-prompt"),
        "{text}"
    );
}

/// LG-148 (L39, docs/decisions/0212): another agent has a folder of its own with its servers only, so a session of Claude Code
/// keeps its files and its name.
#[test]
fn l39_lg148_each_agent_has_its_folder() {
    let f = fixture();
    let executable = Path::new("/usr/local/bin/webcyclone");
    let of_claude = write(&session(&f, executable, None)).unwrap();
    let before = read(&of_claude.join(".mcp.json"));
    let junie = Session {
        agent: "junie",
        ..session(&f, executable, None)
    };
    let folder = write(&junie).unwrap();
    assert!(folder.starts_with(f.data.join("agent/junie")), "{folder:?}");
    let servers = json_of(&folder.join("mcp/mcp.json"));
    let arguments = &servers["mcpServers"][SERVER]["args"];
    assert!(
        arguments.as_array().unwrap().contains(&"junie".into()),
        "{arguments}"
    );
    assert!(!folder.join("skills").exists());
    assert_eq!(read(&of_claude.join(".mcp.json")), before);
}

/// AG-18: Claude Code expands `${VAR}` in `.mcp.json`. A root or a configuration directory with it is left out:
/// the bridge then finds the project by the directory of the session, and the configuration comes with the
/// environment of the tab.
#[test]
fn ag18_a_path_that_claude_code_would_expand_is_not_in_the_server() {
    let f = fixture();
    let project = f._dir.path().join("${HOME}");
    std::fs::create_dir_all(&project).unwrap();
    let config = f._dir.path().join("${USER}");
    let executable = Path::new("/usr/local/bin/webcyclone");
    let folder = write(&Session {
        project: &project,
        ..session(&f, executable, Some(&config))
    })
    .unwrap();
    let mcp = read(&folder.join(".mcp.json"));
    assert!(!mcp.contains("${"), "{mcp}");
    let server = json_of(&folder.join(".mcp.json"))["mcpServers"][SERVER].clone();
    assert_eq!(
        server["args"],
        serde_json::json!(["ctl", "--agent", AGENT, "mcp"])
    );
}

/// AG-18: `bin/webcyclone` runs this binary with the words it gets, the configuration directory of this process and
/// the name of the agent unless the environment names another one.
#[test]
fn ag18_the_command_runs_this_binary_with_the_configuration_of_this_process() {
    let f = fixture();
    let config = f._dir.path().join("it's config");
    let env = Path::new("/usr/bin/env");
    let folder = write(&session(&f, env, Some(&config))).unwrap();
    let output = Command::new(folder.join("bin/webcyclone"))
        .args([
            "sh",
            "-c",
            "printf '%s|%s|%s' \"$WEBCYCLONE_CONFIG_DIR\" \"$WEBCYCLONE_AGENT\" \"$1\"",
            "x",
            "ctl app.info",
        ])
        .env_remove("WEBCYCLONE_AGENT")
        .env_remove("WEBCYCLONE_CONFIG_DIR")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let said = String::from_utf8(output.stdout).unwrap();
    assert_eq!(said, format!("{}|{AGENT}|ctl app.info", config.display()));
    let named = Command::new(folder.join("bin/webcyclone"))
        .args(["sh", "-c", "printf '%s' \"$WEBCYCLONE_AGENT\""])
        .env("WEBCYCLONE_AGENT", "other")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(named.stdout).unwrap(), "other");
}

/// AG-18: a second start writes the folder anew in one step: a session started before it reads every file whole
/// at any moment, a file put into the folder by something else is gone, and the folders it replaced are removed by a
/// start a minute later, with the ones of starts that did not end an hour later; nothing else next to them is touched.
#[test]
fn ag18_a_session_started_earlier_never_sees_the_folder_half_written() {
    let f = fixture();
    let executable = Path::new("/usr/local/bin/webcyclone");
    let folder = write(&session(&f, executable, None)).unwrap();
    std::fs::write(folder.join("docs/planted.md"), "not of WebCyclone").unwrap();
    let names: Vec<String> = files(&session(&f, executable, None))
        .into_iter()
        .map(|file| file.path)
        .collect();
    let done = Arc::new(AtomicBool::new(false));
    let reader = {
        let (folder, done, names) = (folder.clone(), done.clone(), names.clone());
        std::thread::spawn(move || {
            let mut looks = 0;
            while !done.load(Ordering::Relaxed) || looks == 0 {
                for name in &names {
                    let text = std::fs::read(folder.join(name));
                    let text =
                        text.unwrap_or_else(|error| panic!("{name} at look {looks}: {error}"));
                    assert!(
                        !text.is_empty() || name.ends_with(".gitkeep"),
                        "{name} empty at look {looks}"
                    );
                }
                looks += 1;
            }
            looks
        })
    };
    for _ in 0..20 {
        assert_eq!(write(&session(&f, executable, None)).unwrap(), folder);
    }
    done.store(true, Ordering::Relaxed);
    let looks = reader.join().unwrap();
    assert!(looks > 0);
    assert!(!folder.join("docs/planted.md").exists(), "written anew");
    let base = folder.parent().unwrap().to_owned();
    let names = || -> BTreeSet<String> {
        std::fs::read_dir(&base)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };
    let retired = names()
        .into_iter()
        .filter(|name| name.starts_with(".retired-"))
        .count();
    assert_eq!(retired, 20, "{:?}", names());
    // A start that did not end, an hour and a minute ago; something that is not of the folders.
    let now = std::time::SystemTime::now();
    let ago = |seconds: u64| now - std::time::Duration::from_secs(seconds);
    let stale = base.join(format!(".written-{}-1-1", super::seconds(ago(3660))));
    let young = base.join(format!(".written-{}-1-2", super::seconds(ago(30))));
    for dir in [&stale, &young, &base.join(".other-1-1-1")] {
        std::fs::create_dir_all(dir.join("docs")).unwrap();
    }
    remove_left_behind(&base, now + RETIRED + std::time::Duration::from_secs(1));
    let expected: BTreeSet<String> = [
        key_of(&f.project),
        young.file_name().unwrap().to_string_lossy().into_owned(),
        ".other-1-1-1".to_owned(),
    ]
    .into();
    assert_eq!(names(), expected);
}

/// SEC-1, AG-18 (decision 5 of docs/decisions/0111): the session is allowed without a question only the tools of
/// WebCyclone — its server of MCP, `webcyclone ctl`, reading its pages —, then gets the folder, then the arguments of
/// the person; nothing changes how Claude Code logs in, and nothing skips the questions of its permissions.
#[test]
fn sec1_ag18_the_command_allows_only_the_tools_of_webcyclone() {
    let f = fixture();
    let config = f.data.join("config");
    let executable = Path::new("/usr/local/bin/webcyclone");
    let person = [
        "--model".to_owned(),
        "opus".to_owned(),
        "a prompt".to_owned(),
    ];
    let path = std::ffi::OsString::from("/opt/homebrew/bin:/usr/bin");
    let launch = futures_lite::future::block_on(start(
        &session(&f, executable, Some(&config)),
        &person,
        Some(&path),
    ))
    .unwrap();
    let folder = folder_of(&f.data, &f.project).canonicalize().unwrap();
    assert_eq!(launch.folder, folder);
    let folder_text = folder.to_str().unwrap();
    let read = format!("Read(/{folder_text}/docs/**)");
    let expected = [
        "--allowedTools",
        "mcp__plugin_webcyclone_webcyclone__*",
        "Bash(webcyclone ctl *)",
        &read,
        "--plugin-dir",
        folder_text,
        "--model",
        "opus",
        "a prompt",
    ];
    assert_eq!(launch.arguments, expected);
    for word in [
        "--dangerously-skip-permissions",
        "--bare",
        "--settings",
        "--permission-mode",
        "--mcp-config",
    ] {
        assert!(
            !launch.arguments.iter().any(|argument| argument == word),
            "{word}"
        );
    }
    let environment: Vec<(&str, &str)> = launch
        .environment
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let bin = format!("{folder_text}/bin:/opt/homebrew/bin:/usr/bin");
    assert_eq!(
        environment,
        [
            ("PATH", bin.as_str()),
            ("WEBCYCLONE_AGENT", AGENT),
            ("WEBCYCLONE_CONFIG_DIR", config.to_str().unwrap()),
        ]
    );
    // Without a `PATH` of the application: the directories of the system after `bin/`.
    let bare = launch_of(&f, &folder, None);
    assert_eq!(
        bare.environment[0].1,
        format!("{folder_text}/bin:/usr/bin:/bin:/usr/sbin:/sbin")
    );
}

fn launch_of(f: &Fixture, folder: &Path, path: Option<&std::ffi::OsStr>) -> Launch {
    launch(
        &session(f, Path::new("/usr/local/bin/webcyclone"), None),
        folder,
        &[],
        path,
    )
}

/// SEC-1: a folder whose path a rule would read otherwise gets no rule of reading (Claude Code asks the person then),
/// and one with the separator of `PATH` is not put into `PATH` (Claude Code still puts `bin/` of a plugin into the
/// `PATH` of its Bash); the tools of the server and `ctl` are allowed all the same.
#[test]
fn sec1_ag18_a_path_a_rule_or_path_would_misread_is_left_out() {
    let f = fixture();
    for odd in [
        "/data/a(1)/k",
        "/data/*/k",
        "/data/a,b/k",
        "/data/x~/k",
        "relative/k",
    ] {
        let rules = rules(Path::new(odd));
        assert_eq!(
            rules,
            [
                "mcp__plugin_webcyclone_webcyclone__*",
                "Bash(webcyclone ctl *)"
            ],
            "{odd}"
        );
    }
    let spaced = rules(Path::new(
        "/Users/x/Library/Application Support/webcyclone-data/agent/claude/k",
    ));
    assert_eq!(
        spaced[2],
        "Read(//Users/x/Library/Application Support/webcyclone-data/agent/claude/k/docs/**)"
    );
    let colon = launch_of(&f, Path::new("/data/a:b/k"), None);
    assert!(
        colon.environment.iter().all(|(name, _)| name != "PATH"),
        "{colon:?}"
    );
}

/// AG-18: a write the disk refuses is the code of the service with the file, what the system said and what to do; no
/// half folder stays.
#[test]
fn ag18_a_refused_write_says_where_and_what_to_do() {
    let f = fixture();
    let base = f.data.join("agent/claude");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o500)).unwrap();
    let written = write(&session(&f, Path::new("/usr/local/bin/webcyclone"), None));
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
    let error = written.unwrap_err();
    assert_eq!(error.code, "agent.session-not-written", "{error:?}");
    assert!(
        error.message.contains(&*base.to_string_lossy()),
        "{error:?}"
    );
    assert!(error.message.contains("ermission denied"), "{error:?}");
    assert!(error.fix.contains("start the agent again"), "{error:?}");
    assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
}

/// The backticked values of the text of the skill.
fn named(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

/// The values the text may name that are neither a method, a page nor a code: what it says about this session.
const OTHER_NAMES: [&str; 6] = [
    // The sources of the search of WebCyclone.
    "lsp.symbols",
    "search.files",
    "search.text",
    // The key of the server of MCP of the folder.
    SERVER,
    // How `ctl` is called.
    "webcyclone ctl <method> --json '{…}'",
    // How Claude Code names the tool of `app.info`: the dot is `_`, a dash stays (the blind run of step 5a).
    "app_info",
];

/// One segment of lowercase letters, digits and dashes, a dot, another one: the shape of a method and of a code.
fn looks_like_a_method_or_code(value: &str) -> bool {
    let segment = |part: &str| {
        part.starts_with(|first: char| first.is_ascii_lowercase())
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    matches!(value.split_once('.'), Some((a, b)) if segment(a) && segment(b))
}

/// AG-18, AG-7: every method, page and code the skill names exists — by the table of methods, the pages of this build
/// and the list of codes; any other value is one the pages name too, or one of [`OTHER_NAMES`]. The test names what
/// is not.
#[test]
fn ag18_ag7_the_skill_names_only_methods_pages_and_codes_that_exist() {
    assert!(SKILL_TEXT.contains("${CLAUDE_PLUGIN_ROOT}/docs/README.md"));
    let unknown = unknown_names(SKILL_TEXT);
    assert!(
        unknown.is_empty(),
        "the skill names what does not exist: {unknown:?}"
    );
    // The guard sees each class.
    let wrong = "`plugins.creat` `dialogs.not-askd` `${CLAUDE_PLUGIN_ROOT}/docs/recipes/none.md` `nope.md` `x y`";
    assert_eq!(unknown_names(wrong).len(), 5, "{:?}", unknown_names(wrong));
}

fn unknown_names(text: &str) -> Vec<String> {
    let codes: BTreeSet<&str> = codes::every().into_iter().map(|code| code.code).collect();
    let in_the_pages: BTreeSet<&str> = documentation::files()
        .filter(|(path, _)| documentation::is_page(path))
        .flat_map(|(_, text)| named(text))
        .collect();
    let mut unknown = Vec::new();
    for value in named(text) {
        let page = value
            .strip_prefix("${CLAUDE_PLUGIN_ROOT}/docs/")
            .unwrap_or(value);
        let known = if value == "${CLAUDE_PLUGIN_ROOT}/docs/" {
            true
        } else if page.ends_with(".md") {
            documentation::file(page).is_some()
        } else if looks_like_a_method_or_code(value) {
            table::find(value).is_some() || codes.contains(value) || OTHER_NAMES.contains(&value)
        } else {
            OTHER_NAMES.contains(&value) || in_the_pages.contains(value)
        };
        if !known {
            unknown.push(value.to_owned());
        }
    }
    unknown
}

/// AG-18: the skill is `webcyclone:plugins`, and its description — what Claude Code decides by when to use it — names
/// what a person asks for: a plugin, a command, a window, a setting, keys of WebCyclone; it fits the listing.
#[test]
fn ag18_the_description_of_the_skill_names_what_a_person_asks_for() {
    let front = SKILL_TEXT
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map(|(front, _)| front)
        .expect("the front matter");
    let field = |name: &str| {
        front
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name}: ")))
            .unwrap_or_else(|| panic!("no {name}"))
    };
    assert_eq!(field("name"), SKILL);
    let description = field("description");
    for word in [
        "WebCyclone",
        "plugin",
        "command",
        "window",
        "setting",
        "keys",
    ] {
        assert!(description.contains(word), "{word}: {description}");
    }
    // Claude Code cuts the description in the listing at 1 536 characters.
    assert!(description.chars().count() < 1024, "{description}");
    assert!(
        !description.contains(['<', '>']),
        "shown as &lt; &gt;: {description}"
    );
}
