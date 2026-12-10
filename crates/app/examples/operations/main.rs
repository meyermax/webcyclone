//! The indicator of operations in the status bar and its list, in the real window, for the report (UI-10,
//! docs/decisions/0115): one operation with a fraction, one without, three at once, the list with the button that stops
//! one. The application starts as `webcyclone_app::start` puts a project together, without activating itself: the
//! window does not take the focus, and the pictures are frames of the renderer of GPUI, drawn on purpose
//! (`Window::render_to_image`). The operations are begun in the store of the project, as the core begins them.
//!
//!   cargo run -p webcyclone-app --example operations -- <light|dark> <config> <project> <pictures>
//!
//! Pictures: `<pictures>/ui10-{fraction,going-on,three,list}-<theme>.png`, the right part of the status bar (and the
//! list above it), and `ui10-window-<theme>.png`, the whole window with the list. The process quits by itself.
//!
//!   cargo run -p webcyclone-app --example operations -- hold <seconds> <config> <project> -NSAppSleepDisabled YES
//!
//! For the measure of the rest (docs/decisions/0066): the window stays `<seconds>` with nothing running (`PHASE
//! idle`), as long with an operation whose segment goes to and fro and one whose fraction changes ten times a second
//! (`PHASE operation`), and as long after they ended (`PHASE after`); whoever runs it reads the CPU time of the process
//! with `ps` at each line.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp};
use webcyclone_app::{Application, Startup, start};
use webcyclone_core::{CoreText, OperationText, Operations, Paths};
use webcyclone_ui::SHOW_BACKGROUND_OPERATIONS;

fn main() {
    let usage = "usage: operations <light|dark> <config> <project> <pictures> | hold <seconds> <config> <project>";
    // `-NSAppSleepDisabled YES` is for the system: neither the option nor its value is ours.
    let mut args = Vec::new();
    let mut given = std::env::args().skip(1);
    while let Some(arg) = given.next() {
        if arg.starts_with("-NS") {
            given.next();
            continue;
        }
        args.push(arg);
    }
    if args.first().map(String::as_str) == Some("hold") {
        let seconds: u64 = args
            .get(1)
            .and_then(|seconds| seconds.parse().ok())
            .expect(usage);
        let (config, project) = (
            PathBuf::from(args.get(2).expect(usage)),
            PathBuf::from(args.get(3).expect(usage)),
        );
        hold(Duration::from_secs(seconds), config, project);
        return;
    }
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let (theme, config, project, out) = (
        arg(0),
        PathBuf::from(arg(1)),
        PathBuf::from(arg(2)),
        PathBuf::from(arg(3)),
    );
    std::fs::create_dir_all(&project).expect("the project");
    std::fs::create_dir_all(&config).expect("the configuration");
    std::fs::create_dir_all(&out).expect("the pictures");
    std::fs::write(project.join("notes.md"), "# Notes\n").expect("a file");
    let settings = format!("[ui]\ntheme = \"themes.{theme}\"\n");
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            pause(cx, 1500).await;
            pictures(&app, &theme, &out, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The rest of the window without operations, with two, and after them.
fn hold(phase: Duration, config: PathBuf, project: PathBuf) {
    std::fs::create_dir_all(&project).expect("the project");
    std::fs::create_dir_all(&config).expect("the configuration");
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            println!("PID {}", std::process::id());
            // What starts with a project settles first: the walks of the plugins, the first frame.
            pause(cx, 10_000).await;
            println!("PHASE idle");
            pause(cx, phase.as_millis() as u64).await;
            let operations = app.registry.operations().expect("the store of the project");
            let going_on = operations.begin(data("Indexing"));
            let measured = operations.begin(data("Fetching origin"));
            println!("PHASE operation");
            let tenths = phase.as_millis() as u64 / 100;
            for tenth in 0..tenths {
                pause(cx, 100).await;
                measured.report(None, Some((tenth % 100) as f32 / 100.));
            }
            drop((going_on, measured));
            pause(cx, 2000).await;
            println!("PHASE after");
            pause(cx, phase.as_millis() as u64).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

fn data(text: &str) -> OperationText {
    OperationText::Core(CoreText::Data(text.into()))
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    let operations: Operations = app.registry.operations().expect("the store of the project");
    let window = app.window;
    let shown = webcyclone_core::SHOWN_AFTER + webcyclone_core::TOLD_EVERY * 2;

    let fetching = operations.begin(data("Fetching origin"));
    fetching.report(Some(data("Receiving objects")), Some(0.42));
    pause(cx, shown.as_millis() as u64).await;
    picture(out, "fraction", theme, window, Part::Bar, cx).await;
    drop(fetching);
    pause(cx, 1300).await;

    let indexing = operations.begin(OperationText::Core(CoreText::LoadingPlugin {
        name: "Todo Lines".into(),
    }));
    pause(cx, shown.as_millis() as u64).await;
    picture(out, "going-on", theme, window, Part::Bar, cx).await;

    let downloading = operations.begin(OperationText::Core(CoreText::Downloading {
        download: "typescript-5.9.3.tgz".into(),
    }));
    downloading.set_stop(Some(Arc::new(|| {})));
    let fetching = operations.begin(data("Fetching origin"));
    fetching.report(Some(data("remote: Counting objects")), Some(0.8));
    pause(cx, shown.as_millis() as u64).await;
    picture(out, "three", theme, window, Part::Bar, cx).await;

    cx.update(|cx| {
        let context = cx.update_window(window, |_, window, _| {
            webcyclone_ui::commands::context_keys(window)
        });
        if let Ok(context) = context {
            app.runner.run(SHOW_BACKGROUND_OPERATIONS, &context);
        }
    });
    pause(cx, 600).await;
    picture(out, "list", theme, window, Part::List, cx).await;
    picture(out, "window", theme, window, Part::Whole, cx).await;
    drop((indexing, downloading, fetching));
}

/// Which part of the window a picture keeps.
enum Part {
    /// The right part of the status bar.
    Bar,
    /// The same with the list above it.
    List,
    Whole,
}

async fn picture(
    out: &Path,
    name: &str,
    theme: &str,
    window: AnyWindowHandle,
    part: Part,
    cx: &mut AsyncApp,
) {
    for _ in 0..4 {
        pause(cx, 150).await;
        draw(window, cx);
    }
    let file = out.join(format!("ui10-{name}-{theme}.png"));
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    let image = match frame {
        Ok(Ok(image)) => image,
        Ok(Err(error)) | Err(error) => {
            println!("NO PICTURE {}: {error}", file.display());
            return;
        }
    };
    let (width, height) = image.dimensions();
    // The scale of the screen: the status bar is 24 points high.
    let scale = (width / 1440).max(1);
    let (keep_width, keep_height) = match part {
        Part::Bar => (900 * scale, 30 * scale),
        Part::List => (900 * scale, 330 * scale),
        Part::Whole => (width, height),
    };
    let (keep_width, keep_height) = (keep_width.min(width), keep_height.min(height));
    let kept = image::imageops::crop_imm(
        &image,
        width - keep_width,
        height - keep_height,
        keep_width,
        keep_height,
    )
    .to_image();
    kept.save(&file).expect("the picture is written");
    println!("PICTURE {}", file.display());
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

fn draw(window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    });
}
