//! The terminal in a real window of the application (step 9 of stage 3, docs/decisions/0055): the measures of
//! AR-4 from inside the process, as the probes of step 1 took them, and the pictures of the window.
//!
//!   cargo run --release -p webcyclone-app --example terminal -- measure <work>
//!   cargo run -p webcyclone-app --example terminal -- picture <work> <file.png>
//!
//! `<work>` is an empty directory: the project, the configuration (its `settings.toml` chooses the theme of a
//! picture) and the home of the shells go there. The application starts as the tests start it (`start`), not
//! as `webcyclone` does: it does not make itself the active application, so the window does not take the focus
//! of the user. The frames are drawn by `Window::draw` here, not by the screen: they need no focus either.
//!
//! A process of an application that is not active is put to sleep by the system (App Nap): its main thread
//! does not run for hundreds of milliseconds, seconds under load, also without any stream. The measures of
//! typing are taken with it off: `… measure <work> -NSAppSleepDisabled YES` (an argument of the defaults of
//! the process, no code). `MEASURE_PHASES=yes,cat` runs some phases only; each says `PHASE <name> <pid>` for
//! `/usr/bin/sample`, and every keystroke over 50 ms is told with the time its main thread ran on a processor
//! (docs/plans/stage-3/report-step-9.md, «Простои при потоке: причина»).
//!
//! The shell is the one of the user (`SHELL`) with the home and `ZDOTDIR` of `<work>`: it reads and writes no
//! file of the user (`~/.zshrc`, `~/.zsh_history`). A stream comes from a run of the terminal for other plugins
//! (`terminals.run`), `yes` or `cat` of a file of 100 MB, with no shell at all.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, AsyncApp, Entity, EntityInputHandler as _, component::Theme,
    px,
};
use webcyclone_app::{Application, RegisteredViews, Startup, register_builtin_views, start};
use webcyclone_builtin_terminal::views::TerminalWindow;
use webcyclone_core::{
    Paths, Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        commands::{Argument, Commands as _},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        processes::{
            EnvironmentVariable, ForegroundGroup, ProcessCommand, ProcessOutput, Processes,
            TerminalSize,
        },
    },
};

/// The services of the project, for the runs of the stream.
static HOST: OnceLock<Host> = OnceLock::new();

