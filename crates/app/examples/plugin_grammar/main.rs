//! The grammar of a language of a plugin in the real window (PL-11, AR-4, UI-5, docs/decisions/0080): the pictures
//! of a file of the language coloured by the grammar of the plugin in both themes, and the measures — typing in a
//! file of 10 000 lines of the language of the plugin against the same text in the built-in JSON, the time to the
//! first colours after opening, the memory of a document. The application starts as `webcyclone_app::start` puts
//! a project together, without activating itself: the window does not take the focus, its frames are drawn on
//! purpose, the pictures are the frames of the renderer (`render_to_image`). For the measures pass
//! `-NSAppSleepDisabled YES`: App Nap stalls an inactive process.
//!
//!   cargo run --release -p webcyclone-app --example plugin_grammar -- pictures <light|dark> <config> <project> <pictures>
//!   cargo run --release -p webcyclone-app --example plugin_grammar -- measure <config> <project> -NSAppSleepDisabled YES
//!
//! The plugin is a folder of the global plugins: `plugin.toml` with the language `jsonl`, the module of the
//! grammar of JSON the tests of the host run (`crates/plugin_host/tests/grammars/json.wasm`, built by the SDK)
//! and the query of gpui-kit for JSON.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, EntityInputHandler as _, Modifiers,
    PlatformInput, component::highlighter::LanguageRegistry, component::input::EditorState, point,
    px,
};
use webcyclone_app::{Application, Startup, start};
use webcyclone_core::{
    Paths,
    api::commands::{Argument, Commands as _},
};
use webcyclone_editor::{EditorTab, OPEN_FILE};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: plugin_grammar pictures <light|dark> <config> <project> <pictures> | measure <config> <project>";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let (mode, theme, config, project, out) = match arg(0).as_str() {
        "pictures" => (
            "pictures",
            arg(1),
            PathBuf::from(arg(2)),
            PathBuf::from(arg(3)),
            Some(PathBuf::from(arg(4))),
        ),
        "measure" => (
            "measure",
            "light".to_owned(),
            PathBuf::from(arg(1)),
            PathBuf::from(arg(2)),
            None,
        ),
        _ => panic!("{usage}"),
    };
    std::fs::create_dir_all(&project).expect("the project");
    std::fs::create_dir_all(&config).expect("the configuration");
    let project = project.canonicalize().expect("the project");
    let settings = format!("[ui]\ntheme = \"themes.{theme}\"\n[editor]\nautosave = false\n");
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    write_plugin(&Paths::new(&config).plugins().join("acme.lines"));
    match mode {
        "pictures" => std::fs::write(project.join("example.jsonl"), EXAMPLE).expect("the file"),
        _ => {
            let text = big(10_000);
            for name in ["big.jsonl", "big.json"] {
                std::fs::write(project.join(name), &text).expect("the file");
            }
            for copy in 0..5 {
                std::fs::write(project.join(format!("copy{copy}.jsonl")), &text).expect("the file");
                std::fs::write(project.join(format!("copy{copy}.json")), &text).expect("the file");
            }
        }
    }
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            register_plugins_with_views: |_, _| webcyclone_app::RegisteredViews::default(),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            pause(cx, 500).await;
            match &out {
                Some(out) => pictures(&app, &theme, out, cx).await,
                None => measure(&app, cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// A file of JSON Lines with each kind of token.
const EXAMPLE: &str = r#"{"id": 1, "name": "Ada", "tags": ["math", "engines"], "born": 1815, "active": false}
{"id": 2, "name": "Grace \"Amazing\"", "tags": [], "born": 1906, "active": true, "note": null}
{"id": 3, "name": "Linus", "scores": [9.5, -2, 3e8], "address": {"city": "Helsinki", "zip": "00100"}}
{"id": 4, "name": "Unicode \u00e9\u00e8", "nested": {"deep": {"deeper": [1, [2, [3]]]}}}
"#;

/// JSON Lines of `count` lines.
fn big(count: usize) -> String {
    let mut text = String::new();
    for n in 0..count {
        text.push_str(&format!(
            "{{\"id\": {n}, \"name\": \"item {n} \\u00e9\", \"tags\": [\"a\", \"b\"], \"price\": -{n}.5e2, \"ok\": true, \"none\": null}}\n"
        ));
    }
    text
}

fn write_plugin(folder: &Path) {
    std::fs::create_dir_all(folder.join("grammar")).expect("the folder of the plugin");
    std::fs::create_dir_all(folder.join("strings")).expect("the strings");
    let module =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin_host/tests/grammars/json.wasm");
    std::fs::copy(module, folder.join("grammar/json.wasm")).expect("the module");
    let json = LanguageRegistry::singleton()
        .language("json")
        .expect("the grammar of JSON of gpui-kit");
    std::fs::write(
        folder.join("grammar/highlights.scm"),
        json.highlights.as_ref(),
    )
    .expect("the query");
    std::fs::write(
        folder.join("grammar/folds.scm"),
        "(object) @fold\n(array) @fold\n",
    )
    .expect("the folds");
    let manifest = "id = \"acme.lines\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\n\
        [[language]]\nid = \"jsonl\"\nname-key = \"language\"\nextensions = [\"jsonl\"]\n\
        brackets = [{ open = \"[\", close = \"]\" }, { open = \"{\", close = \"}\" }]\n\
        auto-closing = [{ open = \"\\\"\", close = \"\\\"\" }]\n\
        grammar = { module = \"grammar/json.wasm\", highlights = \"grammar/highlights.scm\", folds = \"grammar/folds.scm\" }\n";
    std::fs::write(folder.join("plugin.toml"), manifest).expect("plugin.toml");
    std::fs::write(
        folder.join("strings/en.toml"),
        "name = \"JSON Lines\"\nlanguage = \"JSON Lines\"\n",
    )
    .expect("strings");
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

/// Opens a file and waits for its tab.
async fn open(app: &Application, file: &str, cx: &mut AsyncApp) -> Entity<EditorTab> {
    let arguments = vec![Argument::new("path", file)];
    app.runner
        .execute(OPEN_FILE.into(), arguments)
        .expect("the file opens");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        pause(cx, 2).await;
        if let Some(tab) = cx.update(|cx| app.tabs.read(cx).tab(file).cloned()) {
            return tab;
        }
        assert!(Instant::now() < deadline, "the file did not open");
    }
}

/// Draws a frame on purpose: the window of an application that is not active gets none from the system.
fn draw(window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    });
}

