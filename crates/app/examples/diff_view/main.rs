//! The tab of a difference in the real window (GIT-3, AR-4, docs/decisions/0056): measurements from inside the
//! process and pictures. The application starts as `webcyclone_app::start` puts a project together, without
//! activating itself: the window does not take the focus. The example makes the repository of the project with
//! the system `git` (a configuration of its own, fixed names and dates), then runs `git.show-diff` as the user
//! does; the plugin `git` of the build reads the sides, its view draws them.
//!
//!   cargo run --release -p webcyclone-app --example diff_view -- measure <p10k|f100k|f20k> <split|unified> <config> <project>
//!   cargo run --release -p webcyclone-app --example diff_view -- pictures <light|dark> <config> <project> <pictures>
//!
//! `measure`: `p10k` — 8000 lines, every third one changed: a patch of about 11.5 thousand lines, the whole file
//! in it; `f100k` — 100 thousand lines with 100 groups: above the threshold, the groups with three lines
//! around them; `f20k` — 20 thousand lines with 100 groups: the biggest file that is whole in the patch. The
//! time from the command to the first frame with the difference, the memory of the process, 300 frames of a
//! scroll by 48 px, the switch of the layout, the next difference. A frame is drawn on purpose and timed
//! (`Window::draw`), as the probes of step 1 did; the window need not be in front.
//!
//! `pictures`: `<pictures>/step-5-diff-split-<theme>.png` and `step-5-diff-unified-<theme>.png`, by the id of
//! the window of this process (`screencapture -l`) when the window is seen, else the frame of the renderer.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, PlatformInput, Point, ScrollDelta,
    ScrollEvent, point, px,
};
use webcyclone_app::{Application, Startup, start};
use webcyclone_builtin_git::{
    diff::commands::{NEXT_DIFFERENCE, SHOW_DIFF, TOGGLE_DIFF_LAYOUT},
    views::DiffView,
};
use webcyclone_core::{
    Paths,
    api::commands::{Argument, Commands as _},
};