/// The home of the shells, set before the application starts.
static HOME: OnceLock<PathBuf> = OnceLock::new();

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: terminal measure <work> | terminal picture <work> <file.png>";
    let mode = args.next().expect(usage);
    let work = PathBuf::from(args.next().expect(usage));
    let picture = args.next().map(PathBuf::from);
    let project = work.join("project");
    let config = work.join("config");
    let home = work.join("home");
    for directory in [&project, &config, &home] {
        std::fs::create_dir_all(directory).expect("the directories of the work");
    }
    // The prompt of the pictures: the directory and nothing of the user.
    std::fs::write(home.join(".zshrc"), "PROMPT='%1~ %# '\nunset HISTFILE\n").expect(".zshrc");
    let _ = HOME.set(home);
    std::fs::create_dir_all(project.join("src")).expect("src");
    let program: String = (0..5000)
        .map(|i| format!("export function name{i}(argument: string): number {{ return argument.length + {i}; }}\n"))
        .collect();
    std::fs::write(project.join("src/main.ts"), program).expect("main.ts");
    let startup = Startup {
        paths: Ok(Paths::new(&config)),
        register_plugins: with_host,
        register_plugins_with_views: with_isolated_shells,
        watch_the_disk: false,
        ..Startup::new(project.clone())
    };
    webcyclone_app::gpui_application().run(move |cx| {
        let app = start(startup, |_| {}, cx).expect("the application starts");
        cx.spawn(async move |cx| {
            match mode.as_str() {
                "measure" => measure(&app, &work, cx).await,
                _ => take_picture(&app, picture.as_deref().expect(usage), cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The built-in plugins and one that keeps the services of the project for the runs.
fn with_host(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let _ = HOST.set(host.clone());
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    let keeper = Plugin {
        manifest: Manifest {
            id: "measure".into(),
            name_key: "title".into(),
            version: "0.1.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions: Vec::new(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Measure\"".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers::default(),
    };
    errors.extend(registry.register(keeper, TrustLevel::BuiltIn).err());
    errors
}

/// The shell of the user with the home of the work.
struct IsolatedShells(Arc<dyn Processes>);

impl Processes for IsolatedShells {
    fn start(
        &self,
        process: String,
        mut command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        let home = HOME.get().expect("the home").display().to_string();
        command.environment.extend([
            EnvironmentVariable::set("HOME", &home),
            EnvironmentVariable::set("ZDOTDIR", &home),
        ]);
        self.0.start(process, command)
    }
    fn write(&self, process: u32, data: Vec<u8>) -> Result<(), ApiError> {
        self.0.write(process, data)
    }
    fn close_input(&self, process: u32) -> Result<(), ApiError> {
        self.0.close_input(process)
    }
    fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        self.0.read(process)
    }
    fn kill(&self, process: u32) -> Result<(), ApiError> {
        self.0.kill(process)
    }
    fn finish_before_leaving(
        &self,
        process: u32,
        doing: webcyclone_core::api::texts::Message,
    ) -> Result<(), ApiError> {
        self.0.finish_before_leaving(process, doing)
    }
    fn resize(&self, process: u32, size: TerminalSize) -> Result<(), ApiError> {
        self.0.resize(process, size)
    }
    fn foreground(&self, process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        self.0.foreground(process)
    }
}

fn with_isolated_shells(registry: &Registry, host: &Host) -> RegisteredViews {
    let host = Host {
        processes: Arc::new(IsolatedShells(host.processes.clone())),
        ..host.clone()
    };
    register_builtin_views(registry, &host)
}

async fn pause(cx: &mut AsyncApp, milliseconds: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(milliseconds))
        .await;
}

fn terminal(app: &Application, cx: &mut AsyncApp) -> Option<Entity<TerminalWindow>> {
    cx.update(|cx| {
        let panel = app
            .main_window
            .read(cx)
            .tool_window("terminal.window", cx)?;
        let view = panel.read(cx).native_view()?.view().clone();
        view.downcast().ok()
    })
}

fn execute(app: &Application, command: &str, args: Vec<Argument>) {
    let _ = app.runner.execute(command.into(), args);
}

/// Waits until the screen of the tab in front has `text`.
async fn wait_for_screen(app: &Application, text: &str, cx: &mut AsyncApp) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let screen =
            terminal(app, cx).map(|view| cx.update(|cx| view.read(cx).active_tab().cloned_text()));
        let screen = screen.unwrap_or_default();
        if screen.contains(text) || Instant::now() > deadline {
            return screen;
        }
        pause(cx, 50).await;
    }
}

trait Text {
    fn cloned_text(self) -> String;
}

impl Text for Option<&webcyclone_builtin_terminal::views::Tab> {
    fn cloned_text(self) -> String {
        self.and_then(|tab| tab.session.snapshot())
            .map(|snapshot| snapshot.text())
            .unwrap_or_default()
    }
}

/// A screen of `columns` × `lines` with a color of its own in every cell, different for every `seed`.
fn colored_screen(columns: usize, lines: usize, seed: u64) -> Vec<u8> {
    let mut bytes = b"\x1b[H".to_vec();
    let mut value = seed;
    for line in 0..lines {
        for _ in 0..columns {
            value = value
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let (r, g, b) = (
                (value >> 16) as u8,
                (value >> 24) as u8,
                (value >> 32) as u8,
            );
            let c = char::from(b'a' + (value >> 40) as u8 % 26);
            bytes.extend(format!("\x1b[38;2;{r};{g};{b}m{c}").into_bytes());
        }
        if line + 1 < lines {
            bytes.extend(b"\r\n");
        }
    }
    bytes.extend(b"\x1b[0m");
    bytes
}

fn percentiles(name: &str, values: &mut [Duration]) -> String {
    values.sort();
    let at = |p: f64| {
        let index = ((values.len() as f64 - 1.) * p).round() as usize;
        values
            .get(index)
            .map_or(0., |value| value.as_secs_f64() * 1000.)
    };
    let max = values
        .last()
        .map_or(0., |value| value.as_secs_f64() * 1000.);
    format!(
        "{name}: n {}, p50 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
        values.len(),
        at(0.5),
        at(0.99),
        max
    )
}

fn load() -> String {
    let output = Command::new("/usr/sbin/sysctl")
        .args(["-n", "vm.loadavg"])
        .output();
    let text = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    text.unwrap_or_default().trim().to_owned()
}

fn front(app: &Application) -> AnyWindowHandle {
    app.window
}

/// Draws the whole window once, as a frame does, and says how long it took.
fn draw(app: &Application, cx: &mut AsyncApp) -> Duration {
    let window = front(app);
    cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            let began = Instant::now();
            window.draw(cx).clear(cx);
            began.elapsed()
        })
        .unwrap_or_default()
    })
}

