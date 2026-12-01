//! The acceptance of stage 3 in the real window (criterion 2 and RUN-1…RUN-3 of `docs/plans/stage-3.md`; the
//! same scenario as the tests `application acceptance_3::*` and `application npm_real::run1_run2_run3_acceptance_*`;
//! docs/plans/stage-3/report-step-12-acceptance.md): two files changed in the editor, one group of one of them
//! committed, a new branch, its push to a local bare repository; then the window Git, and a script of
//! `package.json` in a tab of the terminal with a path in its output that Cmd+click opens.
//!
//!   cargo run -p webcyclone-app --example acceptance_3 -- <work> <light|dark> <pictures> -NSAppSleepDisabled YES
//!
//! `<work>` is an empty directory: the project, the bare repository, the configuration of the application and
//! the home of `git` and of the shells go there; nothing of the user is read or written (`git` gets a
//! configuration of its own, fixed names and dates; the shell the home of `<work>`). The keys are the ones of
//! the user (the shortcuts of step 11), given to the window by GPUI — not by the system: the window does not
//! take the focus, the application does not make itself active. The commands without a shortcut run as Find
//! Action runs them. The pictures are frames of the renderer (`Window::render_to_image`): a window of an
//! application that is not active gets no frames of the screen.
//!
//! Pictures: `<pictures>/acceptance-commit-<theme>.png` — the window Commit with one file out and one group of the
//! other one chosen, its difference with the flags, the message; `acceptance-push-<theme>.png` — the
//! notification of the push; `acceptance-git-<theme>.png` — the window Git with the new commit and the branch;
//! `acceptance-npm-<theme>.png` — the window of the scripts with the script that runs and its tab of the
//! terminal, the file of the path opened at its place. At the end the example checks with `git` what the
//! scenario made and prints `CHECK …` lines; `DONE` when every check passed.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, AsyncApp, Focusable as _, InputEvent as _, Keystroke,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
};
use webcyclone_app::{Application, RegisteredViews, Startup, register_views, start};
use webcyclone_builtin_git::{
    Git,
    commit::{COMMIT, SHOW_COMMIT_DIFF, TOGGLE_WINDOW},
};
use webcyclone_builtin_npm::{STOP, TOGGLE, WINDOW as SCRIPTS};
use webcyclone_core::{
    Paths, Registry,
    api::{
        BoxFuture, Host,
        commands::{Argument, Commands as _},
        errors::ApiError,
        processes::{
            EnvironmentVariable, ForegroundGroup, ProcessCommand, ProcessOutput, Processes,
            TerminalSize,
        },
    },
};
use webcyclone_editor::{GO_TO_LINE, SAVE_ALL};
use webcyclone_ui::search::GO_TO_FILE;

/// The environment of every `git`, the example's and the plugin's: a configuration of its own.
static ENVIRONMENT: OnceLock<Vec<(String, String)>> = OnceLock::new();
/// The home of the shells.
static HOME: OnceLock<PathBuf> = OnceLock::new();
/// The plugin of the build, kept: the example waits on what it knows.
static GIT: OnceLock<Arc<Git>> = OnceLock::new();

const STYLES: &str = "стили/главная.css";
const STYLES_TEXT: &str = "body {\n  margin: 0;\n  font-family: sans-serif;\n}\n\n.заголовок {\n  font-size: 2rem;\n  color: #333;\n}\n";
const PAGE: &str = "index.html";
const PAGE_TEXT: &str = "<!doctype html>\n<link rel=\"stylesheet\" href=\"стили/главная.css\">\n<h1 class=\"заголовок\">Площадь</h1>\n";
const BRANCH: &str = "feature/приёмка";
const MESSAGE: &str = "Стили: поля страницы";

