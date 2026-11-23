//! Bench scenarios with the TypeScript language server (stage 0, rule AR-4):
//! `--bench-lsp running | popup | stopped` on top of the `typing` scenario,
//! and `--bench-lsp running` on top of `memory`.
//!
//! - `running`: the same synthetic typing as without a server, while
//!   `tsc --lsp` answers the completion requests the typing triggers.
//! - `popup`: only keystrokes pressed while the completion menu is on screen
//!   are measured; the typed text keeps the menu coming back.
//! - `stopped`: the server is suspended with `SIGSTOP` (`kill -STOP`) before
//!   the first keystroke and resumed after the last one. Nothing it is sent
//!   gets an answer: the main thread must not notice (AR-4).
//!
//! This module only prepares the server and looks at it. The keystrokes and
//! the frame timings stay in [`super::driver`], the same for every mode.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::component::input::EditorState;
use gpui_kit::{AnyWindowHandle, AsyncApp, Entity, Subscription};
use serde_json::{Value, json};

use super::{
    frames::{Frame, first_frame_drawn_after},
    report::round3,
    stats::millis,
    sys::{self, ProcessState, Signal},
};
use crate::{
    lsp::client::{LspClient, ServerState},
    workspace::Workspace,
};

/// How often the preparation looks at the server and the menu.
const POLL: Duration = Duration::from_millis(2);
/// How long one completion request may take before it is asked again: a bit
/// over the client's own request timeout of 5 s.
const PROBE_WAIT: Duration = Duration::from_secs(6);
/// How long a signal may take to show in the state of the process.
const SIGNAL_WAIT: Duration = Duration::from_secs(5);

/// What the `popup` mode types: a prefix that many names of the TypeScript
/// compiler start with, so the menu has items after every letter. A space
/// ends the word and closes the menu; Enter comes after a space, so it is a
/// line break and not the choice of a menu item. The lines are as short as
/// in the plain typing scenario.
pub const POPUP_KEYS: &[&str] = &[
    "c", "r", "e", "a", "t", "e", "space", "c", "r", "e", "a", "t", "e", "space", "c", "r", "e",
    "a", "t", "e", "space", "enter",
];
/// The `popup` mode gives up after this many keystrokes per measured one.
pub const POPUP_KEY_BUDGET: usize = 4;

/// What the language server does during the measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspMode {
    Running,
    Popup,
    Stopped,
}

impl LspMode {
    pub const NAMES: &str = "running, popup or stopped";

    pub fn name(self) -> &'static str {
        match self {
            LspMode::Running => "running",
            LspMode::Popup => "popup",
            LspMode::Stopped => "stopped",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [LspMode::Running, LspMode::Popup, LspMode::Stopped]
            .into_iter()
            .find(|mode| mode.name() == name)
    }
}

/// When the completion menu came on screen, as the editor reported it.
#[derive(Debug, Default)]
struct MenuLog {
    open: bool,
    opened_at: Vec<Instant>,
}

impl MenuLog {
    /// Called on every change of the editor: records closed -> open.
    fn note(&mut self, open: bool, at: Instant) {
        if open && !self.open {
            self.opened_at.push(at);
        }
        self.open = open;
    }
}

/// Resumes a stopped server when dropped, so that a failed scenario does not
/// leave a suspended process behind: a stopped server cannot notice that the
/// application is gone.
struct StopGuard(u32);

impl Drop for StopGuard {
    fn drop(&mut self) {
        let _ = sys::send_signal(self.0, Signal::Continue);
    }
}

/// The language server of the measured launch, ready and watched.
pub struct Server {
    mode: LspMode,
    workspace: Entity<Workspace>,
    editor: Entity<EditorState>,
    pid: u32,
    ready: Value,
    process_at_start: ProcessState,
    menu: Rc<RefCell<MenuLog>>,
    _observer: Subscription,
    stopped: Option<StopGuard>,
}

