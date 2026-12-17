//! The layer of version control on the margin of the editor in the real window (GIT-1, GIT-6, AR-4,
//! docs/decisions/0054): measurements from inside the process and pictures. The application starts as
//! `webcyclone_app::start` puts a project together, without activating itself: the window does not take the
//! focus. A provider of this example gives the base and the annotations of the file; the core does not know
//! which provider it talks to.
//!
//!   cargo run --release -p webcyclone-app --example vcs_gutter -- measure <lines> <layer|plain|inline> <config> <project>
//!   cargo run --release -p webcyclone-app --example vcs_gutter -- tree <statuses> <config> <project>
//!   cargo run --release -p webcyclone-app --example vcs_gutter -- pictures <light|dark> <config> <project> <pictures>
//!   cargo run --release -p webcyclone-app --example vcs_gutter -- real <config> <repository> <pictures>
//!   cargo run -p webcyclone-app --example vcs_gutter -- inline <light|dark> <config> <project> <pictures>
//!
//! `measure`: a TypeScript file of `<lines>` lines with changes against its base every 50 lines; `layer`
//! registers the provider, `plain` does not (the same build without the layer); `inline` is `layer` with the
//! annotation after the line of the caret (UI-22), which the other two have off, with an annotation for every
//! three lines of the base, asked when the tab is shown. Typing of 300 keys in the
//! middle of the file, 30–50 ms apart: the time of the keystroke and of the frame after it; the handler of an
//! edit of the layer, the comparisons off the main thread and the time from an edit to the marks of its text;
//! then 200 frames of a scroll; then 200 keys Down, 30–50 ms apart, whose frames with `inline` draw the annotation
//! of each line of the base the caret comes to; then 100 frames with the caret on a line of the base, which show
//! the annotation after it with `inline`. A frame is drawn on purpose and timed (`Window::draw`), as the
//! probes of step 1 did; the window need not be in front.
//!
//! `tree`: the frame of the window with the project tree shown, before and after `<statuses>` statuses.
//!
//! `real`: the provider of the build (the plugin `git`) in a repository the caller made with its `src/big.ts`
//! committed and changed: what it gives the core, the marks, a picture.
//!
//! `pictures`: the window with the colors of the statuses, the bar of the changes and the annotations; then
//! with the panel of a change open. `<pictures>/vcs-gutter-<theme>.png`, `vcs-panel-<theme>.png`, by the id of
//! the window of this process (`screencapture -l`) when the window is seen; the window of an application that
//! is not active is under the others and gets no frames from the system, so then the picture is the frame of
//! the renderer of GPUI, drawn on purpose.
//!
//! `inline`: the editor with the focus, the caret on a line of the base: the annotation after the end of the line,
//! each part in its color (UI-22, docs/decisions/0146). `<pictures>/inline-blame-<theme>.png`, always the frame of
//! the renderer: no screen and no focus of the system.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, Focusable as _, Keystroke, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Point, ScrollDelta,
    ScrollEvent, point, px,
};
use webcyclone_app::{Application, Startup, start};
use webcyclone_core::{
    Paths, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Commands as _},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        text::{Position, Range},
        vcs::{Annotation, FileBase, FileState, FileStatus, VcsEvent, VcsProvider},
        vcs_handler::VcsHandler,
    },
};
use webcyclone_editor::{Changes, EditorTab, OPEN_FILE, TOGGLE_ANNOTATIONS, Timings};