/// The `pnpm` of the example: the output of a linter with a path, its line and its column, then it runs on.
const PNPM: &str = "#!/bin/sh
printf '\\033[2m$ stylelint стили\\033[0m\\n\\n'
printf 'стили/главная.css:8:3 - warning: the colour is too dark (color-contrast)\\n\\n'
printf '1 warning, watching for changes…\\n'
exec sleep 600
";

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: acceptance_3 <work> <light|dark> <pictures>";
    let work = PathBuf::from(args.next().expect(usage));
    let theme = args.next().expect(usage);
    let pictures = PathBuf::from(args.next().expect(usage));
    let (project, config, home) = (work.join("project"), work.join("config"), work.join("home"));
    let origin = work.join("origin.git");
    for directory in [&project, &config, &home.join("bin"), &pictures] {
        std::fs::create_dir_all(directory).expect("the directories of the work");
    }
    let gitconfig = home.join("gitconfig");
    std::fs::write(
        &gitconfig,
        "[user]\n\tname = Tester\n\temail = tester@example.org\n[init]\n\tdefaultBranch = main\n\
         [core]\n\tautocrlf = false\n",
    )
    .expect("the configuration of git");
    let home_text = home.display().to_string();
    let _ = ENVIRONMENT.set(vec![
        ("HOME".into(), home_text.clone()),
        ("XDG_CONFIG_HOME".into(), home_text),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ("GIT_CONFIG_GLOBAL".into(), gitconfig.display().to_string()),
        ("GIT_AUTHOR_DATE".into(), "2026-12-01T10:00:00+05:00".into()),
        (
            "GIT_COMMITTER_DATE".into(),
            "2026-12-01T10:00:00+05:00".into(),
        ),
    ]);
    repository(&project, &origin);
    let pnpm = home.join("bin/pnpm");
    std::fs::write(&pnpm, PNPM).expect("pnpm");
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&pnpm, std::fs::Permissions::from_mode(0o755)).expect("pnpm");
    let rc = format!(
        "export PATH=\"{}:$PATH\"\nPROMPT='%1~ %# '\nPS1='\\W $ '\nunset HISTFILE\n",
        home.join("bin").display()
    );
    for file in [".zshrc", ".bashrc", ".profile"] {
        std::fs::write(home.join(file), &rc).expect("the files of the shell");
    }
    let _ = HOME.set(home);
    let settings = format!(
        "[ui]\ntheme = \"themes.{theme}\"\n[editor]\nautosave = false\ninheritance-marks = false\n"
    );
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    let startup = Startup {
        paths: Ok(Paths::new(&config)),
        register_plugins_with_views: with_views,
        ..Startup::new(project.clone())
    };
    webcyclone_app::gpui_application().run(move |cx| {
        let app = start(startup, |_| {}, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            let passed = scenario(&app, &theme, &pictures, &project, &origin, cx).await;
            println!("{}", if passed { "DONE" } else { "FAILED" });
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// `git` with the environment of the example in `directory`; the example stops when it fails.
fn git(directory: &Path, arguments: &[&str]) -> String {
    let mut command = Command::new("git");
    command.args(arguments).current_dir(directory);
    command.env_remove("GIT_DIR").env_remove("GIT_INDEX_FILE");
    for (name, value) in ENVIRONMENT.get().expect("set at the start") {
        command.env(name, value);
    }
    let output = command.output().expect("git is installed");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned()
}

/// The project, a repository whose `main` tracks `main` of a bare one.
fn repository(project: &Path, origin: &Path) {
    let files = [
        (STYLES, STYLES_TEXT),
        (PAGE, PAGE_TEXT),
        (
            "package.json",
            r#"{"name": "площадь", "private": true, "scripts": {"check": "stylelint стили", "build": "vite build"}}"#,
        ),
        ("pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
    ];
    for (path, text) in files {
        let path = project.join(path);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
        std::fs::write(path, text).expect("a file of the project");
    }
    git(project, &["init", "-q", "-b", "main"]);
    git(project, &["add", "."]);
    git(project, &["commit", "-q", "-m", "Первая страница"]);
    let parent = origin.parent().expect("the work");
    let (project_text, origin_text) = (project.display().to_string(), origin.display().to_string());
    git(
        parent,
        &["clone", "-q", "--bare", &project_text, &origin_text],
    );
    git(project, &["remote", "add", "origin", &origin_text]);
    git(project, &["fetch", "-q", "origin"]);
    git(
        project,
        &["branch", "-q", "--set-upstream-to=origin/main", "main"],
    );
}

fn git_kept(
    host: Host,
) -> (
    webcyclone_core::api::Plugin,
    webcyclone_view_api::NativeViews,
) {
    let (plugin, git, views) = webcyclone_builtin_git::with_views(host);
    git.queue()
        .set_environment(ENVIRONMENT.get().cloned().unwrap_or_default());
    let _ = GIT.set(git);
    (plugin, views)
}

/// The plugins with views of the build: `git` kept, the terminal with the home of the example for its shells.
fn with_views(registry: &Registry, host: &Host) -> RegisteredViews {
    let host = Host {
        processes: Arc::new(Isolated {
            real: host.processes.clone(),
        }),
        ..host.clone()
    };
    register_views(
        registry,
        &host,
        [
            ("git", git_kept as _),
            ("terminal", webcyclone_builtin_terminal::plugin as _),
        ],
    )
}

fn plugin() -> &'static Arc<Git> {
    GIT.get().expect("the plugin is made")
}

/// The real processes, with the home of the example for the shells.
struct Isolated {
    real: Arc<dyn Processes>,
}

impl Processes for Isolated {
    fn start(
        &self,
        process: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        let home = HOME.get().expect("set at the start").display().to_string();
        let mut command = command;
        command.environment.extend([
            EnvironmentVariable::set("HOME", &home),
            EnvironmentVariable::set("ZDOTDIR", &home),
        ]);
        self.real.start(process, command)
    }

    fn write(&self, process: u32, data: Vec<u8>) -> Result<(), ApiError> {
        self.real.write(process, data)
    }

    fn close_input(&self, process: u32) -> Result<(), ApiError> {
        self.real.close_input(process)
    }

    fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        self.real.read(process)
    }

    fn kill(&self, process: u32) -> Result<(), ApiError> {
        self.real.kill(process)
    }

    fn finish_before_leaving(
        &self,
        process: u32,
        doing: webcyclone_core::api::texts::Message,
    ) -> Result<(), ApiError> {
        self.real.finish_before_leaving(process, doing)
    }

    fn resize(&self, process: u32, size: TerminalSize) -> Result<(), ApiError> {
        self.real.resize(process, size)
    }

    fn foreground(&self, process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        self.real.foreground(process)
    }
}

async fn pause(cx: &mut AsyncApp, milliseconds: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(milliseconds))
        .await;
}

/// Draws a frame now: the window gets none of the screen, and the keys go by the elements of the last frame.
fn draw(window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    });
}