async fn measure(app: &Application, work: &Path, cx: &mut AsyncApp) {
    app.trust.set(true);
    execute(
        app,
        "editor.open-file",
        vec![
            Argument::new("path", "src/main.ts"),
            Argument::new("line", 2500i64),
        ],
    );
    pause(cx, 1500).await;
    let window = front(app);
    let size = cx.update(|cx| {
        cx.update_window(window, |_, window, _| window.viewport_size())
            .unwrap_or_default()
    });
    println!("window {size:?}, load {}", load());

    // `MEASURE_PHASES=yes,none` runs these only: the frames are `frames`. Each phase of typing says
    // `PHASE <name> <pid>` first, so that `/usr/bin/sample` can look at this process while it types.
    let phases = std::env::var("MEASURE_PHASES").ok();
    let wanted = |phase: &str| {
        phases
            .as_deref()
            .is_none_or(|phases| phases.split(',').any(|wanted| wanted == phase))
    };
    // The frame of the grid: every frame a new screen with a color in every cell.
    let sizes = [(200usize, 50usize, 9f32, 30), (300, 100, 5.5, 30)];
    for (columns, lines, font_size, stretch) in sizes.into_iter().filter(|_| wanted("frames")) {
        set_font(font_size, cx);
        execute(app, "terminal.toggle", Vec::new());
        pause(cx, 1000).await;
        for _ in 0..stretch {
            execute(app, "ui.stretch-tool-window", Vec::new());
        }
        pause(cx, 300).await;
        let _ = draw(app, cx);
        let Some(view) = terminal(app, cx) else {
            println!("no terminal");
            return;
        };
        let grid = cx.update(|cx| view.read(cx).size);
        println!(
            "frame: asked {columns}x{lines}, grid {}x{}, font {font_size}, load {}",
            grid.columns,
            grid.lines,
            load()
        );
        let mut draws = Vec::new();
        let mut prepares = Vec::new();
        let mut paints = Vec::new();
        for frame in 0..155u64 {
            let bytes = colored_screen(grid.columns, grid.lines, frame + 1);
            cx.update(|cx| {
                if let Some(tab) = view.read(cx).active_tab() {
                    tab.session.feed(&bytes);
                }
                // As the task of the view does when the model says it changed.
                view.update(cx, |_, cx| cx.notify());
            });
            let drawn = draw(app, cx);
            let last = cx.update(|cx| view.read(cx).frames.last().copied());
            if frame >= 5 {
                draws.push(drawn);
                if let Some(last) = last {
                    prepares.push(last.prepare);
                    paints.push(last.paint);
                }
            }
        }
        println!("  {}", percentiles("Window::draw", &mut draws));
        println!("  {}", percentiles("grid: copy + prepare", &mut prepares));
        println!("  {}", percentiles("grid: paint", &mut paints));
        execute(app, "terminal.toggle", Vec::new());
        pause(cx, 300).await;
    }
    set_font(12., cx);

    // Typing in the editor: no stream, `yes`, `cat` of 100 MB.
    let file = work.join("big.txt");
    let line = "0123456789 \x1b[31mred\x1b[0m the quick brown fox jumps over the lazy dog, again and again and again\n";
    let big: String = line.repeat(100 * 1024 * 1024 / line.len());
    std::fs::write(&file, big).expect("the file of the stream");
    let host = HOST.get().expect("the host").clone();
    // `…-hidden`: the window of the terminal hidden while the editor is typed into, so the editor has the
    // whole height; `load-hidden`: no stream, three `yes > /dev/null` outside of the application instead.
    let streams = [
        "none",
        "yes",
        "yes-hidden",
        "cat",
        "none-hidden",
        "load-hidden",
        "none-again",
    ];
    for stream in streams.into_iter().filter(|stream| wanted(stream)) {
        execute(app, "terminal.toggle", Vec::new());
        pause(cx, 500).await;
        let run = match stream {
            "yes" | "yes-hidden" => Some(ProcessCommand::new("/usr/bin/yes", Vec::<String>::new())),
            "cat" => Some(ProcessCommand::new(
                "/bin/cat",
                [file.display().to_string()],
            )),
            _ => None,
        };
        let mut number = None;
        if let Some(command) = run {
            let terminals = host.terminals.clone();
            let started = cx
                .background_spawn(async move { terminals.run(stream.into(), command).await })
                .await;
            number = started.ok();
            pause(cx, 300).await;
        }
        if stream.ends_with("-hidden") {
            // The stream goes on in a tab of a window that is not drawn.
            execute(app, "terminal.toggle", Vec::new());
            pause(cx, 300).await;
        }
        let hogs: Vec<std::process::Child> = match stream {
            "load-hidden" => (0..3)
                .filter_map(|_| {
                    Command::new("/usr/bin/yes")
                        .stdout(std::process::Stdio::null())
                        .spawn()
                        .ok()
                })
                .collect(),
            _ => Vec::new(),
        };
        {
            use std::io::Write as _;
            println!("PHASE {stream} {}", std::process::id());
            let _ = std::io::stdout().flush();
        }
        let typed = type_in_the_editor(app, 250, cx).await;
        let ages = terminal(app, cx).map(|view| {
            cx.update(|cx| {
                view.read(cx)
                    .frames
                    .iter()
                    .map(|frame| frame.age)
                    .collect::<Vec<_>>()
            })
        });
        let mut ages = ages.unwrap_or_default();
        let stale = ages.iter().filter(|age| !age.is_zero()).count();
        println!("typing with {stream}: load {}", load());
        for (name, mut values) in typed {
            println!("  {}", percentiles(name, &mut values));
        }
        println!(
            "  frames whose copy was the last one: {stale} of {}",
            ages.len()
        );
        ages.retain(|age| !age.is_zero());
        println!("  {}", percentiles("age of that copy", &mut ages));
        if let Some(number) = number {
            let _ = host.terminals.stop(number);
        }
        for mut child in hogs {
            let _ = child.kill();
            let _ = child.wait();
        }
        execute(app, "editor.focus-editor", Vec::new());
        execute(app, "ui.focus-editor", Vec::new());
        pause(cx, 500).await;
    }
    let _ = std::fs::remove_file(&file);
}

