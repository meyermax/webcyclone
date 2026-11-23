//! The whole chain in a headless window: the real editor of gpui-component,
//! our providers and service, the client, and the scripted server process
//! of `mock_server.rs` at the other end of real pipes.
//!
//! GPUI's test clock is simulated, the server is not: waiting here is done
//! in wall-clock time, pumping the test executor between short sleeps.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::test::TestWindowExt as _;
// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Focusable as _, Point, TestAppContext,
    Window, WindowBounds, WindowOptions, px, size,
};
use serde_json::Value;

use super::{
    client::{ClientConfig, LspClient, ServerState},
    position::offset_to_lsp,
    service::MAX_RESTARTS,
    testing::{KillOnDrop, MockState, mock_server, process_alive, signal as send_signal},
};
use crate::workspace::Workspace;

const WAIT: Duration = Duration::from_secs(15);

/// Line 1 holds `target` after an emoji and Cyrillic text: UTF-16 columns
/// 15..21, character columns 14..20, byte columns 23..29. The mock server
/// always answers a definition request with UTF-16 15..21 on line 1 of `defs.ts`.
const DEFS: &str = "// definitions\n/* 👋 привет */target = 1;\n";
const MAIN: &str = "const wave = '👋'; // привет\nconst x = \n";

pub struct Fixture {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub handle: AnyWindowHandle,
    pub workspace: Entity<Workspace>,
}

impl Fixture {
    pub fn main(&self) -> PathBuf {
        self.root.join("main.ts")
    }

    fn defs(&self) -> PathBuf {
        self.root.join("defs.ts")
    }
}

/// A project with `main.ts` and `defs.ts` in a window, served by the mock.
pub fn open_project(
    cx: &mut TestAppContext,
    scenario: &str,
    configure: impl FnOnce(&mut ClientConfig),
) -> Fixture {
    // The server is a real process: its answers wake our tasks from the I/O
    // threads of async-io and async-process. GPUI's deterministic test
    // scheduler rejects wake-ups from other threads unless parking is allowed.
    cx.executor().allow_parking();

    let dir = tempfile::tempdir().unwrap();
    // The temporary directory is a symlink on macOS; use the real path as a server would.
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("main.ts"), MAIN).unwrap();
    std::fs::write(root.join("defs.ts"), DEFS).unwrap();

    let mut config = ClientConfig::new(mock_server(scenario), root.clone());
    configure(&mut config);

    let (handle, workspace) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::lsp::bind_keys(cx);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(1200.), px(800.)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Workspace::with_language_server(root.clone(), Some(config), window, cx))
        })
        .expect("open test window")
    });
    Fixture {
        _dir: dir,
        root,
        handle,
        workspace,
    }
}

