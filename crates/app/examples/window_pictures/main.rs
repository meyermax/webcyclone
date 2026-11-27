//! Pictures of the real window of the application, which starts the way `webcyclone` does
//! (`webcyclone_app::gpui_application` and `launch`, with the icons): a script of keys and pictures.
//!
//!   cargo run -p webcyclone-app --example window_pictures -- <script> <project> <configuration> <pictures>
//!
//! The configuration directory is the one of the user (`settings.toml` chooses the theme, for example). With
//! `WEBCYCLONE_TYPESCRIPT=<package of @typescript/native-preview for this platform>` the project gets that
//! server in `node_modules` and is trusted, as the tests with the real server do. `sh
//! scripts/window-pictures.sh` takes the pictures of the stage in both themes.
//!
//! A picture is of the window by the id of its window on the screen (`screencapture -l`, found by the PID
//! of this process). When the screen is off, or the system does not give a picture of the window, it is the
//! frame of the renderer of GPUI instead, and the line says so: `PICTURE <file> window` or
//! `PICTURE <file> renderer`.
//!
//! The script: one step a line, `#` begins a comment.
//!
//! | Step | What it does |
//! | --- | --- |
//! | `wait <ms>` | waits |
//! | `wait-for-status <text>` | waits, up to 60 s, until an item of the status bar has the text |
//! | `open <path> [<line>:<column>]` | opens a file of the project, the place from 1, and waits until it is the active one |
//! | `command <id>` | runs a command of the registry, as Find Action does |
//! | `press <keys> …` | presses keys one after another, as the keymap writes them |
//! | `type <text>` | types the text, a key a character |
//! | `tap <modifier>` | presses a modifier twice, as for `shift shift` |
//! | `pointer-away` | moves the pointer of GPUI to the bottom right: a palette selects the row under it |
//! | `right-click <x> <y>` | clicks with the right button there, in pixels of the window |
//! | `picture <name>` | takes `<pictures>/<name><suffix>.png`, the suffix from `WINDOW_PICTURES_SUFFIX` |
//! | `quit` | quits |

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::{
    App, AppContext as _, AsyncApp, InputEvent as _, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    point, px,
};
use webcyclone_app::{Reports, Startup, gpui_application, launch, running};
use webcyclone_core::{
    Paths,
    api::{
        commands::{Argument, Commands as _},
        documents::Documents as _,
        values::Value,
    },
};

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: window_pictures <script> <project> <configuration> <pictures>";
    let mut next = || PathBuf::from(args.next().unwrap_or_else(|| panic!("{usage}")));
    let (script, project, config, pictures) = (next(), next(), next(), next());
    let script = std::fs::read_to_string(&script).expect("the script can be read");
    std::fs::create_dir_all(&pictures).expect("the directory of the pictures");
    if let Ok(package) = std::env::var("WEBCYCLONE_TYPESCRIPT") {
        put_typescript(&project, &config, Path::new(&package));
    }
    let startup = Startup {
        paths: Ok(Paths::new(&config)),
        ..Startup::new(project)
    };
    gpui_application().run(move |cx| {
        launch(startup, Reports::default(), App::quit, cx);
        let steps: Vec<String> = script.lines().map(str::to_owned).collect();
        cx.spawn(async move |cx| {
            for step in steps {
                let step = step.trim();
                if step.is_empty() || step.starts_with('#') {
                    continue;
                }
                println!("STEP {step}");
                do_step(step, &pictures, cx).await;
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The server of the tests in `node_modules` of the project, which the configuration trusts.
fn put_typescript(project: &Path, config: &Path, package: &Path) {
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-arm64",
        ("macos", _) => "darwin-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("linux", _) => "linux-x64",
        (_, "aarch64") => "win32-arm64",
        _ => "win32-x64",
    };
    let native = project.join(format!("node_modules/@typescript/typescript-{platform}"));
    if !native.exists() {
        std::fs::create_dir_all(native.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(package, &native).unwrap();
    }
    let manifest = project.join("node_modules/typescript/package.json");
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    std::fs::write(
        manifest,
        "{\"name\": \"typescript\", \"version\": \"7.0.2\"}",
    )
    .unwrap();
    let root = project.canonicalize().unwrap();
    let text = format!("projects = [{:?}]\n", root.to_str().unwrap());
    std::fs::write(config.join("trusted-projects.toml"), text).unwrap();
}

async fn do_step(step: &str, pictures: &Path, cx: &mut AsyncApp) {
    let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
    let executor = cx.background_executor().clone();
    let timer = |ms: u64| executor.timer(Duration::from_millis(ms));
    match verb {
        "wait" => timer(rest.parse().expect("milliseconds")).await,
        "wait-for-status" => {
            let deadline = Instant::now() + Duration::from_secs(60);
            while Instant::now() < deadline {
                let found = cx.update(|cx| {
                    let app = running(cx).expect("the application runs");
                    let items = app.services.status_items.items("en");
                    items.iter().any(|item| item.text.contains(rest))
                });
                if found {
                    return;
                }
                timer(100).await;
            }
            println!("TIMEOUT {rest}");
        }
        "open" => {
            let mut parts = rest.split(' ');
            let path = parts.next().expect("a path");
            let mut arguments = vec![Argument::new("path", path)];
            if let Some((line, column)) = parts.next().and_then(|place| place.split_once(':')) {
                let number = |text: &str| Value::Integer(text.parse::<i64>().unwrap() - 1);
                arguments.push(Argument::new("line", number(line)));
                arguments.push(Argument::new("character", number(column)));
            }
            run_command("editor.open-file", arguments, cx);
            // The command opens it in the background: the next keys are for it.
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                let active = cx.update(|cx| {
                    let app = running(cx).expect("the application runs");
                    app.documents.active().map(|active| active.path)
                });
                if active.as_deref() == Some(path) {
                    break;
                }
                timer(50).await;
            }
            timer(300).await;
        }
        "command" => run_command(rest, Vec::new(), cx),
        "press" => {
            for keys in rest.split(' ') {
                press(keys, cx);
                timer(80).await;
            }
        }
        "type" => {
            for character in rest.chars() {
                type_character(character, cx);
                timer(30).await;
            }
        }
        "tap" => {
            let pressed = Modifiers {
                shift: rest == "shift",
                control: rest == "ctrl",
                alt: rest == "alt",
                platform: rest == "cmd",
                function: false,
            };
            for modifiers in [pressed, Modifiers::default()].repeat(2) {
                in_window(cx, |window, cx| {
                    let capslock = window.capslock();
                    let event = ModifiersChangedEvent {
                        modifiers,
                        capslock,
                    };
                    window.dispatch_event(event.to_platform_input(), cx);
                });
                timer(50).await;
            }
        }
        "pointer-away" => in_window(cx, |window, cx| {
            let size = window.viewport_size();
            let event = MouseMoveEvent {
                position: point(size.width - px(40.), size.height - px(60.)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            window.dispatch_event(event.to_platform_input(), cx);
        }),
        "right-click" => {
            let mut numbers = rest
                .split(' ')
                .map(|number| number.parse::<f32>().expect("pixels"));
            let (x, y) = (numbers.next().unwrap(), numbers.next().unwrap());
            let position = point(px(x), px(y));
            let button = MouseButton::Right;
            in_window(cx, |window, cx| {
                let modifiers = Modifiers::default();
                let down = MouseDownEvent {
                    button,
                    position,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                };
                window.dispatch_event(down.to_platform_input(), cx);
                let up = MouseUpEvent {
                    button,
                    position,
                    modifiers,
                    click_count: 1,
                };
                window.dispatch_event(up.to_platform_input(), cx);
            });
        }
        "picture" => {
            let suffix = std::env::var("WINDOW_PICTURES_SUFFIX").unwrap_or_default();
            picture(&pictures.join(format!("{rest}{suffix}.png")), cx).await;
        }
        "quit" => {
            cx.update(|cx| cx.quit());
        }
        other => println!("UNKNOWN STEP {other}"),
    }
}

fn run_command(id: &str, arguments: Vec<Argument>, cx: &mut AsyncApp) {
    let done = cx.update(|cx| {
        let app = running(cx).expect("the application runs");
        app.runner.execute(id.into(), arguments)
    });
    if let Err(error) = done {
        println!("REFUSED {id}: {error}");
    }
}

fn in_window(cx: &mut AsyncApp, update: impl FnOnce(&mut gpui_kit::Window, &mut App)) {
    let window = cx.update(|cx| running(cx).expect("the application runs").window);
    let _ = cx.update_window(window, |_, window, cx| update(window, cx));
}

/// As the system gives a keystroke: Enter and Tab as events, the rest as keystrokes of GPUI.
fn press(keys: &str, cx: &mut AsyncApp) {
    let os = gpui_kit::OperatingSystem::Mac;
    let key = Keystroke::parse_with_os(keys, os).unwrap_or_else(|_| panic!("keys {keys}"));
    in_window(cx, |window, cx| {
        if matches!(key.key.as_str(), "enter" | "tab") {
            let down = KeyDownEvent {
                keystroke: key.clone(),
                is_held: false,
                prefer_character_input: false,
            };
            window.dispatch_event(down.to_platform_input(), cx);
        } else {
            window.dispatch_keystroke(key.clone(), cx);
        }
        let up = KeyUpEvent { keystroke: key };
        window.dispatch_event(up.to_platform_input(), cx);
    });
}

fn type_character(character: char, cx: &mut AsyncApp) {
    let text = character.to_string();
    let os = gpui_kit::OperatingSystem::Mac;
    let mut key = Keystroke::parse_with_os(&text, os)
        .unwrap_or_else(|_| Keystroke::parse_with_os("a", os).unwrap());
    key.key = text.clone();
    key.key_char = Some(text);
    in_window(cx, |window, cx| {
        window.dispatch_keystroke(key, cx);
    });
}

/// The picture of the window on the screen, else the frame of the renderer.
async fn picture(file: &Path, cx: &mut AsyncApp) {
    // The frame with the last changes is drawn.
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    let _ = std::fs::remove_file(file);
    if let Some(id) = window_number() {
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
    let frame = cx.update(|cx| {
        let window = running(cx).expect("the application runs").window;
        cx.update_window(window, |_, window, _| window.render_to_image())
    });
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

/// The number of the biggest window of this process on the screen, by `CGWindowListCopyWindowInfo`.
fn window_number() -> Option<String> {
    let script = format!(
        "ObjC.import('CoreGraphics');\
         var list = ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0));\
         var best = null, area = 0;\
         for (var i = 0; i < list.count; i++) {{\
           var w = list.objectAtIndex(i);\
           if (w.objectForKey('kCGWindowOwnerPID').js != {pid} || w.objectForKey('kCGWindowLayer').js != 0) continue;\
           var b = w.objectForKey('kCGWindowBounds');\
           var a = b.objectForKey('Width').js * b.objectForKey('Height').js;\
           if (a > area) {{ area = a; best = w.objectForKey('kCGWindowNumber').js; }}\
         }}\
         best === null ? '' : String(best);",
        pid = std::process::id()
    );
    let found = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", &script])
        .output()
        .ok()?;
    let number = String::from_utf8_lossy(&found.stdout).trim().to_owned();
    (!number.is_empty()).then_some(number)
}
