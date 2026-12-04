//! The table, the form and the check boxes of the tool windows of a third-party plugin in a real window of
//! the application (step 7 of stage 4, docs/decisions/0074): the pictures of the window in both themes and
//! the measures of its frames from inside the process.
//!
//!   cargo run -p webcyclone-app --example table_form -- pictures <work> <pictures>
//!   cargo run -p webcyclone-app --release --example table_form -- measure <work> -NSAppSleepDisabled YES
//!
//! `<work>` is an empty directory: the project and the configuration go there. The application starts as the
//! tests start it (`start`), not as `webcyclone` does: it does not make itself the active application, so the
//! window does not take the focus of the user. Such a window gets no frames of the screen: a frame is drawn
//! on purpose (`Window::draw`) and a picture is the frame of the renderer (`Window::render_to_image`). An
//! inactive process is put to sleep by App Nap, which stalls the measures: `-NSAppSleepDisabled YES` keeps
//! it awake.
//!
//! The plugin (`plugin.rs`) is linked in and registered as a third-party one, as the host registers a plugin
//! in WASM, after the built-in plugins of this build; the ones with native views are left out.

mod plugin;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use gpui_kit::{
    Action, AnyWindowHandle, AppContext as _, AsyncApp, Focusable as _, Keystroke, Modifiers,
    MouseMoveEvent, PlatformInput,
    base::actions::{SelectDown, SelectFirst, SelectLast, SelectPageDown, SelectUp},
    point, px,
};
use webcyclone_app::{Application, RegisteredViews, Startup, register_builtin_plugins, start};
use webcyclone_core::{
    Paths, Registry, TrustLevel,
    api::{
        Host,
        commands::{Argument, Commands as _},
        errors::ApiError,
    },
};
use webcyclone_ui::SELECT_THEME;

use plugin::{Rows, TABLE};

static ROWS: OnceLock<Arc<Rows>> = OnceLock::new();

/// Not a file of a language with a server: the window shows the plugin and nothing that asks for a download.
const FILE: &str = "README.md";
const SOURCE: &str = "# Rows\n\
\n\
The rows of the table come from the plugin `acme.rows`, a page at a time.\n";

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: table_form pictures <work> <pictures> | measure <work>";
    let mode = args.next().expect(usage);
    let work = PathBuf::from(args.next().expect(usage));
    let pictures = match mode.as_str() {
        "pictures" => Some(PathBuf::from(args.next().expect(usage))),
        "measure" => None,
        _ => panic!("{usage}"),
    };
    let project = work.join("project");
    let config = work.join("config");
    for directory in [&project, &config] {
        std::fs::create_dir_all(directory).expect("the directories of the work");
    }
    std::fs::write(project.join(FILE), SOURCE).expect("a file of the project");
    let startup = Startup {
        paths: Ok(Paths::new(&config)),
        register_plugins: register,
        register_plugins_with_views: |_, _| RegisteredViews::default(),
        watch_the_disk: false,
        ..Startup::new(project)
    };
    webcyclone_app::gpui_application().run(move |cx| {
        let app = start(startup, |_| {}, cx).expect("the application starts");
        cx.spawn(async move |cx| {
            match &pictures {
                Some(pictures) => take_pictures(&app, pictures, cx).await,
                None => measure(&app, cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The built-in plugins, the themes among them, and the plugin of the example, a third-party one.
fn register(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = register_builtin_plugins(registry, host);
    let (plugin, rows) = plugin::plugin(host.clone(), 1_000_000);
    let _ = ROWS.set(rows);
    errors.extend(registry.register(plugin, TrustLevel::ThirdParty).err());
    for error in &errors {
        println!("{error}");
    }
    errors
}

fn rows() -> &'static Rows {
    ROWS.get().expect("registered at the start")
}

async fn pause(cx: &mut AsyncApp, milliseconds: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(milliseconds))
        .await;
}

fn execute(app: &Application, command: &str, args: Vec<Argument>) {
    if let Err(error) = app.runner.execute(command.into(), args) {
        println!("{command}: {error}");
    }
}

fn front(app: &Application) -> AnyWindowHandle {
    app.window
}

/// Draws a frame now: the window gets none of the screen. Every view is drawn again, not taken from the cache.
fn draw(app: &Application, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(front(app), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    });
}

/// Shows a tool window and moves the focus into it, as its button does.
async fn show(app: &Application, toggle: &str, cx: &mut AsyncApp) {
    execute(app, toggle, Vec::new());
    pause(cx, 400).await;
    draw(app, cx);
}

/// Moves the focus into a tool window that is shown, as a click on it does.
fn focus(app: &Application, id: &str, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        let panel = app.main_window.read(cx).tool_window(id, cx)?.clone();
        cx.update_window(front(app), |_, window, cx| {
            window.focus(&panel.read(cx).focus_handle(cx), cx);
        })
        .ok()
    });
}

fn press(app: &Application, keys: &str, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(front(app), |_, window, cx| {
            for key in keys.split(' ') {
                if let Ok(keystroke) = Keystroke::parse_with_os(key, cx.platform_info().os) {
                    window.dispatch_keystroke(keystroke, cx);
                }
            }
        })
    });
}

