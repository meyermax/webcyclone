//! The dialogs of the services of plugins in the real window, for the reports (docs/decisions/0073): the
//! confirmation of a third-party plugin with its name, its prompt for a line of text, the question before the
//! project closes with what the plugins would lose, and the question before quitting with a document that is not
//! saved and those marks. The application starts as `webcyclone_app::start` puts a project together, without
//! activating itself: the window does not take the focus, and the pictures are frames of the renderer of GPUI,
//! drawn on purpose (`Window::render_to_image`).
//!
//!   cargo run -p webcyclone-app --example plugin_dialogs -- <light|dark> <config> <project> <pictures>
//!
//! Pictures: `<pictures>/step-6-{confirm,prompt,leaving,quit}-<theme>.png`. The process quits by itself. No
//! secret is ever asked for: the keychain is not touched.

use std::{
    cell::RefCell,
    future::ready,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Keystroke};
use webcyclone_app::{Application, CLOSE_PROJECT, QUIT, Startup, start};
use webcyclone_core::{
    Paths, Registry, TrustLevel,
    api::{
        Handlers, Host, Plugin,
        commands::{Argument, Commands as _},
        dialogs::Confirmation,
        errors::ApiError,
        manifest::{Manifest, StringResource},
        texts::{Message, MessageArgument},
    },
};
use webcyclone_editor::OPEN_FILE;

const FILE: &str = "notes.md";

thread_local! {
    static HOSTS: RefCell<Vec<(String, Host)>> = const { RefCell::new(Vec::new()) };
}

fn host_of(id: &str) -> Host {
    HOSTS.with(|hosts| {
        let hosts = hosts.borrow();
        let found = hosts.iter().find(|(known, _)| known == id);
        found.map(|(_, host)| host.clone()).expect("registered")
    })
}

fn plugin(id: &str, name: &str) -> Plugin {
    use webcyclone_core::api::{
        commands::{Command, Parameter},
        dialogs::TextPrompt,
        manifest::Contribution,
        values::ValueKind,
    };
    let command = |command: &str, parameter: &str| -> Contribution {
        Command {
            id: command.into(),
            title_key: "title".into(),
            condition: None,
            parameters: vec![Parameter {
                name: parameter.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into()
    };
    let contributions = vec![
        command(&format!("{id}.forget"), "what"),
        Confirmation {
            id: format!("{id}.ask"),
            title_key: "ask".into(),
            text_key: "forget".into(),
            confirm_key: "button".into(),
            command: format!("{id}.forget"),
        }
        .into(),
        command(&format!("{id}.named"), "text"),
        TextPrompt {
            id: format!("{id}.name"),
            title_key: "name".into(),
            placeholder_key: Some("placeholder".into()),
            command: format!("{id}.named"),
        }
        .into(),
    ];
    let texts = format!(
        "plugin = \"{name}\"\ntitle = \"Forget\"\nask = \"Forget the done items?\"\n\
         forget = \"%{{count}} done items are forgotten for good: this cannot be undone.\"\nbutton = \"Forget\"\n\
         name = \"New List\"\nplaceholder = \"The name of the list\"\nsync = \"syncs the lists with the server\""
    );
    Plugin {
        manifest: Manifest {
            id: id.into(),
            name_key: "plugin".into(),
            version: "1.0.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: texts,
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Quiet)),
            ..Handlers::default()
        },
    }
}

/// Commands that do nothing: the pictures show the questions, not what follows.
struct Quiet;

impl webcyclone_core::api::command_handler::CommandHandler for Quiet {
    fn run(
        &self,
        _command: String,
        _args: Vec<Argument>,
    ) -> webcyclone_core::api::BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(ready(Ok(())))
    }
}

/// The plugins of the build, a third-party plugin and a built-in one of the example.
fn register(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    for (id, name, trust) in [
        ("acme.todo", "Todo", TrustLevel::ThirdParty),
        ("sync", "Sync", TrustLevel::BuiltIn),
    ] {
        let own = registry.host_of(host, id);
        HOSTS.with(|hosts| hosts.borrow_mut().push((id.to_owned(), own)));
        errors.extend(registry.register(plugin(id, name), trust).err());
    }
    errors
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: plugin_dialogs <light|dark> <config> <project> <pictures>";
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
    std::fs::write(project.join(FILE), "# Notes\n").expect("a file");
    let settings = format!("[ui]\ntheme = \"themes.{theme}\"\n[editor]\nautosave = false\n");
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            register_plugins: register,
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            pause(cx, 800).await;
            pictures(&app, &theme, &out, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    let (todo, sync) = (host_of("acme.todo"), host_of("sync"));
    let window = app.window;

    let texts = vec![MessageArgument {
        name: "count".into(),
        value: "3".into(),
    }];
    let arguments = vec![Argument::new("what", "done")];
    todo.dialogs
        .confirm("acme.todo.ask".into(), texts, arguments)
        .expect("asked");
    picture(&out.join(format!("step-6-confirm-{theme}.png")), window, cx).await;
    press(window, "escape", cx).await;

    todo.dialogs
        .ask_text(
            "acme.todo.name".into(),
            "Groceries".into(),
            None,
            Vec::new(),
        )
        .expect("asked");
    picture(&out.join(format!("step-6-prompt-{theme}.png")), window, cx).await;
    press(window, "escape", cx).await;

    sync.leaving
        .mark(Some(Message::new("sync")))
        .expect("marked");
    todo.leaving
        .mark(Some(Message::new("sync")))
        .expect("marked");
    let context = cx.update(|cx| {
        cx.update_window(window, |_, window, _| {
            webcyclone_ui::commands::context_keys(window)
        })
    });
    let context = context.expect("the window");
    app.runner.run(CLOSE_PROJECT, &context);
    picture(&out.join(format!("step-6-leaving-{theme}.png")), window, cx).await;
    press(window, "escape", cx).await;

    let arguments = vec![Argument::new("path", FILE)];
    app.runner
        .execute(OPEN_FILE.into(), arguments)
        .expect("the file opens");
    pause(cx, 500).await;
    type_text(window, "Buy milk. ", cx).await;
    todo.leaving.mark(None).expect("over");
    app.runner.run(QUIT, &context);
    picture(&out.join(format!("step-6-quit-{theme}.png")), window, cx).await;
    press(window, "escape", cx).await;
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

async fn press(window: AnyWindowHandle, key: &str, cx: &mut AsyncApp) {
    draw(window, cx);
    let _ = cx.update(|cx| {
        let key = Keystroke::parse_with_os(key, cx.platform_info().os).expect("a key");
        cx.update_window(window, |_, window, cx| {
            window.dispatch_keystroke(key, cx);
        })
    });
    pause(cx, 400).await;
    draw(window, cx);
}

/// Text typed at once, as an input method gives it.
async fn type_text(window: AnyWindowHandle, text: &str, cx: &mut AsyncApp) {
    draw(window, cx);
    let _ = cx.update(|cx| {
        let first = text.chars().next().expect("a text").to_string();
        let mut key = Keystroke::parse_with_os(&first, cx.platform_info().os).expect("a key");
        key.key_char = Some(text.to_owned());
        cx.update_window(window, |_, window, cx| {
            window.dispatch_keystroke(key, cx);
        })
    });
    pause(cx, 200).await;
    draw(window, cx);
}

/// The frame of the renderer after the dialogs of gpui-kit have faded in.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    for _ in 0..6 {
        pause(cx, 200).await;
        draw(window, cx);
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