/// Keys as the user presses them, one after the other (`down down space`), to the window.
async fn press(app: &Application, keys: &str, cx: &mut AsyncApp) {
    for key in keys.split(' ') {
        draw(app.window, cx);
        let _ = cx.update(|cx| {
            let key = Keystroke::parse_with_os(key, cx.platform_info().os).expect("a key");
            cx.update_window(app.window, |_, window, cx| {
                window.dispatch_keystroke(key, cx);
            })
        });
        pause(cx, 60).await;
    }
    draw(app.window, cx);
}

/// The shortcut of a command in the keymap of the application, pressed.
async fn press_shortcut(app: &Application, command: &str, cx: &mut AsyncApp) {
    let keymap = app.keymap.keymap();
    let keys = keymap.shortcuts(command).first().cloned();
    let keys = keys.unwrap_or_else(|| panic!("{command} has no shortcut"));
    press(app, &keys.to_string(), cx).await;
}

/// Text typed at once, as an input method gives it.
async fn type_text(app: &Application, text: &str, cx: &mut AsyncApp) {
    draw(app.window, cx);
    let _ = cx.update(|cx| {
        let first = text.chars().next().expect("a text").to_string();
        let mut key = Keystroke::parse_with_os(&first, cx.platform_info().os).expect("a key");
        key.key_char = Some(text.to_owned());
        cx.update_window(app.window, |_, window, cx| {
            window.dispatch_keystroke(key, cx);
        })
    });
    pause(cx, 60).await;
    draw(app.window, cx);
}

/// Waits until `done`, at most 30 s; says what did not happen.
async fn wait_until(
    app: &Application,
    what: &str,
    cx: &mut AsyncApp,
    done: impl Fn(&Application, &mut AsyncApp) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if done(app, cx) {
            return true;
        }
        draw(app.window, cx);
        pause(cx, 20).await;
    }
    println!("CHECK failed: {what} did not happen in 30 s");
    false
}

