//! Plugins in the editor in the real window (PL-6, PL-8, AR-4, docs/decisions/0075): pictures and measures from
//! inside the process. The application starts as `webcyclone_app::start` puts a project together, without
//! activating itself: the window does not take the focus, and its frames are drawn on purpose
//! (`Window::draw`), the pictures are the frames of the renderer (`render_to_image`). Only the plugins of the
//! example are registered: no language server, no version control.
//!
//!   cargo run --release -p webcyclone-app --example plugin_decorations -- pictures <light|dark> <config> <project> <pictures>
//!   cargo run --release -p webcyclone-app --example plugin_decorations -- typing <listening|plain> <config> <project> -NSAppSleepDisabled YES
//!   cargo run --release -p webcyclone-app --example plugin_decorations -- decorations <count> <config> <project> -NSAppSleepDisabled YES
//!
//! `pictures`: the plugin `console` (third-party) with every kind of decoration, the icon on the margin and
//! Problems, then the list of Alt+Enter with its fix and the refactoring of a built-in provider of the
//! example: `<pictures>/plugin-decorations-<theme>.png`, `plugin-fixes-<theme>.png`.
//!
//! `typing`: a TypeScript file of 5000 lines; `listening` registers a third-party plugin that listens to the
//! selection (PL-6), `plain` does not. 300 keys in the middle, 30–50 ms apart: the time of the key and of the
//! frame after it, and how many events of the selection the plugin heard.
//!
//! `decorations`: a file of 100 000 lines and `<count>` decorations of every kind spread over it: the time of
//! `decorations.set`, of the editor showing them, of the first frame; the frames of a scroll and of typing
//! with them and before them.

#[allow(dead_code)]
mod console;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, Focusable as _, Keystroke, Modifiers,
    PlatformInput, Point, ScrollDelta, ScrollEvent, point, px,
};
use webcyclone_app::{Application, Startup, start};
use webcyclone_core::{
    Paths, Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        commands::{Argument, Commands as _},
        decorations::{
            Decoration, DecorationKind, DecorationSource, Decorations as _, GutterIcon, Underline,
        },
        diagnostics::Severity,
        document_handler::DocumentHandler,
        documents::{Document, DocumentEdits},
        documents::{DocumentEvent, Documents as _},
        errors::ApiError,
        icons::Icon,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol, Feature,
            HoverText, LanguageProvider, LineMark, Location, Place, RenameAnswer, RenameCheck,
            SignatureHelp, SignatureReason, Target,
        },
        listeners::DocumentListener,
        manifest::{Manifest, StringResource},
        text::{Position, Range, TextEdit},
        texts::Message,
        themes::ColorRole,
    },
};
use webcyclone_editor::{EditorTab, OPEN_FILE, PluginDecorations, TOGGLE_PROBLEMS, assist_of};

const FILE: &str = "src/checks.ts";

/// What `pictures` shows: every kind of decoration of the plugin `console`.
const SAMPLE: &str = r#"// TODO: take the greeting from the settings
const unused = 0;

export function greet(name: string): string {
  console.log("greet", name);
  debugger;
  return `Hello, ${name}!`;
}