/// Waits until the server of `workspace` has loaded the project, proves it
/// with a real completion request through `editor`, and puts it into the
/// state `mode` asks for. Fails after `limit`.
pub async fn prepare(
    mode: LspMode,
    workspace: &Entity<Workspace>,
    window: AnyWindowHandle,
    editor: &Entity<EditorState>,
    limit: Duration,
    cx: &mut AsyncApp,
) -> Result<Server, String> {
    let started = Instant::now();
    let deadline = started + limit;

    let client = loop {
        let client = current_client(workspace, cx).ok_or(
            "no language server for this file: it is switched off (WEBCYCLONE_TS_LSP=off) \
             or the file is not TypeScript",
        )?;
        match client.state() {
            ServerState::Running => break client,
            ServerState::Failed {
                reason,
                restartable: false,
            } => return Err(format!("the language server cannot start: {reason}")),
            state if Instant::now() > deadline => {
                return Err(format!(
                    "the language server is not running after {limit:?}: {state:?}"
                ));
            }
            _ => sleep(cx, POLL).await,
        }
    };
    let running_after = started.elapsed();
    let pid = client
        .pid()
        .ok_or("the running language server has no process id")?;

    // The server answers `initialize` before it has read the project. A
    // completion request that comes back with items means the project is
    // loaded; it goes the way a user's request goes, through the editor.
    let first_asked = Instant::now();
    let mut attempts = 0u32;
    let items = loop {
        attempts += 1;
        let asked = Instant::now();
        window
            .update(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| editor.show_completions(window, cx));
            })
            .map_err(|error| format!("the window is gone: {error}"))?;
        let items = loop {
            let items = cx.update(|cx| {
                let menu = editor.read(cx).completion_menu_state();
                menu.open.then_some(menu.items.len())
            });
            if items.is_some() || asked.elapsed() > PROBE_WAIT || Instant::now() > deadline {
                break items;
            }
            sleep(cx, POLL).await;
        };
        if let Some(items) = items {
            break items;
        }
        if Instant::now() > deadline {
            return Err(format!(
                "the language server gave no completion items within {limit:?} \
                 ({attempts} requests)"
            ));
        }
    };
    let first_completion = first_asked.elapsed();
    cx.update(|cx| editor.update(cx, |editor, cx| editor.dismiss_lsp_overlays(cx)));

    let menu = Rc::new(RefCell::new(MenuLog::default()));
    let observer = cx.update(|cx| {
        cx.observe(editor, {
            let menu = menu.clone();
            move |editor, cx| {
                let open = editor.read(cx).completion_menu_state().open;
                menu.borrow_mut().note(open, Instant::now());
            }
        })
    });

    let mut server = Server {
        mode,
        workspace: workspace.clone(),
        editor: editor.clone(),
        pid,
        ready: json!({
            "running_after_ms": millis(running_after),
            "first_completion_ms": millis(first_completion),
            "completion_requests": attempts,
            "completion_items_shown": items,
        }),
        process_at_start: ProcessState::Alive,
        menu,
        _observer: observer,
        stopped: None,
    };
    if mode == LspMode::Stopped {
        server.stop(cx).await?;
    }
    server.process_at_start = sys::process_state(pid);
    Ok(server)
}

impl Server {
    pub fn mode(&self) -> LspMode {
        self.mode
    }

    /// Whether the completion menu is on screen right now.
    pub fn menu_open(&self, cx: &AsyncApp) -> bool {
        cx.update(|cx| self.editor.read(cx).completion_menu_state().open)
    }

    /// The moments the completion menu came on screen, in time order.
    pub fn menu_opened_at(&self) -> Vec<Instant> {
        self.menu.borrow().opened_at.clone()
    }

    /// `phys_footprint` of the server process, in bytes.
    pub fn footprint_bytes(&self) -> Option<u64> {
        sys::footprint_of(self.pid).map(|footprint| footprint.current)
    }