fn changes() -> Vec<String> {
    let state = plugin().commit().lock();
    let changes = state.tree.iter().flat_map(|tree| tree.changes().iter());
    changes.map(|change| change.in_project.clone()).collect()
}

fn cursor() -> Option<String> {
    plugin().commit().lock().cursor.clone()
}

fn notifications(app: &Application) -> Vec<String> {
    let shown = app.services.notifications.shown("en").into_iter();
    shown
        .map(|shown| format!("{}: {}", shown.id, shown.text))
        .collect()
}

fn branch(app: &Application) -> Option<String> {
    let items = app.services.status_items.items("en").into_iter();
    items
        .into_iter()
        .find(|item| item.id == "git.branch")
        .map(|item| item.text)
}

/// The document in front and the offset of its caret.
fn place(app: &Application, cx: &mut AsyncApp) -> Option<(String, usize)> {
    cx.update(|cx| {
        let document = app.tabs.read(cx).active_document()?;
        let document = document.read(cx);
        let caret = document.editor().read(cx).cursor();
        Some((document.name().to_owned(), caret))
    })
}

/// Go to File: the shortcut, a part of the name, Enter.
async fn go_to_file(app: &Application, name: &str, path: &str, cx: &mut AsyncApp) -> bool {
    press_shortcut(app, GO_TO_FILE, cx).await;
    type_text(app, name, cx).await;
    pause(cx, 700).await;
    press(app, "enter", cx).await;
    wait_until(app, &format!("{path} is open"), cx, |app, cx| {
        place(app, cx).is_some_and(|(open, _)| open == path)
    })
    .await
}

/// Go to Line, then End.
async fn go_to_the_end_of_line(app: &Application, line: usize, cx: &mut AsyncApp) {
    press_shortcut(app, GO_TO_LINE, cx).await;
    type_text(app, &line.to_string(), cx).await;
    press(app, "enter end", cx).await;
}

/// `key` (Down or Up) in the tree of the window Commit until the cursor is on `node`.
async fn move_to(app: &Application, node: &str, key: &str, cx: &mut AsyncApp) -> bool {
    for _ in 0..12 {
        if cursor().as_deref() == Some(node) {
            return true;
        }
        press(app, key, cx).await;
    }
    println!("CHECK failed: no {node} by {key}, at {:?}", cursor());
    false
}

/// The frame of the renderer, after a few frames drawn.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    pause(cx, 300).await;
    let _ = std::fs::remove_file(file);
    for _ in 0..3 {
        draw(window, cx);
        pause(cx, 100).await;
    }
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {}", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

/// A check of the end, printed.
fn check(what: &str, got: &str, wanted: &str) -> bool {
    let passed = got == wanted;
    match passed {
        true => println!("CHECK ok: {what}: {got:?}"),
        false => println!("CHECK failed: {what}: {got:?}, wanted {wanted:?}"),
    }
    passed
}

