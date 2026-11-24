//! How long a level of 100 thousand nodes takes from the answer of the plugin to the frame, and what
//! the keys cost when it is open.

use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Context, Entity, Focusable as _, IntoElement,
    Keystroke, ParentElement as _, Render, Result, Styled as _, Window, WindowOptions, canvas, div,
};
use webcyclone_core::api::tool_windows::ToolWindows;
use webcyclone_ui::{MainWindow, MainWindowServices, ToolWindowPanel};

use crate::sample::{BIG_LEVEL, FILES, Sample};

const REPEATS: usize = 20;
const KEYS: usize = 100;
/// `generated`, `generated/deep`, `generated/deep/big`: from the first node of the tree.
const TO_THE_BIG_NODE: [&str; 7] = ["down", "down", "right", "down", "right", "down", "down"];

/// The main window and, after it in every frame, a mark of the time.
struct BenchRoot {
    main_window: Entity<MainWindow>,
    panel: Entity<ToolWindowPanel>,
    /// When the last frame was ready and how many rows the tree had in it.
    frame: Option<(Instant, usize)>,
}

impl Render for BenchRoot {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = cx.weak_entity();
        let panel = self.panel.clone();
        let mark = move |_, (), _: &mut Window, cx: &mut App| {
            let rows = panel.read(cx).row_count();
            let _ = root.update(cx, |root, _| root.frame = Some((Instant::now(), rows)));
        };
        div()
            .size_full()
            .child(self.main_window.clone())
            .child(canvas(|_, _, _| (), mark).absolute().size_0())
    }
}

struct Bench {
    window: AnyWindowHandle,
    root: Entity<BenchRoot>,
    service: Arc<dyn ToolWindows>,
    sample: Arc<Sample>,
}

pub fn run(
    project: PathBuf,
    services: MainWindowServices,
    service: Arc<dyn ToolWindows>,
    sample: Arc<Sample>,
    cx: &mut App,
) -> Result<()> {
    let (window, root) = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
        let main_window = cx.new(|cx| MainWindow::new(project, services, window, cx));
        let panel = main_window.read(cx).tool_window(FILES, cx);
        let panel = panel.expect("the sample is registered").clone();
        cx.new(|_| BenchRoot {
            main_window,
            panel,
            frame: None,
        })
    })?;
    let bench = Bench {
        window,
        root,
        service,
        sample,
    };
    cx.spawn(async move |cx| {
        if let Err(error) = bench.run(cx).await {
            eprintln!("{error:#}");
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
    Ok(())
}

impl Bench {
    async fn run(&self, cx: &mut AsyncApp) -> Result<()> {
        cx.background_executor().timer(Duration::from_secs(1)).await;
        self.window.update(cx, |_, window, cx| {
            let focus = self.root.read(cx).panel.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        })?;
        for key in TO_THE_BIG_NODE {
            self.press(key, cx)?;
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }

        // A task of the main thread that wants to run every millisecond sees how long it is busy.
        let longest = Rc::new(Cell::new(Duration::ZERO));
        let seen = longest.clone();
        let watch = cx.spawn(async move |cx| {
            loop {
                let started = Instant::now();
                cx.background_executor()
                    .timer(Duration::from_millis(1))
                    .await;
                seen.set(seen.get().max(started.elapsed()));
            }
        });
        let mut loads = Vec::new();
        let mut busy = Vec::new();
        for _ in 0..REPEATS {
            longest.set(Duration::ZERO);
            let frame = self
                .press_and_wait("right", cx, |rows| rows > BIG_LEVEL)
                .await?
                .frame;
            let answered = self.sample.answered.lock().unwrap().take();
            loads.push(frame - answered.expect("the level was asked for"));
            busy.push(longest.get());
            self.press_and_wait("left", cx, |rows| rows < BIG_LEVEL)
                .await?;
            // Out of sight and out of date: the next time the level is asked for again.
            self.service.refresh(FILES.into(), None)?;
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
        drop(watch);
        report("answer of the plugin -> frame with the level", loads);
        report("the main thread is away at most, meanwhile", busy);

        self.press_and_wait("right", cx, |rows| rows > BIG_LEVEL)
            .await?;
        let (mut handled, mut drawn) = (Vec::new(), Vec::new());
        for index in 0..REPEATS {
            let expand = index % 2 == 1;
            let key = if expand { "right" } else { "left" };
            let step = self
                .press_and_wait(key, cx, |rows| expand == (rows > BIG_LEVEL))
                .await?;
            handled.push(step.handled);
            drawn.push(step.frame - step.pressed);
        }
        report(
            "collapse or expand the loaded level: the key itself",
            handled,
        );
        report("collapse or expand the loaded level: key -> frame", drawn);

        let mut handled = Vec::new();
        for _ in 0..KEYS {
            handled.push(self.press("down", cx)?);
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        report("down in the open level: the key itself", handled);
        Ok(())
    }

    /// How long the main thread handles a key.
    fn press(&self, key: &'static str, cx: &mut AsyncApp) -> Result<Duration> {
        let key = Keystroke::parse(key)?;
        self.window.update(cx, |_, window, cx| {
            let pressed = Instant::now();
            window.dispatch_keystroke(key, cx);
            pressed.elapsed()
        })
    }

    async fn press_and_wait(
        &self,
        key: &'static str,
        cx: &mut AsyncApp,
        is_shown: impl Fn(usize) -> bool,
    ) -> Result<Step> {
        let pressed = Instant::now();
        let handled = self.press(key, cx)?;
        loop {
            let frame = cx.update(|cx| self.root.read(cx).frame);
            if let Some((frame, rows)) = frame
                && frame > pressed
                && is_shown(rows)
            {
                return Ok(Step {
                    pressed,
                    handled,
                    frame,
                });
            }
            cx.background_executor()
                .timer(Duration::from_millis(1))
                .await;
        }
    }
}

struct Step {
    pressed: Instant,
    handled: Duration,
    frame: Instant,
}

fn report(what: &str, mut times: Vec<Duration>) {
    times.sort();
    let at = |part: usize| times[(times.len() - 1) * part / 100].as_secs_f64() * 1000.;
    println!(
        "{what}: median {:.2} ms, p95 {:.2} ms, max {:.2} ms ({} times)",
        at(50),
        at(95),
        at(100),
        times.len()
    );
}
