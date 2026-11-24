//! Runs one bench scenario inside the live application and writes its JSON.
//!
//! Timings of frames are not measured here: they are read from GPUI's frame
//! profiler (`FrameTimingCollector`, `Window::input_latency_snapshot`,
//! `Window::frame_duration_snapshot`). This module only drives the scenario
//! and remembers when things happened.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::Mutex,
    time::{Duration, Instant},
};

use gpui_kit::component::input::{EditorState, Position, RopeExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AsyncApp, Entity, FrameEvent, FrameTimingCollector, InputEvent as _,
    Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollDelta, ScrollEvent, Subscription, Window, WindowId, point, px, set_trace_enabled,
};
use serde_json::{Value, json};

use super::{
    BenchOptions, Scenario,
    frames::{Draw, Frame, FrameLog, first_frame_drawn_after, key_samples},
    lsp::{self, LspMode},
    report::{self, histogram_stats, round3, summary_json},
    stats::{Jitter, millis, summarize},
    sys::{self, ProcessClock},
};
use crate::workspace::{Workspace, WorkspaceEvent};

/// How often a waiting scenario looks for new frames and milestones.
const POLL: Duration = Duration::from_millis(1);
/// Pause between synthetic keystrokes: a human-like rate that stays below
/// GPUI's "high-rate input" threshold, with jitter so that the keystrokes do
/// not lock onto the display refresh.
const KEY_PAUSE_MIN: Duration = Duration::from_millis(30);
const KEY_PAUSE_MAX: Duration = Duration::from_millis(50);
/// What the typing scenario types, over and over: a line of code and Enter.
const TYPED_KEYS: &[&str] = &[
    "l", "e", "t", "space", "v", "a", "l", "u", "e", "space", "=", "space", "i", "n", "d", "e",
    "x", "space", "+", "space", "1", ";", "enter",
];
/// How long to wait for syntax highlighting before measuring without it.
const HIGHLIGHT_WAIT: Duration = Duration::from_secs(30);
/// How many frames after an open are listed in the result of the open scenario.
const FRAMES_LISTED: usize = 12;