    /// `kill -STOP`, sent off the main thread, and the proof that it worked.
    async fn stop(&mut self, cx: &AsyncApp) -> Result<(), String> {
        signal(self.pid, Signal::Stop, cx)
            .await
            .map_err(|error| format!("kill -STOP {}: {error}", self.pid))?;
        self.stopped = Some(StopGuard(self.pid));
        if wait_for_state(self.pid, ProcessState::Stopped, cx).await {
            Ok(())
        } else {
            Err(format!(
                "the language server (pid {}) did not stop after kill -STOP: it is {}",
                self.pid,
                sys::process_state(self.pid).name()
            ))
        }
    }

    /// Looks at the server after the measurement, resumes it if it was
    /// stopped, and describes all of it for the result file.
    pub async fn finish(mut self, cx: &AsyncApp) -> Value {
        let process_at_end = sys::process_state(self.pid);
        let footprint = sys::footprint_of(self.pid);
        let client = current_client(&self.workspace, cx);
        let client_state = client.as_ref().map(|client| state_name(&client.state()));
        let pid_at_end = client.and_then(|client| client.pid());

        let resumed = match self.stopped.take() {
            Some(guard) => {
                let pid = guard.0;
                // The guard is the fallback; here the signal is sent off the
                // main thread like the first one.
                std::mem::forget(guard);
                let sent = signal(pid, Signal::Continue, cx).await.is_ok();
                json!(sent && wait_for_state(pid, ProcessState::Alive, cx).await)
            }
            None => Value::Null,
        };

        let megabytes = |bytes: u64| round3(bytes as f64 / (1024.0 * 1024.0));
        json!({
            "mode": self.mode.name(),
            "server_pid": self.pid,
            "ready": self.ready,
            "server_process_at_start": self.process_at_start.name(),
            "server_process_at_end": process_at_end.name(),
            "server_pid_at_end": pid_at_end,
            "server_restarted": pid_at_end != Some(self.pid),
            "client_state_at_end": client_state,
            "server_footprint_mb": footprint.map(|footprint| megabytes(footprint.current)),
            "server_lifetime_max_mb": footprint.map(|footprint| megabytes(footprint.lifetime_max)),
            "resumed_at_end": resumed,
            "menu_opened_times": self.menu.borrow().opened_at.len(),
        })
    }
}

/// The server the language service has right now.
fn current_client(workspace: &Entity<Workspace>, cx: &AsyncApp) -> Option<LspClient> {
    cx.update(|cx| {
        let service = workspace.read(cx).language_service().read(cx);
        service.client().cloned()
    })
}

fn state_name(state: &ServerState) -> &'static str {
    match state {
        ServerState::Starting => "starting",
        ServerState::Running => "running",
        ServerState::NotResponding => "not responding",
        ServerState::Stopping => "stopping",
        ServerState::Stopped => "stopped",
        ServerState::Failed { .. } => "failed",
    }
}

/// `kill` can block (docs/plans/stage-0/report-lsp.md), so it never runs on
/// the main thread while frames are being measured.
async fn signal(pid: u32, signal: Signal, cx: &AsyncApp) -> std::io::Result<()> {
    cx.background_executor()
        .spawn(async move { sys::send_signal(pid, signal) })
        .await
}

