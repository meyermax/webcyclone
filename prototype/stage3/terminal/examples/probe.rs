//! The terminal in a real window of GPUI. Input is events made inside this process; nothing goes through
//! the system. The process quits by itself.
//!
//!   probe frame <columns> <lines> <font> <frames> <pattern: words|cells> <renderer: glyphs|lines>
//!   probe stream <A|B> <keystrokes> <command…>     typing in the editor while the terminal runs a command
//!   probe idle <seconds>                           CPU with the blinking cursor, start of the shell
//!   probe scenario <project> <screenshots> [A|B]   the checks of RUN-1 and RUN-3 with screenshots
//!   probe close <A|B>                              which processes outlive a closed tab

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Line},
    term::TermMode,
    vte::ansi::{Processor, StdSyncHandler},
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Focusable as _,
    IntoElement, KeyBinding, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, PlatformInput, Render, ScrollDelta, ScrollEvent, Styled as _,
    Window, WindowBounds, WindowOptions, actions, application,
    assets::Assets,
    component::input::{Editor, EditorState},
    div, point, px, size,
};
use webcyclone_stage3_terminal_probe::{
    links::Target,
    pty,
    session::{Session, Size, Start, Variant},
    view::{FrameStat, LockPolicy, Renderer, TerminalView},
};

actions!(probe, [MatchBrace]);

struct Root {
    editor: Option<Entity<EditorState>>,
    terminal: Entity<TerminalView>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row = div().flex().flex_row().size_full();
        let row = match &self.editor {
            Some(editor) => row.child(
                div()
                    .w(px(560.))
                    .h_full()
                    .child(Editor::new(editor).size_full()),
            ),
            None => row,
        };
        row.child(div().flex_1().h_full().child(self.terminal.clone()))
    }
}

/// Global state of the probe.
#[derive(Default)]
struct Probe {
    /// The terminal that has the keyboard: the interceptor gives it every key that is not reserved.
    terminal: Option<Entity<TerminalView>>,
    intercept: bool,
    braces: usize,
}

impl gpui_kit::Global for Probe {}

