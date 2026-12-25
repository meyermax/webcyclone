//! An agent and the program itself (RS-4, docs/decisions/0165): `webcyclone ctl`, its bridge of MCP and the socket
//! against the window of the program, which Rune runs and draws without a window of the system. What a `Runtime` in a
//! test does not give is here: the pixels of `window.picture`, the start, the socket and the end of the process.

use std::{
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_control_api::{table, testing::Conn};

use crate::control::{BINARY, Bridge, ctl};

/// How long the program may take to start, to answer and to end: many times what it needs.
const WAIT: Duration = Duration::from_secs(60);

/// The program with a project of one file, its configuration and its home in a temporary directory.
struct Program {
    child: Child,
    dir: tempfile::TempDir,
}

impl Program {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::create_dir_all(dir.path().join("config")).unwrap();
        std::fs::write(project.join("src/main.ts"), "export const answer = 42;\n").unwrap();
        let child = Command::new(BINARY)
            .arg(&project)
            // Longer than any test: the test ends the program.
            .args(["--", "--realtime", "--frames", "1000000"])
            .env("WEBCYCLONE_CONFIG_DIR", dir.path().join("config"))
            .env("HOME", dir.path())
            .env_remove("WEBCYCLONE_AGENT")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the program starts");
        let mut program = Self { child, dir };
        let deadline = Instant::now() + WAIT;
        // The server answers before the project of the window is open.
        let is_open = |(status, answer): (i32, Value)| {
            status == 0 && answer["projects"] != json!([]) && !answer["projects"].is_null()
        };
        while !is_open(program.ctl("app.info", json!({}))) {
            assert!(Instant::now() < deadline, "the program does not answer");
            assert_eq!(program.child.try_wait().unwrap(), None, "the program ended");
            std::thread::sleep(Duration::from_millis(50));
        }
        program
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("config")
    }

    fn ctl(&self, method: &str, params: Value) -> (i32, Value) {
        ctl(&self.data(), &[method, "--json", &params.to_string()])
    }

    /// The answer of a call of `ctl` that must have one.
    fn call(&self, method: &str, params: Value) -> Value {
        let (status, answer) = self.ctl(method, params.clone());
        assert_eq!(status, 0, "{method} {params}: {answer}");
        answer
    }

    /// Calls until `done` of the answer: the window goes on between two calls.
    fn until(&self, method: &str, params: Value, done: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let answer = self.call(method, params.clone());
            if done(&answer) {
                return answer;
            }
            assert!(Instant::now() < deadline, "{method} {params}: {answer}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn socket(&self) -> PathBuf {
        fn find(folder: &Path) -> Option<PathBuf> {
            let entries = std::fs::read_dir(folder).ok()?;
            entries.flatten().find_map(|entry| {
                let path = entry.path();
                if path.is_dir() {
                    return find(&path);
                }
                path.extension()
                    .is_some_and(|extension| extension == "sock")
                    .then_some(path)
            })
        }
        find(&self.data()).expect("the socket of the program")
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The three faces of one program.
struct Faces<'a> {
    program: &'a Program,
    socket: Conn,
    bridge: Bridge,
    id: u64,
}

impl<'a> Faces<'a> {
    fn new(program: &'a Program) -> Self {
        Self {
            program,
            socket: Conn::to(&program.socket()),
            bridge: Bridge::start(&program.data(), &[]),
            id: 0,
        }
    }

    /// The answers or the errors of the socket, `ctl` and MCP, in this order.
    fn each(&mut self, method: &str, params: &Value) -> [Result<Value, Value>; 3] {
        self.id += 1;
        let said = |mut answer: Value| match answer.get_mut("result") {
            Some(result) => Ok(result.take()),
            None => Err(answer["error"]["data"].take()),
        };
        let socket = said(self.socket.call(self.id, method, params.clone()));
        let (status, answer) = self.program.ctl(method, params.clone());
        let by_ctl = match status {
            0 => Ok(answer),
            _ => said(answer),
        };
        let mut answer = self.bridge.call(self.id, method, params.clone());
        let result = &mut answer["result"];
        let by_mcp = if result["isError"] == json!(false) {
            Ok(result["structuredContent"].take())
        } else {
            // A refusal is a text for the model: its first line has the code.
            let text = result["content"][0]["text"].as_str().unwrap_or_default();
            let line = text.lines().next().unwrap_or_default();
            Err(json!({"code": line.strip_prefix("error ").unwrap_or(line)}))
        };
        [socket, by_ctl, by_mcp]
    }

    fn acts(&mut self, method: &str, params: Value, after: impl Fn(&Value)) {
        for answer in self.each(method, &params) {
            after(&answer.unwrap_or_else(|error| panic!("{method} {params}: {error}")));
        }
    }

    /// The code of the refusal, the same by each face.
    fn refused(&mut self, method: &str, params: Value) -> String {
        let codes = self.each(method, &params).map(|answer| {
            let error = answer.expect_err("a refusal");
            error["code"].as_str().unwrap_or_default().to_owned()
        });
        assert!(codes.iter().all(|code| *code == codes[0]), "{codes:?}");
        codes[0].clone()
    }
}

/// The width and the height of a PNG: its header has them after the signature and the name of the chunk.
fn size_of(png: &Path) -> (u32, u32) {
    let bytes = std::fs::read(png).unwrap();
    assert_eq!(bytes[1..4], *b"PNG", "{}", png.display());
    let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    (side(16), side(20))
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn file_of(picture: &Value) -> PathBuf {
    picture["file"].as_str().expect("a file").into()
}

/// AG-1, AG-2, RS-4: a picture of a part of the window by each face, with the shape the schema says, in a file of the
/// person alone and of the size the answer names; an element that is not on the screen is refused by each face.
#[test]
fn rs4_ag1_ag2_a_picture_of_the_window_by_each_face() {
    let program = Program::start();
    let mut faces = Faces::new(&program);
    let bar = program.call("window.elements", json!({"under": "status-bar"}));
    let rect = bar["elements"][0]["rect"].clone();
    let side = |at: usize| rect[at].as_i64().unwrap();
    let method = table::find("window.picture").unwrap();
    let schema = serde_json::to_value(method.output_schema()).unwrap();
    faces.acts("window.picture", json!({"under": "status-bar"}), |answer| {
        let keys = |value: &Value| -> Vec<String> {
            let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
            keys.sort();
            keys
        };
        assert_eq!(keys(answer), keys(&schema["properties"]), "{answer}");
        let file = file_of(answer);
        let (width, height) = size_of(&file);
        assert_eq!(answer["width"], width, "{answer}");
        assert_eq!(answer["height"], height, "{answer}");
        let scale = answer["scale"].as_f64().unwrap();
        assert_eq!(f64::from(width), side(2) as f64 * scale, "{rect} {answer}");
        assert_eq!(f64::from(height), side(3) as f64 * scale, "{rect} {answer}");
        assert_eq!(answer["origin"], json!([side(0), side(1)]), "{answer}");
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(file.parent().unwrap()), 0o700);
    });
    assert_eq!(
        faces.refused("window.picture", json!({"under": "status-baz"})),
        "window.unknown-element"
    );
}

/// RS-4, REL-5: the folder keeps the last pictures only, and another file of it is not touched.
#[test]
fn rs4_the_folder_of_the_pictures_keeps_the_last_ones() {
    let program = Program::start();
    let mut socket = Conn::to(&program.socket());
    let mut take = |id: u64| {
        let answer = socket.call(id, "window.picture", json!({"under": "status-bar"}));
        file_of(&answer["result"])
    };
    let first = take(1);
    let folder = first.parent().unwrap().to_owned();
    std::fs::write(folder.join("mine.png"), "not a picture of the window").unwrap();
    let taken: Vec<PathBuf> = (2..22).map(&mut take).collect();
    assert!(!first.exists(), "the oldest is gone");
    assert!(taken.iter().all(|file| file.exists()), "{taken:?}");
    assert!(folder.join("mine.png").exists());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 21);
}

/// RS-4, AG-2, AG-3, AG-4: an agent opens a file and changes a setting in the program, sees both in the window with the
/// notification for the person, takes the change back and sees the card of it; the whole window is in a picture.
#[test]
fn rs4_ag2_ag3_ag4_an_agent_works_in_the_program_and_sees_what_it_did() {
    let program = Program::start();
    program.call(
        "commands.execute",
        json!({"command": "editor.open-file", "arguments": {"path": "src/main.ts"}}),
    );
    let all = json!({"count": 1000});
    let is = |element: &Value, role: &str, name: &str| {
        element["role"] == role && element["name"].as_str().is_some_and(|it| it.contains(name))
    };
    let shows = |answer: &Value, role: &str, name: &str| {
        let elements = answer["elements"].as_array().unwrap();
        elements.iter().any(|element| is(element, role, name))
    };
    program.until("window.elements", all.clone(), |answer| {
        shows(answer, "tab", "main.ts")
    });
    let set = program.call(
        "settings.set",
        json!({"key": "editor.autosave", "value": false}),
    );
    program.until("window.elements", all.clone(), |answer| {
        shows(answer, "button", "Undo")
    });
    program.call("changes.rollback", json!({"change": set["change"]}));
    let settings = program.call("settings.list", json!({"prefix": "editor.autosave"}));
    assert_eq!(settings["settings"][0]["value"], json!(true), "{settings}");
    let whole = program.call("window.picture", json!({}));
    let elements = program.call("window.elements", all);
    let scale = whole["scale"].as_f64().unwrap();
    for (side, at) in [("width", 0), ("height", 1)] {
        let points = elements["size"][at].as_f64().unwrap();
        assert_eq!(whole[side].as_f64().unwrap(), points * scale, "{whole}");
    }
}

/// RS-4, REL-3: the system ends the program with a signal: it ends by itself, and its socket goes with it.
#[test]
fn rs4_rel3_a_signal_ends_the_program_and_its_socket() {
    let mut program = Program::start();
    let socket = program.socket();
    let pid = program.child.id().to_string();
    let sent = Command::new("/bin/kill").args(["-TERM", &pid]).status();
    assert!(sent.unwrap().success());
    let deadline = Instant::now() + WAIT;
    let status = loop {
        if let Some(status) = program.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "the program goes on");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "{status}");
    assert!(!socket.exists(), "{}", socket.display());
    let (status, refused) = program.ctl("app.info", json!({}));
    assert_ne!(status, 0, "{refused}");
}