const FILE: &str = "src/big.ts";
const PROVIDER: &str = "examplevcs.repository";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: vcs_gutter measure <lines> <layer|plain|inline> <config> <project> | tree <statuses> \
                 <config> <project> | pictures <light|dark> <config> <project> <pictures> | real <config> \
                 <repository> <pictures> | inline <light|dark> <config> <project> <pictures>";
    let mode = args.first().cloned().unwrap_or_else(|| panic!("{usage}"));
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    // The configuration and the project come after the arguments of the task.
    let (task, at) = match mode.as_str() {
        "measure" => {
            let lines = arg(1).parse().expect("a number of lines");
            let inline = arg(2) == "inline";
            let layer = inline || arg(2) == "layer";
            (
                Task::Measure {
                    lines,
                    layer,
                    inline,
                },
                3,
            )
        }
        "tree" => {
            let statuses = arg(1).parse().expect("a number of statuses");
            (Task::Tree { statuses }, 2)
        }
        "pictures" => {
            let out = PathBuf::from(arg(4));
            (Task::Pictures { theme: arg(1), out }, 2)
        }
        "inline" => {
            let out = PathBuf::from(arg(4));
            (Task::Inline { theme: arg(1), out }, 2)
        }
        "real" => (
            Task::Real {
                out: PathBuf::from(arg(3)),
            },
            1,
        ),
        _ => panic!("{usage}"),
    };
    let (config, project) = (PathBuf::from(arg(at)), PathBuf::from(arg(at + 1)));
    let lines = match &task {
        Task::Measure { lines, .. } => *lines,
        Task::Tree { .. } => 5_000,
        Task::Pictures { .. } | Task::Real { .. } | Task::Inline { .. } => 60,
    };
    let base = typescript(lines);
    let text = changed(&base);
    std::fs::create_dir_all(project.join("src")).expect("the project");
    std::fs::create_dir_all(&config).expect("the configuration");
    // A repository of the caller has its file already, committed and changed.
    if !matches!(task, Task::Real { .. }) {
        std::fs::write(project.join(FILE), &text).expect("the file");
    }
    let theme = match &task {
        Task::Pictures { theme, .. } | Task::Inline { theme, .. } => {
            format!("[ui]\ntheme = \"themes.{theme}\"\n")
        }
        _ => String::new(),
    };
    // The annotation after the line of the caret where it is measured or pictured, else as before it was there.
    let inline = matches!(
        task,
        Task::Measure { inline: true, .. } | Task::Inline { .. }
    );
    // The marks of inheritance would ask a language server: the layer of version control alone.
    let settings = format!(
        "{theme}[editor]\nautosave = false\ninheritance-marks = false\ninline-annotations = {inline}\n"
    );
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    if let Task::Tree { .. } = task {
        for index in 0..200 {
            let name = project.join(format!("file{index:03}.ts"));
            std::fs::write(name, "let a;\n").expect("a file");
        }
    }
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        let provider = Provider {
            base: Arc::new(base.into_bytes()),
            // Thousands of labels in a big file.
            block: match &task {
                Task::Measure { inline: true, .. } => 3,
                _ => 10,
            },
        };
        cx.spawn(async move |cx| {
            pause(cx, 500).await;
            match task {
                Task::Measure {
                    lines,
                    layer,
                    inline,
                } => measure(&app, provider, lines, layer, inline, cx).await,
                Task::Tree { statuses } => tree(&app, provider, statuses, cx).await,
                Task::Pictures { theme, out } => pictures(&app, provider, &theme, &out, cx).await,
                Task::Real { out } => real(&app, &out, cx).await,
                Task::Inline { theme, out } => {
                    inline_picture(&app, provider, &theme, &out, cx).await
                }
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

enum Task {
    Measure {
        lines: usize,
        layer: bool,
        /// The annotation after the line of the caret on.
        inline: bool,
    },
    Tree {
        statuses: usize,
    },
    Pictures {
        theme: String,
        out: PathBuf,
    },
    /// The provider of the build, `git`, in a repository the caller made.
    Real {
        out: PathBuf,
    },
    /// The annotation after the line of the caret.
    Inline {
        theme: String,
        out: PathBuf,
    },
}

/// Functions of ten lines: what a big TypeScript file looks like to the editor.
fn typescript(lines: usize) -> String {
    let mut text = String::with_capacity(lines * 32);
    for n in 0..lines.div_ceil(10) {
        text.push_str(&format!(
            "export function f{n}(a: number): number {{\n  const b = a * {n};\n  // компонент {n}\n  if (b > 10) {{\n    return b - 1;\n  }}\n  const c = `t${{b}}`;\n  return b + c.length;\n}}\n\n"
        ));
    }
    text
}

/// Every 50th line changed, and a line added and one deleted every 500 lines.
fn changed(base: &str) -> String {
    let mut text = String::with_capacity(base.len() + base.len() / 16);
    for (number, line) in base.split_inclusive('\n').enumerate() {
        match number % 500 {
            250 => continue,
            _ if number % 50 == 7 => text.push_str("  return 0; // изменено\n"),
            _ => text.push_str(line),
        }
        if number % 500 == 120 {
            text.push_str("  // added\n");
        }
    }
    text
}

/// The provider of the example: the base of [`FILE`] and an annotation for every `block` lines of it.
#[derive(Clone)]
struct Provider {
    base: Arc<Vec<u8>>,
    block: u32,
}

impl Provider {
    fn register(&self, app: &Application) {
        let provider = VcsProvider {
            id: PROVIDER.into(),
            annotation_command: None,
            diff_command: None,
            ignored: Vec::new(),
        };
        let plugin = Plugin {
            manifest: Manifest {
                id: "examplevcs".into(),
                name_key: "name".into(),
                version: "0.1.0".into(),
                api_version: "0.4.0".into(),
                contributions: vec![provider.into()],
                strings: vec![StringResource {
                    locale: "en".into(),
                    toml: "name = \"Example VCS\"\n".into(),
                }],
                implementation: None,
                main: None,
                activation: Vec::new(),
                permissions: None,
            },
            handlers: Handlers {
                vcs_handler: Some(Arc::new(self.clone())),
                command_handler: Some(Arc::new(self.clone())),
                ..Handlers::default()
            },
        };
        // One provider in a registry: this one in place of the one of the build, such as `git`.
        for entry in app.registry.all::<VcsProvider>() {
            app.registry.withdraw(entry.id).expect("withdrawn");
        }
        app.registry
            .register(plugin, TrustLevel::BuiltIn)
            .expect("the provider registers");
    }
}

impl VcsHandler for Provider {
    fn base(&self, _: String, path: String) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        let content = (path == FILE).then(|| self.base.to_vec());
        Box::pin(async move {
            Ok(content.map(|content| FileBase {
                content,
                revision: "5a1e7c9".into(),
            }))
        })
    }

    fn annotations(
        &self,
        _: String,
        _: String,
    ) -> BoxFuture<'_, Result<Vec<Annotation>, ApiError>> {
        let lines = self.base.iter().filter(|byte| **byte == b'\n').count() as u32;
        let authors = ["Ольга Кузнецова", "Max", "Anna Petrova"];
        let size = self.block;
        let annotations = (0..lines.div_ceil(size)).map(move |block| Annotation {
            lines: Range::new(
                Position::new(block * size, 0),
                Position::new((block * size + size).min(lines), 0),
            ),
            revision: format!("{:07x}", 0xabc000 + block),
            author: authors[block as usize % authors.len()].into(),
            time: 1_764_460_800 - i64::from(block) * 86_400 * 3,
            summary: format!("Change the function f{block}"),
        });
        Box::pin(std::future::ready(Ok(annotations.collect())))
    }

    fn event(&self, _: String, _: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

impl CommandHandler for Provider {
    fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

/// Opens the file and waits for its tab, and for its marks when there is a provider.
async fn open(app: &Application, layer: bool, cx: &mut AsyncApp) -> Entity<EditorTab> {
    let arguments = vec![Argument::new("path", FILE)];
    app.runner
        .execute(OPEN_FILE.into(), arguments)
        .expect("the file opens");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        pause(cx, 20).await;
        let tab = cx.update(|cx| app.tabs.read(cx).tab(FILE).cloned());
        if let Some(tab) = tab {
            let marked = cx.update(|cx| !changes(&tab, cx).read(cx).shown().is_empty());
            if marked || !layer {
                return tab;
            }
        }
        assert!(
            Instant::now() < deadline,
            "the file did not open with its marks"
        );
    }
}

fn changes(tab: &Entity<EditorTab>, cx: &App) -> Entity<Changes> {
    tab.read(cx).changes().clone()
}

/// Runs `action` in the window, then draws a frame and returns the time of the action and of the frame.
fn timed(
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
    action: impl FnOnce(&mut gpui_kit::Window, &mut App),
) -> (Duration, Duration) {
    cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            let began = Instant::now();
            action(window, cx);
            let acted = began.elapsed();
            let began = Instant::now();
            window.draw(cx).clear(cx);
            (acted, began.elapsed())
        })
    })
    .unwrap_or_default()
}

