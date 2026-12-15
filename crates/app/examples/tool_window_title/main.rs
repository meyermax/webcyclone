//! The titles of the tool windows and the buttons at the edges of the main window (UI-11, docs/decisions/0138): the
//! pictures of a real window in both themes for the report of step 6a.
//!
//!   cargo run -p webcyclone-app --example tool_window_title -- <work> <pictures> [<look>]
//!
//! With `<look>` (such as `before` or `after`) it takes the pictures of the rows instead (UI-14, the addition of
//! 0138): `step-6a-look-<look>-<state>-<theme>.png`, a selected row with the focus and without it, a row under the
//! pointer, in a tree, a list and a table.
//!
//! With `islands` it takes the pictures of the layout and the cards (UI-16, UI-17, UI-19, UI-20, docs/decisions/0142):
//! `islands-<theme>.png` — a file of code open, the tree on the left, the Plugins at the bottom across the width, the
//! Outline on the right — and its cut-outs `-stripe` (the left column with "…", the right one with its line),
//! `-corners` (where the left card, the editors and the bottom card meet), `-tabs` (the corner of the editors with
//! their first tab); and `mono-default.png`, the code in the standard font of the code.
//!
//! With `polish-<state>` (such as `polish-before`) it takes the pictures of the buttons of the titles and of the marks
//! of inheritance (UI-14, UI-18, NAV-8, docs/decisions/0143): `polish-<state>-<theme>.png` — the Project on the left,
//! the Plugins at the bottom, the Outline on the right, a file of the language of the plugin of the example with a mark
//! of each kind in the editor — and its cut-outs `-title` (the title of the Project), `-marks` (the line numbers with
//! the marks) and `-bottom` (the title of the Plugins, the titles of its columns and its first row).
//!
//! `<work>` is an empty directory: the project and the configuration go there. The application starts as the tests
//! start it (`start`), not as `webcyclone` does: it does not make itself the active application, so the window does
//! not take the focus of the user, and it hides itself at once (`App::hide`); the screen is not taken. Such a window
//! gets no frames of the screen: a frame is drawn on purpose (`Window::draw`) and a picture is the frame of the
//! renderer (`Window::render_to_image`).
//!
//! Three states, each in the light and the dark theme: the focus in the Project window (its button has the accent,
//! the buttons of the other shown windows the muted background, the hidden ones none), the focus in the editor (no
//! button has the accent) and the focus in the window on the right. Each picture is the window and two cut-outs: the
//! left column with the title of the left side, and the right column with the title of the right side. The window on
//! the right is a plugin of the example with two buttons of actions, linked in as a third-party one.

mod plugin;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, AsyncApp, Focusable as _, Keystroke, Modifiers,
    MouseMoveEvent, PlatformInput, point, px,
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