const FILE: &str = "src/compared.ts";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: diff_view measure <p10k|f100k|f20k> <split|unified> <config> <project> | \
                 pictures <light|dark> <config> <project> <pictures>";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let task = match arg(0).as_str() {
        "measure" => Task::Measure {
            case: arg(1),
            split: arg(2) == "split",
        },
        "pictures" => Task::Pictures {
            theme: arg(1),
            out: PathBuf::from(arg(4)),
        },
        _ => panic!("{usage}"),
    };
    // The configuration and the project come after the arguments of the task.
    let at = match task {
        Task::Measure { .. } => 3,
        Task::Pictures { .. } => 2,
    };
    let (config, project) = (PathBuf::from(arg(at)), PathBuf::from(arg(at + 1)));
    let (base, text) = match &task {
        Task::Measure { case, .. } => texts(case),
        Task::Pictures { .. } => sample(),
    };
    std::fs::create_dir_all(project.join("src")).expect("the project");
    std::fs::create_dir_all(&config).expect("the configuration");
    std::fs::write(project.join(FILE), &base).expect("the file");
    git(&project, &["init", "-q", "--template=", "-b", "main"]);
    git(&project, &["add", FILE]);
    git(&project, &["commit", "-q", "-m", "base"]);
    std::fs::write(project.join(FILE), &text).expect("the file");
    let theme = match &task {
        Task::Pictures { theme, .. } => format!("[ui]\ntheme = \"themes.{theme}\"\n"),
        Task::Measure { .. } => String::new(),
    };
    let settings = format!("{theme}[editor]\nautosave = false\ninheritance-marks = false\n");
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            // The plugin finds the repository on a thread of its own.
            pause(cx, 800).await;
            match task {
                Task::Measure { case, split } => measure(&app, &case, split, cx).await,
                Task::Pictures { theme, out } => pictures(&app, &theme, &out, cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

enum Task {
    Measure { case: String, split: bool },
    Pictures { theme: String, out: PathBuf },
}

/// `git` with a configuration of its own, not of the user, and fixed names and dates.
fn git(directory: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("HOME", directory)
        .env("GIT_AUTHOR_NAME", "Example")
        .env("GIT_AUTHOR_EMAIL", "example@example.org")
        .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
        .env("GIT_COMMITTER_NAME", "Example")
        .env("GIT_COMMITTER_EMAIL", "example@example.org")
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git is installed");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
}

/// Functions of ten lines: what a big TypeScript file looks like.
fn typescript(lines: usize) -> String {
    let mut text = String::with_capacity(lines * 32);
    for n in 0..lines.div_ceil(10) {
        text.push_str(&format!(
            "export function f{n}(a: number): number {{\n  const b = a * {n};\n  // компонент {n}\n  if (b > 10) {{\n    return b - 1;\n  }}\n  const c = `t${{b}}`;\n  return b + c.length;\n}}\n\n"
        ));
    }
    text
}

/// The base and the working file of a case.
fn texts(case: &str) -> (String, String) {
    let (lines, every) = match case {
        // Every third line: a patch of about 11.5 thousand lines.
        "p10k" => (8_000, 3),
        // A hundred groups.
        "f100k" => (100_000, 1_000),
        "f20k" => (20_000, 200),
        other => panic!("unknown case {other}: p10k, f100k, f20k"),
    };
    let base = typescript(lines);
    let mut text = String::with_capacity(base.len() + base.len() / 8);
    for (number, line) in base.split_inclusive('\n').enumerate() {
        match number % every == every / 2 {
            true => text.push_str("  return 0; // изменено\n"),
            false => text.push_str(line),
        }
    }
    (base, text)
}

/// A file of the pictures: a changed line, added lines, a removed line, Cyrillic.
fn sample() -> (String, String) {
    let base = "\
import { readFile } from \"node:fs/promises\";

// Читает настройки проекта.
export async function settings(path: string): Promise<Record<string, string>> {
  const text = await readFile(path, \"utf8\");
  const lines = text.split(\"\\n\");
  const result: Record<string, string> = {};
  for (const line of lines) {
    const [name, value] = line.split(\"=\");
    result[name] = value;
  }
  return result;
}

export function greet(name: string): string {
  return `Привет, ${name}!`;
}

export const VERSION = \"1.0.0\";
";
    let text = base
        .replace(
            "    const [name, value] = line.split(\"=\");\n",
            "    if (line.trim() === \"\") {\n      continue;\n    }\n    const [name, value] = line.split(\"=\", 2);\n",
        )
        .replace("  return `Привет, ${name}!`;\n", "  return `Здравствуйте, ${name}!`;\n")
        .replace("\nexport const VERSION = \"1.0.0\";\n", "");
    (base.to_owned(), text)
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

/// The memory of this process, in MiB, as `ps` says it.
fn resident() -> f64 {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    let kib: f64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap_or(0.);
    kib / 1024.
}

/// The view of the tab of the difference, if there is one.
fn view(app: &Application, cx: &mut AsyncApp) -> Option<Entity<DiffView>> {
    cx.update(|cx| {
        cx.update_window(app.window, |_, window, cx| {
            let tabs = webcyclone_ui::native_views::tabs(window, cx).into_iter();
            let mut views =
                tabs.filter_map(|tab| tab.read(cx).view().view().clone().downcast().ok());
            views.next()
        })
        .ok()
        .flatten()
    })
}

/// Runs `action` in the window, then draws a frame and returns how long the frame took.
fn timed(
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
    action: impl FnOnce(&mut gpui_kit::Window, &mut App),
) -> Duration {
    cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            action(window, cx);
            let began = Instant::now();
            window.draw(cx).clear(cx);
            began.elapsed()
        })
    })
    .unwrap_or_default()
}

fn run(app: &Application, command: &str, arguments: Vec<Argument>) {
    app.runner
        .execute(command.into(), arguments)
        .unwrap_or_else(|error| panic!("{command}: {error}"));
}

/// Runs `git.show-diff` and draws frames until the difference is in one; returns the time from the command to
/// the end of that frame, and the time of the frame itself.
async fn open(app: &Application, cx: &mut AsyncApp) -> (Duration, Duration) {
    let began = Instant::now();
    run(app, SHOW_DIFF, vec![Argument::new("path", FILE)]);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let frame = timed(app.window, cx, |_, _| {});
        let shown = view(app, cx).is_some_and(|view| {
            cx.update(|cx| {
                let view = view.read(cx);
                view.compared().is_some() && !view.is_reading()
            })
        });
        // Nothing ran between the frame and the look: the frame drew the difference.
        if shown {
            return (began.elapsed(), frame);
        }
        assert!(
            Instant::now() < deadline,
            "the difference did not come ({frame:?})"
        );
        pause(cx, 1).await;
    }
}

async fn measure(app: &Application, case: &str, split: bool, cx: &mut AsyncApp) {
    let before = resident();
    let (first, frame) = open(app, cx).await;
    let window = app.window;
    let view = view(app, cx).expect("the tab");
    let (groups, lines, whole) = cx.update(|cx| {
        let compared = view.read(cx).compared().expect("compared");
        let difference = &compared.difference;
        (
            difference.groups().len(),
            difference.patch().lines().count(),
            difference.is_whole_in_the_patch(),
        )
    });
    // The tab opens side by side; one column is switched to after the first frame.
    if !split {
        let view = view.clone();
        timed(window, cx, move |_, cx| {
            view.update(cx, |view, cx| view.toggle_layout(cx))
        });
    }
    let shown = resident();
    println!(
        "case {case}, {}: {groups} groups, patch {lines} lines, whole file {whole}",
        if split { "split" } else { "unified" }
    );
    println!(
        "from the command to the first frame with the difference: {:.1} ms (that frame {:.2} ms)",
        first.as_secs_f64() * 1000.,
        frame.as_secs_f64() * 1000.
    );
    // The highlighting of gpui-kit in the background.
    pause(cx, 2_000).await;
    timed(window, cx, |_, _| {});
    let highlighted = resident();
    let center = cx
        .update(|cx| cx.update_window(window, |_, window, _| window.viewport_size()))
        .map(|size| point(size.width * 0.6, size.height / 2.))
        .unwrap_or_default();
    let mut frames = Vec::new();
    for _ in 0..300 {
        frames.push(timed(window, cx, move |window, cx| {
            scroll(window, cx, center, px(48.))
        }));
        pause(cx, 1).await;
    }
    let scrolled = resident();
    println!(
        "scroll 300 frames by 48 px, frame ms p50/p95/p99/max: {}",
        percentiles(&mut frames)
    );
    let mut switches = Vec::new();
    for _ in 0..2 {
        let view = view.clone();
        switches.push(timed(window, cx, move |_, cx| {
            view.update(cx, |view, cx| view.toggle_layout(cx))
        }));
        pause(cx, 50).await;
    }
    println!(
        "switch of the layout ×2, frame ms: {}",
        percentiles(&mut switches)
    );
    let mut next = Vec::new();
    for _ in 0..20 {
        next.push(timed(window, cx, |_, _| {}));
        cx.update(|_| run(app, NEXT_DIFFERENCE, Vec::new()));
        pause(cx, 5).await;
        next.push(timed(window, cx, |_, _| {}));
    }
    println!(
        "next difference ×20, frame ms p50/p95/p99/max: {}",
        percentiles(&mut next)
    );
    println!(
        "memory, MiB: before {before:.0}, with the difference {shown:.0}, highlighted {highlighted:.0}, after the scroll {scrolled:.0}"
    );
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    let _ = open(app, cx).await;
    // The highlighting, then the first group as the current one.
    pause(cx, 800).await;
    cx.update(|_| run(app, NEXT_DIFFERENCE, Vec::new()));
    pause(cx, 300).await;
    picture(
        &out.join(format!("step-5-diff-split-{theme}.png")),
        app.window,
        cx,
    )
    .await;
    cx.update(|_| run(app, TOGGLE_DIFF_LAYOUT, Vec::new()));
    pause(cx, 500).await;
    picture(
        &out.join(format!("step-5-diff-unified-{theme}.png")),
        app.window,
        cx,
    )
    .await;
}

fn scroll(
    window: &mut gpui_kit::Window,
    cx: &mut App,
    at: Point<gpui_kit::Pixels>,
    by: gpui_kit::Pixels,
) {
    window.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), -by)),
            ..ScrollEvent::default()
        }),
        cx,
    );
}