/// Types a text into the focus, a key a character.
fn type_text(app: &Application, text: &str, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(front(app), |_, window, cx| {
            for character in text.chars() {
                let text = character.to_string();
                if let Ok(mut keystroke) = Keystroke::parse_with_os(&text, cx.platform_info().os) {
                    keystroke.key_char = Some(text.clone());
                    window.dispatch_keystroke(keystroke, cx);
                }
            }
        })
    });
}

/// The row under a resting pointer is drawn as hovered: the pointer of GPUI goes to the editor.
fn pointer_away(app: &Application, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(front(app), |_, window, cx| {
            let event = MouseMoveEvent {
                position: point(px(640.), px(120.)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            window.dispatch_event(PlatformInput::MouseMove(event), cx);
        })
    });
}

fn picture(app: &Application, file: &Path, cx: &mut AsyncApp) {
    let _ = std::fs::remove_file(file);
    let frame =
        cx.update(|cx| cx.update_window(front(app), |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

/// The table with a selected row whose box was checked by Space, the form with what the core and what the
/// plugin found wrong, the tree with check boxes; then the table waiting for the pages at its end.
async fn take_pictures(app: &Application, pictures: &Path, cx: &mut AsyncApp) {
    std::fs::create_dir_all(pictures).expect("the directory of the pictures");
    execute(app, "editor.open-file", vec![Argument::new("path", FILE)]);
    pause(cx, 800).await;
    draw(app, cx);
    // The plugin did not take the pattern `XXX`: it says so under the field.
    execute(
        app,
        "acme.rows.apply",
        vec![Argument::new("pattern", "XXX")],
    );
    pause(cx, 500).await;
    draw(app, cx);
    show(app, plugin::TOGGLE_TASKS, cx).await;
    press(app, "down down", cx);
    show(app, plugin::TOGGLE_FILTER, cx).await;
    // The focus is in the first field; the limit gets a number below its minimum.
    press(app, "tab cmd-a", cx);
    type_text(app, "0", cx);
    show(app, plugin::TOGGLE_TABLE, cx).await;
    for _ in 0..6 {
        execute(app, "ui.stretch-tool-window", Vec::new());
    }
    pause(cx, 300).await;
    draw(app, cx);
    press(app, "down down down down space", cx);
    pause(cx, 300).await;
    for theme in ["light", "dark"] {
        execute(
            app,
            SELECT_THEME,
            vec![Argument::new("theme", format!("themes.{theme}"))],
        );
        pause(cx, 500).await;
        pointer_away(app, cx);
        draw(app, cx);
        pause(cx, 200).await;
        draw(app, cx);
        picture(
            app,
            &pictures.join(format!("step-7-table-form-{theme}.png")),
            cx,
        );
    }
    // The pages at the end of the table take long: the rows wait in their places, the window does not.
    rows().set_delay(Duration::from_secs(30));
    press(app, "end", cx);
    for theme in ["light", "dark"] {
        execute(
            app,
            SELECT_THEME,
            vec![Argument::new("theme", format!("themes.{theme}"))],
        );
        pause(cx, 500).await;
        pointer_away(app, cx);
        draw(app, cx);
        picture(
            app,
            &pictures.join(format!("step-7-table-waits-{theme}.png")),
            cx,
        );
    }
}

/// How long the main thread takes for a frame: what an action does and the drawing of the whole window, which
/// the screen would wait for.
async fn measure(app: &Application, cx: &mut AsyncApp) {
    execute(app, "editor.open-file", vec![Argument::new("path", FILE)]);
    pause(cx, 800).await;
    let size = cx.update(|cx| {
        cx.update_window(front(app), |_, window, _| window.viewport_size())
            .unwrap_or_default()
    });
    println!("window {size:?}, load {}", load());
    let mut results = Vec::new();
    for total in [10_000, 1_000_000] {
        rows().set_total(total);
        // A plugin that takes a few milliseconds for a page, on its own thread.
        rows().set_delay(Duration::from_millis(5));
        if total == 10_000 {
            show(app, plugin::TOGGLE_TABLE, cx).await;
        }
        focus(app, TABLE, cx);
        pause(cx, 300).await;
        draw(app, cx);
        let frames = |name: &str| format!("{total} rows: {name}");
        results.push((frames("a frame without a change"), idle(app, 120, cx).await));
        results.push((
            frames("Down, a frame each"),
            keys(app, &SelectDown, 200, cx).await,
        ));
        results.push((
            frames("Up, a frame each"),
            keys(app, &SelectUp, 100, cx).await,
        ));
        results.push((
            frames("Page Down, a frame each"),
            keys(app, &SelectPageDown, 100, cx).await,
        ));
        let mut ends = keys(app, &SelectLast, 1, cx).await;
        for _ in 0..20 {
            ends.extend(keys(app, &SelectFirst, 1, cx).await);
            ends.extend(keys(app, &SelectLast, 1, cx).await);
        }
        results.push((frames("Home and End, a frame each"), ends));
        results.push((frames("Space on a check box"), space(app, 50, cx).await));
        // What the frames drew: the table with its rows and a selected one.
        let shown = cx.update(|cx| {
            let panel = app.main_window.read(cx).tool_window(TABLE, cx)?.read(cx);
            Some((panel.row_count(), panel.selected_element()))
        });
        println!("{total} rows: the window has {shown:?}");
    }
    rows().set_delay(Duration::ZERO);
    show(app, plugin::TOGGLE_FILTER, cx).await;
    pause(cx, 300).await;
    draw(app, cx);
    results.push((
        "form: a character typed in a field".into(),
        typing(app, 100, cx).await,
    ));
    for (name, mut times) in results {
        times.sort();
        let at = |part: f64| {
            let index = ((times.len() as f64 - 1.) * part).round() as usize;
            times.get(index).copied().unwrap_or_default()
        };
        println!(
            "{name}: {} frames, p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
            times.len(),
            milliseconds(at(0.5)),
            milliseconds(at(0.95)),
            milliseconds(times.last().copied().unwrap_or_default()),
        );
    }
    println!("load {}", load());
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.
}

/// Frames in which only the table changed: it is told to draw itself again.
async fn idle(app: &Application, count: usize, cx: &mut AsyncApp) -> Vec<Duration> {
    let mut times = Vec::with_capacity(count);
    for _ in 0..count {
        let measured = cx.update(|cx| {
            let panel = app.main_window.read(cx).tool_window(TABLE, cx)?.clone();
            cx.update_window(front(app), |_, window, cx| {
                let began = Instant::now();
                panel.update(cx, |_, cx| cx.notify());
                window.draw(cx).clear(cx);
                began.elapsed()
            })
            .ok()
        });
        times.extend(measured);
        pause(cx, 16).await;
    }
    times
}

/// An action of the keys and the frame after it; between the frames the pages of the plugin may come.
async fn keys(
    app: &Application,
    action: &dyn Action,
    count: usize,
    cx: &mut AsyncApp,
) -> Vec<Duration> {
    let mut times = Vec::with_capacity(count);
    for _ in 0..count {
        let action = action.boxed_clone();
        let measured = cx.update(|cx| {
            cx.update_window(front(app), |_, window, cx| {
                let began = Instant::now();
                window.dispatch_action(action, cx);
                window.draw(cx).clear(cx);
                began.elapsed()
            })
        });
        times.extend(measured.ok());
        pause(cx, 16).await;
    }
    times
}

async fn space(app: &Application, count: usize, cx: &mut AsyncApp) -> Vec<Duration> {
    let mut times = Vec::with_capacity(count);
    for _ in 0..count {
        let measured = cx.update(|cx| {
            cx.update_window(front(app), |_, window, cx| {
                let began = Instant::now();
                if let Ok(keystroke) = Keystroke::parse("space") {
                    window.dispatch_keystroke(keystroke, cx);
                }
                window.draw(cx).clear(cx);
                began.elapsed()
            })
        });
        times.extend(measured.ok());
        pause(cx, 16).await;
    }
    times
}

async fn typing(app: &Application, count: usize, cx: &mut AsyncApp) -> Vec<Duration> {
    let text: Vec<char> = "TODO|FIXME|XXX ".chars().collect();
    let mut times = Vec::with_capacity(count);
    for index in 0..count {
        let character = text[index % text.len()].to_string();
        let measured = cx.update(|cx| {
            cx.update_window(front(app), |_, window, cx| {
                let began = Instant::now();
                if let Ok(mut keystroke) =
                    Keystroke::parse_with_os(&character, cx.platform_info().os)
                {
                    keystroke.key_char = Some(character.clone());
                    window.dispatch_keystroke(keystroke, cx);
                }
                window.draw(cx).clear(cx);
                began.elapsed()
            })
        });
        times.extend(measured.ok());
        pause(cx, 16).await;
    }
    times
}

/// The load average of the machine, for the report.
fn load() -> String {
    let output = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "vm.loadavg"])
        .output();
    let text = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    text.unwrap_or_default().trim().to_owned()
}