/// U20, UI-175: the command `webcyclone` of a terminal opens a file at its line in the program that runs, by a path from
/// the directory of the terminal, and ends at once; what is not there is said and opens nothing.
#[test]
fn u20_ui175_the_command_of_a_terminal_opens_a_file_in_the_program_that_runs() {
    let program = Program::start();
    let home = program.dir.path();
    let webcyclone = |args: &[&str]| {
        let ran = Command::new(BINARY)
            .arg(webcyclone_app::terminal_command::MARK)
            .args(args)
            .current_dir(home.join("project/src"))
            .env("WEBCYCLONE_CONFIG_DIR", program.data())
            .env("HOME", home)
            .stdin(Stdio::null())
            .output()
            .expect("the command runs");
        let said = String::from_utf8(ran.stderr).expect("UTF-8");
        (ran.status.code(), said)
    };
    assert_eq!(webcyclone(&["main.ts:1:8"]), (Some(0), String::new()));
    let answer = program.until("documents.list", json!({}), |answer| {
        answer["active"]["path"] == json!("src/main.ts")
    });
    let caret = json!({"line": 0, "character": 7});
    assert_eq!(answer["active"]["caret"], caret, "{answer}");
    // Again, at another place: the same document.
    assert_eq!(webcyclone(&["--line", "1", "main.ts"]).0, Some(0));
    let start = json!({"line": 0, "character": 0});
    let answer = program.until("documents.list", json!({}), |answer| {
        answer["active"]["caret"] == start
    });
    assert_eq!(answer["documents"].as_array().map(Vec::len), Some(1));

    let (status, said) = webcyclone(&["other.ts:3"]);
    assert_eq!(status, Some(2), "{said}");
    assert!(
        said.contains("there is no") && said.contains("other.ts:3"),
        "{said}"
    );
    // `ctl` is a part of the command.
    let (status, said) = webcyclone(&["ctl", "app.info"]);
    assert_eq!((status, said), (Some(0), String::new()));
}