async fn wait_for_state(pid: u32, wanted: ProcessState, cx: &AsyncApp) -> bool {
    let deadline = Instant::now() + SIGNAL_WAIT;
    loop {
        if sys::process_state(pid) == wanted {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
        sleep(cx, POLL).await;
    }
}

async fn sleep(cx: &AsyncApp, duration: Duration) {
    cx.background_executor().timer(duration).await;
}

/// For every keystroke that brought the completion menu on screen before the
/// next keystroke: the time from the keystroke to the end of the frame that
/// first showed the menu. `keys`, `opened` and `frames` are in time order.
pub fn menu_shown_latencies(
    keys: &[Instant],
    opened: &[Instant],
    frames: &[Frame],
) -> Vec<Duration> {
    keys.iter()
        .enumerate()
        .filter_map(|(index, &key)| {
            let opened_at = *opened.get(opened.partition_point(|&at| at < key))?;
            if keys.get(index + 1).is_some_and(|&next| opened_at >= next) {
                return None;
            }
            let frame = first_frame_drawn_after(frames, opened_at)?;
            Some(frame.present_end.saturating_duration_since(key))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    // Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, TestAppContext};

    use super::*;
    use crate::lsp::ui_tests::{Fixture, kill_on_drop, open_file, open_project, wait_for_state};

    /// Runs [`prepare`] in the headless window of the LSP tests and hands
    /// the server to `inspect` before [`Server::finish`] is called. GPUI's
    /// test clock is simulated and the server is a real process, so the
    /// clock is pushed forward while waiting in wall-clock time.
    fn prepare_and_finish<T: 'static>(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        file: &Path,
        mode: LspMode,
        limit: Duration,
        inspect: impl FnOnce(&Server, &AsyncApp) -> T + 'static,
    ) -> Result<(T, Value), String> {
        let editor = open_file(cx, fixture, file);
        let (workspace, window) = (fixture.workspace.clone(), fixture.handle);
        let slot = Rc::new(RefCell::new(None));
        cx.update(|cx| {
            let slot = slot.clone();
            cx.spawn(async move |cx| {
                let outcome = match prepare(mode, &workspace, window, &editor, limit, cx).await {
                    Ok(server) => {
                        let seen = inspect(&server, cx);
                        Ok((seen, server.finish(cx).await))
                    }
                    Err(error) => Err(error),
                };
                *slot.borrow_mut() = Some(outcome);
            })
            .detach();
        });
        let deadline = Instant::now() + Duration::from_secs(30);
        while slot.borrow().is_none() {
            assert!(Instant::now() < deadline, "timed out preparing the server");
            cx.executor().advance_clock(POLL);
            cx.run_until_parked();
            cx.update_window(fixture.handle, |_, window, cx| window.render_frame(cx))
                .expect("test window is open");
            std::thread::sleep(Duration::from_millis(2));
        }
        slot.take().expect("the outcome was just seen")
    }

    #[gpui_kit::test]
    async fn ar_4_bench_prepare_stops_the_server_with_sigstop_and_finish_resumes_it(
        cx: &mut TestAppContext,
    ) {
        let fixture = open_project(cx, "normal", |_| {});
        let main = fixture.main();
        open_file(cx, &fixture, &main);
        wait_for_state(cx, &fixture, ServerState::Running);
        let cleanup = kill_on_drop(cx, &fixture);
        let pid = cleanup.0;

        let (seen, report) = prepare_and_finish(
            cx,
            &fixture,
            &main,
            LspMode::Stopped,
            Duration::from_secs(15),
            |server, cx| {
                (
                    server.mode(),
                    server.menu_open(cx),
                    server.footprint_bytes(),
                    sys::process_state(server.pid),
                )
            },
        )
        .expect("the mock server answers the completion request");

        // While the scenario would type: the process is suspended, the menu
        // of the readiness request is closed again.
        let (mode, menu_open, footprint, process) = seen;
        assert_eq!(mode, LspMode::Stopped);
        assert!(!menu_open, "the readiness menu must be dismissed");
        assert!(footprint.is_some_and(|bytes| bytes > 0), "{footprint:?}");
        assert_eq!(process, ProcessState::Stopped);

        assert_eq!(report["mode"], json!("stopped"));
        assert_eq!(report["server_pid"], json!(pid));
        assert_eq!(report["server_pid_at_end"], json!(pid));
        assert_eq!(report["server_restarted"], json!(false));
        assert_eq!(report["server_process_at_start"], json!("stopped"));
        assert_eq!(report["server_process_at_end"], json!("stopped"));
        assert_eq!(report["resumed_at_end"], json!(true));
        assert_eq!(report["ready"]["completion_requests"], json!(1));
        assert!(
            report["ready"]["completion_items_shown"].as_u64() >= Some(1),
            "{report}"
        );
        assert!(
            report["server_footprint_mb"].as_f64() > Some(0.0),
            "{report}"
        );
        // Nothing is left suspended behind the scenario.
        assert_eq!(sys::process_state(pid), ProcessState::Alive);
    }

    #[gpui_kit::test]
    async fn ar_4_bench_prepare_leaves_a_running_server_running(cx: &mut TestAppContext) {
        let fixture = open_project(cx, "normal", |_| {});
        let main = fixture.main();
        open_file(cx, &fixture, &main);
        wait_for_state(cx, &fixture, ServerState::Running);
        let cleanup = kill_on_drop(cx, &fixture);

        let (process, report) = prepare_and_finish(
            cx,
            &fixture,
            &main,
            LspMode::Popup,
            Duration::from_secs(15),
            |server, _| sys::process_state(server.pid),
        )
        .expect("the mock server answers the completion request");

        assert_eq!(process, ProcessState::Alive);
        assert_eq!(report["mode"], json!("popup"));
        assert_eq!(report["server_pid"], json!(cleanup.0));
        assert_eq!(report["server_process_at_start"], json!("alive"));
        assert_eq!(report["server_process_at_end"], json!("alive"));
        assert_eq!(report["client_state_at_end"], json!("running"));
        assert_eq!(report["resumed_at_end"], Value::Null);
        assert_eq!(report["menu_opened_times"], json!(0));
    }

    /// A launch that asks for a server and has none must fail with a reason,
    /// not measure typing without a server under the wrong label.
    #[gpui_kit::test]
    async fn ar_4_bench_prepare_fails_when_the_file_has_no_language_server(
        cx: &mut TestAppContext,
    ) {
        let fixture = open_project(cx, "normal", |_| {});
        let notes = fixture.root.join("notes.txt");
        std::fs::write(&notes, "plain text\n").unwrap();

        let error = prepare_and_finish(
            cx,
            &fixture,
            &notes,
            LspMode::Running,
            Duration::from_secs(15),
            |_, _| (),
        )
        .expect_err("a text file starts no language server");
        assert!(
            error.contains("no language server for this file"),
            "{error}"
        );
    }

    /// A server that never answers the completion request is given up on
    /// after the limit, with the number of requests in the message.
    #[gpui_kit::test]
    async fn ar_4_bench_prepare_gives_up_on_a_server_without_completions(cx: &mut TestAppContext) {
        let fixture = open_project(cx, "hang-on-completion", |config| {
            config.request_timeout = Duration::from_millis(200);
        });
        let main = fixture.main();
        open_file(cx, &fixture, &main);
        wait_for_state(cx, &fixture, ServerState::Running);
        let _cleanup = kill_on_drop(cx, &fixture);

        let error = prepare_and_finish(
            cx,
            &fixture,
            &main,
            LspMode::Running,
            Duration::from_millis(300),
            |_, _| (),
        )
        .expect_err("the server is silent");
        assert!(
            error.contains("gave no completion items within 300ms (1 requests)"),
            "{error}"
        );
    }

    #[test]
    fn ar_4_bench_lsp_mode_names_round_trip() {
        for name in ["running", "popup", "stopped"] {
            assert_eq!(LspMode::from_name(name).map(LspMode::name), Some(name));
            assert!(LspMode::NAMES.contains(name));
        }
        assert_eq!(LspMode::from_name("paused"), None);
        assert_eq!(LspMode::from_name(""), None);
    }

    /// The popup text must keep the menu useful: identifier characters ask
    /// for completions, the space closes the menu before Enter is pressed.
    #[test]
    fn ar_4_bench_popup_keys_end_every_word_with_a_space_before_enter() {
        use crate::lsp::convert::is_completion_trigger;

        let enter = POPUP_KEYS.iter().position(|key| *key == "enter").unwrap();
        assert_eq!(enter, POPUP_KEYS.len() - 1, "one line per cycle");
        assert_eq!(POPUP_KEYS[enter - 1], "space");
        let letters: Vec<&&str> = POPUP_KEYS
            .iter()
            .filter(|key| key.chars().count() == 1)
            .collect();
        assert!(letters.len() * 4 >= POPUP_KEYS.len() * 3, "mostly letters");
        for key in letters {
            assert!(is_completion_trigger(key), "{key} must ask for completions");
        }
        assert!(!is_completion_trigger(" "));
        // The keys are valid for `Keystroke::parse`.
        for key in POPUP_KEYS {
            assert!(gpui_kit::Keystroke::parse(key).is_ok(), "{key}");
        }
    }

    /// `scripts/bench.sh` is the one command of the measurements: it must
    /// run the three server modes under the labels the summary compares,
    /// and keep the server out of every other launch.
    #[test]
    fn ar_4_bench_script_runs_the_server_modes_and_switches_the_server_off_elsewhere() {
        let script = include_str!("../../scripts/bench.sh");
        for piece in [
            "only=\"${BENCH_ONLY:-startup memory typing open memory-lsp typing-lsp}\"",
            "server_setting=off",
            "WEBCYCLONE_TS_LSP=\"$server_setting\" python3",
            "memory memory-lsp \"$memory_runs\" \"$project\" \"$medium_file\" --bench-lsp running",
            "typing_medium typing-nolsp-a\n",
            "typing_medium typing-lsp --bench-lsp running",
            "typing_medium typing-lsp-popup --bench-lsp popup",
            "typing_medium typing-lsp-stopped --bench-lsp stopped",
            "typing_medium typing-nolsp-b\n",
            "sh \"$here/fetch-ts-lsp.sh\"",
        ] {
            assert!(script.contains(piece), "bench.sh lost `{piece}`");
        }
        // Every launch goes through the two places that set the variable.
        assert_eq!(script.matches("python3 -I -c \"$launcher\"").count(), 2);
        assert_eq!(
            script
                .matches("WEBCYCLONE_TS_LSP=\"$server_setting\" python3 -I -c \"$launcher\"")
                .count(),
            2
        );
        for mode in ["running", "popup", "stopped"] {
            assert!(LspMode::from_name(mode).is_some());
        }
    }

    #[test]
    fn ar_4_bench_menu_log_records_only_the_moments_the_menu_appears() {
        let base = Instant::now();
        let at = |millis| base + Duration::from_millis(millis);
        let mut log = MenuLog::default();
        for (open, millis) in [
            (false, 0),
            (true, 10),
            (true, 12),
            (false, 20),
            (false, 21),
            (true, 35),
        ] {
            log.note(open, at(millis));
        }
        assert_eq!(log.opened_at, [at(10), at(35)]);
        assert!(log.open);
    }

    #[test]
    fn ar_4_bench_menu_latency_ties_a_keystroke_to_the_frame_that_showed_its_menu() {
        let base = Instant::now();
        let at = |millis| base + Duration::from_millis(millis);
        let frame = |draw, presented| Frame {
            dirty_at: None,
            signal_at: None,
            draw_start: at(draw),
            draw_end: at(presented - 1),
            present_start: at(presented - 1),
            present_end: at(presented),
            refresh_interval: None,
        };
        // Key 0 at 100: its menu opens at 120 and is shown by the frame
        // drawn at 125. Key 1 at 140: no menu before key 2. Key 2 at 180:
        // the menu opens at 200 and has to wait for the frame drawn at 305.
        // Key 3 at 300 is the last one: its menu opens at 330.
        let keys = [at(100), at(140), at(180), at(300)];
        let opened = [at(50), at(120), at(200), at(330)];
        let frames = [
            frame(105, 110),
            frame(125, 131),
            frame(145, 150),
            frame(185, 190),
            frame(305, 310),
            frame(335, 342),
        ];
        assert_eq!(
            menu_shown_latencies(&keys, &opened, &frames),
            [
                Duration::from_millis(31),
                Duration::from_millis(130),
                Duration::from_millis(42),
            ]
        );
        assert!(menu_shown_latencies(&keys, &[], &frames).is_empty());
        assert!(menu_shown_latencies(&[], &opened, &frames).is_empty());
        // A menu that never reached a frame gives no sample.
        assert!(menu_shown_latencies(&[at(400)], &[at(410)], &frames).is_empty());
    }
}
