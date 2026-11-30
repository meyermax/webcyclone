//! The views in a real window, and the time of a frame (GIT-6, GIT-2, AR-4):
//!
//!     cargo run --release --example live -- [--hold <seconds>] [--commits <n>] [--log-height <px>]
//!
//! Opens the probe shell with 50 thousand synthetic commits, without taking the focus, and waits until the
//! history is laid out. With `--hold` it prints `ready <pid>` and keeps the window that long for a picture
//! (taken from outside by the PID of the window). Then it measures and quits by itself; the numbers go to
//! the standard output, one line each.
//!
//! What is measured is the work of the main thread for a frame, as `scripts/benchmark.sh` measures it:
//! `Window::draw` after the change, layout and paint of the whole window. The display is not waited for.

use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, AsyncApp, Bounds, Entity, ScrollStrategy, WindowBounds,
    WindowOptions, point, px, size,
};
use webcyclone_stage3_views_probe::{
    git::{
        self, GitState, changes,
        views::log::{Filter, LogView, PATHS_ONLY, ROW_HEIGHT},
    },
    graph::history::Shape,
    host::{self, Shell},
};

struct Options {
    hold: u64,
    commits: usize,
    branches: usize,
    changes: usize,
    log_height: f32,
}

fn options() -> Options {
    let mut options = Options {
        hold: 0,
        commits: 50_000,
        branches: 24,
        changes: 400,
        log_height: 380.,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    for pair in args.chunks(2) {
        let value = pair.get(1).map(String::as_str).unwrap_or_default();
        match pair[0].as_str() {
            "--hold" => options.hold = value.parse().expect("seconds"),
            "--commits" => options.commits = value.parse().expect("a count"),
            "--log-height" => options.log_height = value.parse().expect("pixels"),
            "--branches" => options.branches = value.parse().expect("a count"),
            "--changes" => options.changes = value.parse().expect("a count"),
            other => panic!("unknown argument {other}"),
        }
    }
    options
}

fn main() {
    let options = options();
    // The icons of the product: the check marks and the arrows of gpui-kit among them (UI-5).
    let application = gpui_kit::application().with_assets(webcyclone_ui::icons::UiAssets);
    application.run(move |cx| {
        gpui_kit::init(cx);
        host::init(cx);
        host::LOG_HEIGHT.store(options.log_height as u32, Ordering::Relaxed);
        let shape = Shape {
            commits: options.commits,
            open_branches: options.branches,
            ..Shape::criterion()
        };
        let began = Instant::now();
        let changes = changes::sample(options.changes);
        println!(
            "changes            {} files made in {:.1} ms",
            changes.len(),
            began.elapsed().as_secs_f64() * 1000.0
        );
        let state = Arc::new(GitState::new(shape, changes));
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let window_options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // The owner works at this machine: the window does not take the focus.
            focus: false,
            show: true,
            ..WindowOptions::default()
        };
        let (window, shell, core) =
            host::open_shell(state, window_options, cx).expect("the shell opens");
        let hold = options.hold;
        cx.spawn(async move |cx| {
            let _core = core;
            measure(window, shell, hold, cx).await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

fn rss_kib() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output();
    let text = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    text.ok().and_then(|text| text.parse().ok()).unwrap_or(0)
}

struct Times(Vec<Duration>);

impl Times {
    fn line(mut self, name: &str) {
        self.0.sort();
        let at = |q: f64| self.0[((self.0.len() - 1) as f64 * q).round() as usize];
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        println!(
            "{name:<44} frames {:>4}  p50 {:6.2} ms  p95 {:6.2} ms  max {:6.2} ms",
            self.0.len(),
            ms(at(0.5)),
            ms(at(0.95)),
            ms(at(1.0))
        );
    }
}

/// Does `change`, then draws the window and returns how long both took in the main thread.
fn frame(
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
    change: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App),
) -> Duration {
    cx.update_window(window, |_, window, cx| {
        let began = Instant::now();
        change(window, cx);
        window.draw(cx).clear(cx);
        began.elapsed()
    })
    .expect("the window is open")
}

async fn pause(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

async fn measure(window: AnyWindowHandle, shell: Entity<Shell>, hold: u64, cx: &mut AsyncApp) {
    let opened = Instant::now();
    let rss_before = rss_kib();
    // Both tool windows open; the log is made when it is shown.
    let _ = cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            shell.toggle(git::COMMIT, window, cx);
            shell.toggle(git::LOG, window, cx);
        });
    });
    let log: Entity<LogView> = loop {
        let found = cx.update(|cx| {
            let panel = shell.read(cx).panel(git::LOG)?;
            let view = panel.read(cx).view()?.view.clone();
            view.downcast::<LogView>().ok()
        });
        if let Some(log) = found {
            break log;
        }
        pause(cx, 5).await;
    };
    let mut first_rows = None;
    loop {
        let (rows, done) = cx.update(|cx| {
            let log = log.read(cx);
            (log.row_count(), log.laid_out)
        });
        if rows > 0 && first_rows.is_none() {
            first_rows = Some(opened.elapsed());
        }
        if let Some(done) = done {
            println!(
                "history            {rows} commits; first rows in the list after {:.1} ms; \
                 laid out in the background in {:.1} ms; all in the list after {:.1} ms",
                first_rows.unwrap_or_default().as_secs_f64() * 1000.0,
                done.as_secs_f64() * 1000.0,
                opened.elapsed().as_secs_f64() * 1000.0
            );
            break;
        }
        pause(cx, 2).await;
    }
    for _ in 0..5 {
        frame(window, cx, |_, _| {});
    }
    println!(
        "memory             RSS {} MiB before the history, {} MiB with it",
        rss_before / 1024,
        rss_kib() / 1024
    );
    if hold > 0 {
        println!("ready {}", std::process::id());
        pause(cx, hold * 1000).await;
    }

    let mut idle = Vec::new();
    for _ in 0..60 {
        idle.push(frame(window, cx, |_, _| {}));
    }
    Times(idle).line("idle frame (nothing changed)");

    let scroll = |cx: &mut AsyncApp, rows_per_frame: f32, frames: usize, from: f32| -> Times {
        let mut times = Vec::new();
        for step in 0..frames {
            let y = (from + rows_per_frame * step as f32) * f32::from(ROW_HEIGHT);
            times.push(frame(window, cx, |_, cx| {
                let handle = log.read(cx).scroll().clone();
                handle
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(point(px(0.), px(-y)));
                log.update(cx, |_, cx| cx.notify());
            }));
        }
        Times(times)
    };
    scroll(cx, 0.5, 300, 0.).line("scroll 11 px a frame (trackpad, slow)");
    scroll(cx, 3., 300, 1000.).line("scroll 3 rows a frame (trackpad, fast)");
    scroll(cx, 40., 300, 5000.).line("scroll 40 rows a frame (all rows new)");
    PATHS_ONLY.store(true, Ordering::Relaxed);
    scroll(cx, 3., 300, 1000.).line("scroll 3 rows a frame, every line a path");
    scroll(cx, 40., 300, 5000.).line("scroll 40 rows a frame, every line a path");
    PATHS_ONLY.store(false, Ordering::Relaxed);

    let rows = cx.update(|cx| log.read(cx).row_count());
    let jump = |cx: &mut AsyncApp, row: usize, strategy: ScrollStrategy| -> Duration {
        frame(window, cx, |_, cx| {
            log.update(cx, |log, cx| log.select(row, strategy, cx));
        })
    };
    let mut jumps = Vec::new();
    for round in 0..20 {
        jumps.push(jump(cx, rows / 2 + round, ScrollStrategy::Center));
        jumps.push(jump(cx, rows - 1, ScrollStrategy::Bottom));
        jumps.push(jump(cx, round * 7, ScrollStrategy::Top));
    }
    Times(jumps).line("jump: the middle, the end, the start");

    let mut keys = Vec::new();
    for row in 0..300 {
        keys.push(jump(cx, 20_000 + row, ScrollStrategy::Nearest));
    }
    Times(keys).line("selection one row down (the key Down)");

    for filter in [
        Filter::Branch("HEAD".into()),
        Filter::Author(3),
        Filter::All,
    ] {
        let mut took = Duration::ZERO;
        let name = format!("{filter:?}");
        let drawn = frame(window, cx, |_, cx| {
            took = log.update(cx, |log, cx| log.set_filter(filter, cx));
        });
        let shown = cx.update(|cx| log.read(cx).row_count());
        println!(
            "filter {name:<28} {shown} rows; the part made in {:.2} ms, with its frame {:.2} ms",
            took.as_secs_f64() * 1000.0,
            drawn.as_secs_f64() * 1000.0
        );
        scroll(cx, 3., 100, 0.).line(&format!("  scroll after the filter {name}"));
    }
    let commit: Entity<git::views::commit::CommitView> = cx
        .update(|cx| {
            let panel = shell.read(cx).panel(git::COMMIT)?;
            panel.read(cx).view()?.view.clone().downcast().ok()
        })
        .expect("the commit view");
    let mut times = Vec::new();
    for step in 0..300 {
        let y = step as f32 * 3. * 24.;
        times.push(frame(window, cx, |_, cx| {
            let handle = commit.read(cx).scroll().clone();
            handle
                .0
                .borrow()
                .base_handle
                .set_offset(point(px(0.), px(-y)));
            commit.update(cx, |_, cx| cx.notify());
        }));
    }
    Times(times).line("commit tree: scroll 3 rows a frame");
    let mut times = Vec::new();
    for _ in 0..20 {
        times.push(frame(window, cx, |_, cx| {
            commit.update(cx, |view, cx| view.toggle_all(cx));
        }));
    }
    Times(times).line("commit tree: check and clear all files");
    println!("done");
}