fn editor_of(tab: &Entity<EditorTab>, cx: &mut AsyncApp) -> Entity<EditorState> {
    cx.update(|cx| tab.read(cx).editor().clone())
}

/// Whether the first bytes of the text have a colour of the highlighter.
fn coloured(app: &Application, editor: &Entity<EditorState>, cx: &mut AsyncApp) -> bool {
    let _ = app;
    cx.update(|cx| {
        let theme = gpui_kit::component::Theme::global(cx)
            .highlight_theme
            .clone();
        let editor = editor.read(cx);
        let end = editor.text().len().min(4000);
        let styles = editor.read_highlighter(|highlighter| highlighter.styles(&(0..end), &*theme));
        styles.is_some_and(|styles| styles.iter().any(|(_, style)| style.color.is_some()))
    })
}

/// Waits for the first colours, drawing frames meanwhile; the time from `since`.
async fn first_colours(
    app: &Application,
    tab: &Entity<EditorTab>,
    since: Instant,
    cx: &mut AsyncApp,
) -> Duration {
    let editor = editor_of(tab, cx);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        draw(app.window, cx);
        if coloured(app, &editor, cx) {
            return since.elapsed();
        }
        assert!(Instant::now() < deadline, "no colours");
        pause(cx, 1).await;
    }
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    std::fs::create_dir_all(out).expect("the directory of the pictures");
    let tab = open(app, "example.jsonl", cx).await;
    let took = first_colours(app, &tab, Instant::now(), cx).await;
    let language = cx.update(|cx| tab.read(cx).document().read(cx).language().to_owned());
    println!("language: {language}, coloured in {took:.1?}");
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
    for _ in 0..5 {
        draw(app.window, cx);
        pause(cx, 60).await;
    }
    let file = out.join(format!("plugin-grammar-{theme}.png"));
    let _ = std::fs::remove_file(&file);
    let frame =
        cx.update(|cx| cx.update_window(app.window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(&file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

async fn measure(app: &Application, cx: &mut AsyncApp) {
    // The first document of the language of the plugin compiles the module: once a process, apart.
    for (file, what) in [
        ("big.jsonl", "the language of the plugin"),
        ("big.json", "the built-in JSON"),
    ] {
        let started = Instant::now();
        let tab = open(app, file, cx).await;
        let took = first_colours(app, &tab, started, cx).await;
        println!("{what}: the first colours of 10 000 lines {took:.1?} after Open File");
        typing(app, &tab, what, cx).await;
    }
    for (extension, what) in [
        ("jsonl", "the language of the plugin"),
        ("json", "the built-in JSON"),
    ] {
        let before = resident_bytes();
        let mut times = Vec::new();
        for copy in 0..5 {
            let started = Instant::now();
            let tab = open(app, &format!("copy{copy}.{extension}"), cx).await;
            times.push(first_colours(app, &tab, started, cx).await);
        }
        pause(cx, 500).await;
        let grown = resident_bytes().saturating_sub(before);
        report(
            &format!("{what}: the first colours of another document of 10 000 lines"),
            &times,
        );
        println!(
            "{what}: memory of a document of 10 000 lines {:.1} MiB",
            grown as f64 / 5. / 1048576.
        );
    }
}

/// 200 characters typed in the middle, 25 ms apart: the time of each keystroke on the thread of the window, its
/// input and the frame that shows it.
async fn typing(app: &Application, tab: &Entity<EditorTab>, what: &str, cx: &mut AsyncApp) {
    let editor = editor_of(tab, cx);
    let at = cx.update(|cx| {
        let text = editor.read(cx).text().to_string();
        let middle = text.len() / 2;
        middle + text[middle..].find("item").expect("a word")
    });
    cx.update(|cx| editor.update(cx, |editor, cx| editor.set_selected_range(at..at, cx)));
    let mut input = Vec::new();
    let mut frames = Vec::new();
    for n in 0..200 {
        let character = ["x", "y", " ", "z"][n % 4];
        let (took_input, took_frame) = cx
            .update(|cx| {
                cx.update_window(app.window, |_, window, cx| {
                    let started = Instant::now();
                    editor.update(cx, |editor, cx| {
                        editor.replace_text_in_range(None, character, window, cx)
                    });
                    let typed = started.elapsed();
                    window.refresh();
                    window.draw(cx).clear(cx);
                    (typed, started.elapsed())
                })
            })
            .expect("the window");
        input.push(took_input);
        frames.push(took_frame);
        pause(cx, 25).await;
    }
    report(&format!("{what}: a keystroke, its input"), &input);
    report(
        &format!("{what}: a keystroke, its input and its frame"),
        &frames,
    );
    colours_after_a_keystroke(app, &editor, what, cx).await;
}

/// A quote typed before a number on 20 lines: the time until the number has the colour of a string, as the
/// highlighter shows it. The highlighter of gpui-kit parses in the background too.
async fn colours_after_a_keystroke(
    app: &Application,
    editor: &Entity<EditorState>,
    what: &str,
    cx: &mut AsyncApp,
) {
    let colour_at = |at: usize, cx: &mut AsyncApp| {
        cx.update(|cx| {
            let theme = gpui_kit::component::Theme::global(cx)
                .highlight_theme
                .clone();
            let styles = editor
                .read(cx)
                .read_highlighter(|highlighter| highlighter.styles(&(at..at + 1), &*theme));
            styles.and_then(|styles| styles.first().and_then(|(_, style)| style.color))
        })
    };
    let mut times = Vec::new();
    for line in 0..20 {
        let at = cx.update(|cx| {
            let text = editor.read(cx).text().to_string();
            let start = text
                .match_indices('\n')
                .nth(1000 + line * 300)
                .map_or(0, |(at, _)| at + 1);
            start + text[start..].find("-").expect("a number")
        });
        let before = colour_at(at, cx);
        cx.update(|cx| editor.update(cx, |editor, cx| editor.set_selected_range(at..at, cx)));
        let started = Instant::now();
        let _ = cx.update(|cx| {
            cx.update_window(app.window, |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.replace_text_in_range(None, "\"", window, cx)
                });
            })
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while colour_at(at + 1, cx) == before {
            assert!(Instant::now() < deadline, "the colours did not change");
            pause(cx, 1).await;
        }
        times.push(started.elapsed());
        pause(cx, 50).await;
    }
    report(
        &format!("{what}: a quote typed, until the colours show it"),
        &times,
    );
}

fn report(what: &str, times: &[Duration]) {
    let mut sorted = times.to_vec();
    sorted.sort();
    let median = sorted[sorted.len() / 2];
    let p95 = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)];
    let worst = sorted[sorted.len() - 1];
    println!(
        "{what}: median {median:.2?}, 95% {p95:.2?}, worst {worst:.2?} of {}",
        sorted.len()
    );
}

fn resident_bytes() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    let kib: u64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .expect("KiB");
    kib * 1024
}
