//! Find in Files as the reference has it (UI-21, docs/decisions/0145): the pictures of a real window in both themes
//! for the report of step 6a.
//!
//!   cargo run -p webcyclone-app --example find_in_files -- <work> <pictures>
//!
//! `<work>` is an empty directory: the project and the configuration go there. The application starts as the tests
//! start it (`start`), not as `webcyclone` does: it does not make itself the active application, so the window does
//! not take the focus of the user, and it hides itself at once (`App::hide`); the screen is not taken. Such a window
//! gets no frames of the screen: a frame is drawn on purpose (`Window::draw`) and a picture is the frame of the
//! renderer (`Window::render_to_image`).
//!
//! The pictures: `find-in-files-<theme>.png` — a query with a mask of files, the third line selected and its
//! preview —, and `find-in-files-moved.png`, the same in the dark theme after the window was dragged by its top row
//! to the left and up.

use std::{path::PathBuf, time::Duration};

use gpui_kit::{
    AppContext as _, AsyncApp, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, point, px,
};
use webcyclone_app::{Application, RegisteredViews, Startup, register_builtin_plugins, start};
use webcyclone_core::{
    Paths, Registry,
    api::{
        Host,
        commands::{Argument, Commands as _},
        errors::ApiError,
    },
};
use webcyclone_ui::{
    SELECT_THEME,
    search::{FIND_IN_FILES, MASK_ON_ID, QUERY_ID, TOP_ROW_ID},
};

/// A small project of TypeScript where a name has several uses.
const FILES: &[(&str, &str)] = &[
    (
        "src/components/MainMenu.tsx",
        "import { useState } from 'react';\n\
         import { openMenu } from '../menu';\n\
         \n\
         export function MainMenu() {\n\
         \x20   const [open, setOpen] = useState(false);\n\
         \x20   // The menu opens on the first click.\n\
         \x20   const toggle = () => setOpen(openMenu(!open));\n\
         \x20   return <button onClick={toggle}>Menu</button>;\n\
         }\n",
    ),
    (
        "src/menu.ts",
        "export function openMenu(open: boolean): boolean {\n\
         \x20   console.log('menu', open);\n\
         \x20   return open;\n\
         }\n\
         \n\
         export const menuItems = ['File', 'Edit', 'View'];\n",
    ),
    (
        "src/main.ts",
        "import { openMenu, menuItems } from './menu';\n\
         \n\
         openMenu(menuItems.length > 0);\n",
    ),
    ("README.md", "# Menu\n\nThe menu of the application.\n"),
];

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: find_in_files <work> <pictures>";
    let work = PathBuf::from(args.next().expect(usage));
    let pictures = PathBuf::from(args.next().expect(usage));
    let project = work.join("project");
    let config = work.join("config");
    for directory in [&project, &config, &pictures] {
        std::fs::create_dir_all(directory).expect("the directories of the work");
    }
    for (path, text) in FILES {
        let path = project.join(path);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
        std::fs::write(path, text).expect("a file of the project");
    }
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
            take_pictures(&app, &pictures, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

fn register(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let errors = register_builtin_plugins(registry, host);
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

/// Draws a frame now: the window gets none of the screen.
fn draw(app: &Application, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(app.window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    });
}

fn dispatch(app: &Application, event: PlatformInput, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(app.window, |_, window, cx| {
            window.dispatch_event(event, cx);
        })
    });
}

fn mouse_move(app: &Application, position: Point<Pixels>, pressed: bool, cx: &mut AsyncApp) {
    let event = MouseMoveEvent {
        position,
        pressed_button: pressed.then_some(MouseButton::Left),
        modifiers: Modifiers::default(),
    };
    dispatch(app, PlatformInput::MouseMove(event), cx);
}

fn press(app: &Application, keys: &str, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(app.window, |_, window, cx| {
            for key in keys.split(' ') {
                if let Ok(keystroke) = Keystroke::parse_with_os(key, cx.platform_info().os) {
                    window.dispatch_keystroke(keystroke, cx);
                }
            }
        })
    });
}

fn type_text(app: &Application, text: &str, cx: &mut AsyncApp) {
    for character in text.chars() {
        let keystroke = Keystroke {
            modifiers: Modifiers::default(),
            key: match character {
                ' ' => "space".into(),
                other => other.to_lowercase().to_string(),
            },
            key_char: Some(character.to_string()),
        };
        let _ = cx.update(|cx| {
            cx.update_window(app.window, |_, window, cx| {
                window.dispatch_keystroke(keystroke, cx)
            })
        });
    }
}