/// Keys the IDE keeps over the terminal (the rule of the report). Everything else goes to the shell.
fn reserved(keystroke: &Keystroke) -> bool {
    let m = &keystroke.modifiers;
    // Cmd is never sent to a shell on macOS: the terminal view keeps Cmd+C, Cmd+V for itself.
    if m.platform {
        return !matches!(keystroke.key.as_str(), "c" | "v");
    }
    matches!(
        (m.control, m.alt, m.shift, keystroke.key.as_str()),
        (false, true, false, "f12") // toggle the terminal, back to the editor
            | (false, false, true, "escape") // hide the tool window, focus to the editor
            | (true, false, _, "tab") // the switcher
    )
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // What the shell of the probe must not get from the process that started it.
    for name in [
        "TMUX",
        "TMUX_PANE",
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
        "TERM_SESSION_ID",
    ] {
        // SAFETY: before any thread.
        unsafe { std::env::remove_var(name) };
    }
    application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.set_global(Probe {
            intercept: true,
            ..Probe::default()
        });
        cx.bind_keys([KeyBinding::new("ctrl-m", MatchBrace, None)]);
        cx.on_action(|_: &MatchBrace, cx| cx.global_mut::<Probe>().braces += 1);
        cx.intercept_keystrokes(|event, window, cx| {
            let probe = cx.global::<Probe>();
            if !probe.intercept {
                return;
            }
            let Some(terminal) = probe.terminal.clone() else {
                return;
            };
            if !terminal.read(cx).focus_handle(cx).is_focused(window) || reserved(&event.keystroke)
            {
                return;
            }
            let keystroke = event.keystroke.clone();
            let taken = terminal.update(cx, |view, cx| view.key(&keystroke, cx));
            if taken {
                cx.stop_propagation();
            }
        })
        .detach();
        // A run that hangs ends by itself: the owner works at this machine.
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_secs(150))
                .await;
            println!("watchdog: 150 s, quitting");
            cx.update(|cx| cx.quit());
        })
        .detach();
        let mode = arguments.first().cloned().unwrap_or_default();
        let rest = arguments[1.min(arguments.len())..].to_vec();
        cx.spawn(async move |cx| {
            match mode.as_str() {
                "frame" => frame(rest, cx).await,
                "stream" => stream(rest, cx).await,
                "idle" => idle(rest, cx).await,
                "scenario" => scenario(rest, cx).await,
                "close" => close(rest, cx).await,
                "abandon" => abandon(rest, cx).await,
                other => println!("unknown mode {other:?}"),
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

// ---------------------------------------------------------------------------------------------- common

fn environment(project: &Path) -> Vec<(String, String)> {
    let empty = project.join(".probe-shell");
    let _ = std::fs::create_dir_all(&empty);
    vec![
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        // The owner's own files of zsh are not read: the shell must not write its history into the home
        // directory (the rules of the probe). The system ones are.
        ("ZDOTDIR".into(), empty.display().to_string()),
        ("SHELL_SESSIONS_DISABLE".into(), "1".into()),
        ("HTOPRC".into(), empty.join("htoprc").display().to_string()),
        ("LESSHISTFILE".into(), "-".into()),
    ]
}

fn shell_start(variant: Variant, project: &Path, size: Size, scrollback: usize) -> Start {
    let shell = pty::user_shell();
    let name = shell
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Start {
        variant,
        // Variant A cannot set argv[0]: `-l` makes the login shell of zsh, bash and fish.
        arguments: if variant == Variant::A {
            vec!["-l".into()]
        } else {
            vec![]
        },
        arg0: Some(format!("-{name}")),
        program: shell,
        directory: project.to_owned(),
        environment: environment(project),
        size,
        scrollback,
    }
}

fn command_start(variant: Variant, command: &str, directory: &Path, size: Size) -> Start {
    Start {
        variant,
        program: "/bin/sh".into(),
        arguments: vec!["-c".into(), command.into()],
        arg0: None,
        directory: directory.to_owned(),
        environment: vec![("TERM".into(), "xterm-256color".into())],
        size,
        scrollback: 10_000,
    }
}

struct Opened {
    window: AnyWindowHandle,
    terminal: Entity<TerminalView>,
    editor: Option<Entity<EditorState>>,
}

fn open(
    cx: &mut AsyncApp,
    session: Session,
    width: f32,
    height: f32,
    font_size: f32,
    editor_text: Option<String>,
    focus: bool,
) -> Opened {
    cx.update(|cx| {
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            focus,
            ..WindowOptions::default()
        };
        let mut slots = (None, None);
        let (window, _) = gpui_kit::open_window(options, cx, |window, cx| {
            let terminal = cx.new(|cx| TerminalView::new(session, font_size, cx));
            let editor = editor_text.map(|text| {
                cx.new(|cx| {
                    EditorState::new(window, cx)
                        .language("typescript")
                        .line_number(true)
                        .soft_wrap(false)
                        .default_value(text)
                })
            });
            slots = (Some(terminal.clone()), editor.clone());
            cx.new(|_| Root { editor, terminal })
        })
        .expect("the window opens");
        let (terminal, editor) = (slots.0.expect("terminal"), slots.1);
        cx.global_mut::<Probe>().terminal = Some(terminal.clone());
        if focus {
            cx.activate(true);
        }
        Opened {
            window,
            terminal,
            editor,
        }
    })
}

async fn pause(cx: &mut AsyncApp, milliseconds: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(milliseconds))
        .await;
}

fn in_window<R>(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    f: impl FnOnce(&mut Window, &mut App) -> R,
) -> R {
    window
        .update(cx, |_, window, cx| f(window, cx))
        .expect("the window is open")
}

fn press(cx: &mut AsyncApp, window: AnyWindowHandle, keys: &'static str) {
    in_window(cx, window, |window, cx| {
        window.dispatch_keystroke(Keystroke::parse(keys).expect("keys"), cx);
    });
}

fn keystroke_of(character: char) -> Keystroke {
    let (key, key_char) = match character {
        '\n' => ("enter".to_owned(), None),
        ' ' => ("space".to_owned(), Some(" ".to_owned())),
        other => (other.to_lowercase().to_string(), Some(other.to_string())),
    };
    Keystroke {
        modifiers: Modifiers {
            shift: character.is_uppercase(),
            ..Modifiers::default()
        },
        key,
        key_char,
    }
}

async fn type_text(cx: &mut AsyncApp, window: AnyWindowHandle, text: &str) {
    for character in text.chars() {
        in_window(cx, window, |window, cx| {
            window.dispatch_keystroke(keystroke_of(character), cx);
        });
        pause(cx, 8).await;
    }
}

fn screen(cx: &mut AsyncApp, terminal: &Entity<TerminalView>) -> Vec<String> {
    cx.update(|cx| {
        let term = terminal.read(cx).session.term.lock();
        let grid = term.grid();
        let offset = grid.display_offset() as i32;
        (0..term.screen_lines() as i32)
            .map(|line| {
                let row = &grid[Line(line - offset)];
                let text: String = (0..term.columns()).map(|c| row[Column(c)].c).collect();
                text.trim_end().to_owned()
            })
            .collect()
    })
}

/// Waits until the output has been quiet for `quiet_ms`; returns when the screen changed last.
async fn settle(
    cx: &mut AsyncApp,
    terminal: &Entity<TerminalView>,
    quiet_ms: u64,
    timeout_ms: u64,
) -> Instant {
    let started = Instant::now();
    let mut last = screen(cx, terminal);
    let mut since = Instant::now();
    while started.elapsed() < Duration::from_millis(timeout_ms) {
        pause(cx, 10).await;
        let now = screen(cx, terminal);
        if now != last {
            last = now;
            since = Instant::now();
        } else if since.elapsed() >= Duration::from_millis(quiet_ms) {
            break;
        }
    }
    since
}

fn window_number() -> isize {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    let main_thread = MainThreadMarker::new().expect("the main thread");
    let windows = NSApplication::sharedApplication(main_thread).windows();
    windows.firstObject().map(|w| w.windowNumber()).unwrap_or(0)
}

fn screenshot(directory: &Path, name: &str) {
    let file = directory.join(format!("{name}.png"));
    let status = Command::new("screencapture")
        .args(["-x", "-o", "-l", &window_number().to_string()])
        .arg(&file)
        .status();
    println!(
        "  screenshot {}: {}",
        file.display(),
        status.map(|s| s.success()).unwrap_or(false)
    );
}

fn percentile(values: &mut [Duration], p: f64) -> Duration {
    if values.is_empty() {
        return Duration::ZERO;
    }
    values.sort();
    let index = ((values.len() as f64 - 1.) * p).round() as usize;
    values[index]
}

fn ms(duration: Duration) -> String {
    format!("{:.2}", duration.as_secs_f64() * 1000.)
}

fn summary(name: &str, values: &[Duration]) -> String {
    let mut values = values.to_vec();
    let max = values.iter().max().copied().unwrap_or_default();
    format!(
        "{name}: p50 {} / p95 {} / p99 {} / max {} ms (n={})",
        ms(percentile(&mut values, 0.5)),
        ms(percentile(&mut values, 0.95)),
        ms(percentile(&mut values, 0.99)),
        ms(max),
        values.len()
    )
}

fn load() -> String {
    let output = Command::new("sysctl").args(["-n", "vm.loadavg"]).output();
    output
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Draws the window now in a callback of the next frame and returns how long `Window::draw` took, as
/// the typing measure of stage 2 (docs/decisions/0023).
async fn drawn_frame(cx: &mut AsyncApp, window: AnyWindowHandle) -> Duration {
    let (send, receive) = async_channel::bounded(1);
    in_window(cx, window, move |window, _| {
        window.on_next_frame(move |window, cx| {
            let began = Instant::now();
            window.draw(cx).clear(cx);
            let _ = send.try_send(began.elapsed());
        });
        window.refresh();
    });
    let timeout = cx.background_executor().timer(Duration::from_secs(3));
    let received = futures_lite_select(receive, timeout).await;
    match received {
        Some(drawn) => drawn,
        None => {
            println!("no frame in 3 s: the window is not visible");
            std::process::exit(2);
        }
    }
}

/// The first of a frame and a timer.
async fn futures_lite_select(
    receive: async_channel::Receiver<Duration>,
    timer: gpui_kit::Task<()>,
) -> Option<Duration> {
    let frame = async { receive.recv().await.ok() };
    let late = async {
        timer.await;
        None
    };
    futures_lite::future::or(frame, late).await
}

// ----------------------------------------------------------------------------------------------- frame

/// xorshift: the same screens every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const WORDS: &[&str] = &[
    "const",
    "value",
    "return",
    "функция",
    "export",
    "import",
    "строка",
    "number",
    "await",
    "async",
    "interface",
    "тип",
    "class",
    "extends",
    "string",
    "boolean",
    "null",
    "undefined",
    "promise",
    "=>",
];

/// A whole screen of colored text: words of every style, or every cell of its own colors.
fn colored_screen(columns: usize, lines: usize, seed: u64, cells: bool) -> Vec<u8> {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut out = String::from("\x1b[H");
    for line in 0..lines {
        let mut used = 0;
        if cells {
            while used < columns {
                let c = (b'!' + random.below(90) as u8) as char;
                out.push_str(&format!(
                    "\x1b[38;2;{};{};{};48;5;{}m{c}",
                    random.below(256),
                    random.below(256),
                    random.below(256),
                    random.below(256)
                ));
                used += 1;
            }
        } else {
            while used < columns {
                let word = WORDS[random.below(WORDS.len() as u64) as usize];
                let width = word.chars().count();
                if used + width + 1 > columns {
                    out.push_str(&" ".repeat(columns - used));
                    break;
                }
                let mut style = vec![match random.below(4) {
                    0 => format!(
                        "38;2;{};{};{}",
                        random.below(256),
                        random.below(256),
                        random.below(256)
                    ),
                    _ => format!("38;5;{}", random.below(256)),
                }];
                for (chance, code) in [(5, "1"), (7, "3"), (9, "4"), (15, "7")] {
                    if random.below(chance) == 0 {
                        style.push(code.into());
                    }
                }
                if random.below(6) == 0 {
                    style.push(format!("48;5;{}", random.below(256)));
                }
                out.push_str(&format!("\x1b[0;{}m{word}\x1b[0m ", style.join(";")));
                used += width + 1;
            }
        }
        out.push_str("\x1b[0m");
        if line + 1 < lines {
            out.push_str("\r\n");
        }
    }
    out.into_bytes()
}

async fn frame(arguments: Vec<String>, cx: &mut AsyncApp) {
    let number = |i: usize, default: usize| {
        arguments
            .get(i)
            .and_then(|a| a.parse().ok())
            .unwrap_or(default)
    };
    let (columns, lines, font_size, frames) =
        (number(0, 200), number(1, 50), number(2, 12), number(3, 200));
    let cells = arguments.get(4).is_some_and(|p| p == "cells");
    let renderer = if arguments.get(5).is_some_and(|r| r == "lines") {
        Renderer::Lines
    } else {
        Renderer::Glyphs
    };
    let directory = std::env::temp_dir();
    let session = Session::start(command_start(
        Variant::B,
        "sleep 120",
        &directory,
        Size { columns, lines },
    ))
    .expect("the session starts");
    // The window is sized for the grid after the first frame tells the cell.
    let opened = open(cx, session, 1200., 700., font_size as f32, None, true);
    cx.update(|cx| {
        opened
            .terminal
            .update(cx, |view, _| view.renderer = renderer)
    });
    pause(cx, 800).await;
    let (cell_w, cell_h) = cx.update(|cx| opened.terminal.read(cx).cell);
    let (width, height) = (
        f32::from(cell_w) * columns as f32 + 1.,
        f32::from(cell_h) * lines as f32 + 1.,
    );
    in_window(cx, opened.window, |window, _| {
        window.resize(size(px(width), px(height)))
    });
    pause(cx, 800).await;
    let grid = cx.update(|cx| opened.terminal.read(cx).size);
    println!(
        "frame: grid {}x{} (asked {columns}x{lines}), font {font_size}, cell {:.2}x{:.2}, window {width:.0}x{height:.0}, pattern {}, renderer {renderer:?}, load {}",
        grid.columns,
        grid.lines,
        f32::from(cell_w),
        f32::from(cell_h),
        if cells { "cells" } else { "words" },
        load()
    );
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    for (phase, changes) in [
        ("every frame a new screen", true),
        ("the same screen", false),
    ] {
        let mut draws = Vec::new();
        let mut stats: Vec<FrameStat> = Vec::new();
        for i in 0..frames {
            if changes || i == 0 {
                let bytes = colored_screen(grid.columns, grid.lines, i as u64 + 1, cells);
                cx.update(|cx| {
                    let view = opened.terminal.read(cx);
                    parser.advance(&mut *view.session.term.lock(), &bytes);
                });
            }
            cx.update(|cx| {
                opened.terminal.update(cx, |view, cx| {
                    view.stats.borrow_mut().clear();
                    view.cursor_on = !view.cursor_on;
                    cx.notify();
                })
            });
            let drawn = drawn_frame(cx, opened.window).await;
            let stat = cx.update(|cx| opened.terminal.read(cx).stats.borrow().last().copied());
            if i >= 5 {
                draws.push(drawn);
                stats.extend(stat);
            }
        }
        println!("  {phase}:");
        println!("    {}", summary("Window::draw", &draws));
        let pick = |f: fn(&FrameStat) -> Duration| stats.iter().map(f).collect::<Vec<_>>();
        println!("    {}", summary("grid: lock", &pick(|s| s.lock_wait)));
        println!(
            "    {}",
            summary("grid: copy under the lock", &pick(|s| s.snapshot))
        );
        println!("    {}", summary("grid: shaping", &pick(|s| s.shaping)));
        println!("    {}", summary("grid: paint", &pick(|s| s.paint)));
        if let Some(last) = stats.last() {
            println!(
                "    cells {}, shaped segments {}",
                last.cells, last.segments
            );
        }
    }
    cx.update(|cx| opened.terminal.read(cx).session.close());
}

// ---------------------------------------------------------------------------------------------- stream

/// A file of source-like lines, about 100 lines of TypeScript repeated.
fn editor_text(lines: usize) -> String {
    let mut text = String::new();
    for i in 0..lines {
        text.push_str(&format!("export function name{i}(argument: string): number {{ return argument.length + {i}; }}\n"));
    }
    text
}

const TYPED: &str = "const value = compute(input, 'строка');\nif (value > 0) { return value; }\n";

async fn stream(arguments: Vec<String>, cx: &mut AsyncApp) {
    let variant = if arguments.first().is_some_and(|v| v == "A") {
        Variant::A
    } else {
        Variant::B
    };
    let count: usize = arguments.get(1).and_then(|a| a.parse().ok()).unwrap_or(250);
    let command = arguments[2.min(arguments.len())..].join(" ");
    let directory = std::env::temp_dir();
    let size = Size {
        columns: 200,
        lines: 50,
    };
    // The program waits for the editor to be ready: it starts on a line of input.
    let wrapped = format!("read go; {command}");
    let session = Session::start(command_start(variant, &wrapped, &directory, size))
        .expect("the session starts");
    let opened = open(cx, session, 1500., 900., 12., Some(editor_text(5000)), true);
    let policy = if std::env::var("PROBE_LOCK").is_ok_and(|v| v == "wait") {
        LockPolicy::Wait
    } else {
        LockPolicy::Try
    };
    cx.update(|cx| {
        opened
            .terminal
            .update(cx, |view, _| view.lock_policy = policy)
    });
    let window = opened.window;
    pause(cx, 1500).await;
    let editor = opened.editor.clone().expect("the editor");
    in_window(cx, window, |window, cx| {
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        editor.update(cx, |editor, cx| {
            editor.set_cursor_position(
                gpui_kit::component::input::Position::new(2500, 0),
                window,
                cx,
            )
        });
    });
    pause(cx, 500).await;
    let grid = cx.update(|cx| opened.terminal.read(cx).size);
    let active = in_window(cx, window, |window, _| window.is_window_active());
    let rss_before = pty::resident_bytes(std::process::id()).unwrap_or(0);
    println!(
        "stream: variant {variant:?}, lock {policy:?}, command `{command}`, terminal {}x{}, window active {active}, load {}",
        grid.columns,
        grid.lines,
        load()
    );
    let started = Instant::now();
    cx.update(|cx| opened.terminal.read(cx).write(b"go\n".to_vec()));
    pause(cx, 300).await;

    // Keystrokes from a timer on another thread, 30–50 ms apart; each is drawn by the next frame.
    let (press, presses) = async_channel::unbounded::<Instant>();
    let executor = cx.background_executor().clone();
    let timer = executor.clone();
    executor
        .spawn(async move {
            let mut random = Random(7);
            for _ in 0..count {
                timer
                    .timer(Duration::from_millis(30 + random.below(21)))
                    .await;
                if press.send(Instant::now()).await.is_err() {
                    return;
                }
            }
        })
        .detach();
    let characters: Vec<char> = TYPED.chars().cycle().take(count).collect();
    let mut queued = Vec::new();
    let mut handled = Vec::new();
    let mut drawn = Vec::new();
    let mut total = Vec::new();
    let mut terminal_paints = Vec::new();
    let mut lock_waits = Vec::new();
    let pending: Rc<RefCell<Option<(Instant, Duration, Duration)>>> = Rc::default();
    let (frame_send, frames) =
        async_channel::unbounded::<(Duration, Duration, Duration, Duration)>();
    for &character in &characters {
        let Ok(sent) = presses.recv().await else {
            break;
        };
        let began = Instant::now();
        let pending_now = pending.clone();
        let send = frame_send.clone();
        in_window(cx, window, move |window, cx| {
            window.dispatch_keystroke(keystroke_of(character), cx);
            let handled = began.elapsed();
            *pending_now.borrow_mut() = Some((sent, began.duration_since(sent), handled));
            let pending_frame = pending_now.clone();
            window.on_next_frame(move |window, cx| {
                let Some((sent, queued, handled)) = pending_frame.borrow_mut().take() else {
                    return;
                };
                let t = Instant::now();
                window.draw(cx).clear(cx);
                let _ = send.try_send((queued, handled, t.elapsed(), sent.elapsed()));
            });
        });
        if let Ok((q, h, d, t)) = frames.recv().await {
            queued.push(q);
            handled.push(h);
            drawn.push(d);
            total.push(t);
        }
        let stats: Vec<FrameStat> = cx.update(|cx| {
            opened
                .terminal
                .read(cx)
                .stats
                .borrow_mut()
                .drain(..)
                .collect()
        });
        for stat in stats {
            terminal_paints.push(stat.shaping + stat.paint + stat.snapshot + stat.lock_wait);
            lock_waits.push(stat.lock_wait);
        }
    }
    let typed_for = started.elapsed();
    let still_active = in_window(cx, window, |window, _| window.is_window_active());
    let parsed_while_typing = cx.update(|cx| {
        opened
            .terminal
            .read(cx)
            .session
            .parsed
            .load(Ordering::Relaxed)
    });
    println!(
        "  typed {} keystrokes in {:.1} s, window active at the end {still_active}",
        drawn.len(),
        typed_for.as_secs_f64()
    );
    let mut sum = Vec::new();
    for i in 0..drawn.len() {
        sum.push(queued[i] + handled[i] + drawn[i]);
    }
    println!(
        "  {}",
        summary("keystroke: wait + handle + draw (stage 2 measure)", &sum)
    );
    println!("  {}", summary("  wait for the main thread", &queued));
    println!("  {}", summary("  handle", &handled));
    println!("  {}", summary("  draw (editor and terminal)", &drawn));
    println!(
        "  {}",
        summary("keystroke to frame drawn, wall clock", &total)
    );
    println!(
        "  {}",
        summary(
            "terminal grid in a frame (lock+copy+shape+paint)",
            &terminal_paints
        )
    );
    println!(
        "  {}",
        summary("terminal lock wait of the main thread", &lock_waits)
    );
    if variant == Variant::B {
        println!(
            "  parsed while typing: {:.1} MiB = {:.1} MiB/s",
            parsed_while_typing as f64 / 1_048_576.,
            parsed_while_typing as f64 / 1_048_576. / typed_for.as_secs_f64()
        );
    }
    // A command that ends: its whole time, from `go`.
    let ended = cx.update(|cx| opened.terminal.read(cx).session.exit.clone());
    let deadline = Instant::now() + Duration::from_secs(40);
    while ended.get().is_none() && Instant::now() < deadline && !command.starts_with("yes") {
        pause(cx, 50).await;
    }
    match ended.get() {
        Some((at, how)) => {
            let parsed = cx.update(|cx| {
                opened
                    .terminal
                    .read(cx)
                    .session
                    .parsed
                    .load(Ordering::Relaxed)
            });
            println!(
                "  the command ended after {:.2} s ({how}); parsed {:.1} MiB (B only)",
                at.duration_since(started).as_secs_f64(),
                parsed as f64 / 1_048_576.
            );
        }
        None => println!(
            "  the command still runs after {:.1} s: hung up",
            started.elapsed().as_secs_f64()
        ),
    }
    let frames_asked = cx.update(|cx| opened.terminal.read(cx).frames_asked);
    let (busy, stale) = cx.update(|cx| {
        let view = opened.terminal.read(cx);
        (view.busy_frames.get(), view.stale_max.get())
    });
    println!(
        "  frames that found the model busy {busy}, the oldest copy drawn {} ms",
        ms(stale)
    );
    let rss_after = pty::resident_bytes(std::process::id()).unwrap_or(0);
    println!(
        "  frames asked by the terminal {frames_asked}; resident memory {:.0} → {:.0} MiB; load {}",
        rss_before as f64 / 1_048_576.,
        rss_after as f64 / 1_048_576.,
        load()
    );
    // Ctrl+C reaches `yes` and stops it: how long from the keystroke to the end of the output.
    if command.starts_with("yes") {
        let interrupt = Instant::now();
        cx.update(|cx| opened.terminal.read(cx).write(vec![3]));
        let deadline = Instant::now() + Duration::from_secs(10);
        while ended.get().is_none() && Instant::now() < deadline {
            pause(cx, 5).await;
        }
        println!(
            "  Ctrl+C to the end of `yes`: {} ms",
            ms(interrupt.elapsed())
        );
    }
    cx.update(|cx| opened.terminal.read(cx).session.close());
    pause(cx, 200).await;
}

// ------------------------------------------------------------------------------------------------ idle

async fn idle(arguments: Vec<String>, cx: &mut AsyncApp) {
    let seconds: u64 = arguments.first().and_then(|a| a.parse().ok()).unwrap_or(10);
    let project = std::env::temp_dir().join("webcyclone-terminal-idle");
    let _ = std::fs::create_dir_all(&project);
    let start = shell_start(
        Variant::B,
        &project,
        Size {
            columns: 120,
            lines: 30,
        },
        10_000,
    );
    let shell = start.program.clone();
    let session = Session::start(start).expect("the shell starts");
    let opened = open(cx, session, 1000., 600., 13., None, true);
    let started = cx.update(|cx| opened.terminal.read(cx).session.started);
    let quiet = settle(cx, &opened.terminal, 500, 8000).await;
    let first = cx.update(|cx| opened.terminal.read(cx).session.first_output.get().copied());
    println!(
        "idle: shell {}, first output after {} ms, last change of the screen (prompt) {} ms, load {}",
        shell.display(),
        first
            .map(|f| ms(f.duration_since(started)))
            .unwrap_or("-".into()),
        ms(quiet.duration_since(started)),
        load()
    );
    for blink in [true, false] {
        cx.update(|cx| {
            opened.terminal.update(cx, |view, cx| {
                view.blink = blink;
                if blink {
                    view.start_blinking(cx)
                } else {
                    view.stop_blinking()
                }
                view.stats.borrow_mut().clear();
            })
        });
        pause(cx, 1000).await;
        let before = pty::cpu_time();
        let wall = Instant::now();
        pause(cx, seconds * 1000).await;
        let used = pty::cpu_time() - before;
        let frames = cx.update(|cx| opened.terminal.read(cx).stats.borrow().len());
        println!(
            "  blinking {blink}: CPU {} ms in {:.1} s = {:.2} % of one core; frames of the grid {frames}",
            ms(used),
            wall.elapsed().as_secs_f64(),
            used.as_secs_f64() / wall.elapsed().as_secs_f64() * 100.
        );
    }
    cx.update(|cx| opened.terminal.read(cx).session.close());
    pause(cx, 300).await;
}

// -------------------------------------------------------------------------------------------- scenario

fn check(ok: bool, what: &str) {
    println!("{}: {what}", if ok { "ok" } else { "WRONG" });
}

fn mouse(cx: &mut AsyncApp, window: AnyWindowHandle, input: PlatformInput) {
    in_window(cx, window, |window, cx| {
        window.dispatch_event(input, cx);
    });
}

fn cell_center(
    cx: &mut AsyncApp,
    terminal: &Entity<TerminalView>,
    window: AnyWindowHandle,
    line: usize,
    column: usize,
) -> gpui_kit::Point<gpui_kit::Pixels> {
    let _ = window;
    let ((w, h), origin) = cx.update(|cx| (terminal.read(cx).cell, terminal.read(cx).origin()));
    point(
        origin.x + w * column as f32 + w / 2.,
        origin.y + h * line as f32 + h / 2.,
    )
}

fn find_line(lines: &[String], needle: &str) -> Option<usize> {
    lines.iter().position(|line| line.contains(needle))
}

async fn scenario(arguments: Vec<String>, cx: &mut AsyncApp) {
    let project = PathBuf::from(arguments.first().expect("the project directory"));
    let pictures = PathBuf::from(arguments.get(1).expect("the directory of the screenshots"));
    let variant = if arguments.get(2).is_some_and(|v| v == "A") {
        Variant::A
    } else {
        Variant::B
    };
    let start = shell_start(
        variant,
        &project,
        Size {
            columns: 120,
            lines: 36,
        },
        10_000,
    );
    let session = Session::start(start).expect("the shell starts");
    let opened = open(cx, session, 1100., 640., 13., None, true);
    let window = opened.window;
    let terminal = opened.terminal.clone();
    in_window(cx, window, |window, cx| {
        let focus = terminal.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    let started = cx.update(|cx| terminal.read(cx).session.started);
    let quiet = settle(cx, &terminal, 600, 10_000).await;
    let first = cx.update(|cx| terminal.read(cx).session.first_output.get().copied());
    let shell_pid = cx.update(|cx| terminal.read(cx).session.pid);
    println!(
        "scenario: variant {variant:?}, shell pid {shell_pid}, first output {} ms, prompt (quiet) {} ms, window active {}, load {}",
        first
            .map(|f| ms(f.duration_since(started)))
            .unwrap_or("-".into()),
        ms(quiet.duration_since(started)),
        in_window(cx, window, |w, _| w.is_window_active()),
        load()
    );
    screenshot(&pictures, "01-prompt");

    // Environment, locale, terminal size.
    type_text(cx, window, "clear; echo \"TERM=$TERM COLORTERM=$COLORTERM LANG=$LANG LC_ALL=$LC_ALL\"; locale | head -3; stty size; tty\n").await;
    settle(cx, &terminal, 300, 3000).await;
    for line in screen(cx, &terminal)
        .iter()
        .filter(|l| !l.is_empty())
        .take(8)
    {
        println!("  | {line}");
    }

    // Colors, styles, wide and combined characters, box drawing, OSC 8.
    type_text(cx, window, "clear; sh colors.sh\n").await;
    settle(cx, &terminal, 300, 3000).await;
    screenshot(&pictures, "02-colors");
    let lines = screen(cx, &terminal);
    check(
        lines.iter().any(|l| l.contains("кириллица: Съешь")),
        "Cyrillic in the grid",
    );
    check(
        lines.iter().any(|l| l.contains("│ box  │")),
        "box drawing in the grid",
    );
    // OSC 8: the cells of the link carry it.
    if let Some(line) = find_line(&lines, "osc8:") {
        let column = lines[line].find("a hyperlink").unwrap_or(0);
        let hovered = cx.update(|cx| terminal.read(cx).link_at(line, column + 2));
        check(
            matches!(&hovered, Some(h) if h.target == Target::Url("https://example.com/docs".into())),
            &format!("OSC 8 link under the pointer: {hovered:?}"),
        );
    }

    // Keys as the program sees them: `cat -v` echoes them.
    type_text(cx, window, "clear; cat -v\n").await;
    pause(cx, 300).await;
    for keys in [
        "up",
        "ctrl-left",
        "alt-b",
        "f1",
        "f5",
        "shift-f5",
        "pageup",
        "delete",
        "shift-tab",
        "home",
    ] {
        press(cx, window, keys);
        pause(cx, 20).await;
    }
    // A Cyrillic letter typed on a Russian layout: GPUI gives its character.
    in_window(cx, window, |window, cx| {
        window.dispatch_keystroke(
            Keystroke {
                modifiers: Modifiers::default(),
                key: "a".into(),
                key_char: Some("ф".into()),
            },
            cx,
        );
    });
    press(cx, window, "enter");
    settle(cx, &terminal, 300, 2000).await;
    let lines = screen(cx, &terminal);
    let echoed = lines
        .iter()
        .find(|l| l.contains("^["))
        .cloned()
        .unwrap_or_default();
    println!("  cat -v: {echoed}");
    check(
        echoed.contains("^[[A")
            && echoed.contains("^[[1;5D")
            && echoed.contains("^[b")
            && echoed.contains("^[OP")
            && echoed.contains("^[[15~")
            && echoed.contains("^[[15;2~"),
        "arrows, Ctrl, Alt and function keys reach the program",
    );
    check(
        lines.iter().any(|l| l.contains('ф')),
        "a Cyrillic letter reaches the program",
    );
    screenshot(&pictures, "03-keys");
    press(cx, window, "ctrl-c");
    pause(cx, 300).await;

    // Ctrl+C interrupts the foreground program; the arrow recalls the history.
    type_text(cx, window, "clear; sleep 100\n").await;
    pause(cx, 500).await;
    let (group, _) = cx.update(|cx| terminal.read(cx).session.foreground_directory());
    check(
        group.is_some_and(|g| g != shell_pid),
        &format!("`sleep` is the foreground group: {group:?}"),
    );
    press(cx, window, "ctrl-c");
    pause(cx, 400).await;
    let (group, _) = cx.update(|cx| terminal.read(cx).session.foreground_directory());
    check(
        group == Some(shell_pid),
        &format!("Ctrl+C gave the terminal back to the shell: {group:?}"),
    );
    press(cx, window, "up");
    pause(cx, 300).await;
    let lines = screen(cx, &terminal);
    check(
        lines
            .iter()
            .any(|l| l.ends_with("sleep 100") && !l.starts_with("clear")),
        "the arrow recalls the last command",
    );
    press(cx, window, "ctrl-u");

    // A global binding over the terminal: Ctrl+M is Enter for the shell.
    let braces = cx.update(|cx| cx.global::<Probe>().braces);
    type_text(cx, window, "clear; echo intercepted").await;
    press(cx, window, "ctrl-m");
    pause(cx, 400).await;
    let lines = screen(cx, &terminal);
    let after = cx.update(|cx| cx.global::<Probe>().braces);
    check(
        lines.iter().any(|l| l == "intercepted") && after == braces,
        "with the interceptor Ctrl+M goes to the shell, the global binding does not run",
    );
    cx.update(|cx| cx.global_mut::<Probe>().intercept = false);
    type_text(cx, window, "echo bound").await;
    press(cx, window, "ctrl-m");
    pause(cx, 400).await;
    let lines = screen(cx, &terminal);
    let after = cx.update(|cx| cx.global::<Probe>().braces);
    check(
        !lines.iter().any(|l| l == "bound") && after == braces + 1,
        "without it the global binding takes Ctrl+M and the shell gets nothing",
    );
    cx.update(|cx| cx.global_mut::<Probe>().intercept = true);
    press(cx, window, "ctrl-u");

    // Bracketed paste: zsh does not run a pasted line until Enter.
    type_text(cx, window, "clear\n").await;
    pause(cx, 300).await;
    cx.update(|cx| {
        terminal
            .read(cx)
            .paste("echo pasted-one\necho pasted-two\n")
    });
    pause(cx, 500).await;
    let mode = cx.update(|cx| *terminal.read(cx).session.term.lock().mode());
    let lines = screen(cx, &terminal);
    check(
        mode.contains(TermMode::BRACKETED_PASTE),
        "zsh asked for bracketed paste",
    );
    check(
        !lines.iter().any(|l| l == "pasted-one"),
        "a pasted line with a line break did not run",
    );
    screenshot(&pictures, "04-paste");
    press(cx, window, "ctrl-c");
    pause(cx, 300).await;

    // The size of the window is the size of the terminal: `stty size` after a resize.
    in_window(cx, window, |window, _| {
        window.resize(size(px(800.), px(500.)))
    });
    pause(cx, 600).await;
    let grid = cx.update(|cx| terminal.read(cx).size);
    type_text(cx, window, "clear; stty size\n").await;
    settle(cx, &terminal, 300, 2000).await;
    let lines = screen(cx, &terminal);
    let expected = format!("{} {}", grid.lines, grid.columns);
    check(
        lines.iter().any(|l| l == &expected),
        &format!("stty size after a resize is {expected}"),
    );
    in_window(cx, window, |window, _| {
        window.resize(size(px(1100.), px(640.)))
    });
    pause(cx, 600).await;

    // Scrollback: 3000 lines, the wheel goes up.
    type_text(cx, window, "clear; seq 1 3000\n").await;
    settle(cx, &terminal, 300, 3000).await;
    let at = cell_center(cx, &terminal, window, 5, 5);
    mouse(
        cx,
        window,
        PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(0., 200.)),
            modifiers: Modifiers::default(),
            ..ScrollEvent::default()
        }),
    );
    pause(cx, 300).await;
    let lines = screen(cx, &terminal);
    let offset = cx.update(|cx| {
        terminal
            .read(cx)
            .session
            .term
            .lock()
            .grid()
            .display_offset()
    });
    check(
        offset == 200 && lines.iter().any(|l| l == "2800"),
        &format!("the wheel scrolled back 200 lines: offset {offset}"),
    );
    screenshot(&pictures, "05-scrollback");

    // Selection with the mouse; the text is taken from the model (the system clipboard is not touched).
    let from = cell_center(cx, &terminal, window, 2, 0);
    let to = cell_center(cx, &terminal, window, 4, 3);
    mouse(
        cx,
        window,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: from,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
    );
    mouse(
        cx,
        window,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }),
    );
    mouse(
        cx,
        window,
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: to,
            modifiers: Modifiers::default(),
            click_count: 1,
        }),
    );
    pause(cx, 200).await;
    let selected = cx.update(|cx| terminal.read(cx).session.term.lock().selection_to_string());
    println!("  selected: {selected:?}");
    check(
        selected.as_deref().is_some_and(|s| s.lines().count() == 3),
        "a drag over three lines of the scrollback selects them",
    );
    screenshot(&pictures, "06-selection");
    // A double click selects a word.
    let word = cell_center(cx, &terminal, window, 6, 1);
    mouse(
        cx,
        window,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: word,
            modifiers: Modifiers::default(),
            click_count: 2,
            first_mouse: false,
        }),
    );
    mouse(
        cx,
        window,
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: word,
            modifiers: Modifiers::default(),
            click_count: 2,
        }),
    );
    let selected = cx.update(|cx| terminal.read(cx).session.term.lock().selection_to_string());
    println!("  double click: {selected:?}");
    press(cx, window, "ctrl-l");
    pause(cx, 300).await;

    // Paths and links: the outputs of tsc, ESLint, jest and node, Cmd over them.
    type_text(cx, window, "clear; sh links.sh\n").await;
    settle(cx, &terminal, 300, 3000).await;
    let lines = screen(cx, &terminal);
    for (needle, offset) in [
        ("src/app.ts(3,7)", 2),
        ("src/app.ts:3:7 -", 2),
        ("src/sum.test.ts:4:5)", 2),
        ("lib/x.js:2:9", 2),
        ("  2:9  error", 3),
        ("https://example.com/a_(b)", 10),
    ] {
        let Some(line) = find_line(&lines, needle) else {
            check(false, &format!("{needle} is on the screen"));
            continue;
        };
        let column = lines[line].find(needle).unwrap_or(0) + offset;
        let at = cell_center(cx, &terminal, window, line, column);
        mouse(
            cx,
            window,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers: Modifiers {
                    platform: true,
                    ..Modifiers::default()
                },
            }),
        );
        pause(cx, 100).await;
        let hovered = cx.update(|cx| terminal.read(cx).hovered.clone());
        println!(
            "  Cmd over `{needle}`: {:?}",
            hovered.as_ref().map(|h| (&h.target, &h.cells))
        );
        if needle.starts_with("src/sum") {
            screenshot(&pictures, "07-link-under-the-pointer");
        }
    }
    // Which directory resolves a relative path when the shell went elsewhere.
    type_text(cx, window, "cd sub/dir\n").await;
    pause(cx, 400).await;
    let (group, directory) = cx.update(|cx| terminal.read(cx).session.foreground_directory());
    println!("  after `cd sub/dir`: foreground group {group:?}, its directory {directory:?}");
    check(
        directory.as_deref().is_some_and(|d| d.ends_with("sub/dir")),
        "the kernel tells the current directory of the shell",
    );
    let directories = [directory.clone().unwrap_or_default(), project.clone()];
    let resolved =
        webcyclone_stage3_terminal_probe::links::resolve("src/app.ts", &directories, None);
    println!("  `src/app.ts` from [shell's directory, project root]: {resolved:?}");
    type_text(cx, window, "sleep 3 & cd ../..; (cd sub && sleep 2)\n").await;
    pause(cx, 500).await;
    let (group, directory) = cx.update(|cx| terminal.read(cx).session.foreground_directory());
    println!(
        "  while a subshell runs in sub/: foreground group {group:?}, its directory {directory:?}"
    );
    pause(cx, 2000).await;

    // The second screen: vim (no files of the owner: -u NONE -i NONE -n), the mouse in it.
    type_text(cx, window, "clear; vim -u NONE -i NONE -n long.txt\n").await;
    settle(cx, &terminal, 400, 4000).await;
    let mode = cx.update(|cx| *terminal.read(cx).session.term.lock().mode());
    check(
        mode.contains(TermMode::ALT_SCREEN),
        "vim is on the second screen",
    );
    screenshot(&pictures, "08-vim");
    type_text(cx, window, ":set mouse=a\n").await;
    pause(cx, 300).await;
    let mode = cx.update(|cx| *terminal.read(cx).session.term.lock().mode());
    check(
        mode.intersects(TermMode::MOUSE_MODE),
        &format!(
            "vim asked for the mouse: SGR {}",
            mode.contains(TermMode::SGR_MOUSE)
        ),
    );
    let at = cell_center(cx, &terminal, window, 10, 4);
    mouse(
        cx,
        window,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
    );
    mouse(
        cx,
        window,
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
        }),
    );
    pause(cx, 300).await;
    let cursor = cx.update(|cx| terminal.read(cx).session.term.lock().grid().cursor.point);
    check(
        cursor.line.0 == 10 && cursor.column.0 == 4,
        &format!("a click moved the cursor of vim: {cursor:?}"),
    );
    press(cx, window, "escape");
    type_text(cx, window, ":q!\n").await;
    settle(cx, &terminal, 300, 3000).await;
    let mode = cx.update(|cx| *terminal.read(cx).session.term.lock().mode());
    check(
        !mode.contains(TermMode::ALT_SCREEN),
        "back on the first screen after vim",
    );

    // less and htop.
    type_text(cx, window, "clear; less long.txt\n").await;
    settle(cx, &terminal, 400, 3000).await;
    screenshot(&pictures, "09-less");
    press(cx, window, "space");
    pause(cx, 200).await;
    type_text(cx, window, "q").await;
    pause(cx, 300).await;
    type_text(cx, window, "clear; htop\n").await;
    settle(cx, &terminal, 800, 4000).await;
    screenshot(&pictures, "10-htop");
    let mode = cx.update(|cx| *terminal.read(cx).session.term.lock().mode());
    println!(
        "  htop: second screen {}, mouse {}",
        mode.contains(TermMode::ALT_SCREEN),
        mode.intersects(TermMode::MOUSE_MODE)
    );
    press(cx, window, "f10");
    settle(cx, &terminal, 300, 3000).await;
    let mode = cx.update(|cx| *terminal.read(cx).session.term.lock().mode());
    check(!mode.contains(TermMode::ALT_SCREEN), "F10 ended htop");

    // A crash of the shell (REL-1): the tab tells it, the application lives.
    type_text(cx, window, "kill -SEGV $$\n").await;
    pause(cx, 1000).await;
    let exit = cx.update(|cx| {
        terminal
            .read(cx)
            .session
            .exit
            .get()
            .map(|(_, how)| how.clone())
    });
    check(
        exit.is_some(),
        &format!("the end of the shell is seen: {exit:?}"),
    );
    screenshot(&pictures, "11-crashed");
    pause(cx, 300).await;
    println!("scenario: done");
}