const FILE: &str = "README.md";
const SOURCE: &str = "# Titles\n\
\n\
The title of a tool window has its name, the buttons of its actions and Hide.\n";
const PROJECT: &str = "project-tree.project";
const CODE_FILE: &str = "src/main.ts";
/// Code with the pairs that a font with ligatures joins: `!==`, `=>`, `->`, `<=`, `===`.
const CODE: &str = "// The standard font of the code (UI-20): no ligatures.\n\
export function compare(a: number, b: number): boolean {\n\
    const same = a === b;\n\
    const arrow = (x: number) => x <= 10 && x !== 0;\n\
    return same || arrow(a); // a -> b\n\
}\n";

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: tool_window_title <work> <pictures> [<look>]";
    let work = PathBuf::from(args.next().expect(usage));
    let pictures = PathBuf::from(args.next().expect(usage));
    let look = args.next().filter(|look| !look.starts_with('-'));
    let project = work.join("project");
    let config = work.join("config");
    for directory in [&project, &config] {
        std::fs::create_dir_all(directory).expect("the directories of the work");
    }
    std::fs::write(project.join(FILE), SOURCE).expect("a file of the project");
    std::fs::create_dir_all(project.join("src")).expect("a directory of the project");
    std::fs::write(project.join("src/main.ts"), CODE).expect("a file of the project");
    std::fs::write(project.join(plugin::MARKS_FILE), plugin::MARKS_TEXT)
        .expect("a file of the project");
    let startup = Startup {
        paths: Ok(Paths::new(&config)),
        register_plugins: register,
        register_plugins_with_views: |_, _| RegisteredViews::default(),
        watch_the_disk: false,
        ..Startup::new(project)
    };
    webcyclone_app::gpui_application().run(move |cx| {
        let app = start(startup, |_| {}, cx).expect("the application starts");
        // Out of sight at once, before the system shows the window: the pictures are frames of the renderer.
        cx.hide();
        cx.spawn(async move |cx| {
            match &look {
                Some(look) if look == "islands" => take_island_pictures(&app, &pictures, cx).await,
                Some(look) if look.starts_with("polish") => {
                    take_polish_pictures(&app, &pictures, look, cx).await
                }
                Some(look) => take_look_pictures(&app, &pictures, look, cx).await,
                None => take_pictures(&app, &pictures, cx).await,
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
    let plugin = plugin::plugin(host.clone());
    errors.extend(registry.register(plugin, TrustLevel::ThirdParty).err());
    let shapes = plugin::shapes_plugin();
    errors.extend(registry.register(shapes, TrustLevel::BuiltIn).err());
    for error in &errors {
        println!("{error}");
    }
    errors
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

/// The pointer of GPUI rests in the editor: no button is drawn as hovered.
fn pointer_away(app: &Application, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(front(app), |_, window, cx| {
            let event = MouseMoveEvent {
                position: point(px(700.), px(400.)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            window.dispatch_event(PlatformInput::MouseMove(event), cx);
        })
    });
}

/// The frame of the renderer, and the two cut-outs of the columns of buttons with the titles next to them.
fn picture(app: &Application, pictures: &Path, name: &str, cx: &mut AsyncApp) {
    let frame = cx.update(|cx| {
        cx.update_window(front(app), |_, window, _| {
            let scale = window.scale_factor();
            window.render_to_image().map(|image| (image, scale))
        })
    });
    let (image, scale) = match frame {
        Ok(Ok(frame)) => frame,
        Ok(Err(error)) | Err(error) => {
            println!("NO PICTURE {name}: {error}");
            return;
        }
    };
    let file = pictures.join(format!("{name}.png"));
    image.save(&file).expect("the picture is written");
    println!("PICTURE {}", file.display());
    // In points: the left column and the place on the left with its title, the right column and the place on the
    // right; the top of each, under the title bar of the window.
    let points = |value: f32| (value * scale).round() as u32;
    let (width, height) = (image.width(), image.height());
    let cut_width = points(360.).min(width);
    let cut_height = points(220.).min(height);
    for (side, left) in [("left", 0), ("right", width - cut_width)] {
        let cut = image::imageops::crop_imm(&image, left, 0, cut_width, cut_height).to_image();
        let file = pictures.join(format!("{name}-{side}.png"));
        cut.save(&file).expect("the cut-out is written");
        println!("PICTURE {}", file.display());
    }
}

async fn take_pictures(app: &Application, pictures: &Path, cx: &mut AsyncApp) {
    std::fs::create_dir_all(pictures).expect("the directory of the pictures");
    execute(app, "editor.open-file", vec![Argument::new("path", FILE)]);
    pause(cx, 800).await;
    draw(app, cx);
    // The window on the right and the Plugins at the bottom are shown, the Project in front on the left.
    execute(app, plugin::TOGGLE, Vec::new());
    execute(app, "plugins.toggle", Vec::new());
    execute(app, "project-tree.toggle", Vec::new());
    pause(cx, 800).await;
    draw(app, cx);
    for theme in ["light", "dark"] {
        execute(
            app,
            SELECT_THEME,
            vec![Argument::new("theme", format!("themes.{theme}"))],
        );
        pause(cx, 500).await;
        for (state, focus_in) in [
            ("focus-project", Some(PROJECT)),
            ("focus-editor", None),
            ("focus-right", Some(plugin::WINDOW)),
        ] {
            match focus_in {
                Some(id) => focus(app, id, cx),
                None => {
                    execute(app, "editor.open-file", vec![Argument::new("path", FILE)]);
                    pause(cx, 300).await;
                }
            }
            pointer_away(app, cx);
            draw(app, cx);
            pause(cx, 300).await;
            draw(app, cx);
            let looks = cx.update(|cx| app.main_window.read(cx).stripe_looks());
            println!("LOOKS {state} {theme} {looks:?}");
            picture(app, pictures, &format!("step-6a-{state}-{theme}"), cx);
        }
    }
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

/// The pointer of GPUI rests at a point of the window, in points.
fn pointer_at(app: &Application, x: f32, y: f32, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(front(app), |_, window, cx| {
            let event = MouseMoveEvent {
                position: point(px(x), px(y)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            window.dispatch_event(PlatformInput::MouseMove(event), cx);
        })
    });
}

/// The rows (UI-14): in each window a selected row, the focus in one of them, a row of the list on the right under
/// the pointer. Two states in both themes: the focus in the tree, the focus in the table of the Plugins.
async fn take_look_pictures(app: &Application, pictures: &Path, look: &str, cx: &mut AsyncApp) {
    std::fs::create_dir_all(pictures).expect("the directory of the pictures");
    execute(app, "editor.open-file", vec![Argument::new("path", FILE)]);
    pause(cx, 800).await;
    draw(app, cx);
    execute(app, plugin::TOGGLE, Vec::new());
    execute(app, "plugins.toggle", Vec::new());
    execute(app, "project-tree.toggle", Vec::new());
    pause(cx, 800).await;
    draw(app, cx);
    // A row selected in each window: the second of the list, the first of the table, README.md in the tree.
    for (id, keys) in [
        (plugin::WINDOW, "down down"),
        ("plugins.list", "down"),
        (PROJECT, "down down"),
    ] {
        focus(app, id, cx);
        draw(app, cx);
        press(app, keys, cx);
        pause(cx, 300).await;
        draw(app, cx);
    }
    for theme in ["light", "dark"] {
        execute(
            app,
            SELECT_THEME,
            vec![Argument::new("theme", format!("themes.{theme}"))],
        );
        pause(cx, 500).await;
        for (state, focus_in) in [("focus-tree", PROJECT), ("focus-table", "plugins.list")] {
            focus(app, focus_in, cx);
            // The pointer on the fourth row of the list on the right.
            pointer_at(app, 1200., 150., cx);
            draw(app, cx);
            pause(cx, 300).await;
            draw(app, cx);
            let looks = cx.update(|cx| app.main_window.read(cx).stripe_looks());
            println!("LOOKS {state} {theme} {looks:?}");
            picture(
                app,
                pictures,
                &format!("step-6a-look-{look}-{state}-{theme}"),
                cx,
            );
        }
    }
}

/// A cut-out of a picture, in points.
fn cut(pictures: &Path, name: &str, part: &str, area: [f32; 4], scale: f32) {
    let file = pictures.join(format!("{name}.png"));
    let Ok(image) = image::open(&file) else {
        println!("NO PICTURE {name}");
        return;
    };
    let image = image.to_rgba8();
    let points = |value: f32| (value * scale).round().max(0.) as u32;
    let [x, y, width, height] = area.map(points);
    let width = width.min(image.width().saturating_sub(x));
    let height = height.min(image.height().saturating_sub(y));
    let piece = image::imageops::crop_imm(&image, x, y, width, height).to_image();
    let out = pictures.join(format!("{name}-{part}.png"));
    piece.save(&out).expect("the cut-out is written");
    println!("PICTURE {}", out.display());
}

/// Which fonts the text system of the process has and which one each weight of the font of the interface takes: the
/// pictures show the fonts, this says which they are.
fn tell_fonts(cx: &mut AsyncApp) {
    cx.update(|cx| {
        let text = cx.text_system().clone();
        let names = text.all_font_names();
        for family in [
            webcyclone_ui::fonts::UI_FAMILY,
            webcyclone_ui::fonts::CODE_FAMILY,
        ] {
            let has = names.iter().any(|name| name == family);
            println!("FONTS {family}: {has}");
        }
        for weight in [
            gpui_kit::FontWeight::NORMAL,
            gpui_kit::FontWeight::SEMIBOLD,
            gpui_kit::FontWeight::BOLD,
        ] {
            let font = gpui_kit::Font {
                weight,
                ..gpui_kit::font(webcyclone_ui::fonts::UI_FAMILY)
            };
            let id = text.resolve_font(&font);
            println!("FONTS Inter {weight:?}: {id:?}");
        }
    });
}

/// The layout, the cards, the columns and the fonts in both themes (UI-16, UI-17, UI-19, UI-20).
async fn take_island_pictures(app: &Application, pictures: &Path, cx: &mut AsyncApp) {
    std::fs::create_dir_all(pictures).expect("the directory of the pictures");
    tell_fonts(cx);
    execute(
        app,
        "editor.open-file",
        vec![Argument::new("path", CODE_FILE)],
    );
    pause(cx, 800).await;
    draw(app, cx);
    execute(app, plugin::TOGGLE, Vec::new());
    execute(app, "plugins.toggle", Vec::new());
    execute(app, "project-tree.toggle", Vec::new());
    pause(cx, 800).await;
    draw(app, cx);
    // A row selected in the tree and in the table.
    for (id, keys) in [("plugins.list", "down"), (PROJECT, "down down")] {
        focus(app, id, cx);
        draw(app, cx);
        press(app, keys, cx);
        pause(cx, 300).await;
        draw(app, cx);
    }
    let scale = cx
        .update(|cx| cx.update_window(front(app), |_, window, _| window.scale_factor()))
        .unwrap_or(2.);
    for theme in ["dark", "light"] {
        execute(
            app,
            SELECT_THEME,
            vec![Argument::new("theme", format!("themes.{theme}"))],
        );
        pause(cx, 500).await;
        execute(
            app,
            "editor.open-file",
            vec![Argument::new("path", CODE_FILE)],
        );
        pause(cx, 300).await;
        pointer_away(app, cx);
        draw(app, cx);
        pause(cx, 300).await;
        draw(app, cx);
        let name = format!("islands-{theme}");
        picture(app, pictures, &name, cx);
        let (width, height) = cx
            .update(|cx| {
                cx.update_window(front(app), |_, window, _| {
                    let size = window.viewport_size();
                    (f32::from(size.width), f32::from(size.height))
                })
            })
            .unwrap_or((1440., 932.));
        cut(
            pictures,
            &name,
            "stripe-left",
            [0., 0., 120., height],
            scale,
        );
        cut(
            pictures,
            &name,
            "stripe-right",
            [width - 120., 0., 120., 360.],
            scale,
        );
        // The left card ends at 40 + 280, the bottom card begins 200 above the status bar of 24.
        let (x, y) = (40. + 280., height - 24. - 200.);
        cut(
            pictures,
            &name,
            "corners",
            [x - 60., y - 60., 120., 120.],
            scale,
        );
        cut(pictures, &name, "tabs", [x - 20., 0., 220., 110.], scale);
        if theme == "dark" {
            let code = [x - 4., 30., 640., 200.];
            let file = pictures.join(format!("{name}.png"));
            let _ = std::fs::copy(&file, pictures.join("mono-default.png"));
            cut(pictures, "mono-default", "code", code, scale);
            let _ = std::fs::rename(
                pictures.join("mono-default-code.png"),
                pictures.join("mono-default.png"),
            );
        }
    }
}

/// The buttons of the titles and the marks of inheritance in both themes (UI-14, UI-18, NAV-8).
async fn take_polish_pictures(app: &Application, pictures: &Path, look: &str, cx: &mut AsyncApp) {
    std::fs::create_dir_all(pictures).expect("the directory of the pictures");
    let open_marks = || {
        execute(
            app,
            "editor.open-file",
            vec![Argument::new("path", plugin::MARKS_FILE)],
        );
    };
    open_marks();
    pause(cx, 800).await;
    draw(app, cx);
    execute(app, plugin::TOGGLE, Vec::new());
    execute(app, "plugins.toggle", Vec::new());
    execute(app, "project-tree.toggle", Vec::new());
    pause(cx, 800).await;
    draw(app, cx);
    let scale = cx
        .update(|cx| cx.update_window(front(app), |_, window, _| window.scale_factor()))
        .unwrap_or(2.);
    for theme in ["dark", "light"] {
        execute(
            app,
            SELECT_THEME,
            vec![Argument::new("theme", format!("themes.{theme}"))],
        );
        pause(cx, 500).await;
        // The focus in the editor; the marks come after the pause of the text.
        open_marks();
        draw(app, cx);
        pause(cx, 1500).await;
        pointer_away(app, cx);
        draw(app, cx);
        pause(cx, 300).await;
        draw(app, cx);
        let name = format!("{look}-{theme}");
        picture(app, pictures, &name, cx);
        for side in ["left", "right"] {
            let _ = std::fs::remove_file(pictures.join(format!("{name}-{side}.png")));
        }
        let (width, height) = cx
            .update(|cx| {
                cx.update_window(front(app), |_, window, _| {
                    let size = window.viewport_size();
                    (f32::from(size.width), f32::from(size.height))
                })
            })
            .unwrap_or((1440., 932.));
        cut(pictures, &name, "title", [40., 32., 284., 40.], scale);
        cut(pictures, &name, "marks", [320., 32., 300., 360.], scale);
        let top = height - 24. - 200.;
        cut(
            pictures,
            &name,
            "bottom",
            [40., top - 4., width - 80., 92.],
            scale,
        );
    }
}