/// The bounds of an element of the last frame, in the window.
fn bounds_of(
    app: &Application,
    id: &'static str,
    cx: &mut AsyncApp,
) -> Option<gpui_kit::Bounds<Pixels>> {
    cx.update(|cx| {
        cx.update_window(app.window, |_, window, _| {
            use gpui_kit::test::TestWindowExt as _;
            window.try_find(id).map(|found| found.bounds())
        })
        .ok()
        .flatten()
    })
}

fn click(app: &Application, id: &'static str, cx: &mut AsyncApp) {
    let Some(bounds) = bounds_of(app, id, cx) else {
        println!("NO ELEMENT {id}");
        return;
    };
    let position = point(
        bounds.left() + px(8.).max(bounds.size.width / 4.),
        bounds.center().y,
    );
    mouse_move(app, position, false, cx);
    let down = MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    };
    dispatch(app, PlatformInput::MouseDown(down), cx);
    let up = MouseUpEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::default(),
        click_count: 1,
    };
    dispatch(app, PlatformInput::MouseUp(up), cx);
}

/// Drags the window of Find in Files by its title.
async fn drag_by(app: &Application, by: Point<Pixels>, cx: &mut AsyncApp) {
    let Some(top) = bounds_of(app, TOP_ROW_ID, cx) else {
        println!("NO TOP ROW");
        return;
    };
    let from = point(top.left() + px(20.), top.center().y);
    mouse_move(app, from, false, cx);
    let down = MouseDownEvent {
        button: MouseButton::Left,
        position: from,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    };
    dispatch(app, PlatformInput::MouseDown(down), cx);
    draw(app, cx);
    for step in 1..=8 {
        let fraction = step as f32 / 8.;
        mouse_move(
            app,
            from + point(by.x * fraction, by.y * fraction),
            true,
            cx,
        );
        draw(app, cx);
    }
    let up = MouseUpEvent {
        button: MouseButton::Left,
        position: from + by,
        modifiers: Modifiers::default(),
        click_count: 1,
    };
    dispatch(app, PlatformInput::MouseUp(up), cx);
    pause(cx, 100).await;
    draw(app, cx);
}

fn picture(app: &Application, pictures: &std::path::Path, name: &str, cx: &mut AsyncApp) {
    let frame =
        cx.update(|cx| cx.update_window(app.window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            let file = pictures.join(format!("{name}.png"));
            image.save(&file).expect("the picture is written");
            println!("PICTURE {}", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {name}: {error}"),
    }
}

async fn take_pictures(app: &Application, pictures: &std::path::Path, cx: &mut AsyncApp) {
    execute(
        app,
        "editor.open-file",
        vec![Argument::new("path", "src/main.ts")],
    );
    execute(app, "project-tree.toggle", Vec::new());
    pause(cx, 1500).await;
    draw(app, cx);
    for theme in ["dark", "light"] {
        execute(
            app,
            SELECT_THEME,
            vec![Argument::new("theme", format!("themes.{theme}"))],
        );
        pause(cx, 500).await;
        // The command runs on the thread that draws, after this.
        execute(app, FIND_IN_FILES, Vec::new());
        pause(cx, 400).await;
        draw(app, cx);
        if theme == "dark" {
            type_text(app, "menu", cx);
            pause(cx, 600).await;
            draw(app, cx);
            // The mask: its box, then its text; the focus back in the query.
            click(app, MASK_ON_ID, cx);
            draw(app, cx);
            type_text(app, "*.ts*", cx);
            pause(cx, 600).await;
            draw(app, cx);
            click(app, QUERY_ID, cx);
        }
        for _ in 0..3 {
            pause(cx, 500).await;
            draw(app, cx);
        }
        // The third line, with its preview.
        press(app, "down down", cx);
        let state = cx.update(|cx| {
            let state = webcyclone_ui::search::inspect::find_in_files_state(&app.main_window, cx);
            state.map(|state| (state.lines.len(), state.selected))
        });
        println!("LINES {theme} {state:?}");
        // The pointer rests on the editor, under no row.
        mouse_move(app, point(px(80.), px(700.)), false, cx);
        pause(cx, 800).await;
        draw(app, cx);
        pause(cx, 300).await;
        draw(app, cx);
        picture(app, pictures, &format!("find-in-files-{theme}"), cx);
        if theme == "dark" {
            drag_by(app, point(px(-180.), px(-50.)), cx).await;
            mouse_move(app, point(px(1300.), px(860.)), false, cx);
            pause(cx, 300).await;
            draw(app, cx);
            picture(app, pictures, "find-in-files-moved", cx);
        }
        press(app, "escape", cx);
        pause(cx, 300).await;
        draw(app, cx);
    }
}