// ----------------------------------------------------------------------------------------------- close

/// Which processes outlive a tab that is closed: the shell, a job in the background, the program in the
/// foreground; and a job started with `nohup`.
async fn close(arguments: Vec<String>, cx: &mut AsyncApp) {
    let variant = if arguments.first().is_some_and(|v| v == "A") {
        Variant::A
    } else {
        Variant::B
    };
    let project = std::env::temp_dir().join("webcyclone-terminal-close");
    let _ = std::fs::create_dir_all(&project);
    let session = Session::start(shell_start(
        variant,
        &project,
        Size {
            columns: 100,
            lines: 30,
        },
        1000,
    ))
    .expect("the shell starts");
    let opened = open(cx, session, 900., 500., 13., None, false);
    let terminal = opened.terminal.clone();
    settle(cx, &terminal, 500, 8000).await;
    let shell = cx.update(|cx| terminal.read(cx).session.pid);
    let write = |cx: &mut AsyncApp, text: &str| {
        let bytes = text.as_bytes().to_vec();
        cx.update(|cx| terminal.read(cx).write(bytes));
    };
    write(
        cx,
        "sleep 4241 & echo bg=$!; nohup sleep 4242 >/dev/null 2>&1 & echo nohup=$!; sleep 4243\r",
    );
    pause(cx, 800).await;
    let lines = screen(cx, &terminal);
    let pid_of = |key: &str| -> Option<u32> {
        lines
            .iter()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|v| v.trim().parse().ok())
    };
    let (background, nohup) = (pid_of("bg="), pid_of("nohup="));
    let (foreground, _) = cx.update(|cx| terminal.read(cx).session.foreground_directory());
    println!(
        "close: variant {variant:?}: shell {shell}, background {background:?}, nohup {nohup:?}, foreground group {foreground:?}"
    );
    let closing = Instant::now();
    cx.update(|cx| terminal.read(cx).session.close());
    let mut leftovers = Vec::new();
    for wait in [100u64, 1000] {
        pause(cx, wait).await;
        let alive = |pid: Option<u32>| pid.is_some_and(pty::is_alive);
        println!(
            "  {:>4} ms after closing: shell alive {}, background {}, nohup {}, foreground {}",
            closing.elapsed().as_millis(),
            alive(Some(shell)),
            alive(background),
            alive(nohup),
            alive(foreground)
        );
        leftovers = [Some(shell), background, nohup, foreground]
            .into_iter()
            .flatten()
            .filter(|&p| pty::is_alive(p))
            .collect();
    }
    for pid in &leftovers {
        let state = Command::new("ps")
            .args(["-o", "stat=,ppid=,command=", "-p", &pid.to_string()])
            .output();
        let state = state
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default();
        println!("  leftover {pid}: {state}");
    }
    // Nothing of the probe stays behind.
    for pid in leftovers {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
        println!("  killed the leftover {pid}");
    }
}