async fn scenario(
    app: &Application,
    theme: &str,
    pictures: &Path,
    project: &Path,
    origin: &Path,
    cx: &mut AsyncApp,
) -> bool {
    app.trust.set(true);
    let mut passed = wait_until(app, "the repository is found", cx, |_, _| {
        GIT.get().is_some_and(|git| git.target().is_some())
    })
    .await;

    // Two files changed in the editor: two groups apart in the one with the Cyrillic name, one in the other.
    passed &= go_to_file(app, "главная", STYLES, cx).await;
    go_to_the_end_of_line(app, 2, cx).await;
    type_text(app, " /* без полей */", cx).await;
    go_to_the_end_of_line(app, 8, cx).await;
    type_text(app, " /* тёмный текст */", cx).await;
    press_shortcut(app, SAVE_ALL, cx).await;
    passed &= go_to_file(app, "index", PAGE, cx).await;
    go_to_the_end_of_line(app, 3, cx).await;
    type_text(app, " <!-- черновик -->", cx).await;
    press_shortcut(app, SAVE_ALL, cx).await;
    passed &= wait_until(app, "the window Commit knows both changes", cx, |_, _| {
        changes() == [PAGE, STYLES]
    })
    .await;

    // The window Commit (Cmd+0): Changes, стили/, главная.css, index.html. index.html out whole (Down to it,
    // Space); the difference of главная.css (Up to it, Cmd+D), F7 to its second group, Space leaves it out.
    press_shortcut(app, TOGGLE_WINDOW, cx).await;
    pause(cx, 500).await;
    passed &= move_to(app, &format!("file:{PAGE}"), "down", cx).await;
    press(app, "space", cx).await;
    passed &= move_to(app, &format!("file:{STYLES}"), "up", cx).await;
    press_shortcut(app, SHOW_COMMIT_DIFF, cx).await;
    pause(cx, 1500).await;
    press(app, "f7 f7 space", cx).await;
    // Back in the window (Cmd+0), Tab to the message, the message.
    press_shortcut(app, TOGGLE_WINDOW, cx).await;
    press(app, "tab", cx).await;
    type_text(app, MESSAGE, cx).await;
    picture(
        &pictures.join(format!("acceptance-commit-{theme}.png")),
        app.window,
        cx,
    )
    .await;

    // Commit (Cmd+K), a new branch (Alt+Cmd+N), Push (Cmd+Shift+K).
    press_shortcut(app, COMMIT, cx).await;
    passed &= wait_until(app, "the commit", cx, |app, _| {
        notifications(app)
            .iter()
            .any(|told| told.starts_with("git.committed: "))
    })
    .await;
    press_shortcut(app, "git.new-branch", cx).await;
    pause(cx, 300).await;
    type_text(app, BRANCH, cx).await;
    press(app, "enter", cx).await;
    passed &= wait_until(app, "the new branch is the current one", cx, |app, _| {
        branch(app).as_deref() == Some(BRANCH)
    })
    .await;
    press_shortcut(app, "git.push", cx).await;
    let pushed = format!(
        "git.pushed-new: Pushed {BRANCH} to the new branch origin/{BRANCH}, which is its upstream from now on"
    );
    passed &= wait_until(app, "the push", cx, |app, _| {
        notifications(app).contains(&pushed)
    })
    .await;
    picture(
        &pictures.join(format!("acceptance-push-{theme}.png")),
        app.window,
        cx,
    )
    .await;

    // The window Git (Cmd+9): the log with the new commit and its branch, once the notifications that only
    // inform hid themselves (10 s).
    press_shortcut(app, "git.toggle-log", cx).await;
    pause(cx, 11_000).await;
    picture(
        &pictures.join(format!("acceptance-git-{theme}.png")),
        app.window,
        cx,
    )
    .await;
    press_shortcut(app, "git.toggle-log", cx).await;

    // What git says.
    let head = git(project, &["rev-parse", "HEAD"]);
    passed &= check(
        "the commit",
        &git(
            project,
            &[
                "-c",
                "core.quotepath=false",
                "show",
                "--format=%s",
                "--name-only",
                "HEAD",
            ],
        ),
        &format!("{MESSAGE}\n\n{STYLES}"),
    );
    passed &= check(
        "the file in the commit: the first group only",
        &git(project, &["show", &format!("HEAD:{STYLES}")]),
        STYLES_TEXT
            .replacen("  margin: 0;\n", "  margin: 0; /* без полей */\n", 1)
            .trim_end(),
    );
    passed &= check(
        "the index and the working tree",
        &git(
            project,
            &["-c", "core.quotepath=false", "status", "--porcelain"],
        ),
        &format!(" M {PAGE}\n M {STYLES}"),
    );
    passed &= check(
        "the upstream of the branch",
        &git(project, &["rev-parse", "--abbrev-ref", "@{upstream}"]),
        &format!("origin/{BRANCH}"),
    );
    passed &= check(
        "the branch in the bare repository",
        &git(origin, &["rev-parse", &format!("refs/heads/{BRANCH}")]),
        &head,
    );
    passed &= check(
        "main of the bare repository",
        &git(origin, &["rev-parse", "refs/heads/main"]),
        &git(project, &["rev-parse", "HEAD~1"]),
    );

    // The window of the scripts (its command, as Find Action runs it): the script `check` by Down and Enter.
    let mut runs = false;
    let _ = app.runner.execute(TOGGLE.into(), Vec::new());
    pause(cx, 800).await;
    for _ in 0..12 {
        let selected = cx.update(|cx| {
            let panel = app.main_window.read(cx).tool_window(SCRIPTS, cx)?.clone();
            let _ = cx.update_window(app.window, |_, window, cx| {
                window.focus(&panel.read(cx).focus_handle(cx), cx);
            });
            panel.read(cx).selected_element()
        });
        if selected.as_deref() == Some("package.json::check") {
            runs = true;
            break;
        }
        press(app, "down", cx).await;
    }
    passed &= runs;
    press(app, "enter", cx).await;
    passed &= wait_until(app, "the output of the script", cx, |app, cx| {
        screen(app, cx).contains("главная.css:8:3")
    })
    .await;
    // Cmd+click on the path: the file at line 8, column 3.
    let at = cx.update(|cx| {
        let view = terminal(app, cx)?;
        let view = view.read(cx);
        let text = view.describe();
        let (line, column) = text.lines().skip(1).enumerate().find_map(|(line, text)| {
            let at = text.find("стили/главная.css:8:3")?;
            Some((line, text[..at].chars().count()))
        })?;
        Some(view.point_of_cell(line, column + 2))
    });
    let cmd = Modifiers {
        platform: true,
        ..Modifiers::default()
    };
    if let Some(at) = at {
        for _ in 0..20 {
            let _ = cx.update(|cx| {
                cx.update_window(app.window, |_, window, cx| {
                    let moved = MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers: cmd,
                    };
                    window.dispatch_event(moved.to_platform_input(), cx);
                })
            });
            draw(app.window, cx);
            pause(cx, 50).await;
        }
        let _ = cx.update(|cx| {
            cx.update_window(app.window, |_, window, cx| {
                let down = MouseDownEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: cmd,
                    click_count: 1,
                    first_mouse: false,
                };
                window.dispatch_event(down.to_platform_input(), cx);
                let up = MouseUpEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: cmd,
                    click_count: 1,
                };
                window.dispatch_event(up.to_platform_input(), cx);
            })
        });
    }
    // Line 8, column 3 of главная.css: the offset of `color` on that line.
    let offset = STYLES_TEXT.find("  color").expect("the line") + 2 + " /* без полей */".len();
    passed &= wait_until(
        app,
        "Cmd+click opens the file at its place",
        cx,
        |app, cx| place(app, cx) == Some((STYLES.to_owned(), offset)),
    )
    .await;
    // The focus back in the window of the scripts, the script still runs.
    let _ = cx.update(|cx| {
        let panel = app.main_window.read(cx).tool_window(SCRIPTS, cx).cloned();
        cx.update_window(app.window, |_, window, cx| {
            if let Some(panel) = panel {
                window.focus(&panel.read(cx).focus_handle(cx), cx);
            }
        })
    });
    picture(
        &pictures.join(format!("acceptance-npm-{theme}.png")),
        app.window,
        cx,
    )
    .await;
    let element = Argument::new("element", "package.json::check");
    let _ = app.runner.execute(STOP.into(), vec![element]);
    passed &= wait_until(app, "Stop ends the script", cx, |app, cx| {
        screen(app, cx).starts_with("[check* ended")
    })
    .await;
    passed
}

fn terminal(
    app: &Application,
    cx: &gpui_kit::App,
) -> Option<gpui_kit::Entity<webcyclone_builtin_terminal::views::TerminalWindow>> {
    let panel = app
        .main_window
        .read(cx)
        .tool_window(webcyclone_builtin_terminal::WINDOW, cx)?;
    let view = panel.read(cx).native_view()?.view().clone();
    view.downcast().ok()
}

/// The tabs of the terminal and the screen of the one in front.
fn screen(app: &Application, cx: &mut AsyncApp) -> String {
    cx.update(|cx| {
        terminal(app, cx)
            .map(|view| view.read(cx).describe())
            .unwrap_or_default()
    })
}
