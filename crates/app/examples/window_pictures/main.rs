//! Pictures of the real window of the application, which starts the way `webcyclone` does
//! (`webcyclone_app::gpui_application` and `launch_any`, with the icons): a script of keys and pictures.
//!
//!   cargo run -p webcyclone-app --example window_pictures -- <script> <project> <configuration> <pictures>
//!
//! The configuration directory is the one of the user (`settings.toml` chooses the theme, for example). With
//! `WEBCYCLONE_TYPESCRIPT=<package of @typescript/native-preview for this platform>` the project gets that
//! server in `node_modules` and is trusted, as the tests with the real server do; so does every directory of
//! `open-project`. `sh
//! scripts/window-pictures.sh` takes the pictures of the stage in both themes.
//!
//! A picture is of the window by the id of its window on the screen (`screencapture -l`, found by the PID
//! of this process). When the screen is off, or the system does not give a picture of the window, it is the
//! frame of the renderer of GPUI instead, and the line says so: `PICTURE <file> window` or
//! `PICTURE <file> renderer`.
//!
//! The keys, the commands and the pictures go to the window in front: the one of the project in front (UI-8),
//! else the window without a project.
//!
//! The script: one step a line, `#` begins a comment.
//!
//! | Step | What it does |
//! | --- | --- |
//! | `wait <ms>` | waits |
//! | `wait-for-status <text>` | waits, up to 60 s, until an item of the status bar has the text |
//! | `open <path> [<line>:<column>]` | opens a file of the project, the place from 1, and waits until it is the active one |
//! | `command <id>` | runs a command of the registry in the window in front, as Find Action does |
//! | `open-project <path>` | opens another directory as a project, as Open Project… does, and waits for it; a relative path is in the project of the start |
//! | `windows` | prints the windows of the process: their numbers and titles, the one in front first |
//! | `tabs` | prints the tabs of the window in front, as the system has them |
//! | `projects` | prints every project: the title of its window, whether it is seen, its tabs |
//! | `project-windows` | the same for every window of a project, also of one that waits (REL-3): whether it is put together |
//! | `move-tab-out` | the tab in front goes to a window of its own, as Move Tab to New Window of the system |
//! | `merge-all` | every window of the projects becomes a tab of the one in front, as Merge All Windows |
//! | `minimize`, `fullscreen` | the window in front is minimized, goes to full screen or back |
//! | `close-window` | the window in front closes, as by its button when nothing asks |
//! | `reopen` | what a click on the icon in the Dock does without a window shown |
//! | `alive` | prints the number of the windows of the process, which still runs |
//! | `press <keys> …` | presses keys one after another, as the keymap writes them |
//! | `type <text>` | types the text, a key a character |
//! | `tap <modifier>` | presses a modifier twice, as for `shift shift` |
//! | `pointer-away` | moves the pointer of GPUI to the bottom right: a palette selects the row under it |
//! | `right-click <x> <y>` | clicks with the right button there, in pixels of the window |
//! | `click <x> <y>` | clicks with the left button there, in pixels of the window: `click 100 16` is the button of the project in the title bar (UI-9) |
//! | `head <path> <text>` | writes `<path>/.git/HEAD` in the project of the start: the branch the list of projects shows (UI-9) |
//! | `list` | prints the entries of the list of projects over the window in front (UI-9) |
//! | `frame` | prints the frame of the window in front, as GPUI has it, and its tabs |
//! | `picture <name>` | takes `<pictures>/<name><suffix>.png` of the window in front, the suffix from `WINDOW_PICTURES_SUFFIX` |
//! | `picture-each <name>` | takes `<pictures>/<name>-<n><suffix>.png` of each window, the one in front first |
//! | `activate <directory>` | brings the window of an open project to the front, also of one that waits (REL-3) |
//! | `documents` | prints for every project its tabs with the caret of each, from 1, and the current one; or that it waits |
//! | `servers` | prints the processes this process started and the directory each runs in: the language servers |
//! | `read-only <path>`, `writable <path>` | takes the permission to write from a directory of the project, or `config`, the configuration directory, and gives it back (docs/decisions/0047) |
//! | `write-file <path> <line>` | another program adds the line at the end of a file of the project |
//! | `hide-application`, `show-application` | hides the application, as Cmd+H does: the window loses the focus and the documents save themselves; shows it again |
//! | `quit` | quits |
//! | `kill` | ends the process with SIGKILL, as a crash does: nothing is written when it ends |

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
use webcyclone_app::{
    Launching, Reports, Startup, active_project, gpui_application, launch_any, open_directory,
    project_windows, projects, welcome_window,
};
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
    if let Ok(package) = std::env::var("WEBCYCLONE_TYPESCRIPT")
        && project != Path::new("-")
    {
        put_typescript(&project, &config, Path::new(&package));
    }
    // A relative path of `open-project` is in the directory of the start.
    let base = project.clone();
    // `-`: started without a directory, as from Finder; the projects of the last run open (REL-3).
    let named = (project != Path::new("-")).then_some(project);
    let paths = Ok(Paths::new(&config));
    let launching = Launching {
        project: named,
        from_the_system: Vec::new(),
        paths: paths.clone(),
        opening: std::rc::Rc::new(move |project| Startup {
            paths: paths.clone(),
            ..Startup::new(project)
        }),
    };
    gpui_application().run(move |cx| {
        launch_any(launching, Reports::default(), App::quit, cx);
        let steps: Vec<String> = script.lines().map(str::to_owned).collect();
        cx.spawn(async move |cx| {
            // The windows open once the file of the last run is read, in the background.
            let deadline = Instant::now() + Duration::from_secs(30);
            let started = |cx: &mut App| !projects(cx).is_empty() || welcome_window(cx).is_some();
            while !cx.update(started) && Instant::now() < deadline {
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
            }
            for step in steps {
                let step = step.trim();
                if step.is_empty() || step.starts_with('#') {
                    continue;
                }
                println!("STEP {step}");
                do_step(step, &pictures, (&base, &config), cx).await;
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
    // Trusted, with the ones trusted before.
    let root = project.canonicalize().unwrap();
    let file = config.join("trusted-projects.toml");
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let mut roots: Vec<String> = before
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect();
    let root = root.to_string_lossy().into_owned();
    if !roots.contains(&root) {
        roots.push(root);
    }
    let roots: Vec<String> = roots.iter().map(|root| format!("{root:?}")).collect();
    std::fs::write(file, format!("projects = [{}]\n", roots.join(", "))).unwrap();
}

async fn do_step(step: &str, pictures: &Path, (base, config): (&Path, &Path), cx: &mut AsyncApp) {
    let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
    let executor = cx.background_executor().clone();
    let timer = |ms: u64| executor.timer(Duration::from_millis(ms));
    match verb {
        "wait" => timer(rest.parse().expect("milliseconds")).await,
        "wait-for-status" => {
            let deadline = Instant::now() + Duration::from_secs(60);
            while Instant::now() < deadline {
                let found = cx.update(|cx| {
                    let app = active_project(cx).expect("a project is open");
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
                    let app = active_project(cx).expect("a project is open");
                    app.documents.active().map(|active| active.path)
                });
                if active.as_deref() == Some(path) {
                    break;
                }
                timer(50).await;
            }
            timer(300).await;
        }
        "command" => {
            let id = rest.to_owned();
            in_window(cx, |window, cx| {
                let action = webcyclone_ui::commands::RunCommand::new(id);
                window.dispatch_action(Box::new(action), cx);
            });
        }
        "open-project" => {
            let directory = base.join(rest);
            if let Ok(package) = std::env::var("WEBCYCLONE_TYPESCRIPT") {
                put_typescript(&directory, config, Path::new(&package));
            }
            let before = cx.update(|cx| projects(cx).len());
            cx.update(|cx| open_directory(directory, cx));
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline && cx.update(|cx| projects(cx).len()) == before {
                timer(50).await;
            }
            timer(500).await;
        }
        "windows" => {
            for (number, title) in window_numbers() {
                println!("WINDOW {number} {title}");
            }
        }
        "tabs" => in_window(cx, |window, _| {
            let tabs = window.tabbed_windows().unwrap_or_default();
            let titles: Vec<String> = tabs.iter().map(|tab| tab.title.to_string()).collect();
            let full = window.is_fullscreen();
            println!("TABS {} {titles:?} fullscreen={full}", titles.len());
        }),
        "projects" => {
            let open = cx.update(projects);
            for app in open {
                let seen = cx.update_window(app.window, |_, window, _| {
                    let tabs = window.tabbed_windows().map_or(0, |tabs| tabs.len());
                    (
                        window.window_title(),
                        window.is_visible(),
                        tabs,
                        window.is_fullscreen(),
                    )
                });
                if let Ok((title, visible, tabs, full)) = seen {
                    println!("PROJECT {title:?} visible={visible} tabs={tabs} fullscreen={full}");
                }
            }
        }
        "project-windows" => {
            let open = cx.update(project_windows);
            for shown in open {
                let built = shown.application.is_some();
                let seen = cx.update_window(shown.window, |_, window, _| {
                    let tabs = window.tabbed_windows().map_or(0, |tabs| tabs.len());
                    (window.window_title(), window.is_visible(), tabs)
                });
                if let Ok((title, visible, tabs)) = seen {
                    println!(
                        "PROJECT WINDOW {title:?} built={built} visible={visible} tabs={tabs}"
                    );
                }
            }
        }
        "documents" => {
            let open = cx.update(project_windows);
            for shown in open {
                let name = shown.root.file_name().unwrap_or_default().to_string_lossy();
                let Some(app) = shown.application else {
                    println!("DOCUMENTS {name} waits");
                    continue;
                };
                let (tabs, current) = cx.update(|cx| {
                    let tabs = app.tabs.read(cx);
                    let places = tabs.places(cx).tabs.into_iter().map(|tab| {
                        let (line, character) = (tab.caret.line + 1, tab.caret.character + 1);
                        format!("{} {line}:{character}", tab.path)
                    });
                    let current = tabs.active_document();
                    let current = current.map(|document| document.read(cx).name().to_owned());
                    (places.collect::<Vec<_>>(), current)
                });
                println!("DOCUMENTS {name} {tabs:?} current={current:?}");
            }
        }
        "servers" => {
            for (pid, name, directory) in children() {
                println!("SERVER {pid} {name} in {}", directory.display());
            }
        }
        "close-window" => in_window(cx, |window, _| window.remove_window()),
        "reopen" => cx.update(webcyclone_app::reopen),
        "alive" => {
            let windows = cx.update(|cx| cx.windows().len());
            println!("ALIVE windows={windows}");
        }
        "move-tab-out" => in_window(cx, |window, _| window.move_tab_to_new_window()),
        "merge-all" => in_window(cx, |window, _| window.merge_all_windows()),
        "minimize" => in_window(cx, |window, _| window.minimize_window()),
        "fullscreen" => in_window(cx, |window, _| window.toggle_fullscreen()),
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
        "frame" => in_window(cx, |window, _| {
            let tabs = window.tabbed_windows().map_or(1, |tabs| tabs.len());
            println!("FRAME {:?} tabs={tabs}", window.bounds());
        }),
        "head" => {
            let (path, text) = rest.split_once(' ').expect("a path and a text");
            let git = base.join(path).join(".git");
            std::fs::create_dir_all(&git).expect("the directory .git");
            std::fs::write(git.join("HEAD"), format!("{text}\n")).expect("HEAD");
        }
        "list" => {
            let window = front(cx);
            let rows = cx.update(|cx| {
                let list = webcyclone_app::project_list(window.window_id(), cx)?;
                Some(list.read(cx).rows())
            });
            match rows {
                Some(rows) => println!("LIST {rows:?}"),
                None => println!("LIST none"),
            }
        }
        "right-click" | "click" => {
            let mut numbers = rest
                .split(' ')
                .map(|number| number.parse::<f32>().expect("pixels"));
            let (x, y) = (numbers.next().unwrap(), numbers.next().unwrap());
            let position = point(px(x), px(y));
            let button = match verb {
                "click" => MouseButton::Left,
                _ => MouseButton::Right,
            };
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
        "picture-each" => {
            let suffix = std::env::var("WINDOW_PICTURES_SUFFIX").unwrap_or_default();
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            for (index, (number, title)) in window_numbers().into_iter().enumerate() {
                let file = pictures.join(format!("{rest}-{}{suffix}.png", index + 1));
                let taken = Command::new("screencapture")
                    .args(["-x", "-o", "-l", &number])
                    .arg(&file)
                    .status();
                match taken {
                    Ok(status) if status.success() => {
                        println!("PICTURE {} window {title}", file.display());
                    }
                    _ => println!("NO PICTURE {}", file.display()),
                }
            }
        }
        "picture" => {
            let suffix = std::env::var("WINDOW_PICTURES_SUFFIX").unwrap_or_default();
            picture(&pictures.join(format!("{rest}{suffix}.png")), cx).await;
        }
        "activate" => {
            let root = Path::new(rest).canonicalize().expect("a directory");
            let window = cx.update(|cx| {
                let windows = project_windows(cx);
                let shown = windows.into_iter().find(|shown| shown.root == root);
                shown.map(|shown| shown.window)
            });
            match window {
                Some(window) => {
                    let _ = cx.update_window(window, |_, window, _| window.activate_window());
                    timer(800).await;
                }
                None => println!("NOT OPEN {rest}"),
            }
        }
        "read-only" | "writable" => {
            use std::os::unix::fs::PermissionsExt as _;
            let directory = match rest {
                "config" => config.to_owned(),
                relative => base.join(relative),
            };
            let mode = if verb == "read-only" { 0o555 } else { 0o755 };
            let permissions = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(&directory, permissions).expect("a directory");
        }
        "write-file" => {
            let (path, line) = rest.split_once(' ').unwrap_or((rest, ""));
            let file = base.join(path);
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            std::fs::write(&file, format!("{text}{line}\n")).expect("the file is written");
        }
        "hide-application" => cx.update(|cx| cx.hide()),
        "show-application" => cx.update(|cx| cx.activate(true)),
        "quit" => {
            cx.update(|cx| cx.quit());
        }
        "kill" => {
            let pid = std::process::id().to_string();
            let _ = Command::new("kill").args(["-KILL", &pid]).status();
        }
        other => println!("UNKNOWN STEP {other}"),
    }
}

fn run_command(id: &str, arguments: Vec<Argument>, cx: &mut AsyncApp) {
    let done = cx.update(|cx| {
        let app = active_project(cx).expect("a project is open");
        app.runner.execute(id.into(), arguments)
    });
    if let Err(error) = done {
        println!("REFUSED {id}: {error}");
    }
}

/// The window in front: the one of the project in front, else the window without a project.
fn front(cx: &mut AsyncApp) -> gpui_kit::AnyWindowHandle {
    cx.update(|cx| {
        let project = active_project(cx).map(|app| app.window);
        project
            .or_else(|| welcome_window(cx))
            .expect("a window is open")
    })
}

fn in_window(cx: &mut AsyncApp, update: impl FnOnce(&mut gpui_kit::Window, &mut App)) {
    let window = front(cx);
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
    let window = front(cx);
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

/// The number of the window of this process in front on the screen, by `CGWindowListCopyWindowInfo`, which
/// lists them from the front.
fn window_number() -> Option<String> {
    let (number, _) = window_numbers().into_iter().next()?;
    Some(number)
}

/// The numbers and titles of the windows of this process on the screen, the one in front first.
/// The processes this process started, by `ps`, with their names and the directories they run in, by
/// `lsof`.
fn children() -> Vec<(u32, String, PathBuf)> {
    let me = std::process::id();
    let listed = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid=,comm="])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    let children = listed.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        let pid: u32 = words.next()?.parse().ok()?;
        let parent: u32 = words.next()?.parse().ok()?;
        let name = words.collect::<Vec<_>>().join(" ");
        (parent == me && !name.ends_with("ps")).then_some((pid, name))
    });
    let children: Vec<(u32, String)> = children.collect();
    children
        .into_iter()
        .map(|(pid, name)| {
            let cwd = Command::new("lsof")
                .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
                .output()
                .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
                .unwrap_or_default();
            let cwd = cwd
                .lines()
                .find_map(|line| line.strip_prefix('n'))
                .unwrap_or("?");
            (pid, name, PathBuf::from(cwd))
        })
        .collect()
}

fn window_numbers() -> Vec<(String, String)> {
    let script = format!(
        "ObjC.import('CoreGraphics');\
         var list = ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0));\
         var found = [];\
         for (var i = 0; i < list.count; i++) {{\
           var w = list.objectAtIndex(i);\
           if (w.objectForKey('kCGWindowOwnerPID').js != {pid} || w.objectForKey('kCGWindowLayer').js != 0) continue;\
           var name = w.objectForKey('kCGWindowName');\
           found.push(String(w.objectForKey('kCGWindowNumber').js) + ' ' + (name ? name.js : ''));\
         }}\
         found.join('\\n');",
        pid = std::process::id()
    );
    let Ok(found) = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", &script])
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&found.stdout).into_owned();
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    lines
        .map(|line| match line.split_once(' ') {
            Some((number, title)) => (number.to_owned(), title.to_owned()),
            None => (line.to_owned(), String::new()),
        })
        .collect()
}
