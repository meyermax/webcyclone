//! A language of a third-party plugin and its server in the real window (PL-11, docs/decisions/0077): the
//! pictures of a file of TOML with a comment that Comment with Line Comment wrote and the diagnostic of the
//! server in the text and in Problems, in both themes. The application starts as `webcyclone_app::start` puts a
//! project together, without activating itself: the window does not take the focus, its frames are drawn on
//! purpose and the pictures are the frames of the renderer (`render_to_image`).
//!
//!   cargo run --release -p webcyclone-app --example plugin_languages -- pictures <light|dark> <config> <project> <pictures>
//!
//! The server is a script of `sh`: it says hello and what is wrong with the file, then reads what it is told
//! until it is ended. The plugin is registered as the host of plugins registers one, third-party, without code.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, Focusable as _, Modifiers,
    PlatformInput, point, px,
};
use webcyclone_app::{Application, Startup, start};
use webcyclone_core::{
    Paths, Registry, TrustLevel,
    api::{
        Handlers, Host, Plugin, VERSION,
        commands::{Argument, Commands as _},
        errors::ApiError,
        language_servers::{LanguageServer, ProgramPlace, ServerCommand, ServerProgram},
        languages::{Delimiters, Feature, Language},
        manifest::{Manifest, Permissions, StringResource},
    },
};
use webcyclone_editor::{COMMENT_LINE, EditorTab, OPEN_FILE, TOGGLE_PROBLEMS};

const FILE: &str = "Cargo.toml";

thread_local! {
    /// The script of the server for `with_toml`, which is called in the main thread.
    static SCRIPT: std::cell::RefCell<String> = std::cell::RefCell::default();
}
const TEXT: &str = "[package]\nname = \"example\"\nversion =\nedition = \"2024\"\n\n[dependencies]\nserde = \"1\"\n";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: plugin_languages pictures <light|dark> <config> <project> <pictures>";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    assert_eq!(arg(0), "pictures", "{usage}");
    let (theme, config, project, out) = (
        arg(1),
        PathBuf::from(arg(2)),
        PathBuf::from(arg(3)),
        PathBuf::from(arg(4)),
    );
    std::fs::create_dir_all(&project).expect("the project");
    std::fs::create_dir_all(&config).expect("the configuration");
    let project = project.canonicalize().expect("the project");
    std::fs::write(project.join(FILE), TEXT).expect("the file");
    let settings = format!("[ui]\ntheme = \"themes.{theme}\"\n[editor]\nautosave = false\n");
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    // A function pointer takes nothing along: the script goes through a variable of the main thread.
    let script = script(&project);
    webcyclone_app::gpui_application().run(move |cx| {
        SCRIPT.with(|cell| *cell.borrow_mut() = script);
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            register_plugins: with_toml,
            register_plugins_with_views: |_, _| webcyclone_app::RegisteredViews::default(),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            pause(cx, 500).await;
            pictures(&app, &theme, &out, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// One message of the protocol with its header, as `printf` writes it.
fn framed(body: &str) -> String {
    format!("Content-Length: {}\\r\\n\\r\\n{body}", body.len())
}

/// The server: hello, a second later — after the comment of the example — the diagnostic of the version without
/// a value, for the text the client has then, then it reads until it is ended.
fn script(root: &Path) -> String {
    let hello = r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{"textDocumentSync":1},"serverInfo":{"name":"example","version":"1.0"}}}"#;
    let uri = format!("file://{}/{FILE}", root.display());
    let diagnostics = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{{"uri":"{uri}","diagnostics":[{{"range":{{"start":{{"line":2,"character":0}},"end":{{"line":2,"character":7}}}},"severity":1,"message":"Expected a value after `=`","source":"example"}}]}}}}"#
    );
    format!(
        "printf '{}'; sleep 1; printf '{}'; exec cat > /dev/null",
        framed(hello),
        framed(&diagnostics)
    )
}

/// The built-in plugins of the build without the server of TypeScript, and TOML of a third-party plugin.
fn with_toml(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut problems = webcyclone_app::register_builtin_plugins(registry, host);
    let _ = registry.unregister("lsp");
    let pair = |open: &str, close: &str| Delimiters {
        open: open.into(),
        close: close.into(),
    };
    let language = Language {
        id: "toml".into(),
        name_key: "language".into(),
        extensions: vec!["toml".into()],
        file_names: vec!["Cargo.lock".into()],
        comment: Some("#".into()),
        block_comment: None,
        brackets: vec![pair("[", "]"), pair("{", "}")],
        auto_closing: vec![pair("[", "]"), pair("\"", "\"")],
        grammar: None,
    };
    let server = LanguageServer {
        id: "acme.toml.server".into(),
        title_key: "server".into(),
        languages: vec!["toml".into()],
        program: ServerProgram::Command(ServerCommand {
            program: "sh".into(),
            place: ProgramPlace::System,
            arguments: vec!["-c".into(), SCRIPT.with(|cell| cell.borrow().clone())],
        }),
        initialization: None,
        settings: None,
        features: vec![Feature::Completion],
        completion_triggers: Vec::new(),
        signature_triggers: Vec::new(),
    };
    let plugin = Plugin {
        manifest: Manifest {
            id: "acme.toml".into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: VERSION.into(),
            contributions: vec![language.into(), server.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"TOML\"\nlanguage = \"TOML\"\nserver = \"TOML Example\"\n".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: Some(Permissions {
                processes: vec!["sh".into()],
                ..Permissions::default()
            }),
        },
        handlers: Handlers::default(),
    };
    problems.extend(registry.register(plugin, TrustLevel::ThirdParty).err());
    problems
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
    let document = cx.update(|cx| tab.read(cx).document().clone());
    let language = cx.update(|cx| document.read(cx).language().to_owned());
    println!("language: {language}");
    caret_after(app, &tab, "edition", cx);
    app.runner
        .execute(COMMENT_LINE.into(), Vec::new())
        .expect("Comment with Line Comment");
    let deadline = Instant::now() + Duration::from_secs(20);
    while app
        .services
        .diagnostics
        .of(FILE)
        .iter()
        .all(|published| published.diagnostics.is_empty())
    {
        pause(cx, 50).await;
        draw(app.window, cx, 1).await;
        assert!(Instant::now() < deadline, "the server said nothing");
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
    caret_after(app, &tab, "version =", cx);
    let text = cx.update(|cx| document.read(cx).editor().read(cx).text().to_string());
    println!("text: {text:?}");
    let status = app.services.status_items.items("en");
    let status: Vec<_> = status.into_iter().map(|item| item.text).collect();
    println!("status: {status:?}");
    picture(
        &out.join(format!("plugin-language-{theme}.png")),
        app.window,
        cx,
    )
    .await;
}