/// The time the calling thread ran on a processor.
fn thread_cpu() -> Duration {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

fn set_font(size: f32, cx: &mut AsyncApp) {
    cx.update(|cx| {
        Theme::global_mut(cx).mono_font_size = px(size);
        cx.refresh_windows();
    });
}

type Measured = Vec<(&'static str, Vec<Duration>)>;

/// 250 keystrokes into the editor, 30–50 ms apart, as the stage 2 measure: the wait of the main thread, the
/// handling (the text the system gives the editor, `replace_text_in_range`), the frame (`Window::draw`).
async fn type_in_the_editor(app: &Application, count: usize, cx: &mut AsyncApp) -> Measured {
    let window = front(app);
    let editor = cx.update(|cx| {
        let tab = app.tabs.read(cx).tab("src/main.ts")?.clone();
        Some(tab.read(cx).editor().clone())
    });
    let Some(editor) = editor else {
        println!("no editor");
        return Vec::new();
    };
    if let Some(view) = terminal(app, cx) {
        cx.update(|cx| view.update(cx, |view, _| view.frames.clear()));
    }
    let (mut waits, mut handles, mut draws, mut sums) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // Of the keystrokes whose handling and frame took more than 50 ms: the time on the wall and the time the
    // main thread ran on a processor.
    let (mut stalled_wall, mut stalled_cpu) = (Vec::new(), Vec::new());
    let text: Vec<char> = "const value = compute(input, 'строка');\n"
        .chars()
        .collect();
    let mut seed = 7u64;
    for index in 0..count {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let delay = 30 + (seed >> 33) % 21;
        let sent = cx
            .background_spawn(async move {
                std::thread::sleep(Duration::from_millis(delay));
                Instant::now()
            })
            .await;
        let character = text[index % text.len()].to_string();
        let measured = cx.update(|cx| {
            cx.update_window(window, |_, window, cx| {
                let began = Instant::now();
                let cpu = thread_cpu();
                editor.update(cx, |editor, cx| {
                    editor.replace_text_in_range(None, &character, window, cx);
                });
                let handled = began.elapsed();
                let drawing = Instant::now();
                window.draw(cx).clear(cx);
                let ran = thread_cpu().saturating_sub(cpu);
                (began.duration_since(sent), handled, drawing.elapsed(), ran)
            })
        });
        if let Ok((wait, handle, draw, ran)) = measured {
            if handle + draw > Duration::from_millis(50) {
                stalled_wall.push(handle + draw);
                stalled_cpu.push(ran);
            }
            waits.push(wait);
            handles.push(handle);
            draws.push(draw);
            sums.push(wait + handle + draw);
        }
    }
    vec![
        ("keystroke: wait + handle + draw", sums),
        ("  wait for the main thread", waits),
        ("  handle", handles),
        ("  draw", draws),
        ("stalls over 50 ms: on the wall", stalled_wall),
        ("  the same: the main thread on a processor", stalled_cpu),
    ]
}

async fn take_picture(app: &Application, file: &Path, cx: &mut AsyncApp) {
    execute(
        app,
        "editor.open-file",
        vec![Argument::new("path", "src/main.ts")],
    );
    pause(cx, 800).await;
    execute(app, "terminal.toggle", Vec::new());
    for _ in 0..8 {
        execute(app, "ui.stretch-tool-window", Vec::new());
    }
    let _ = wait_for_screen(app, "%", cx).await;
    execute(app, "terminal.new-tab", Vec::new());
    // zsh lets go of what was typed before its prompt: the commands wait for it.
    pause(cx, 1500).await;
    let _ = wait_for_screen(app, "%", cx).await;
    pause(cx, 500).await;
    let Some(view) = terminal(app, cx) else {
        println!("NO PICTURE: no terminal");
        return;
    };
    // The window is not active and gets no frames of the screen: one frame lays the grid out at the size of
    // the panel before the commands, as the frames of an active window do.
    let _ = draw(app, cx);
    pause(cx, 300).await;
    let typed = "printf '\\e[31mred \\e[32mgreen \\e[34mblue \\e[1;33mbold\\e[0m \\e[7m inverse \\e[0m\\n'; \
                 echo 'src/main.ts(2,5): error TS2322: Type string is not assignable'; echo 'see https://example.org/docs'; ls\r";
    cx.update(|cx| {
        if let Some(tab) = view.read(cx).active_tab() {
            let _ = tab.session.write(typed.as_bytes().to_vec());
        }
    });
    let screen = wait_for_screen(app, "src\n", cx).await;
    // The path of the error under the pointer with Cmd.
    let line = screen
        .lines()
        .position(|line| line.starts_with("src/main.ts(2,5)"));
    if let Some(line) = line {
        cx.update(|cx| view.update(cx, |view, cx| view.point_with_cmd(line, 4, cx)));
    }
    pause(cx, 1000).await;
    let underlined = cx.update(|cx| view.read(cx).underlined().map(<[_]>::to_vec));
    println!("LINE {line:?} UNDERLINED {underlined:?}");
    let _ = draw(app, cx);
    pause(cx, 300).await;
    let _ = std::fs::remove_file(file);
    // The picture of the screen by the PID of the process (`screencapture -l`) is the last frame the system
    // got: a window of an application that is not active and is under other windows gets none, so it shows
    // the window as it opened. The frame of the renderer of GPUI is the scene of now, without the screen.
    if let Some(id) = window_number() {
        let screen = file.with_extension("screen.png");
        let taken = Command::new("screencapture")
            .args(["-x", "-o", "-l", &id])
            .arg(&screen)
            .status();
        if taken.is_ok_and(|status| status.success()) {
            println!("PICTURE {} window", screen.display());
        }
    }
    let window = front(app);
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

/// The number of the window of this process on the screen, by `CGWindowListCopyWindowInfo`.
fn window_number() -> Option<String> {
    let script = format!(
        "ObjC.import('CoreGraphics');\
         var list = ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionAll, 0));\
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
        .find(|line| !line.trim().is_empty())
        .map(str::to_owned)
}