/// U49, UI-176: `webcyclone --wait`, the editor of git, goes on while the file is open and ends with the code 0 when its
/// tab closes; what the program cannot open ends it with an error, so git takes nothing.
#[test]
fn u49_ui176_the_command_of_a_terminal_waits_until_the_tab_closes() {
    let program = Program::start();
    let home = program.dir.path();
    let webcyclone = |args: &[&str]| {
        Command::new(BINARY)
            .arg(webcyclone_app::terminal_command::MARK)
            .args(args)
            .current_dir(home.join("project/src"))
            .env("WEBCYCLONE_CONFIG_DIR", program.data())
            .env("HOME", home)
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the command starts")
    };
    let mut waits = webcyclone(&["--wait", "main.ts"]);
    let listed = |count: usize| {
        program.until("documents.list", json!({}), |answer| {
            answer["documents"]
                .as_array()
                .is_some_and(|all| all.len() == count)
        })
    };
    listed(1);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(waits.try_wait().unwrap(), None, "the file is open");
    let close = json!({"command": "editor.close-tab", "arguments": {"path": "src/main.ts"}});
    let (status, said) = program.ctl("commands.execute", close);
    assert_eq!(status, 0, "{said}");
    listed(0);
    let ended = waits.wait_with_output().unwrap();
    assert_eq!(ended.status.code(), Some(0), "{ended:?}");

    std::fs::write(home.join("project/src/data.bin"), [0, 159, 146, 150]).unwrap();
    let failed = webcyclone(&["--wait", "data.bin"])
        .wait_with_output()
        .unwrap();
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert!(!failed.stderr.is_empty());
}