/// p50 / p95 / p99 / max.
fn percentiles(times: &mut [Duration]) -> String {
    if times.is_empty() {
        return "-".into();
    }
    times.sort();
    let at = |share: f64| times[((times.len() as f64 - 1.) * share).round() as usize];
    let ms = |time: Duration| format!("{:.2}", time.as_secs_f64() * 1000.);
    format!(
        "{} / {} / {} / {}",
        ms(at(0.5)),
        ms(at(0.95)),
        ms(at(0.99)),
        ms(at(1.))
    )
}

/// The picture of the window on the screen, by its id found by the PID of this process; else the frame of
/// the renderer.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    pause(cx, 300).await;
    let _ = std::fs::remove_file(file);
    let mut visible = false;
    for _ in 0..3 {
        visible = cx
            .update(|cx| {
                cx.update_window(window, |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                    window.is_visible()
                })
            })
            .unwrap_or(false);
        pause(cx, 100).await;
    }
    if let Some(id) = window_number().filter(|_| visible) {
        let taken = Command::new("screencapture")
            .args(["-x", "-o", "-l", &id])
            .arg(file)
            .status();
        let is_there = std::fs::metadata(file).is_ok_and(|meta| meta.len() > 0);
        if taken.is_ok_and(|status| status.success()) && is_there {
            println!("PICTURE {} window", file.display());
            return;
        }
    }
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

/// The number of the window of this process on the screen.
fn window_number() -> Option<String> {
    let script = format!(
        "ObjC.import('CoreGraphics');\
         var list = ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0));\
         var found = [];\
         for (var i = 0; i < list.count; i++) {{\
           var w = list.objectAtIndex(i);\
           if (w.objectForKey('kCGWindowOwnerPID').js != {pid} || w.objectForKey('kCGWindowLayer').js != 0) continue;\
           found.push(String(w.objectForKey('kCGWindowNumber').js));\
         }}\
         found.join('\\n');",
        pid = std::process::id()
    );
    let found = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", &script])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&found.stdout).into_owned();
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}