/// Pumps the test executor and renders frames until `predicate` holds, in
/// wall-clock time: the server and its pipes do not follow GPUI's test clock.
fn wait_until(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    what: &str,
    mut predicate: impl FnMut(&mut Window, &mut App) -> bool,
) {
    let deadline = Instant::now() + WAIT;
    loop {
        cx.run_until_parked();
        let ready = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                predicate(window, cx)
            })
            .expect("test window is open");
        if ready {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn open_file(cx: &mut TestAppContext, fixture: &Fixture, path: &Path) -> Entity<EditorState> {
    cx.update_window(fixture.handle, |_, window, cx| {
        fixture.workspace.update(cx, |workspace, cx| {
            workspace.open_file(path.to_path_buf(), window, cx);
        });
    })
    .unwrap();
    wait_until(cx, fixture.handle, "the editor tab", |_, cx| {
        fixture.workspace.read(cx).editor_panel(path).is_some()
    });
    cx.update(|cx| {
        let workspace = fixture.workspace.read(cx);
        workspace
            .editor_panel(path)
            .unwrap()
            .read(cx)
            .editor()
            .clone()
    })
}

pub fn wait_for_state(cx: &mut TestAppContext, fixture: &Fixture, wanted: ServerState) {
    wait_until(
        cx,
        fixture.handle,
        &format!("server state {wanted:?}"),
        |_, cx| {
            let service = fixture.workspace.read(cx).language_service().read(cx);
            service.state().as_ref() == Some(&wanted)
        },
    );
}

fn wait_for_log(cx: &mut TestAppContext, fixture: &Fixture, needle: &str) {
    wait_until(
        cx,
        fixture.handle,
        &format!("log line with {needle:?}"),
        |_, cx| {
            let lines = fixture.workspace.read(cx).log_lines(cx);
            lines.iter().any(|line| line.contains(needle))
        },
    );
}

fn log(cx: &mut TestAppContext, fixture: &Fixture) -> String {
    cx.update(|cx| fixture.workspace.read(cx).log_lines(cx).join("\n"))
}

fn client(cx: &mut TestAppContext, fixture: &Fixture) -> LspClient {
    cx.update(|cx| {
        let service = fixture.workspace.read(cx).language_service().read(cx);
        service.client().expect("a server was started").clone()
    })
}

/// Asks the mock what it has received. The request is awaited by the test
/// executor like any other, so the test thread never blocks on the pipe.
fn mock_state(cx: &mut TestAppContext, fixture: &Fixture) -> Value {
    let request = client(cx, fixture).request::<MockState>(Value::Null);
    let slot = Arc::new(Mutex::new(None));
    let writer = slot.clone();
    cx.background_spawn(async move {
        *writer.lock().unwrap() = Some(request.await);
    })
    .detach();
    wait_until(cx, fixture.handle, "the mock's state", |_, _| {
        slot.lock().unwrap().is_some()
    });
    let answer = slot.lock().unwrap().take().unwrap();
    answer.expect("mock/state")
}

fn caret_to(cx: &mut TestAppContext, editor: &Entity<EditorState>, offset: usize) {
    cx.update(|cx| {
        editor.update(cx, |state, cx| state.set_selected_range(offset..offset, cx));
    });
}

fn type_text(cx: &mut TestAppContext, fixture: &Fixture, text: &str) {
    cx.update_window(fixture.handle, |_, window, cx| window.input(text, cx))
        .unwrap();
}

fn press(cx: &mut TestAppContext, fixture: &Fixture, key: &str) {
    cx.update_window(fixture.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
}

fn menu_labels(cx: &mut TestAppContext, editor: &Entity<EditorState>) -> Option<Vec<String>> {
    cx.update(|cx| {
        let menu = editor.read(cx).completion_menu_state();
        menu.open
            .then(|| menu.items.iter().map(|item| item.label.clone()).collect())
    })
}

fn signal(pid: u32, signal: &str) {
    assert!(send_signal(pid, signal), "kill {signal} {pid} failed");
}

/// Guard for the fixture's server: see [`KillOnDrop`].
pub fn kill_on_drop(cx: &mut TestAppContext, fixture: &Fixture) -> KillOnDrop {
    let pid = client(cx, fixture).pid();
    KillOnDrop(pid.expect("the server process was started"))
}

fn median(samples: &[Duration]) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort();
    sorted[sorted.len() / 2]
}

#[gpui_kit::test]
async fn nav_2_typing_in_the_editor_shows_filtered_completions_and_inserts_one(
    cx: &mut TestAppContext,
) {
    let fixture = open_project(cx, "normal", |_| {});
    let main = fixture.main();
    let editor = open_file(cx, &fixture, &main);
    wait_for_state(cx, &fixture, ServerState::Running);
    let _cleanup = kill_on_drop(cx, &fixture);

    // Type after `const x = ` on line 1, below a line with an emoji and Cyrillic.
    let at = MAIN.rfind('\n').unwrap();
    caret_to(cx, &editor, at);
    type_text(cx, &fixture, "gr");

    // The server's list is unsorted and unfiltered; the menu shows the two
    // items with the typed prefix, ordered by `sortText`.
    wait_until(cx, fixture.handle, "the completion menu", |_, cx| {
        editor.read(cx).completion_menu_state().open
    });
    assert_eq!(
        menu_labels(cx, &editor).unwrap(),
        ["greet", "greeting"],
        "prefix filter and sortText order"
    );

    // What went over the pipe: both edits, then one request. The request of
    // the first keystroke was outdated before it could be sent and is skipped;
    // it must never push its old text to the server.
    let state = mock_state(cx, &fixture);
    let received: Vec<&str> = state["received"]
        .as_array()
        .unwrap()
        .iter()
        .map(|method| method.as_str().unwrap())
        .filter(|method| method.starts_with("textDocument/"))
        .collect();
    assert_eq!(
        received,
        [
            "textDocument/didOpen",
            "textDocument/didChange",
            "textDocument/didChange",
            "textDocument/completion"
        ]
    );
    let changes = state["changeParams"].as_array().unwrap();
    // Incremental, with UTF-16 columns: `const x = ` is 10 units.
    assert_eq!(
        changes[0]["contentChanges"],
        serde_json::json!([{
            "range": {
                "start": { "line": 1, "character": 10 },
                "end": { "line": 1, "character": 10 }
            },
            "text": "g"
        }])
    );
    assert_eq!(
        changes[1]["contentChanges"][0]["range"]["start"]["character"],
        11
    );
    let editor_text = cx.update(|cx| editor.read(cx).text().to_string());
    assert_eq!(editor_text, "const wave = '👋'; // привет\nconst x = gr\n");
    let uri = format!("file://{}", main.display());
    assert_eq!(state["documents"][&uri]["text"], editor_text.as_str());
    assert_eq!(
        state["documents"][&uri]["version"], 3,
        "one version per keystroke"
    );

    // The last request asked at the caret, in UTF-16.
    let (caret, expected) = cx.update(|cx| {
        let state = editor.read(cx);
        (state.cursor(), offset_to_lsp(state.text(), state.cursor()))
    });
    assert_eq!(caret, at + 2);
    let params = state["completionParams"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert_eq!(params["position"]["line"], expected.line);
    assert_eq!(params["position"]["character"], expected.character);
    assert_eq!(
        params["context"]["triggerKind"], 1,
        "a word is not a trigger character"
    );

    // Enter inserts the first item in place of the typed prefix.
    press(cx, &fixture, "enter");
    wait_until(cx, fixture.handle, "the inserted completion", |_, cx| {
        editor.read(cx).text().to_string().contains("= greet\n")
    });
    let editor_text = cx.update(|cx| editor.read(cx).text().to_string());
    assert_eq!(
        editor_text,
        "const wave = '👋'; // привет\nconst x = greet\n"
    );

    // The insertion reached the server as well.
    let state = mock_state(cx, &fixture);
    assert_eq!(state["documents"][&uri]["text"], editor_text.as_str());
}

#[gpui_kit::test]
async fn nav_2_ctrl_space_opens_the_menu_and_the_dot_is_sent_as_a_trigger_character(
    cx: &mut TestAppContext,
) {
    let fixture = open_project(cx, "normal", |_| {});
    let main = fixture.main();
    let editor = open_file(cx, &fixture, &main);
    wait_for_state(cx, &fixture, ServerState::Running);
    let _cleanup = kill_on_drop(cx, &fixture);

    // After the emoji and the Cyrillic comment on line 0.
    let at = MAIN.find('\n').unwrap();
    caret_to(cx, &editor, at);
    assert!(menu_labels(cx, &editor).is_none());

    // WebStorm's Basic Completion key on macOS.
    press(cx, &fixture, "ctrl-space");
    wait_until(cx, fixture.handle, "the completion menu", |_, cx| {
        editor.read(cx).completion_menu_state().open
    });
    let labels = menu_labels(cx, &editor).unwrap();
    // The word before the caret is `привет`, so only the Cyrillic item stays.
    assert_eq!(labels, ["приветствие"]);

    let state = mock_state(cx, &fixture);
    let params = state["completionParams"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    // `const wave = '👋'; // привет` is 28 UTF-16 units, 27 characters, 36 bytes.
    assert_eq!(params["position"]["line"], 0);
    assert_eq!(params["position"]["character"], 28);
    assert_eq!(at, 36);

    // A dot is one of the server's trigger characters.
    press(cx, &fixture, "escape");
    type_text(cx, &fixture, ".");
    wait_until(cx, fixture.handle, "the menu after the dot", |_, cx| {
        editor.read(cx).completion_menu_state().open
    });
    let labels = menu_labels(cx, &editor).unwrap();
    assert_eq!(labels.len(), 7, "nothing typed after the dot: {labels:?}");
    assert!(labels.contains(&"line-prefix:const wave = '👋'; // привет.".to_string()));
    let state = mock_state(cx, &fixture);
    let params = state["completionParams"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert_eq!(params["context"]["triggerKind"], 2);
    assert_eq!(params["context"]["triggerCharacter"], ".");
    assert_eq!(params["position"]["character"], 29);
}

#[gpui_kit::test]
async fn nav_2_a_text_replaced_without_edit_events_is_sent_in_full_before_a_request(
    cx: &mut TestAppContext,
) {
    let fixture = open_project(cx, "normal", |_| {});
    let main = fixture.main();
    let editor = open_file(cx, &fixture, &main);
    wait_for_state(cx, &fixture, ServerState::Running);
    let _cleanup = kill_on_drop(cx, &fixture);
    let uri = format!("file://{}", main.display());

    // `set_value` replaces the document without reporting an edit.
    let replaced = "// заменено целиком 🎉\nconst y = gree";
    cx.update_window(fixture.handle, |_, window, cx| {
        editor.update(cx, |state, cx| {
            state.set_value(replaced, window, cx);
            state.set_selected_range(replaced.len()..replaced.len(), cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let state = mock_state(cx, &fixture);
    assert_eq!(
        state["documents"][&uri]["text"], MAIN,
        "the server still has the old text"
    );

    // The next request notices the difference and sends the editor's text first.
    press(cx, &fixture, "ctrl-space");
    wait_until(cx, fixture.handle, "the completion menu", |_, cx| {
        editor.read(cx).completion_menu_state().open
    });
    assert_eq!(menu_labels(cx, &editor).unwrap(), ["greet", "greeting"]);
    let state = mock_state(cx, &fixture);
    assert_eq!(state["documents"][&uri]["text"], replaced);
    let change = state["changeParams"].as_array().unwrap().last().unwrap();
    assert!(
        change["contentChanges"][0].get("range").is_none(),
        "a full-text change"
    );
}

#[gpui_kit::test]
async fn nav_3_cmd_b_opens_the_definition_in_another_tab_at_the_utf16_column(
    cx: &mut TestAppContext,
) {
    let fixture = open_project(cx, "normal", |_| {});
    let (main, defs) = (fixture.main(), fixture.defs());
    let editor = open_file(cx, &fixture, &main);
    wait_for_state(cx, &fixture, ServerState::Running);
    let _cleanup = kill_on_drop(cx, &fixture);

    // The caret stands in `привет`, after the emoji: UTF-16 column 24,
    // character column 23, byte column 28.
    let in_comment = MAIN.find("привет").unwrap() + "пр".len();
    caret_to(cx, &editor, in_comment);
    cx.update(|cx| {
        let state = editor.read(cx);
        assert_eq!(state.cursor_position().character, 23, "character column");
        assert_eq!(
            state.text().offset_to_point(state.cursor()).column,
            28,
            "byte column"
        );
        assert!(fixture.workspace.read(cx).editor_panel(&defs).is_none());
    });

    // WebStorm's Go to Declaration key on macOS.
    press(cx, &fixture, "cmd-b");
    wait_until(cx, fixture.handle, "the tab of defs.ts", |_, cx| {
        fixture.workspace.read(cx).editor_panel(&defs).is_some()
    });

    let target = cx.update(|cx| {
        let workspace = fixture.workspace.read(cx);
        workspace
            .editor_panel(&defs)
            .unwrap()
            .read(cx)
            .editor()
            .clone()
    });
    let expected = DEFS.find("target").unwrap();
    wait_until(
        cx,
        fixture.handle,
        "the caret on the definition",
        |window, cx| {
            let state = target.read(cx);
            state.cursor() == expected && state.focus_handle(cx).is_focused(window)
        },
    );
    cx.update(|cx| {
        let state = target.read(cx);
        assert_eq!(state.text().to_string(), DEFS);
        // The server said UTF-16 column 15. Read as characters or bytes that
        // would be another place: the three columns differ on this line.
        let point = state.text().offset_to_point(state.cursor());
        assert_eq!((point.row, point.column), (1, 23), "byte column");
        assert_eq!(state.cursor_position().character, 14, "character column");
        assert_eq!(
            state.selected_range(),
            expected..expected,
            "a caret, not a selection"
        );
    });

    // The request went out with the caret of main.ts in UTF-16.
    let state = mock_state(cx, &fixture);
    let params = state["definitionParams"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert_eq!(
        params["textDocument"]["uri"],
        format!("file://{}", main.display())
    );
    assert_eq!(params["position"]["line"], 0);
    assert_eq!(
        params["position"]["character"], 24,
        "UTF-16, not characters or bytes"
    );
    // The newly opened file was announced to the server too.
    assert!(state["documents"][format!("file://{}", defs.display())].is_object());

    // From inside defs.ts the definition is in the same file: the caret moves, no new tab.
    caret_to(cx, &target, 0);
    press(cx, &fixture, "cmd-b");
    wait_until(
        cx,
        fixture.handle,
        "the caret back on the definition",
        |_, cx| target.read(cx).cursor() == expected,
    );
    cx.update_window(fixture.handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find_all("editor-panel").len(),
            1,
            "one visible editor tab"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn nav_3_revealing_a_far_position_scrolls_it_into_view(cx: &mut TestAppContext) {
    let fixture = open_project(cx, "normal", |_| {});
    let long = fixture.root.join("long.ts");
    let text: String = (0..500)
        .map(|line| format!("// строка {line} 👋\n"))
        .collect();
    std::fs::write(&long, &text).unwrap();
    let editor = open_file(cx, &fixture, &long);
    wait_for_state(cx, &fixture, ServerState::Running);
    let _cleanup = kill_on_drop(cx, &fixture);

    cx.update_window(fixture.handle, |_, window, cx| {
        window.render_frame(cx);
        let visible = editor
            .read(cx)
            .visible_row_range()
            .expect("the editor is laid out");
        assert!(!visible.contains(&400), "{visible:?}");
        // UTF-16 column 10 of `// строка 400 👋` is the `4`.
        fixture.workspace.update(cx, |workspace, cx| {
            workspace.open_file_at(
                long.clone(),
                Some(lsp_types::Position::new(400, 10)),
                window,
                cx,
            );
        });
    })
    .unwrap();
    wait_until(cx, fixture.handle, "line 400 on screen", |_, cx| {
        editor
            .read(cx)
            .visible_row_range()
            .is_some_and(|visible| visible.contains(&400))
    });
    cx.update(|cx| {
        let state = editor.read(cx);
        assert!(state.text().to_string()[state.cursor()..].starts_with("400 👋"));
    });
}

#[gpui_kit::test]
async fn rel_1_a_crashed_server_is_restarted_a_limited_number_of_times(cx: &mut TestAppContext) {
    // This server dies on every completion request.
    let fixture = open_project(cx, "die-on-completion", |_| {});
    let main = fixture.main();
    let editor = open_file(cx, &fixture, &main);
    wait_for_state(cx, &fixture, ServerState::Running);
    let uri = format!("file://{}", main.display());

    let at = MAIN.rfind('\n').unwrap();
    caret_to(cx, &editor, at);
    let mut typed = String::new();
    for attempt in 1..=MAX_RESTARTS {
        // Typing asks for completions; the server exits with code 3.
        type_text(cx, &fixture, "a");
        typed.push('a');
        wait_for_log(
            cx,
            &fixture,
            &format!("(attempt {attempt} of {MAX_RESTARTS})"),
        );
        // The application lives on, the menu stays closed.
        assert!(menu_labels(cx, &editor).is_none());

        // A new process comes up and gets the document as the editor has it now.
        wait_until(cx, fixture.handle, "the restarted server", |_, cx| {
            let workspace = fixture.workspace.read(cx);
            let service = workspace.language_service().read(cx);
            service.restarts() == attempt && service.state() == Some(ServerState::Running)
        });
        let state = mock_state(cx, &fixture);
        let expected = format!("const wave = '👋'; // привет\nconst x = {typed}\n");
        assert_eq!(state["documents"][&uri]["text"], expected.as_str());
        assert_eq!(state["documents"][&uri]["version"], 1, "opened afresh");
    }

    // One crash more than the limit: no further restart.
    type_text(cx, &fixture, "a");
    typed.push('a');
    wait_for_log(cx, &fixture, "giving up");
    let lines = log(cx, &fixture);
    assert_eq!(
        lines
            .matches("lsp: state: failed: server exited unexpectedly (exit status: 3)")
            .count(),
        MAX_RESTARTS as usize + 1,
        "{lines}"
    );
    assert_eq!(
        lines.matches("lsp: restarting the language server").count(),
        MAX_RESTARTS as usize
    );
    assert_eq!(
        lines.matches("lsp: reopened 1 document(s)").count(),
        MAX_RESTARTS as usize
    );

    // Without a server the editor still edits, and asking again is harmless.
    type_text(cx, &fixture, "b");
    press(cx, &fixture, "ctrl-space");
    press(cx, &fixture, "cmd-b");
    cx.run_until_parked();
    let text = cx.update(|cx| editor.read(cx).text().to_string());
    assert_eq!(
        text,
        format!("const wave = '👋'; // привет\nconst x = {typed}b\n")
    );
    assert!(menu_labels(cx, &editor).is_none());
}

#[gpui_kit::test]
async fn rel_1_a_missing_server_binary_is_reported_once_and_editing_works(cx: &mut TestAppContext) {
    let fixture = open_project(cx, "normal", |config| {
        config.command.program = PathBuf::from("/nonexistent/webcyclone/tsc");
    });
    let main = fixture.main();
    let editor = open_file(cx, &fixture, &main);
    wait_for_log(cx, &fixture, "will not be restarted");

    caret_to(cx, &editor, 0);
    type_text(cx, &fixture, "x");
    press(cx, &fixture, "ctrl-space");
    cx.run_until_parked();
    let text = cx.update(|cx| editor.read(cx).text().to_string());
    assert!(text.starts_with("xconst wave"));

    let lines = log(cx, &fixture);
    assert!(
        lines.contains("lsp: state: failed: cannot start /nonexistent/webcyclone/tsc"),
        "{lines}"
    );
    assert!(!lines.contains("restarting"), "{lines}");
}

#[gpui_kit::test]
async fn ar_4_typing_is_not_delayed_by_a_server_stopped_with_sigstop(cx: &mut TestAppContext) {
    // A handler that waited for the server would take this long per keystroke.
    const REQUEST_TIMEOUT: Duration = Duration::from_millis(1500);
    let fixture = open_project(cx, "normal", |config| {
        config.request_timeout = REQUEST_TIMEOUT;
    });
    let main = fixture.main();
    let editor = open_file(cx, &fixture, &main);
    wait_for_state(cx, &fixture, ServerState::Running);
    let client = client(cx, &fixture);
    let _cleanup = kill_on_drop(cx, &fixture);
    let uri = format!("file://{}", main.display());

    let at = MAIN.rfind('\n').unwrap();
    caret_to(cx, &editor, at);

    // Baseline with a live server, then the same typing with a frozen one.
    let keystroke = |cx: &mut TestAppContext, text: &str| {
        let started = Instant::now();
        type_text(cx, &fixture, text);
        cx.run_until_parked();
        started.elapsed()
    };
    let live: Vec<Duration> = "abcdefghij"
        .chars()
        .map(|c| keystroke(cx, &c.to_string()))
        .collect();

    signal(client.pid().unwrap(), "-STOP");
    let frozen: Vec<Duration> = "klmnopqrst"
        .chars()
        .map(|c| keystroke(cx, &c.to_string()))
        .collect();

    let slowest_live = live.iter().max().unwrap();
    let slowest_frozen = frozen.iter().max().unwrap();
    eprintln!(
        "AR-4 (headless, debug build): keystroke median {:?} and slowest {slowest_live:?} with a \
         live server, median {:?} and slowest {slowest_frozen:?} with a stopped one",
        median(&live),
        median(&frozen),
    );
    // A keystroke here takes a few milliseconds. Two bounds, because they
    // catch different regressions (the first version of this test accepted
    // a 300 ms stall per keystroke):
    // - absolute, for a handler that got slow whatever the server does;
    // - relative, for a handler that waits for the server: it would only be
    //   slow while the server is stopped.
    const STALL: Duration = Duration::from_millis(100);
    assert!(
        *slowest_live < STALL && *slowest_frozen < STALL,
        "a keystroke stalled: live {live:?}, stopped {frozen:?}"
    );
    assert!(
        median(&frozen) < median(&live) * 4 + Duration::from_millis(10),
        "typing is slower while the server is stopped: live {live:?}, stopped {frozen:?}"
    );
    // Every keystroke is in the editor at once.
    let text = cx.update(|cx| editor.read(cx).text().to_string());
    let expected = "const wave = '👋'; // привет\nconst x = abcdefghijklmnopqrst\n";
    assert_eq!(text, expected);

    // The pending completion request ends by timeout and the state is visible in the log.
    wait_for_log(cx, &fixture, "lsp: state: not responding");
    let lines = log(cx, &fixture);
    assert!(
        lines.contains("lsp: textDocument/completion got no answer in 1500 ms"),
        "{lines}"
    );
    assert!(menu_labels(cx, &editor).is_none());

    // Resumed, the server catches up with everything typed meanwhile.
    signal(client.pid().unwrap(), "-CONT");
    let state = mock_state(cx, &fixture);
    assert_eq!(state["documents"][&uri]["text"], expected);
    wait_for_log(cx, &fixture, "lsp: state: running");
    assert_eq!(client.state(), ServerState::Running);
}

/// Review finding: after Cmd+Q a hung or stopped server was left running,
/// with launchd as its parent. Quit handlers have 200 ms in GPUI; the polite
/// shutdown alone can take seconds.
#[gpui_kit::test]
async fn rel_1_quitting_the_application_does_not_leave_a_stopped_server_behind(
    cx: &mut TestAppContext,
) {
    let fixture = open_project(cx, "normal", |_| {});
    let main = fixture.main();
    open_file(cx, &fixture, &main);
    wait_for_state(cx, &fixture, ServerState::Running);
    let pid = client(cx, &fixture).pid().unwrap();
    let _cleanup = KillOnDrop(pid);

    signal(pid, "-STOP");
    assert!(process_alive(pid));

    // What GPUI does on Cmd+Q: run the quit handlers, wait `SHUTDOWN_TIMEOUT`.
    let started = Instant::now();
    cx.quit();

    // From here on nothing polls our tasks: only what was arranged
    // synchronously, or on plain threads, can still happen.
    let deadline = started + Duration::from_secs(2);
    while process_alive(pid) {
        assert!(
            Instant::now() < deadline,
            "the stopped server outlived the application's quit"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let elapsed = started.elapsed();
    eprintln!("REL-1: stopped server gone {elapsed:?} after quit");
    assert!(
        elapsed < gpui_kit::SHUTDOWN_TIMEOUT + Duration::from_millis(50),
        "killed too late for GPUI's quit budget: {elapsed:?}"
    );
}