static MARKS: Mutex<Vec<(&'static str, Instant)>> = Mutex::new(Vec::new());

/// Records a named moment of the startup sequence. Cheap, so `main` calls it
/// in normal launches too.
pub fn mark(name: &'static str) {
    if let Ok(mut marks) = MARKS.lock() {
        marks.push((name, Instant::now()));
    }
}

/// What the workspace reported so far.
#[derive(Default)]
struct Milestones {
    project_scanned: Option<Instant>,
    opened: Vec<Opened>,
    /// Keeps the observers of the opened editors alive.
    observers: Vec<Subscription>,
}

/// One opened editor tab.
#[derive(Clone)]
struct Opened {
    editor: Entity<EditorState>,
    at: Instant,
    /// When a background parse delivered syntax highlighting.
    highlighted_at: Rc<Cell<Option<Instant>>>,
}

/// A bench launch from before the window exists until the result is written.
pub struct Session {
    options: BenchOptions,
    clock: ProcessClock,
    collector: FrameTimingCollector,
}

impl Session {
    /// Call before the window is opened: frame events are recorded only from
    /// this point on.
    pub fn begin(options: BenchOptions, clock: ProcessClock) -> Self {
        set_trace_enabled(true);
        Self {
            options,
            clock,
            collector: FrameTimingCollector::new(),
        }
    }

    /// Starts the scenario on the opened window. `file` is the file given on
    /// the command line, if any: the application opens it by itself.
    pub fn attach(
        self,
        file: Option<PathBuf>,
        window: AnyWindowHandle,
        workspace: Entity<Workspace>,
        cx: &mut App,
    ) {
        let milestones = Rc::new(RefCell::new(Milestones::default()));
        let subscription = cx.subscribe(&workspace, {
            let milestones = milestones.clone();
            move |_, event: &WorkspaceEvent, cx| on_workspace_event(&milestones, event, cx)
        });

        let mut harness = Harness {
            options: self.options,
            clock: self.clock,
            collector: self.collector,
            frames: FrameLog::default(),
            launch_file: file,
            window,
            window_id: window.window_id(),
            workspace,
            milestones,
            window_checks: WindowChecks::default(),
        };
        cx.spawn(async move |cx| {
            let _subscription = subscription;
            let outcome = harness.run(cx).await;
            harness.finish(outcome, cx).await;
        })
        .detach();
    }
}

fn on_workspace_event(milestones: &Rc<RefCell<Milestones>>, event: &WorkspaceEvent, cx: &mut App) {
    let now = Instant::now();
    match event {
        WorkspaceEvent::ProjectScanned => {
            milestones.borrow_mut().project_scanned.get_or_insert(now);
        }
        WorkspaceEvent::EditorOpened { panel, .. } => {
            let editor = panel.read(cx).editor().clone();
            let highlighted_at = Rc::new(Cell::new(None));
            // A file over 256 KB is parsed in the background; the editor is
            // notified when the syntax tree and the fold candidates arrive.
            let observer = cx.observe(&editor, {
                let highlighted_at = highlighted_at.clone();
                move |editor, cx| {
                    if highlighted_at.get().is_none() && has_highlighting(&editor, cx) {
                        highlighted_at.set(Some(Instant::now()));
                    }
                }
            });
            let mut milestones = milestones.borrow_mut();
            milestones.observers.push(observer);
            milestones.opened.push(Opened {
                editor,
                at: now,
                highlighted_at,
            });
        }
    }
}

/// Whether the editor has a syntax tree. The editor does not expose the tree
/// itself; fold candidates are computed from it and are public.
fn has_highlighting(editor: &Entity<EditorState>, cx: &App) -> bool {
    !editor.read(cx).fold_candidates().is_empty()
}

/// The frame that first showed syntax highlighting, and how it got there.
struct Highlight {
    frame: Frame,
    /// `"first-frame"`: parsed inside the first render. `"background"`:
    /// parsed off the main thread and shown by a later frame.
    mode: &'static str,
    ready_at: Option<Instant>,
}

struct Harness {
    options: BenchOptions,
    clock: ProcessClock,
    collector: FrameTimingCollector,
    frames: FrameLog,
    launch_file: Option<PathBuf>,
    window: AnyWindowHandle,
    window_id: WindowId,
    workspace: Entity<Workspace>,
    milestones: Rc<RefCell<Milestones>>,
    window_checks: WindowChecks,
}

/// How often the window was found hidden or inactive during the measurement.
/// GPUI drops frame samples of a hidden window and limits an inactive one to
/// about 30 frames per second, so such a run does not measure the product.
#[derive(Debug, Default, Clone, Copy)]
struct WindowChecks {
    total: u64,
    not_visible: u64,
    not_active: u64,
}

impl WindowChecks {
    /// Memory does not depend on the frame rate, so for it only a hidden
    /// window counts; every timing scenario also needs the window active.
    fn disturbed(&self, scenario: Scenario) -> bool {
        self.not_visible > 0 || (scenario != Scenario::Memory && self.not_active > 0)
    }
}

/// Where the startup times count from: the script's mark taken just before
/// the process was started or, without one, the entry into `main`.
#[derive(Clone, Copy)]
struct StartOrigin {
    clock: ProcessClock,
    t0: Option<u64>,
}

impl StartOrigin {
    fn millis_to(&self, at: Instant) -> Option<f64> {
        let elapsed = match self.t0 {
            Some(t0) => self.clock.since_t0(t0, at),
            None => at.checked_duration_since(self.clock.main_entered()),
        };
        elapsed.map(millis)
    }
}

/// Exit code of a run whose numbers were written but whose window was hidden
/// or inactive at some point: the script repeats such a run.
const EXIT_DISTURBED: i32 = 3;

impl Harness {
    async fn run(&mut self, cx: &mut AsyncApp) -> Result<Value, String> {
        match self.options.scenario {
            Scenario::Startup => self.startup(cx).await,
            Scenario::Memory => self.memory(cx).await,
            Scenario::Typing => self.typing(cx).await,
            Scenario::Open => self.open(cx).await,
            Scenario::Tour => self.tour(cx).await,
        }
    }

    // ---- waiting ---------------------------------------------------------

    /// Notes whether the window is visible and active right now.
    fn check_window(&mut self, cx: &mut AsyncApp) {
        let (visible, active) = self
            .window
            .update(cx, |_, window, _| {
                (window.is_visible(), window.is_window_active())
            })
            .unwrap_or((false, false));
        self.window_checks.total += 1;
        self.window_checks.not_visible += u64::from(!visible);
        self.window_checks.not_active += u64::from(!active);
    }

    fn poll_frames(&mut self) {
        for event in self.collector.collect_unseen() {
            match event {
                FrameEvent::Draw(timing) if timing.window_id == self.window_id => {
                    self.frames.push_draw(Draw {
                        dirty_at: timing.dirty_at,
                        signal_at: timing.signal_at,
                        draw_start: timing.draw_start,
                        draw_end: timing.draw_end,
                        refresh_interval: timing.refresh_interval,
                    });
                }
                FrameEvent::Present(timing) if timing.window_id == self.window_id => {
                    self.frames
                        .push_present(timing.present_start, timing.present_end);
                }
                _ => {}
            }
        }
    }

    /// The first presented frame whose draw started at or after `at`.
    async fn frame_after(
        &mut self,
        at: Instant,
        what: &str,
        cx: &AsyncApp,
    ) -> Result<Frame, String> {
        let deadline = Instant::now() + self.options.timeout;
        loop {
            self.poll_frames();
            if let Some(frame) = first_frame_drawn_after(self.frames.frames(), at) {
                return Ok(*frame);
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "no frame was presented after {what} within {:?}",
                    self.options.timeout
                ));
            }
            sleep(cx, POLL).await;
        }
    }

    async fn wait_until<T>(
        &mut self,
        what: &str,
        limit: Duration,
        cx: &AsyncApp,
        mut check: impl FnMut(&Milestones) -> Option<T>,
    ) -> Result<T, String> {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(value) = check(&self.milestones.borrow()) {
                return Ok(value);
            }
            if Instant::now() > deadline {
                return Err(format!("{what} did not happen within {limit:?}"));
            }
            sleep(cx, POLL).await;
        }
    }

    async fn project_scanned(&mut self, cx: &AsyncApp) -> Result<Instant, String> {
        let timeout = self.options.timeout;
        self.wait_until("the project tree scan", timeout, cx, |milestones| {
            milestones.project_scanned
        })
        .await
    }

    /// The editor tab number `index` of this launch, once it exists.
    async fn opened(&mut self, index: usize, cx: &AsyncApp) -> Result<Opened, String> {
        let timeout = self.options.timeout;
        self.wait_until("opening the file", timeout, cx, |milestones| {
            milestones.opened.get(index).cloned()
        })
        .await
    }

    /// The frame that first showed `opened` with syntax highlighting.
    /// `text_frame` is the frame that first showed its text.
    async fn highlight(
        &mut self,
        opened: &Opened,
        text_frame: Frame,
        cx: &AsyncApp,
    ) -> Result<Highlight, String> {
        // A small file is parsed inside the first render, without a
        // notification: its first frame is already highlighted.
        if opened.highlighted_at.get().is_none()
            && cx.update(|cx| has_highlighting(&opened.editor, cx))
        {
            return Ok(Highlight {
                frame: text_frame,
                mode: "first-frame",
                ready_at: None,
            });
        }
        let highlighted_at = opened.highlighted_at.clone();
        let ready_at = self
            .wait_until("syntax highlighting", HIGHLIGHT_WAIT, cx, |_| {
                highlighted_at.get()
            })
            .await?;
        let frame = self
            .frame_after(ready_at, "syntax highlighting", cx)
            .await?;
        Ok(Highlight {
            frame,
            mode: "background",
            ready_at: Some(ready_at),
        })
    }

    /// Waits until the window shows what the launch asked for: the project
    /// tree and, when a file was given, that file with its highlighting.
    /// Returns the opened file and whether highlighting was seen.
    async fn ready(&mut self, cx: &AsyncApp) -> Result<Option<(Opened, bool)>, String> {
        self.project_scanned(cx).await?;
        if self.launch_file.is_none() {
            return Ok(None);
        }
        let opened = self.opened(0, cx).await?;
        let text_frame = self.frame_after(opened.at, "opening the file", cx).await?;
        let is_empty = cx.update(|cx| opened.editor.read(cx).text().len() == 0);
        // An empty file and a file in a language without a grammar never get
        // highlighting: the first is skipped, the second is waited out.
        let highlighted = !is_empty && self.highlight(&opened, text_frame, cx).await.is_ok();
        Ok(Some((opened, highlighted)))
    }

    // ---- scenarios -------------------------------------------------------

    /// Process start to the first presented frame and to the ready window.
    async fn startup(&mut self, cx: &mut AsyncApp) -> Result<Value, String> {
        let t0 = sys::parse_t0(std::env::var(sys::T0_ENV).ok().as_deref());
        let origin = StartOrigin {
            clock: self.clock,
            t0,
        };

        let first = self
            .frame_after(self.clock.main_entered(), "the launch", cx)
            .await?;

        let scanned = self.project_scanned(cx).await?;
        let mut ready_at = scanned;
        let mut opened = None;
        if self.launch_file.is_some() {
            let file = self.opened(0, cx).await?;
            ready_at = ready_at.max(file.at);
            opened = Some(file);
        }
        let ready = self
            .frame_after(ready_at, "the window became ready", cx)
            .await?;

        let mut highlight_frame_ms = None;
        let mut highlight_mode = None;
        if let Some(opened) = &opened {
            let text_frame = self.frame_after(opened.at, "opening the file", cx).await?;
            if let Ok(highlight) = self.highlight(opened, text_frame, cx).await {
                highlight_frame_ms = origin.millis_to(highlight.frame.present_end);
                highlight_mode = Some(highlight.mode);
            }
        }
        self.check_window(cx);

        let mut marks = serde_json::Map::new();
        marks.insert(
            "main".into(),
            json!(origin.millis_to(self.clock.main_entered())),
        );
        if let Ok(recorded) = MARKS.lock() {
            for (name, at) in recorded.iter() {
                marks.insert((*name).into(), json!(origin.millis_to(*at)));
            }
        }
        let signal_ms = match first.signal_at {
            Some(signal) => origin.millis_to(signal),
            None => None,
        };
        let file_opened_ms = match &opened {
            Some(opened) => origin.millis_to(opened.at),
            None => None,
        };
        let first_frame = json!({
            "signal_ms": signal_ms,
            "draw_start_ms": origin.millis_to(first.draw_start),
            "draw_ms": millis(first.draw_duration()),
            "present_ms": millis(first.present_duration()),
        });

        Ok(json!({
            "origin": if t0.is_some() { "script" } else { "main" },
            "marks_ms": marks,
            "first_frame": first_frame,
            "first_frame_ms": origin.millis_to(first.present_end),
            "project_scanned_ms": origin.millis_to(scanned),
            "file_opened_ms": file_opened_ms,
            "ready_frame_ms": origin.millis_to(ready.present_end),
            "highlight_frame_ms": highlight_frame_ms,
            "highlight_mode": highlight_mode,
        }))
    }

    /// Memory footprint with the project and one file open, after idling.
    async fn memory(&mut self, cx: &mut AsyncApp) -> Result<Value, String> {
        let ready = self.ready(cx).await?;
        // With `--bench-lsp` the server first loads the project and answers
        // a completion request; both processes then idle together.
        let server = match (self.options.lsp, &ready) {
            (Some(mode), Some((opened, _))) => {
                let (workspace, timeout) = (self.workspace.clone(), self.options.timeout);
                Some(
                    lsp::prepare(mode, &workspace, self.window, &opened.editor, timeout, cx)
                        .await?,
                )
            }
            (Some(_), None) => return Err("`--bench-lsp` needs a FILE argument".into()),
            (None, _) => None,
        };
        sleep(cx, self.options.settle).await;

        let mut samples = Vec::new();
        let mut server_samples = Vec::new();
        let mut lifetime_max = 0;
        for index in 0..3 {
            if index > 0 {
                sleep(cx, Duration::from_secs(1)).await;
            }
            self.check_window(cx);
            let footprint = sys::footprint().ok_or("cannot read phys_footprint")?;
            samples.push(footprint.current);
            lifetime_max = footprint.lifetime_max;
            if let Some(server) = &server {
                server_samples.push(
                    server
                        .footprint_bytes()
                        .ok_or("cannot read phys_footprint of the language server")?,
                );
            }
        }
        let megabytes = |bytes: u64| round3(bytes as f64 / (1024.0 * 1024.0));
        let mut sorted = samples.clone();
        sorted.sort_unstable();
        let lsp = match server {
            Some(server) => {
                let mut lsp = server.finish(cx).await;
                server_samples.sort_unstable();
                lsp["server_samples_bytes"] = json!(server_samples);
                lsp["server_footprint_mb"] = json!(megabytes(server_samples[1]));
                lsp["total_footprint_mb"] = json!(megabytes(sorted[1] + server_samples[1]));
                lsp
            }
            None => Value::Null,
        };

        Ok(json!({
            "lsp": lsp,
            "settle_ms": self.options.settle.as_millis() as u64,
            "samples_bytes": samples,
            "footprint_bytes": sorted[1],
            "footprint_mb": megabytes(sorted[1]),
            "lifetime_max_bytes": lifetime_max,
            "lifetime_max_mb": megabytes(lifetime_max),
            "file": self.file_json(ready.as_ref().map(|(opened, _)| opened), cx),
            "highlighted": ready.as_ref().map(|(_, highlighted)| *highlighted),
        }))
    }

    /// Input latency of synthetic keystrokes typed into the opened file.
    async fn typing(&mut self, cx: &mut AsyncApp) -> Result<Value, String> {
        let (opened, highlighted) = self
            .ready(cx)
            .await?
            .ok_or("the typing scenario needs a FILE argument")?;
        let editor = opened.editor.clone();

        if let Some(line) = self.options.line {
            self.window
                .update(cx, |_, window, cx| {
                    editor.update(cx, |editor, cx| {
                        editor.set_cursor_position(Position::new(line - 1, 0), window, cx);
                    });
                })
                .map_err(|error| format!("cannot move the cursor: {error}"))?;
        }
        // With `--bench-lsp` the server is brought into the asked state
        // first; the settle pause then lets both processes calm down.
        let server = match self.options.lsp {
            Some(mode) => {
                let (workspace, timeout) = (self.workspace.clone(), self.options.timeout);
                Some(lsp::prepare(mode, &workspace, self.window, &editor, timeout, cx).await?)
            }
            None => None,
        };
        // The popup mode measures only the keystrokes pressed while the
        // completion menu is on screen, and types until it has enough.
        let popup = server
            .as_ref()
            .is_some_and(|server| server.mode() == LspMode::Popup);
        let (typed_keys, key_budget) = if popup {
            (
                lsp::POPUP_KEYS,
                self.options.keystrokes * lsp::POPUP_KEY_BUDGET,
            )
        } else {
            (TYPED_KEYS, self.options.keystrokes)
        };
        sleep(cx, self.options.settle).await;

        let file_before = self.file_json(Some(&opened), cx);
        let cursor_line_before = cx.update(|cx| editor.read(cx).cursor_position().line + 1);
        let before = self
            .window
            .update(cx, |_, window, _| {
                (
                    window.input_latency_snapshot(),
                    window.frame_duration_snapshot(),
                )
            })
            .map_err(|error| format!("cannot read the profiler: {error}"))?;

        let mut jitter = Jitter::new(0x5EED_CAFE);
        let mut keys = Vec::with_capacity(key_budget);
        // How long the main thread was busy handling each keystroke, before
        // any frame could start.
        let mut handling = Vec::with_capacity(key_budget);
        // Whether the completion menu was on screen when the key was pressed.
        let mut menu_open = Vec::with_capacity(key_budget);
        let mut counted = 0;
        let mut unhandled = 0u64;
        let typing_started = Instant::now();
        while counted < self.options.keystrokes && keys.len() < key_budget {
            let key = typed_keys[keys.len() % typed_keys.len()];
            let keystroke =
                Keystroke::parse(key).map_err(|error| format!("bad key `{key}`: {error}"))?;
            self.check_window(cx);
            let open = server.as_ref().is_some_and(|server| server.menu_open(cx));
            menu_open.push(open);
            counted += usize::from(open || !popup);
            let at = Instant::now();
            let handled = self
                .window
                .update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx))
                .map_err(|error| format!("cannot dispatch a keystroke: {error}"))?;
            handling.push(millis(at.elapsed()));
            if !handled {
                unhandled += 1;
            }
            keys.push(at);
            sleep(cx, jitter.between(KEY_PAUSE_MIN, KEY_PAUSE_MAX)).await;
        }
        let typing_took = typing_started.elapsed();
        // Let the frame of the last keystroke reach the screen.
        sleep(cx, Duration::from_millis(500)).await;
        self.poll_frames();
        if counted < self.options.keystrokes {
            return Err(format!(
                "the completion menu was open at only {counted} of {} keystrokes, {} are needed",
                keys.len(),
                self.options.keystrokes
            ));
        }

        let after = self
            .window
            .update(cx, |_, window, _| {
                (
                    window.input_latency_snapshot(),
                    window.frame_duration_snapshot(),
                )
            })
            .map_err(|error| format!("cannot read the profiler: {error}"))?;

        // GPUI's histograms cover the whole life of the window: subtract what
        // was there before the first keystroke.
        macro_rules! delta {
            ($after:expr, $before:expr) => {{
                let mut delta = $after.clone();
                delta
                    .subtract(&$before)
                    .map_err(|error| format!("cannot subtract histograms: {error}"))?;
                histogram_stats!(delta)
            }};
        }
        let input_latency = delta!(after.0.latency_histogram, before.0.latency_histogram);
        let events_per_frame = delta!(
            after.0.events_per_frame_histogram,
            before.0.events_per_frame_histogram
        );
        let draw_duration = delta!(
            after.1.draw_duration_histogram,
            before.1.draw_duration_histogram
        );
        let dirty_to_present = delta!(
            after.1.dirty_to_present_histogram,
            before.1.dirty_to_present_histogram
        );
        let refresh: Vec<Value> = after
            .1
            .by_refresh_interval
            .iter()
            .map(|frames| {
                let frames = match before
                    .1
                    .by_refresh_interval
                    .iter()
                    .find(|earlier| earlier.refresh_interval == frames.refresh_interval)
                {
                    Some(earlier) => frames.since(earlier),
                    None => frames.clone(),
                };
                json!({
                    "refresh_interval_ms": frames.refresh_interval.map(millis),
                    "refresh_hz": frames.refresh_interval.map(hertz),
                    "frames_drawn": frames.frames_drawn,
                    "frames_on_time": frames.frames_on_time,
                    "frames_late": frames.frames_late,
                    "missed_refreshes": frames.missed_refreshes,
                    "frames_unmeasured": frames.frames_unmeasured,
                    "input_frames_on_time": frames.input_frames_on_time,
                    "input_frames_late": frames.input_frames_late,
                    "draw_ms": histogram_stats!(frames.draw_duration).millis_json(),
                    "work_ms": histogram_stats!(frames.work).millis_json(),
                    "input_work_ms": histogram_stats!(frames.input_work).millis_json(),
                })
            })
            .collect();

        // Our own reading of the same run from the frame journal: every
        // keystroke tied to the frame that showed it.
        let samples = key_samples(&keys, self.frames.frames());
        let is_measured = |index: usize| menu_open[index] || !popup;
        let measured: Vec<_> = samples
            .iter()
            .enumerate()
            .filter(|(index, _)| is_measured(*index))
            .filter_map(|(_, sample)| sample.as_ref())
            .collect();
        let handling: Vec<f64> = handling
            .iter()
            .enumerate()
            .filter(|(index, _)| is_measured(*index))
            .map(|(_, handling)| *handling)
            .collect();
        let keys_measured = handling.len();
        let lsp = match server {
            Some(server) => {
                let shown: Vec<f64> = lsp::menu_shown_latencies(
                    &keys,
                    &server.menu_opened_at(),
                    self.frames.frames(),
                )
                .into_iter()
                .map(millis)
                .collect();
                let mut lsp = server.finish(cx).await;
                lsp["keystrokes_with_menu_open"] =
                    json!(menu_open.iter().filter(|open| **open).count());
                lsp["key_to_menu_frame_ms"] = summary_json(summarize(&shown));
                lsp
            }
            None => Value::Null,
        };
        let series = |pick: &dyn Fn(&super::frames::KeySample) -> Option<Duration>| {
            let values: Vec<f64> = measured
                .iter()
                .filter_map(|sample| pick(sample))
                .map(millis)
                .collect();
            summary_json(summarize(&values))
        };

        Ok(json!({
            "keystrokes_sent": keys.len(),
            "keystrokes_measured": keys_measured,
            "keystrokes_unhandled": unhandled,
            "typed_sequence": typed_keys.join(" "),
            "lsp": lsp,
            "key_pause_ms": [millis(KEY_PAUSE_MIN), millis(KEY_PAUSE_MAX)],
            "typing_took_ms": millis(typing_took),
            "highlighted": highlighted,
            "cursor_line": cursor_line_before,
            "file_before": file_before,
            "file_after": self.file_json(Some(&opened), cx),
            "gpui": {
                "input_latency_ms": input_latency.millis_json(),
                "events_per_frame": events_per_frame.count_json(),
                "mid_draw_events_dropped":
                    after.0.mid_draw_events_dropped - before.0.mid_draw_events_dropped,
                "draw_duration_ms": draw_duration.millis_json(),
                "dirty_to_present_ms": dirty_to_present.millis_json(),
                "by_refresh_interval": refresh,
            },
            "trace": {
                "keystrokes_with_frame": measured.len(),
                "keystrokes_without_frame": keys_measured - measured.len(),
                "latency_ms": series(&|sample| Some(sample.latency)),
                "key_handling_ms": summary_json(summarize(&handling)),
                "wait_for_draw_ms": series(&|sample| Some(sample.wait_for_draw)),
                "wait_for_signal_ms": series(&|sample| sample.wait_for_signal),
                "draw_ms": series(&|sample| Some(sample.draw)),
                "present_ms": series(&|sample| Some(sample.present)),
            },
        }))
    }

    /// Opens and closes one file `runs` times.
    async fn open(&mut self, cx: &mut AsyncApp) -> Result<Value, String> {
        let path = self
            .options
            .file
            .clone()
            .ok_or("the open scenario needs --bench-file")?;
        self.project_scanned(cx).await?;
        sleep(cx, self.options.settle).await;

        let mut runs = Vec::new();
        let mut file = Value::Null;
        let mut series: [Vec<f64>; 4] = Default::default();
        for run in 0..self.options.runs {
            self.check_window(cx);
            let workspace = self.workspace.clone();
            let started = Instant::now();
            self.window
                .update(cx, |_, window, cx| {
                    workspace.update(cx, |workspace, cx| {
                        workspace.open_file(path.clone(), window, cx);
                    });
                })
                .map_err(|error| format!("cannot open the file: {error}"))?;

            let opened = self.opened(0, cx).await?;
            let text_frame = self.frame_after(opened.at, "opening the file", cx).await?;
            let highlight = self.highlight(&opened, text_frame, cx).await?;
            self.check_window(cx);
            if run == 0 {
                file = self.file_json(Some(&opened), cx);
            }

            let since = |at: Instant| millis(at.saturating_duration_since(started));
            let editor_built = since(opened.at);
            let text_ms = since(text_frame.present_end);
            let highlight_ready = highlight.ready_at.map(since);
            let highlight_ms = since(highlight.frame.present_end);
            series[0].push(editor_built);
            series[1].push(text_ms);
            series[2].push(millis(text_frame.draw_duration()));
            series[3].push(highlight_ms);

            self.poll_frames();
            let frames: Vec<Value> = self
                .frames
                .frames()
                .iter()
                .filter(|frame| frame.draw_start >= started)
                .take(FRAMES_LISTED)
                .map(|frame| {
                    json!({
                        "draw_start_ms": since(frame.draw_start),
                        "draw_ms": millis(frame.draw_duration()),
                        "present_end_ms": since(frame.present_end),
                    })
                })
                .collect();
            runs.push(json!({
                "run": run + 1,
                "editor_built_ms": editor_built,
                "text_frame_ms": text_ms,
                "text_frame_draw_ms": millis(text_frame.draw_duration()),
                "highlight_ready_ms": highlight_ready,
                "highlight_frame_ms": highlight_ms,
                "highlight_mode": highlight.mode,
                "frames": frames,
            }));

            // Close the tab and forget the editor, so that the next run opens
            // the file from scratch and the previous buffer is freed.
            {
                let mut milestones = self.milestones.borrow_mut();
                milestones.opened.clear();
                milestones.observers.clear();
            }
            drop(opened);
            let workspace = self.workspace.clone();
            self.window
                .update(cx, |_, window, cx| {
                    workspace.update(cx, |workspace, cx| {
                        workspace.close_file(&path, window, cx);
                    });
                })
                .map_err(|error| format!("cannot close the file: {error}"))?;
            sleep(cx, Duration::from_millis(300)).await;
        }

        Ok(json!({
            "file": file,
            "runs_count": runs.len(),
            "editor_built_ms": summary_json(summarize(&series[0])),
            "text_frame_ms": summary_json(summarize(&series[1])),
            "text_frame_draw_ms": summary_json(summarize(&series[2])),
            "highlight_frame_ms": summary_json(summarize(&series[3])),
            "runs": runs,
        }))
    }

    /// The live check of step 2, with synthetic input dispatched to the real
    /// window: open the first file of the project tree by a click, scroll to
    /// the end of the file, jump there with the keyboard and type a line.
    /// The project must have a file as its first tree row.
    async fn tour(&mut self, cx: &mut AsyncApp) -> Result<Value, String> {
        self.project_scanned(cx).await?;
        sleep(cx, self.options.settle).await;

        // The row's position is not known in a release build: probe downwards
        // from the top of the Project panel until a click opens a file.
        let mut clicked_at = None;
        for y in (30..=240).step_by(6) {
            let position = point(px(80.), px(y as f32));
            self.dispatch(cx, move |window, cx| click(window, position, cx))?;
            sleep(cx, Duration::from_millis(150)).await;
            if !self.milestones.borrow().opened.is_empty() {
                clicked_at = Some(y);
                break;
            }
        }
        let clicked_at = clicked_at.ok_or("no click in the project tree opened a file")?;

        let opened = self.opened(0, cx).await?;
        let editor = opened.editor.clone();
        let text_frame = self.frame_after(opened.at, "opening the file", cx).await?;
        let highlight = self.highlight(&opened, text_frame, cx).await?;
        let file = self.file_json(Some(&opened), cx);
        let scroll_before = cx.update(|cx| f32::from(editor.read(cx).scroll_offset().y));

        // Scroll to the end of the file with the wheel over the editor.
        let over_editor = point(px(860.), px(380.));
        self.dispatch(cx, move |window, cx| {
            window.dispatch_event(
                MouseMoveEvent {
                    position: over_editor,
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            window.dispatch_event(
                ScrollEvent {
                    position: over_editor,
                    delta: ScrollDelta::Pixels(point(px(0.), px(-100_000_000.))),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })?;
        sleep(cx, Duration::from_millis(500)).await;
        let scroll_after = cx.update(|cx| f32::from(editor.read(cx).scroll_offset().y));
        if scroll_after >= scroll_before {
            return Err(format!(
                "the wheel did not scroll the editor: {scroll_before} -> {scroll_after}"
            ));
        }

        // Jump to the end with the keyboard and type one line of code there.
        let lines_before = cx.update(|cx| editor.read(cx).text().lines_len());
        let mut keys = vec!["cmd-down"];
        keys.extend_from_slice(TYPED_KEYS);
        for key in keys {
            let keystroke =
                Keystroke::parse(key).map_err(|error| format!("bad key `{key}`: {error}"))?;
            self.dispatch(cx, move |window, cx| {
                window.dispatch_keystroke(keystroke, cx);
            })?;
            sleep(cx, Duration::from_millis(40)).await;
        }
        sleep(cx, Duration::from_millis(500)).await;
        self.check_window(cx);

        let (cursor_line, lines_after, tail) = cx.update(|cx| {
            let editor = editor.read(cx);
            let text = editor.text();
            let tail_start = text.len().saturating_sub(40);
            let tail: String = text.to_string().split_off(tail_start);
            (editor.cursor_position().line + 1, text.lines_len(), tail)
        });
        let typed = "let value = index + 1;\n";
        if !tail.ends_with(typed) {
            return Err(format!(
                "the typed line is not at the end of the file: {tail:?}"
            ));
        }

        Ok(json!({
            "opened_by_click_at_y": clicked_at,
            "file": file,
            "highlight_mode": highlight.mode,
            "highlight_ms_after_open":
                millis(highlight.frame.present_end.saturating_duration_since(opened.at)),
            "scroll_offset_y_before": scroll_before,
            "scroll_offset_y_after_wheel": scroll_after,
            "lines_before_typing": lines_before,
            "lines_after_typing": lines_after,
            "cursor_line_after_typing": cursor_line,
            "file_tail_after_typing": tail,
        }))
    }

    /// Runs `action` on the window, as an input event would.
    fn dispatch(
        &self,
        cx: &mut AsyncApp,
        action: impl FnOnce(&mut Window, &mut App),
    ) -> Result<(), String> {
        self.window
            .update(cx, |_, window, cx| action(window, cx))
            .map_err(|error| format!("the window is gone: {error}"))
    }

    // ---- output ----------------------------------------------------------

    fn file_json(&self, opened: Option<&Opened>, cx: &AsyncApp) -> Value {
        let Some(opened) = opened else {
            return Value::Null;
        };
        cx.update(|cx| {
            let editor = opened.editor.read(cx);
            let text = editor.text();
            json!({
                "bytes": text.len(),
                "lines": text.lines_len(),
                "language": editor.language_name().to_string(),
            })
        })
    }

    fn environment(&self, cx: &mut AsyncApp) -> Value {
        let power = cx.update(|cx| {
            json!({
                "power_mode": format!("{:?}", cx.power_mode()),
                "thermal_state": format!("{:?}", cx.thermal_state()),
            })
        });
        let window = self
            .window
            .update(cx, |_, window, cx| {
                let size = window.viewport_size();
                let refresh = window.refresh_interval(cx);
                json!({
                    "width": f32::from(size.width),
                    "height": f32::from(size.height),
                    "scale_factor": window.scale_factor(),
                    "visible": window.is_visible(),
                    "active": window.is_window_active(),
                    "refresh_interval_ms": refresh.map(millis),
                    "refresh_hz": refresh.map(hertz),
                })
            })
            .unwrap_or(Value::Null);
        json!({
            "pid": std::process::id(),
            "lsp_mode": self.options.lsp.map(LspMode::name),
            "debug_build": cfg!(debug_assertions),
            "power": power,
            "window": window,
            "window_checks": {
                "total": self.window_checks.total,
                "not_visible": self.window_checks.not_visible,
                "not_active": self.window_checks.not_active,
                "disturbed": self.window_checks.disturbed(self.options.scenario),
            },
            "project_file": self.launch_file.as_ref().map(|file| file.display().to_string()),
            "bench_file": self.options.file.as_ref().map(|file| file.display().to_string()),
        })
    }

    /// Writes the result, holds if asked to, and ends the process.
    async fn finish(&mut self, outcome: Result<Value, String>, cx: &mut AsyncApp) {
        let failure = outcome.as_ref().err().cloned();
        let document = report::envelope(
            self.options.scenario.name(),
            &self.options.label,
            self.environment(cx),
            outcome,
        );
        let out = self.options.out.clone();
        // The disk is never touched from the main thread (AR-4).
        let written = cx
            .background_executor()
            .spawn(async move {
                let text = serde_json::to_string_pretty(&document)
                    .map_err(|error| std::io::Error::other(error.to_string()))?;
                std::fs::write(&out, text + "\n")
            })
            .await;

        if let Err(error) = &written {
            eprintln!(
                "bench: cannot write {}: {error}",
                self.options.out.display()
            );
        }
        if let Some(error) = &failure {
            eprintln!("bench: scenario `{}` failed: {error}", self.options.label);
        }
        if written.is_err() || failure.is_some() {
            std::process::exit(1);
        }
        if self.window_checks.disturbed(self.options.scenario) {
            eprintln!(
                "bench: scenario `{}` was disturbed: the window was hidden or inactive ({:?})",
                self.options.label, self.window_checks
            );
            std::process::exit(EXIT_DISTURBED);
        }

        sleep(cx, self.options.hold).await;
        cx.update(|cx| cx.quit());
    }
}

/// A left click at `position`, as the platform would deliver it.
fn click(window: &mut Window, position: Point<Pixels>, cx: &mut App) {
    let modifiers = Modifiers::default();
    window.dispatch_event(
        MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        }
        .to_platform_input(),
        cx,
    );
    window.dispatch_event(
        MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
        cx,
    );
    window.dispatch_event(
        MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        }
        .to_platform_input(),
        cx,
    );
}

async fn sleep(cx: &AsyncApp, duration: Duration) {
    cx.background_executor().timer(duration).await;
}

fn hertz(refresh_interval: Duration) -> f64 {
    round3(1.0 / refresh_interval.as_secs_f64())
}