async fn measure(
    app: &Application,
    provider: Provider,
    lines: usize,
    layer: bool,
    inline: bool,
    cx: &mut AsyncApp,
) {
    if layer {
        cx.update(|_| provider.register(app));
    }
    let tab = open(app, layer, cx).await;
    let window = app.window;
    let groups = cx.update(|cx| changes(&tab, cx).read(cx).shown().len());
    let timings: Rc<RefCell<Timings>> =
        cx.update(|cx| changes(&tab, cx).update(cx, |changes, _| changes.record_timings()));
    println!(
        "{lines} lines, {}: {groups} groups, strip {:.0} px",
        match (layer, inline) {
            (_, true) => "inline",
            (true, false) => "layer",
            (false, false) => "plain",
        },
        cx.update(|cx| f32::from(tab.read(cx).strip_width()))
    );
    // The caret in the middle, the focus in the editor.
    cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            let editor = tab.read(cx).editor().clone();
            let focus = editor.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            editor.update(cx, |editor, cx| {
                let line = lines / 2;
                let offset =
                    gpui_kit::component::input::RopeExt::line_start_offset(editor.text(), line);
                editor.set_selected_range(offset..offset, cx);
            });
        })
    })
    .expect("the window");
    pause(cx, 300).await;
    if inline {
        // The annotations were asked when the tab was shown; the line of the caret has its own.
        pause(cx, 1000).await;
        let shown = cx.update(|cx| changes(&tab, cx).read(cx).inline_annotation());
        println!(
            "annotation of the line of the caret: {:?}",
            shown.map(|(line, label)| (line, label.inline))
        );
    }
    {
        let mut timings = timings.borrow_mut();
        *timings = Timings::default();
    }
    let typed = "const значение = compute(42, \"текст\");\n";
    let (mut handled, mut frames) = (Vec::new(), Vec::new());
    for (index, character) in typed.chars().cycle().take(300).enumerate() {
        pause(cx, 30 + (index as u64 * 7) % 20).await;
        let (keystroke, frame) = timed(window, cx, move |window, cx| {
            window.dispatch_keystroke(key(character), cx);
        });
        handled.push(keystroke);
        frames.push(frame);
    }
    pause(cx, 1000).await;
    let (mut on_edit, mut comparisons, mut lag) = {
        let timings = timings.borrow();
        (
            timings.on_edit.clone(),
            timings.comparisons.clone(),
            timings.lag.clone(),
        )
    };
    println!(
        "typing 300 keys: keystroke ms {}",
        percentiles(&mut handled)
    );
    println!("typing 300 keys: frame ms {}", percentiles(&mut frames));
    if layer {
        println!("handler of an edit ms {}", percentiles(&mut on_edit));
        println!(
            "comparisons off the main thread ({}) ms {}",
            comparisons.len(),
            percentiles(&mut comparisons)
        );
        println!("from an edit to its marks ms {}", percentiles(&mut lag));
    }
    // The scroll: 200 frames of 37 px, from the top.
    cx.update(|cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| {
            editor.set_scroll_offset(point(px(0.), px(0.)), cx)
        });
    });
    pause(cx, 200).await;
    let center = cx
        .update(|cx| {
            cx.update_window(window, |_, window, _| {
                let size = window.bounds().size;
                point(size.width * 0.6, size.height / 2.)
            })
        })
        .unwrap_or_default();
    let mut scrolled = Vec::new();
    for _ in 0..200 {
        let (_, frame) = timed(window, cx, move |window, cx| {
            scroll(window, cx, center, px(37.))
        });
        scrolled.push(frame);
        pause(cx, 5).await;
    }
    println!(
        "scroll 200 frames by 37 px: frame ms {}",
        percentiles(&mut scrolled)
    );
    let drawn = cx.update(|cx| tab.read(cx).gutter_drawn().bars.len());
    println!("bars on the screen at the end: {drawn}");
    // The arrows walk the lines of the base: the text after the line the caret left goes with each key, and with
    // `inline` the one of the line it came to is drawn in the same frame.
    cx.update(|cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| {
            let offset = gpui_kit::component::input::RopeExt::line_start_offset(editor.text(), 100);
            editor.set_selected_range(offset..offset, cx);
        });
    });
    pause(cx, 200).await;
    let (mut walked, mut walked_frames, mut annotated) = (Vec::new(), Vec::new(), 0);
    for index in 0..200 {
        pause(cx, 30 + (index as u64 * 7) % 20).await;
        let (keystroke, frame) = timed(window, cx, move |window, cx| {
            window.dispatch_keystroke(Keystroke::parse("down").expect("a key"), cx);
        });
        walked.push(keystroke);
        walked_frames.push(frame);
        if cx.update(|cx| tab.read(cx).gutter_drawn().inline.is_some()) {
            annotated += 1;
        }
    }
    println!("200 keys Down: keystroke ms {}", percentiles(&mut walked));
    println!(
        "200 keys Down: frame ms {}",
        percentiles(&mut walked_frames)
    );
    println!("200 keys Down: frames with the annotation after the line of the caret {annotated}");
    // The caret stays: with `inline`, the frames have the annotation after its line.
    pause(cx, 500).await;
    let mut still = Vec::new();
    for _ in 0..100 {
        let (_, frame) = timed(window, cx, |window, _| window.refresh());
        still.push(frame);
    }
    let shown = cx.update(|cx| tab.read(cx).gutter_drawn().inline.is_some());
    println!(
        "100 frames, the caret still, annotation after its line {shown}: frame ms {}",
        percentiles(&mut still)
    );
}

