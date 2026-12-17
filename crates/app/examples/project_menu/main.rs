//! The menu of the right button of the window Project (UI-23, docs/decisions/0147): the pictures of a real window in
//! both themes for the report of step 6a.
//!
//!   cargo run -p webcyclone-app --example project_menu -- <work> <pictures>
//!
//! `<work>` is an empty directory: the project and the configuration go there. The application starts as the tests
//! start it (`start`), not as `webcyclone` does: it hides itself at once (`App::hide`), so the screen is not taken, and
//! a picture is a frame of the renderer (`Window::render_to_image`), drawn on purpose (`Window::draw`).
//!
//! The pictures: `project-menu-<theme>.png` — the menu of a file —, `project-menu-folder.png` — the menu of a
//! directory, where Open in Right Split is inactive — and `project-delete.png` — the question of Delete… of a
//! directory with a file that has changes —, the last two in the dark theme. The project is made up.

use std::{path::PathBuf, time::Duration};

use gpui_kit::{
    AppContext as _, AsyncApp, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, Role, point, px,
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
use webcyclone_ui::{SELECT_THEME, tool_window_element_id};

/// A small made-up project of TypeScript.
const FILES: &[(&str, &str)] = &[
    (
        "src/components/Button.tsx",
        "export function Button() {\n    return <button>Save</button>;\n}\n",
    ),
    (
        "src/components/Toolbar.tsx",
        "import { Button } from './Button';\n\nexport const Toolbar = () => <Button />;\n",
    ),
    (
        "src/hooks/useToggle.ts",
        "export function useToggle(on: boolean) {\n    return !on;\n}\n",
    ),
    (
        "src/main.ts",
        "import { Toolbar } from './components/Toolbar';\n\nconsole.log(Toolbar);\n",
    ),
    ("package.json", "{\"name\": \"garden-notes\"}\n"),
    ("README.md", "# Garden notes\n"),
];

const TREE: &str = "project-tree.project";

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: project_menu <work> <pictures>";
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
    std::fs::write(config.join("settings.toml"), "[editor]\nautosave = false\n")
        .expect("the settings");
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

/// The center of the row of the tree with the label, in the window.
fn row(app: &Application, label: &str, cx: &mut AsyncApp) -> Option<Point<Pixels>> {
    cx.update(|cx| {
        cx.update_window(app.window, |_, window, _| {
            use gpui_kit::test::TestWindowExt as _;
            let rows = window
                .within(tool_window_element_id(TREE))
                .find_all_by_role(Role::TreeItem);
            let row = rows.into_iter().find(|row| row.label() == Some(label));
            row.map(|row| row.bounds().center())
        })
        .ok()
        .flatten()
    })
}

fn button(
    app: &Application,
    at: Point<Pixels>,
    button: MouseButton,
    count: usize,
    cx: &mut AsyncApp,
) {
    mouse_move(app, at, false, cx);
    let down = MouseDownEvent {
        button,
        position: at,
        modifiers: Modifiers::default(),
        click_count: count,
        first_mouse: false,
    };
    dispatch(app, PlatformInput::MouseDown(down), cx);
    let up = MouseUpEvent {
        button,
        position: at,
        modifiers: Modifiers::default(),
        click_count: count,
    };
    dispatch(app, PlatformInput::MouseUp(up), cx);
}

/// A double click on a directory: it expands.
async fn expand(app: &Application, label: &str, cx: &mut AsyncApp) {
    let Some(at) = row(app, label, cx) else {
        println!("NO ROW {label}");
        return;
    };
    button(app, at, MouseButton::Left, 1, cx);
    button(app, at, MouseButton::Left, 2, cx);
    pause(cx, 300).await;
    draw(app, cx);
}

/// The right button on a row; the pointer rests over the row, where the menu opens, as a person leaves it.
async fn menu_of(app: &Application, label: &str, cx: &mut AsyncApp) {
    let Some(at) = row(app, label, cx) else {
        println!("NO ROW {label}");
        return;
    };
    button(app, at, MouseButton::Right, 1, cx);
    pause(cx, 300).await;
    draw(app, cx);
    // Under no item: gpui-kit selects the item under the pointer.
    mouse_move(app, point(px(1200.), px(800.)), false, cx);
    pause(cx, 200).await;
    draw(app, cx);
}

async fn take_pictures(app: &Application, pictures: &std::path::Path, cx: &mut AsyncApp) {
    execute(
        app,
        "editor.open-file",
        vec![Argument::new("path", "src/components/Button.tsx")],
    );
    pause(cx, 1500).await;
    draw(app, cx);
    expand(app, "src", cx).await;
    expand(app, "components", cx).await;
    for theme in ["dark", "light"] {
        execute(
            app,
            SELECT_THEME,
            vec![Argument::new("theme", format!("themes.{theme}"))],
        );
        pause(cx, 500).await;
        draw(app, cx);
        menu_of(app, "Toolbar.tsx", cx).await;
        pause(cx, 300).await;
        draw(app, cx);
        picture(app, pictures, &format!("project-menu-{theme}"), cx);
        press(app, "escape", cx);
        pause(cx, 300).await;
        draw(app, cx);
    }
    execute(
        app,
        SELECT_THEME,
        vec![Argument::new("theme", "themes.dark")],
    );
    pause(cx, 500).await;
    draw(app, cx);
    menu_of(app, "components", cx).await;
    picture(app, pictures, "project-menu-folder", cx);
    press(app, "escape", cx);
    pause(cx, 300).await;
    // A change that is not saved in a file of the directory, then Delete… of the directory.
    execute(
        app,
        "editor.open-file",
        vec![Argument::new("path", "src/components/Button.tsx")],
    );
    pause(cx, 500).await;
    type_text(app, "// draft ", cx);
    pause(cx, 300).await;
    // Delete… of the menu: the menu closes as its item is pressed.
    menu_of(app, "components", cx).await;
    press(app, "escape", cx);
    pause(cx, 300).await;
    execute(
        app,
        "project-tree.delete",
        vec![Argument::new("element", "src/components")],
    );
    pause(cx, 800).await;
    draw(app, cx);
    pause(cx, 300).await;
    draw(app, cx);
    picture(app, pictures, "project-delete", cx);
    press(app, "escape", cx);
}
