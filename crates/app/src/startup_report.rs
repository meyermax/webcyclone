//! How far the startup is (`webcyclone --report-startup`): a benchmark reads it. What a milestone means
//! and why: `docs/decisions/0014`.

use std::{
    cell::Cell,
    fmt,
    io::{self, Write as _},
    rc::Rc,
    time::Duration,
};

use gpui_kit::{App, AppContext as _, Window};
use webcyclone_core::api::errors::ApiError;
use webcyclone_plugin_host::lifecycle::WASM_PARTS;

use crate::application::Application;

/// How long a new window may stay out of sight before the report says so.
const HIDDEN_AFTER: Duration = Duration::from_secs(1);

/// How often the report looks at what the host of plugins started to make.
const LOOK_AT_WASM: Duration = Duration::from_millis(50);

/// A moment of the startup that is worth a line of the report.
#[derive(Clone, Debug, PartialEq)]
pub enum Milestone {
    /// The program runs.
    Main,
    /// The window showed its first frame, whatever was in it.
    FirstFrame,
    /// The window showed a frame with the project: every tool window in sight has its content, what the
    /// files of the user say is applied.
    Content(WindowState),
    /// There is no project that could be shown, and why. No content comes after that.
    Failed(String),
    /// The window is behind another one, minimized or on a display that sleeps: no frames are drawn. May
    /// come before the project is shown and after that, more than once.
    Hidden,
    /// The process started to make a module of WASM of the third-party plugins: `engine`, `converter` or
    /// `grammar` (`ProcessPlugins::wasm_started`). Never without a third-party plugin (PL-3); before the project
    /// is shown or after it, once for each (docs/decisions/0083).
    Wasm(&'static str),
}

/// How the window was when it showed the project: it decides about the speed of frames and about the
/// memory.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowState {
    /// Frames of a window in the background come less often.
    pub is_active: bool,
    /// In points.
    pub size: [f32; 2],
    /// Pixels in a point.
    pub scale: f32,
}

impl WindowState {
    fn of(window: &Window) -> Self {
        let size = window.viewport_size();
        Self {
            is_active: window.is_window_active(),
            size: [size.width.into(), size.height.into()],
            scale: window.scale_factor(),
        }
    }
}

impl fmt::Display for WindowState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = if self.is_active { "active" } else { "inactive" };
        let [width, height] = self.size;
        write!(f, "{state} {width}x{height}@{}", self.scale)
    }
}

impl fmt::Display for Milestone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Main => f.write_str("startup main"),
            Self::FirstFrame => f.write_str("startup first-frame"),
            Self::Content(window) => write!(f, "startup content {window}"),
            // A path may have any characters.
            Self::Failed(reason) => write!(f, "startup failed {}", reason.escape_debug()),
            Self::Hidden => f.write_str("startup hidden"),
            Self::Wasm(part) => write!(f, "startup wasm {part}"),
        }
    }
}

impl Milestone {
    pub fn print(self) {
        // Nobody may be reading.
        let _ = writeln!(io::stdout(), "{self}");
    }
}

/// Reports the first frame of the main window and the first one with the project, each when it is
/// presented, and every time the window goes out of sight. A project that is not there is reported as a
/// failure; one that a plugin cannot show is never reported. What the host of plugins makes of WASM is reported
/// whenever it starts.
pub fn report_startup(app: &Application, report: impl Fn(Milestone) + 'static, cx: &mut App) {
    let (window, main_window) = (app.window, app.main_window.clone());
    let report = Rc::new(report);
    report_wasm(report.clone(), cx);
    cx.spawn({
        let report = report.clone();
        async move |cx| {
            // A window that never was in sight does not change its visibility.
            cx.background_executor().timer(HIDDEN_AFTER).await;
            let is_visible = window.update(cx, |_, window, _| window.is_visible());
            if let Ok(false) = is_visible {
                report(Milestone::Hidden);
            }
        }
    })
    .detach();
    let _ = window.update(cx, {
        let report = report.clone();
        move |_, window, _| {
            let hidden = window.observe_window_visibility(move |visibility, _, _| {
                if !visibility.is_visible() {
                    report(Milestone::Hidden);
                }
            });
            hidden.detach();
        }
    });

    let is_ready = Rc::new(Cell::new(false));
    let configuration_read = app.configuration_read.clone();
    let project_checked = app.project_checked.clone();
    cx.spawn({
        let (is_ready, report) = (is_ready.clone(), report.clone());
        async move |_| {
            if let Ok(Err(error)) = project_checked.recv().await {
                let ApiError { place, message, .. } = error;
                report(Milestone::Failed(format!("{place}: {message}")));
                return;
            }
            // Closed. The tasks that apply what was read were woken earlier, so they have run.
            let _ = configuration_read.recv().await;
            is_ready.set(true);
        }
    })
    .detach();

    cx.spawn(async move |cx| {
        let mut is_first = true;
        loop {
            let (drawing, drawn) = async_channel::bounded(1);
            let is_ready = is_ready.clone();
            let main_window = main_window.clone();
            let asked = window.update(cx, |_, window, _| {
                // Runs right before the frame is drawn, so the frame has what is seen here.
                window.on_next_frame(move |window, cx| {
                    let has_content = is_ready.get() && main_window.read(cx).shows_content(cx);
                    let content = has_content.then(|| WindowState::of(window));
                    let _ = drawing.try_send(content);
                });
            });
            if asked.is_err() {
                return; // the window is closed
            }
            // The main thread draws and presents the frame before it goes on with this task.
            let Ok(content) = drawn.recv().await else {
                return;
            };
            if is_first {
                report(Milestone::FirstFrame);
                is_first = false;
            }
            if let Some(window) = content {
                report(Milestone::Content(window));
                return;
            }
        }
    })
    .detach();
}

/// Reports each module of WASM the host of plugins of the process starts to make, once. A thread of the executor
/// looks at the host now and then (it makes them on threads of its own); the main thread only prints.
fn report_wasm(report: Rc<dyn Fn(Milestone)>, cx: &mut App) {
    let Some(plugins) = crate::projects::process(cx).plugins.borrow().clone() else {
        return;
    };
    let (found, parts) = async_channel::unbounded();
    let executor = cx.background_executor().clone();
    cx.background_spawn(async move {
        let mut told = Vec::new();
        loop {
            for part in plugins.wasm_started() {
                if !told.contains(&part) {
                    told.push(part);
                    if found.send(part).await.is_err() {
                        return; // nobody reports
                    }
                }
            }
            if told.len() == WASM_PARTS.len() {
                return;
            }
            executor.timer(LOOK_AT_WASM).await;
        }
    })
    .detach();
    cx.spawn(async move |_| {
        while let Ok(part) = parts.recv().await {
            report(Milestone::Wasm(part));
        }
    })
    .detach();
}