/// The annotation after the line of the caret (UI-22), in a frame of the renderer.
async fn inline_picture(
    app: &Application,
    provider: Provider,
    theme: &str,
    out: &Path,
    cx: &mut AsyncApp,
) {
    cx.update(|_| provider.register(app));
    let tab = open(app, true, cx).await;
    let window = app.window;
    cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            let editor = tab.read(cx).editor().clone();
            let focus = editor.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            editor.update(cx, |editor, cx| {
                let text = editor.text();
                let line = 12;
                let end = gpui_kit::component::input::RopeExt::line_end_offset(text, line);
                editor.set_selected_range(end..end, cx);
            });
        })
    })
    .expect("the window");
    pause(cx, 700).await;
    let file = out.join(format!("inline-blame-{theme}.png"));
    let _ = std::fs::remove_file(&file);
    let frame = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.render_to_image()
        })
    });
    let shown = cx.update(|cx| tab.read(cx).gutter_drawn().inline);
    println!("annotation: {shown:?}");
    match frame {
        Ok(Ok(image)) => {
            image.save(&file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

async fn tree(app: &Application, provider: Provider, statuses: usize, cx: &mut AsyncApp) {
    cx.update(|_| provider.register(app));
    let window = app.window;
    pause(cx, 500).await;
    let frames = |cx: &mut AsyncApp| {
        let mut times = Vec::new();
        for _ in 0..100 {
            let (_, frame) = timed(window, cx, |window, _| window.refresh());
            times.push(frame);
        }
        times
    };
    let mut before = frames(cx);
    let snapshot: Vec<FileStatus> = (0..statuses)
        .map(|index| FileStatus {
            path: match index % 100 {
                0..50 => format!("file{:03}.ts", index % 200),
                _ => format!("src/deep/d{}/f{index}.ts", index % 97),
            },
            state: match index % 3 {
                0 => FileState::Modified,
                1 => FileState::Added,
                _ => FileState::Untracked,
            },
        })
        .collect();
    let began = Instant::now();
    app.services
        .vcs
        .set_statuses(PROVIDER, snapshot)
        .expect("the statuses are taken");
    let set = began.elapsed();
    pause(cx, 300).await;
    let mut after = frames(cx);
    println!(
        "set-statuses of {statuses}: {:.2} ms",
        set.as_secs_f64() * 1000.
    );
    println!(
        "frame of the window with the tree, no statuses: ms {}",
        percentiles(&mut before)
    );
    println!(
        "frame of the window with the tree, {statuses} statuses: ms {}",
        percentiles(&mut after)
    );
}

async fn pictures(
    app: &Application,
    provider: Provider,
    theme: &str,
    out: &Path,
    cx: &mut AsyncApp,
) {
    cx.update(|_| provider.register(app));
    let statuses = vec![
        FileStatus {
            path: FILE.into(),
            state: FileState::Modified,
        },
        FileStatus {
            path: "src/new.ts".into(),
            state: FileState::Added,
        },
        FileStatus {
            path: "notes.md".into(),
            state: FileState::Untracked,
        },
        FileStatus {
            path: "node_modules".into(),
            state: FileState::Ignored,
        },
    ];
    let project = cx.update(|_| app.paths.root().to_owned());
    std::fs::write(project.join("src/new.ts"), "export const n = 1;\n").expect("a file");
    std::fs::write(project.join("notes.md"), "# Notes\n").expect("a file");
    std::fs::create_dir_all(project.join("node_modules")).expect("a directory");
    for name in ["src/new.ts", "notes.md", "node_modules"] {
        app.watcher.saw(&project.join(name), true);
    }
    app.services
        .vcs
        .set_statuses(PROVIDER, statuses)
        .expect("the statuses are taken");
    let tab = open(app, true, cx).await;
    app.runner
        .execute(TOGGLE_ANNOTATIONS.into(), Vec::new())
        .expect("the annotations");
    pause(cx, 500).await;
    // The tree shows what is in `src`.
    let window = app.window;
    picture(&out.join(format!("vcs-gutter-{theme}.png")), window, cx).await;
    // The panel of the first change on the screen, by a click on its bar.
    let bar = cx.update(|cx| {
        let drawn = tab.read(cx).gutter_drawn();
        drawn.bars.first().map(|bar| bar.bounds.center())
    });
    if let Some(bar) = bar {
        cx.update(|cx| {
            let _ = cx.update_window(window, |_, window, cx| click(window, cx, bar));
        });
        pause(cx, 300).await;
        picture(&out.join(format!("vcs-panel-{theme}.png")), window, cx).await;
    }
}

/// With the provider of the build: the statuses of the tree and the tab, the marks of the changes.
async fn real(app: &Application, out: &Path, cx: &mut AsyncApp) {
    let tab = open(app, true, cx).await;
    let shown = cx.update(|cx| changes(&tab, cx).read(cx).shown());
    let providers = cx.update(|_| app.registry.all::<VcsProvider>());
    let provider = providers.first().map(|entry| entry.value.id.clone());
    println!("provider: {provider:?}");
    println!("changes: {shown:?}");
    // The statuses come from a task of the provider.
    let deadline = Instant::now() + Duration::from_secs(30);
    while cx.update(|cx| tab.read(cx).vcs_state(cx)).is_none() && Instant::now() < deadline {
        pause(cx, 50).await;
    }
    println!(
        "state of the tab: {:?}",
        cx.update(|cx| tab.read(cx).vcs_state(cx))
    );
    let statuses = app.services.vcs.statuses();
    println!(
        "statuses: {}, src: {:?}",
        statuses.len(),
        statuses.of("src")
    );
    picture(&out.join("vcs-git-light.png"), app.window, cx).await;
}

fn key(character: char) -> Keystroke {
    let (key, key_char) = match character {
        '\n' => ("enter".to_owned(), None),
        ' ' => ("space".to_owned(), Some(" ".to_owned())),
        other => (other.to_lowercase().to_string(), Some(other.to_string())),
    };
    Keystroke {
        modifiers: Modifiers::default(),
        key,
        key_char,
    }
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

fn click(window: &mut gpui_kit::Window, cx: &mut App, at: Point<gpui_kit::Pixels>) {
    let modifiers = Modifiers::default();
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            pressed_button: None,
            modifiers,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers,
            click_count: 1,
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
    // The frames of now, also when the system does not ask the window for them: it is not in front. The
    // first frame of the annotations measures them, the next one has the column.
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