console.log(greet("world"));
"#;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: plugin_decorations pictures <light|dark> <config> <project> <pictures> | typing \
                 <listening|plain> <config> <project> | decorations <count> <config> <project>";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let task = match arg(0).as_str() {
        "pictures" => Task::Pictures {
            theme: arg(1),
            out: PathBuf::from(arg(4)),
        },
        "typing" => Task::Typing {
            listening: arg(1) == "listening",
        },
        "decorations" => Task::Decorations {
            count: arg(1).parse().expect("a number of decorations"),
        },
        _ => panic!("{usage}"),
    };
    let (config, project) = (PathBuf::from(arg(2)), PathBuf::from(arg(3)));
    std::fs::create_dir_all(project.join("src")).expect("the project");
    std::fs::create_dir_all(&config).expect("the configuration");
    let text = match &task {
        Task::Pictures { .. } => SAMPLE.to_owned(),
        Task::Typing { .. } => typescript(5_000),
        Task::Decorations { .. } => typescript(100_000),
    };
    std::fs::write(project.join(FILE), text).expect("the file");
    let theme = match &task {
        Task::Pictures { theme, .. } => format!("[ui]\ntheme = \"themes.{theme}\"\n"),
        _ => String::new(),
    };
    let settings = format!("{theme}[editor]\nautosave = false\ninheritance-marks = false\n");
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    let register: fn(&Registry, &Host) -> Vec<ApiError> = match &task {
        Task::Pictures { .. } => with_console,
        Task::Typing { listening: true } => with_a_listener,
        Task::Typing { listening: false } => |_, _| Vec::new(),
        Task::Decorations { .. } => with_a_source,
    };
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            register_plugins: register,
            register_plugins_with_views: |_, _| webcyclone_app::RegisteredViews::default(),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            pause(cx, 500).await;
            match task {
                Task::Pictures { theme, out } => pictures(&app, &theme, &out, cx).await,
                Task::Typing { listening } => typing(&app, listening, cx).await,
                Task::Decorations { count } => decorations(&app, count, cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

enum Task {
    Pictures { theme: String, out: PathBuf },
    Typing { listening: bool },
    Decorations { count: usize },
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

fn manifest(
    id: &str,
    contributions: Vec<webcyclone_core::api::manifest::Contribution>,
) -> Manifest {
    Manifest {
        id: id.into(),
        name_key: "name".into(),
        version: "0.1.0".into(),
        api_version: VERSION.into(),
        contributions,
        strings: vec![StringResource {
            locale: "en".into(),
            toml: "name = \"Example\"\nmark = \"A mark of the example\"\n".into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

/// The plugin `console` as a third-party one, and a built-in provider with a refactoring, so that the list of
/// Alt+Enter has the actions of two providers.
fn with_console(registry: &Registry, host: &Host) -> Vec<ApiError> {
    // The plugins of the build for the themes and the project tree; no language server: the pictures show
    // what the plugins of the example give.
    let mut problems = webcyclone_app::register_builtin_plugins(registry, host);
    let _ = registry.unregister("lsp");
    let refactor = LanguageProvider {
        id: "example.refactor".into(),
        languages: vec!["typescript".into()],
        features: vec![Feature::CodeActions],
        completion_triggers: Vec::new(),
        signature_triggers: Vec::new(),
    };
    let built_in = Plugin {
        manifest: manifest("example", vec![refactor.into()]),
        handlers: Handlers {
            language_handler: Some(Arc::new(Refactor)),
            ..Handlers::default()
        },
    };
    problems.extend(registry.register(built_in, TrustLevel::BuiltIn).err());
    let console = console::plugin(host.clone());
    problems.extend(registry.register(console, TrustLevel::ThirdParty).err());
    problems
}

/// How many events of the selection the listener heard.
static HEARD: AtomicUsize = AtomicUsize::new(0);

struct Listener;

impl DocumentHandler for Listener {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        if matches!(event, DocumentEvent::SelectionChanged(_)) {
            HEARD.fetch_add(1, Ordering::SeqCst);
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

/// A third-party plugin that listens to the selection of every document (PL-6).
fn with_a_listener(registry: &Registry, _: &Host) -> Vec<ApiError> {
    let listener = DocumentListener {
        languages: Vec::new(),
        selections: true,
    };
    let plugin = Plugin {
        manifest: manifest("acme.caret", vec![listener.into()]),
        handlers: Handlers {
            document_handler: Some(Arc::new(Listener)),
            ..Handlers::default()
        },
    };
    registry
        .register(plugin, TrustLevel::ThirdParty)
        .err()
        .into_iter()
        .collect()
}

const SOURCE: &str = "acme.many.marks";

/// A third-party plugin with a decoration source; the example sets its decorations itself.
fn with_a_source(registry: &Registry, _: &Host) -> Vec<ApiError> {
    let source = DecorationSource { id: SOURCE.into() };
    let plugin = Plugin {
        manifest: manifest("acme.many", vec![source.into()]),
        handlers: Handlers::default(),
    };
    registry
        .register(plugin, TrustLevel::ThirdParty)
        .err()
        .into_iter()
        .collect()
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

/// Opens the file and waits for its tab.
async fn open(app: &Application, cx: &mut AsyncApp) -> Entity<EditorTab> {
    let arguments = vec![Argument::new("path", FILE)];
    app.runner
        .execute(OPEN_FILE.into(), arguments)
        .expect("the file opens");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        pause(cx, 20).await;
        if let Some(tab) = cx.update(|cx| app.tabs.read(cx).tab(FILE).cloned()) {
            return tab;
        }
        assert!(Instant::now() < deadline, "the file did not open");
    }
}

fn decorations_of(tab: &Entity<EditorTab>, cx: &mut AsyncApp) -> Entity<PluginDecorations> {
    cx.update(|cx| tab.read(cx).plugin_decorations().clone())
}

/// Draws frames on purpose: the window of an application that is not active gets none from the system.
async fn draw(window: AnyWindowHandle, cx: &mut AsyncApp, frames: usize) {
    for _ in 0..frames {
        let _ = cx.update(|cx| {
            cx.update_window(window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
        });
        pause(cx, 60).await;
    }
}

/// The frame of the renderer, drawn now.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    draw(window, cx, 5).await;
    let _ = std::fs::remove_file(file);
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

/// The caret after the first `marker`, and the focus in the editor, in the process.
fn caret_after(app: &Application, tab: &Entity<EditorTab>, marker: &str, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(app.window, |_, window, cx| {
            let editor = tab.read(cx).editor().clone();
            let text = editor.read(cx).text().to_string();
            let at = text.find(marker).expect("the marker") + marker.len();
            window.focus(&editor.read(cx).focus_handle(cx), cx);
            editor.update(cx, |editor, cx| editor.set_selected_range(at..at, cx));
        })
    });
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    std::fs::create_dir_all(out).expect("the directory of the pictures");
    let tab = open(app, cx).await;
    let decorations = decorations_of(&tab, cx);
    let deadline = Instant::now() + Duration::from_secs(20);
    while cx.update(|cx| decorations.read(cx).icons(cx).len()) < 2 {
        pause(cx, 50).await;
        assert!(Instant::now() < deadline, "the plugin marked nothing");
    }
    app.runner
        .execute(TOGGLE_PROBLEMS.into(), Vec::new())
        .expect("Problems");
    pause(cx, 300).await;
    // Off the text: no hover.
    let _ = cx.update(|cx| {
        cx.update_window(app.window, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(gpui_kit::MouseMoveEvent {
                    position: point(px(1.), px(1.)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })
    });
    caret_after(app, &tab, "export function", cx);
    picture(
        &out.join(format!("plugin-decorations-{theme}.png")),
        app.window,
        cx,
    )
    .await;
    let shown = cx.update(|cx| decorations.read(cx).shown(cx));
    let looks: Vec<_> = shown.iter().map(|shown| shown.look.as_str()).collect();
    println!("shown: {looks:?}");
    println!(
        "icons: {:?}",
        cx.update(|cx| decorations.read(cx).icons(cx))
    );

    caret_after(app, &tab, "  console", cx);
    let _ = cx.update(|cx| {
        cx.update_window(app.window, |_, window, cx| {
            window.dispatch_keystroke(Keystroke::parse("alt-enter").expect("a key"), cx);
        })
    });
    let document = cx.update(|cx| tab.read(cx).document().clone());
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        pause(cx, 50).await;
        let rows = cx.update(|cx| {
            let assist = assist_of(&document, cx);
            assist
                .map(|assist| assist.read(cx).pick_rows())
                .unwrap_or_default()
        });
        if !rows.is_empty() {
            println!("actions: {rows:?}");
            break;
        }
        assert!(Instant::now() < deadline, "no list of actions");
    }
    picture(
        &out.join(format!("plugin-fixes-{theme}.png")),
        app.window,
        cx,
    )
    .await;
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

/// Runs `action` in the window, then draws a frame: the time of the action and of the frame.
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

/// Types `count` keys at the caret: the times of the keys and of the frames.
async fn type_keys(
    window: AnyWindowHandle,
    count: usize,
    cx: &mut AsyncApp,
) -> (Vec<Duration>, Vec<Duration>) {
    let typed = "const значение = compute(42, \"текст\");\n";
    let (mut keys, mut frames) = (Vec::new(), Vec::new());
    for (index, character) in typed.chars().cycle().take(count).enumerate() {
        pause(cx, 30 + (index as u64 * 7) % 20).await;
        let (key_time, frame) = timed(window, cx, move |window, cx| {
            window.dispatch_keystroke(key(character), cx);
        });
        keys.push(key_time);
        frames.push(frame);
    }
    (keys, frames)
}

async fn typing(app: &Application, listening: bool, cx: &mut AsyncApp) {
    let tab = open(app, cx).await;
    caret_after(app, &tab, "компонент 250\n", cx);
    draw(app.window, cx, 3).await;
    HEARD.store(0, Ordering::SeqCst);
    let (mut keys, mut frames) = type_keys(app.window, 300, cx).await;
    pause(cx, 500).await;
    let kind = if listening {
        "a listener of the selection"
    } else {
        "no listener"
    };
    println!("5000 lines, {kind}: key ms {}", percentiles(&mut keys));
    println!("5000 lines, {kind}: frame ms {}", percentiles(&mut frames));
    println!(
        "events of the selection heard: {}",
        HEARD.load(Ordering::SeqCst)
    );
}

/// `count` decorations of every kind, one every `lines / count` lines.
fn spread(lines: u32, count: usize) -> Vec<Decoration> {
    let step = (lines / count.max(1) as u32).max(1);
    let kinds = [
        DecorationKind::Underline(Underline {
            wavy: true,
            color: ColorRole::Warning,
        }),
        DecorationKind::Underline(Underline {
            wavy: false,
            color: ColorRole::Info,
        }),
        DecorationKind::Strikethrough,
        DecorationKind::Faded,
        DecorationKind::TextColor(ColorRole::Success),
        DecorationKind::Background(ColorRole::Error),
        DecorationKind::GutterIcon(GutterIcon {
            icon: Icon::Severity(Severity::Information),
            tooltip: Some(Message::new("mark")),
            command: None,
        }),
        DecorationKind::Ruler(ColorRole::Warning),
    ];
    (0..count)
        .map(|index| {
            let line = index as u32 * step;
            Decoration {
                range: Range::new(Position::new(line, 0), Position::new(line, 6)),
                kind: kinds[index % kinds.len()].clone(),
            }
        })
        .collect()
}

async fn scroll_frames(
    app: &Application,
    tab: &Entity<EditorTab>,
    cx: &mut AsyncApp,
) -> Vec<Duration> {
    cx.update(|cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| {
            editor.set_scroll_offset(point(px(0.), px(0.)), cx)
        });
    });
    pause(cx, 100).await;
    let center = cx
        .update(|cx| {
            cx.update_window(app.window, |_, window, _| {
                let size = window.bounds().size;
                point(size.width * 0.6, size.height / 2.)
            })
        })
        .unwrap_or_default();
    let mut frames = Vec::new();
    for _ in 0..200 {
        let (_, frame) = timed(app.window, cx, move |window, cx| scroll(window, cx, center));
        frames.push(frame);
        pause(cx, 5).await;
    }
    frames
}

fn scroll(window: &mut gpui_kit::Window, cx: &mut App, at: Point<gpui_kit::Pixels>) {
    window.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(-37.))),
            ..ScrollEvent::default()
        }),
        cx,
    );
}

async fn decorations(app: &Application, count: usize, cx: &mut AsyncApp) {
    let tab = open(app, cx).await;
    let decorated = decorations_of(&tab, cx);
    caret_after(app, &tab, "компонент 5000\n", cx);
    draw(app.window, cx, 3).await;
    let mut plain_scroll = scroll_frames(app, &tab, cx).await;
    caret_after(app, &tab, "компонент 5000\n", cx);
    let (mut plain_keys, mut plain_frames) = type_keys(app.window, 100, cx).await;

    let version = app.documents.text(FILE.into()).expect("open").version;
    let marks = spread(100_000, count);
    let began = Instant::now();
    app.services
        .decorations
        .set(SOURCE.into(), FILE.into(), Some(version), marks)
        .expect("the decorations are taken");
    let set = began.elapsed();
    let began = Instant::now();
    // The editor hears of it from the store; the ranges become bytes in the background.
    let deadline = Instant::now() + Duration::from_secs(30);
    while cx.update(|cx| decorated.read(cx).shown(cx).is_empty()) {
        pause(cx, 1).await;
        assert!(Instant::now() < deadline, "the decorations were not shown");
    }
    let shown = began.elapsed();
    let [asked, built, applied] = cx.update(|cx| decorated.read(cx).timings());
    let (_, first_frame) = timed(app.window, cx, |window, _| window.refresh());
    let kinds = cx.update(|cx| decorated.read(cx).shown(cx).len());
    let icons = cx.update(|cx| decorated.read(cx).icons(cx).len());
    let ms = |time: Duration| time.as_secs_f64() * 1000.;
    println!("{count} decorations in 100000 lines: set {:.2} ms", ms(set));
    println!("from set to shown {:.2} ms (polled every 1 ms)", ms(shown));
    println!("asked for on the main thread {:.2} ms", ms(asked));
    println!("made in the background {:.2} ms", ms(built));
    println!(
        "given to the editor on the main thread {:.2} ms",
        ms(applied)
    );
    println!("first frame after them {:.2} ms", ms(first_frame));
    println!("kept by the editor: {kinds} in collections (ruler joined), {icons} icons");
    pause(cx, 300).await;
    let mut decorated_scroll = scroll_frames(app, &tab, cx).await;
    caret_after(app, &tab, "компонент 6000\n", cx);
    let (mut decorated_keys, mut decorated_frames) = type_keys(app.window, 100, cx).await;
    println!(
        "scroll 200 frames, none: frame ms {}",
        percentiles(&mut plain_scroll)
    );
    println!(
        "scroll 200 frames, {count}: frame ms {}",
        percentiles(&mut decorated_scroll)
    );
    println!(
        "typing 100 keys, none: key ms {}",
        percentiles(&mut plain_keys)
    );
    println!(
        "typing 100 keys, none: frame ms {}",
        percentiles(&mut plain_frames)
    );
    println!(
        "typing 100 keys, {count}: key ms {}",
        percentiles(&mut decorated_keys)
    );
    println!(
        "typing 100 keys, {count}: frame ms {}",
        percentiles(&mut decorated_frames)
    );
}

/// A built-in provider of the example: one refactoring wherever it is asked.
struct Refactor;

fn none<T: Send + 'static>(what: &str) -> BoxFuture<'static, Result<T, ApiError>> {
    let error = ApiError::new(
        "example.none",
        "example",
        what,
        "code actions",
        "ask for them",
    );
    Box::pin(std::future::ready(Err(error)))
}

impl LanguageHandler for Refactor {
    fn code_actions(
        &self,
        _: String,
        _: Document,
        _: Range,
        _: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        let action = CodeAction {
            title: "Extract to function in module scope".into(),
            kind: CodeActionKind::Refactoring,
            preferred: false,
            data: "extract".into(),
        };
        Box::pin(std::future::ready(Ok(vec![action])))
    }

    fn resolve_code_action(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(std::future::ready(Ok(Vec::new())))
    }

    fn complete(
        &self,
        _: String,
        _: Place,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        none("complete")
    }

    fn resolve_completion(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        none("resolve-completion")
    }

    fn hover(&self, _: String, _: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        none("hover")
    }

    fn signatures(
        &self,
        _: String,
        _: Place,
        _: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        none("signatures")
    }

    fn locate(
        &self,
        _: String,
        _: Place,
        _: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        none("locate")
    }

    fn prepare_rename(
        &self,
        _: String,
        _: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        none("prepare-rename")
    }

    fn rename(
        &self,
        _: String,
        _: Place,
        _: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        none("rename")
    }

    fn format(
        &self,
        _: String,
        _: Document,
        _: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        none("format")
    }

    fn document_symbols(
        &self,
        _: String,
        _: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        none("document-symbols")
    }

    fn line_marks(
        &self,
        _: String,
        _: Document,
        _: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        none("line-marks")
    }
}