/// The application ends without closing anything (a crash, `kill -9`): what the kernel does with the
/// terminal. Prints the numbers and exits at once; the caller looks at them.
async fn abandon(arguments: Vec<String>, cx: &mut AsyncApp) {
    let variant = if arguments.first().is_some_and(|v| v == "A") {
        Variant::A
    } else {
        Variant::B
    };
    let project = std::env::temp_dir().join("webcyclone-terminal-close");
    let _ = std::fs::create_dir_all(&project);
    let session = Session::start(shell_start(
        variant,
        &project,
        Size {
            columns: 100,
            lines: 30,
        },
        1000,
    ))
    .expect("the shell starts");
    let opened = open(cx, session, 900., 500., 13., None, false);
    let terminal = opened.terminal.clone();
    settle(cx, &terminal, 500, 8000).await;
    let shell = cx.update(|cx| terminal.read(cx).session.pid);
    let bytes = b"sleep 4251 & echo bg=$!; sleep 4253\r".to_vec();
    cx.update(|cx| terminal.read(cx).write(bytes));
    pause(cx, 800).await;
    let lines = screen(cx, &terminal);
    let background: Option<u32> = lines
        .iter()
        .find_map(|l| l.strip_prefix("bg="))
        .and_then(|v| v.trim().parse().ok());
    let (foreground, _) = cx.update(|cx| terminal.read(cx).session.foreground_directory());
    println!(
        "abandon: variant {variant:?}: shell {shell} background {background:?} foreground {foreground:?}"
    );
    std::process::exit(0);
}
