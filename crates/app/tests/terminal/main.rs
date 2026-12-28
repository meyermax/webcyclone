//! The terminal in the window on Rune (RU-7, stage R, docs/decisions/0160): the tests of `main`
//! (`crates/app/tests/application/{terminal,terminal_keys,terminal_safety,terminal_real}.rs`) on `rune::Runtime`, without
//! a window and a screen. The view of the plugin is hosted as the window hosts a native view (`host.rs`); the shells
//! are played (`played.rs`), except in the tests of the real shell. What a test sees is what the window shows: the
//! accessibility tree of Rune (the tabs, the lines of the screen, the line under it), the elements by their keys, the
//! bytes the shell got.

mod behavior;
mod commands;
mod dropped;
mod editor_tab;
mod find;
mod frames;
mod host;
mod keeping;
mod output;
pub(crate) mod played;
mod runs;
mod scroll_bar;
mod sessions;
mod split;
mod tools;

use std::{
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

use host::{Host, wait};
use played::{PROMPT, played, terminal_with_played_shells, terminal_with_real_shells};
use rune::rune_json::Value;
use rune::{Ime, Key, KeyEvent, Mods, PhysicalInput, Runtime, WheelEvent};
use webcyclone_builtin_terminal::{
    CLEAR, CLOSE_TAB, COPY, NEW_TAB, NEXT_TAB, PASTE, PREVIOUS_TAB, TOGGLE, WINDOW,
    views::{
        GRID, MEASURE, MEASURED_CHARACTERS, NEW_TAB_BUTTON, SCREEN, STATUS_ID, close_key, link_key,
        tab_key,
    },
};
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host as PluginHost, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        processes::ProcessCommand,
    },
};
use webcyclone_ui::{testing::TestProject, tool_windows::Move};

/// Whether this build is for macOS: Cmd is the IDE's there.
const MACOS: bool = cfg!(target_os = "macos");

/// A project with the built-in plugins, the shells of the terminal played, and a plugin that runs a program in it.
fn project() -> TestProject {
    TestProject::new().with_plugins(with_runner, terminal_with_played_shells)
}

fn open(project: &TestProject) -> Runtime<Host> {
    open_with(project, true, false)
}

fn open_with(project: &TestProject, trusted: bool, dark: bool) -> Runtime<Host> {
    let mut rt = Host::open(project, trusted, dark).runtime();
    wait(&mut rt, "the first frame of the screen", |rt| {
        rt.find(SCREEN).is_some()
    });
    if trusted {
        // The shell starts on a thread of the view: what a test has it say goes to it once it is there.
        wait(&mut rt, "the prompt of the shell", |rt| {
            !screen(rt).trim().is_empty()
        });
    }
    rt
}

/// What the accessibility tree says of the element with the key: its name, its value, its children.
fn element<S: 'static>(rt: &Runtime<S>, key: &str) -> Option<Value> {
    fn find(value: &Value, key: &str) -> Option<Value> {
        if value.get("key").and_then(Value::as_str) == Some(key) {
            return Some(value.clone());
        }
        value
            .get("children")?
            .as_array()?
            .iter()
            .find_map(|child| find(child, key))
    }
    find(&rt.accessibility_json(), key)
}

/// The text of the screen as the accessibility of the system reads it: the lines of the terminal grid (its text runs,
/// which the JSON of the tree leaves out), the spaces at their ends cut.
fn screen(rt: &Runtime<Host>) -> String {
    screen_of(rt, SCREEN)
}

/// The same of a screen by its key: a tab may have more than one (U5).
fn screen_of<S: 'static>(rt: &Runtime<S>, key: &str) -> String {
    use rune::rune_a11y::{Node, NodeId, Role};
    let tree = rt.accessibility_tree();
    let find = |id: NodeId| {
        tree.nodes
            .iter()
            .find(|(found, _)| *found == id)
            .map(|(_, node)| node)
    };
    fn walk<'a>(node: &'a Node, find: &dyn Fn(NodeId) -> Option<&'a Node>, text: &mut String) {
        if node.role() == Role::TextRun
            && let Some(value) = node.value()
        {
            text.push_str(value);
        }
        for &child in node.children() {
            if let Some(child) = find(child) {
                walk(child, find, text);
            }
        }
    }
    let Some((_, screen)) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(key))
    else {
        return String::new();
    };
    let mut text = String::new();
    walk(screen, &find, &mut text);
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_end().to_owned()
}

/// The titles of the tabs, `*` after the one in front.
fn tabs<S: 'static>(rt: &Runtime<S>) -> Vec<String> {
    tabs_in(rt, "terminal-tabs")
}

/// The same of the list of tabs with this key: the window Run has one of its own.
fn tabs_in<S: 'static>(rt: &Runtime<S>, key: &str) -> Vec<String> {
    let list = element(rt, key).expect("the tabs");
    let children: Vec<Value> = list
        .get("children")
        .and_then(Value::as_array)
        .map(<[Value]>::to_vec)
        .unwrap_or_default();
    children
        .iter()
        .filter(|child| child.get("role").and_then(Value::as_str) == Some("tab"))
        .map(|tab| {
            let name = tab.get("name").and_then(Value::as_str).unwrap_or_default();
            let states = tab.get("states").and_then(Value::as_array);
            let selected = states.is_some_and(|states| {
                states
                    .iter()
                    .any(|state| state.as_str() == Some("selected"))
            });
            format!("{name}{}", if selected { "*" } else { "" })
        })
        .collect()
}

/// The line under the screen.
fn status(rt: &Runtime<Host>) -> Option<String> {
    let status = element(rt, STATUS_ID)?;
    status
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn wait_for_screen(rt: &mut Runtime<Host>, what: &str) {
    wait(rt, &format!("{what:?} on the screen"), |rt| {
        screen(rt).contains(what)
    });
}

fn wait_for_typed(rt: &mut Runtime<Host>, what: &str) {
    wait(rt, &format!("the shell got {what:?}"), |_| {
        played().typed().ends_with(what)
    });
}

/// A key, as a keystroke of `main`'s tests writes it (`ctrl-left`, `cmd-t`, `alt-b`), as Rune gives it on this system.
fn key(text: &str) -> KeyEvent {
    let mut parts: Vec<&str> = text.split('-').collect();
    let name = parts.pop().expect("a key");
    let has = |part: &str| parts.contains(&part);
    let ctrl = has("ctrl");
    let cmd = has("cmd") || (ctrl && !MACOS);
    let mods = Mods {
        shift: has("shift"),
        cmd,
        alt: has("alt"),
        ctrl,
        logo: has("cmd") && MACOS,
    };
    let key = match name {
        "enter" => Key::Enter,
        "backspace" => Key::Backspace,
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "space" => Key::Text(" ".into()),
        name if name.len() > 1 && name.starts_with('f') => {
            Key::Function(name[1..].parse().expect("a function key"))
        }
        name if cmd => Key::Command(name.chars().next().expect("a character")),
        name => Key::Text(name.into()),
    };
    KeyEvent { key, mods }
}

fn press(rt: &mut Runtime<Host>, keystroke: &str) {
    rt.key(key(keystroke));
    rt.frame(1. / 60.);
}

fn type_text(rt: &mut Runtime<Host>, text: &str) {
    for c in text.chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::NONE,
        });
    }
    rt.frame(1. / 60.);
}

/// Where an element is drawn in the window: `[x, y, width, height]`.
fn rect(rt: &Runtime<Host>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("no element keyed {key:?}"))
        .0
}

/// The middle of a cell of the screen in the window, by its line and column.
fn cell(rt: &Runtime<Host>, line: usize, column: usize) -> (f32, f32) {
    let [x, y, _, _] = rect(rt, GRID);
    let (width, height) = cell_size(rt);
    (
        x + width * (column as f32 + 0.5),
        y + height * (line as f32 + 0.5),
    )
}

/// The size of a cell: the width of a character of the text the font is measured with, and the height of the grid
/// by its lines (a text run of the accessibility tree each).
fn cell_size(rt: &Runtime<Host>) -> (f32, f32) {
    use rune::rune_a11y::Role;
    let [_, _, measured, _] = rect(rt, MEASURE);
    let [_, _, _, height] = rect(rt, GRID);
    let tree = rt.accessibility_tree();
    let (_, grid) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(GRID))
        .expect("the grid in the tree");
    let lines = grid
        .children()
        .iter()
        .filter(|&&child| {
            tree.nodes
                .iter()
                .any(|(id, node)| *id == child && node.role() == Role::TextRun)
        })
        .count()
        .max(1);
    (measured / MEASURED_CHARACTERS as f32, height / lines as f32)
}

/// Focuses the screen with a click on it, as the person does.
fn focus(rt: &mut Runtime<Host>) {
    let (x, y) = cell(rt, 0, 0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key:?}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

fn hold(rt: &mut Runtime<Host>, mods: Mods) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
}

/// Cmd on macOS, Ctrl elsewhere: the primary modifier.
fn primary() -> Mods {
    match MACOS {
        true => Mods {
            cmd: true,
            logo: true,
            ..Mods::NONE
        },
        false => Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        },
    }
}

/// The runs a plugin saw.
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The built-in plugins and one that runs a program in the terminal through the core (`terminals`), as Agent runs Claude
/// Code (docs/decisions/0112).
fn with_runner(registry: &Registry, host: &PluginHost) -> Vec<ApiError> {
    struct Runner(PluginHost);

    impl CommandHandler for Runner {
        fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(async move {
                let terminals = self.0.terminals.clone();
                let run = terminals
                    .run("build".into(), ProcessCommand::new("make", ["build"]))
                    .await?;
                SEEN.lock().unwrap().push(format!("run {run}"));
                if command == "runner.stop" {
                    terminals.stop(run)?;
                }
                let code = terminals.wait(run).await?;
                SEEN.lock().unwrap().push(format!("ended {code:?}"));
                Ok(())
            })
        }
    }

    let command = |id: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: "title".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let manifest = |id: &str, contributions: Vec<Contribution>| Manifest {
        id: id.into(),
        name_key: "title".into(),
        version: "0.1.0".into(),
        api_version: webcyclone_core::api::VERSION.into(),
        contributions,
        strings: vec![StringResource {
            locale: "en".into(),
            toml: "title = \"Sample\"".into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    let runner = Plugin {
        manifest: manifest(
            "runner",
            vec![command("runner.build"), command("runner.stop")],
        ),
        handlers: Handlers {
            command_handler: Some(Arc::new(Runner(registry.host_of(host, "runner")))),
            ..Handlers::default()
        },
    };
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    errors.extend(registry.register(runner, TrustLevel::BuiltIn).err());
    errors
}

/// RUN-1, RU-7: the first tab opens when the window is shown the first time: the login shell of the user in the root
/// of the project, in a pseudoterminal of the size of the panel. The shell gets the keys — text in any layout, Escape,
/// Ctrl+M, the arrows, F12 — and the IDE keeps the ones of its data: they go on to the keymap of the window
/// (Shift+Escape, Alt+F12, Ctrl+Tab; Cmd on macOS).
#[test]
fn run1_ru7_the_first_tab_runs_the_shell_and_the_shell_gets_the_keys() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    assert_eq!(tabs(&rt), ["Local*"]);
    let shells = played().running();
    let (command, size) = shells.last().unwrap();
    let name = command.program.rsplit('/').next().unwrap();
    assert_eq!(command.argv0, Some(format!("-{name}")), "a login shell");
    assert_eq!(command.directory, None, "the root of the project");
    let size = size.expect("a pseudoterminal");
    assert!(
        size.columns > 80 && size.rows > 10,
        "the size of the panel: {size:?}"
    );
    let [_, _, width, height] = rect(&rt, SCREEN);
    let (cell_width, cell_height) = (
        width / f32::from(size.columns),
        height / f32::from(size.rows),
    );
    assert!(
        (7.0..=9.).contains(&cell_width),
        "a cell of the font of 13: {cell_width}"
    );
    assert!((17.0..=19.).contains(&cell_height), "{cell_height}");

    focus(&mut rt);
    type_text(&mut rt, "ls привет");
    for keystroke in ["ctrl-m", "escape", "up", "f12", "ctrl-left"] {
        press(&mut rt, keystroke);
    }
    wait_for_typed(&mut rt, "\x1b[1;5D");
    assert_eq!(
        played().typed(),
        "ls привет\r\x1b\x1b[A\x1b[24~\x1b[1;5D",
        "the bytes of xterm"
    );
    wait_for_screen(&mut rt, &format!("{PROMPT}ls привет"));
    assert!(
        rt.state.keys_to_the_window.is_empty(),
        "the shell took them"
    );

    for kept in ["shift-escape", "alt-f12", "ctrl-tab", "cmd-t"] {
        press(&mut rt, kept);
    }
    let kept = std::mem::take(&mut rt.state.keys_to_the_window);
    assert_eq!(
        kept.len(),
        4,
        "the keys of the IDE reach the window: {kept:?}"
    );
    assert_eq!(played().typed(), "ls привет\r\x1b\x1b[A\x1b[24~\x1b[1;5D");
}

/// RUN-1, RU-7 (step 11 of stage 3, docs/decisions/0061): the settings of the terminal work without a restart — the
/// size of the font in the next frame, Option as Meta at the next key, the shell and its arguments in the next tab.
#[test]
fn run1_ru7_the_settings_of_the_terminal_work_without_a_restart() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    let before = played().running().last().unwrap().1.unwrap();
    focus(&mut rt);
    rt.key(KeyEvent {
        key: Key::Text(if MACOS { "∫".into() } else { "b".into() }),
        mods: Mods::ALT,
    });
    rt.frame(1. / 60.);
    wait(&mut rt, "the key reached the shell", |_| {
        !played().typed().is_empty()
    });
    let typed = played().typed();
    assert_eq!(
        typed.ends_with("\x1bb"),
        !MACOS,
        "{typed:?}: Option types on macOS"
    );
    std::fs::write(
        project.paths().settings(),
        "[terminal]\nfont-size = 8\noption-as-meta = true\nshell-path = \"/bin/sh\"\n\
         shell-arguments = [\"-x\"]\n",
    )
    .unwrap();
    wait(&mut rt, "a smaller font gives more cells", |_| {
        let after = played().running().last().unwrap().1.unwrap();
        after.columns > before.columns && after.rows > before.rows
    });
    rt.key(KeyEvent {
        key: Key::Text("b".into()),
        mods: Mods::ALT,
    });
    rt.frame(1. / 60.);
    wait_for_typed(&mut rt, "\x1bb");
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "a second shell", |_| played().running().len() == 2);
    let shells = played().running();
    let (command, _) = shells.last().unwrap();
    assert_eq!(command.program, "/bin/sh");
    assert_eq!(command.arguments, ["-x"]);
    assert_eq!(command.argv0.as_deref(), Some("-sh"), "a login shell");
}

/// UI-15, RU-7 (`main`: `ui15_the_font_of_the_settings_is_the_font_of_every_editor_at_once`, its terminal): a terminal
/// without a font of its own takes the font of the code of the window at once; a family the computer does not have is
/// drawn with the standard one; its own size is above the one of the editor.
#[test]
fn ui15_ru7_the_terminal_takes_the_font_of_the_code() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    let (standard, height) = cell_size(&rt);
    let mut code = |family: &str, size: f32, width: f32| {
        rt.update(|host, _| {
            host.look.code_family = family.into();
            host.look.code_size = size;
        });
        wait(&mut rt, family, |rt| (cell_size(rt).0 - width).abs() < 0.02);
        cell_size(&rt).1
    };
    let twice = code("No Such Mono", 26., standard * 2.);
    assert!(twice > height * 1.8, "{twice} {height}");
    // Menlo is wider than JetBrains Mono: 1233 of 2048 of the size.
    code("Menlo", 26., 26. * 1233. / 2048.);
    std::fs::write(
        project.paths().settings(),
        "[terminal]\nfont-family = \"JetBrains Mono NL\"\nfont-size = 13\n",
    )
    .unwrap();
    wait(&mut rt, "the font of the terminal", |rt| {
        (cell_size(rt).0 - standard).abs() < 0.02
    });
}

/// RUN-1, REL-1, RU-7: tabs are made, closed and gone through with the commands of the terminal and its buttons; a
/// shell that ended says so with its code and stays, and gets no keys; the last tab closed hides the window, and the
/// next show opens a shell.
#[test]
fn run1_rel1_ru7_tabs_and_a_shell_that_ended() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    // The program names its tab (OSC 0), and takes the name back.
    played().say("\x1b]0;my title\x07");
    wait(&mut rt, "the title of the program", |rt| {
        tabs(rt) == ["my title*"]
    });
    played().say("\x1b]0;\x07");
    wait(&mut rt, "the name of the tab again", |rt| {
        tabs(rt) == ["Local*"]
    });
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two tabs", |rt| tabs(rt).len() == 2);
    // Each shell starts on a thread of its own: the one of the third tab has to be the last.
    wait(&mut rt, "two shells", |_| played().running().len() == 2);
    click(&mut rt, NEW_TAB_BUTTON);
    wait(&mut rt, "three tabs", |rt| tabs(rt).len() == 3);
    assert_eq!(tabs(&rt), ["Local", "Local (2)", "Local (3)*"]);
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the previous tab", |rt| {
        tabs(rt) == ["Local", "Local (2)*", "Local (3)"]
    });
    rt.state.execute(NEXT_TAB, Vec::new());
    rt.state.execute(NEXT_TAB, Vec::new());
    wait(&mut rt, "round", |rt| {
        tabs(rt) == ["Local*", "Local (2)", "Local (3)"]
    });
    click(&mut rt, &tab_key(2));
    assert_eq!(
        tabs(&rt),
        ["Local", "Local (2)", "Local (3)*"],
        "a click selects"
    );

    // The shell of the third tab ends with 3: once it runs, on its own thread.
    wait(&mut rt, "three shells", |_| played().running().len() == 3);
    played().exit(Some(3));
    wait(&mut rt, "the end of the shell", |rt| {
        status(rt).as_deref() == Some("Process finished with exit code 3")
    });
    // An ended shell takes no keys: they go on to the window.
    focus(&mut rt);
    press(&mut rt, "escape");
    assert_eq!(
        rt.state.keys_to_the_window.len(),
        1,
        "Escape is the window's"
    );

    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "two tabs left", |rt| tabs(rt).len() == 2);
    click(&mut rt, &close_key(1));
    wait(&mut rt, "one tab left", |rt| tabs(rt) == ["Local*"]);
    assert!(rt.state.moves.is_empty());
    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "the last tab hides the window", |rt| {
        rt.state
            .moves
            .iter()
            .any(|moved| matches!(moved, Move::Toggle { window, .. } if window == WINDOW))
    });
    assert!(tabs(&rt).is_empty());
    rt.state.execute(TOGGLE, Vec::new());
    wait(&mut rt, "a new shell", |rt| tabs(rt) == ["Local (4)*"]);
}

/// Presses an element as a screen reader does: the press action of the accessibility tree, by the role and the name.
fn press_by_role(rt: &mut Runtime<Host>, role: &str, name: &str) -> bool {
    let action = rune::rune_a11y::Action::Click;
    let queued = rt
        .accessibility_action_by_role(role, name, action, None)
        .unwrap_or_else(|error| panic!("{role} {name:?}: {error:?}"));
    rt.frame(1. / 60.);
    queued
}

/// RUN-1, RS-11: the tabs, their close buttons and the button of a new tab are buttons of Rune, not areas that hear a
/// drag: a screen reader presses them; a press that ends elsewhere does nothing; the screen keeps the keys.
#[test]
fn run1_rs11_the_buttons_of_the_tabs_are_pressed() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    let has_the_keys = |rt: &Runtime<Host>| {
        let mut elements = rt.elements().into_iter();
        elements.any(|element| element.focused && element.key.as_deref() == Some(SCREEN))
    };
    assert!(has_the_keys(&rt), "the screen has the keys");
    assert!(press_by_role(&mut rt, "button", "New Tab"));
    wait(&mut rt, "two tabs", |rt| {
        tabs(rt) == ["Local", "Local (2)*"]
    });
    assert!(press_by_role(&mut rt, "tab", "Local"));
    assert_eq!(tabs(&rt), ["Local*", "Local (2)"], "a press selects");

    // A press that leaves the button before it ends.
    let (from, to) = (rect(&rt, NEW_TAB_BUTTON), rect(&rt, SCREEN));
    rt.pointer_down(from[0] + 4., from[1] + 4.);
    rt.pointer_move(to[0] + 60., to[1] + 60.);
    rt.pointer_up(to[0] + 60., to[1] + 60.);
    rt.frame(1. / 60.);
    assert_eq!(tabs(&rt), ["Local*", "Local (2)"], "nothing was pressed");
    assert!(has_the_keys(&rt), "a press on a button leaves the keys");

    // The button in a tab is pressed, not the tab under it.
    click(&mut rt, &tab_key(1));
    assert_eq!(tabs(&rt), ["Local", "Local (2)*"]);
    click(&mut rt, &close_key(0));
    wait(&mut rt, "one tab left", |rt| tabs(rt) == ["Local (2)*"]);
    assert!(has_the_keys(&rt), "the keys stay");
}

/// RUN-1, RS-11: a program that asked for the mouse hears a press of the middle and of the right button too, in both
/// forms of the report, and their release; Shift, and a program that did not ask, leave them without effect.
#[test]
fn run1_rs11_the_program_hears_the_middle_and_the_right_button() {
    use rune::PointerButton::{Middle, Secondary};
    // The middle button would paste (U30).
    let project = project().settings("[terminal]\npaste-on-middle-click = false\n");
    let mut rt = open(&project);
    let press_and_release = |rt: &mut Runtime<Host>, button, (x, y): (f32, f32)| {
        rt.button_down(x, y, button);
        rt.frame(1. / 60.);
        rt.button_up(x, y, button);
        rt.frame(1. / 60.);
    };
    let typed_since = |before: &str| played().typed()[before.len()..].to_owned();

    // Nobody asked for the mouse: nothing is typed, nothing is selected; the screen takes the keys.
    let place = cell(&rt, 0, 3);
    press_and_release(&mut rt, Middle, place);
    press_and_release(&mut rt, Secondary, place);
    assert_eq!(played().typed(), "");
    rt.state.clipboard = Some("kept".into());
    let to = cell(&rt, 0, 0);
    for button in [Middle, Secondary] {
        rt.button_down(place.0, place.1, button);
        rt.pointer_move(to.0, to.1);
        rt.button_up(to.0, to.1, button);
        rt.frame(1. / 60.);
        rt.state.execute(COPY, Vec::new());
        for _ in 0..20 {
            rt.frame(1. / 60.);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(rt.state.clipboard.as_deref(), Some("kept"), "{button:?}");
    }
    press(&mut rt, "a");
    wait_for_typed(&mut rt, "a");

    // The new form of the report (SGR): the button, the column and the line from 1.
    played().say("\x1b[?1000h\x1b[?1006hasked\r\n");
    wait_for_screen(&mut rt, "asked");
    let before = played().typed();
    let place = cell(&rt, 1, 3);
    press_and_release(&mut rt, Middle, place);
    press_and_release(&mut rt, Secondary, place);
    assert_eq!(
        typed_since(&before),
        "\x1b[<1;4;2M\x1b[<1;4;2m\x1b[<2;4;2M\x1b[<2;4;2m"
    );
    let before = played().typed();
    rt.pointer_down(place.0, place.1);
    rt.pointer_up(place.0, place.1);
    rt.frame(1. / 60.);
    assert_eq!(typed_since(&before), "\x1b[<0;4;2M\x1b[<0;4;2m");

    // Shift keeps the mouse for the terminal.
    let before = played().typed();
    hold(
        &mut rt,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    press_and_release(&mut rt, Middle, place);
    press_and_release(&mut rt, Secondary, place);
    hold(&mut rt, Mods::NONE);
    assert_eq!(typed_since(&before), "");

    // The old form (X10).
    played().say("\x1b[?1006lold\r\n");
    wait_for_screen(&mut rt, "old");
    let before = played().typed();
    press_and_release(&mut rt, Middle, place);
    press_and_release(&mut rt, Secondary, place);
    assert_eq!(
        typed_since(&before),
        "\x1b[M!$\"\x1b[M#$\"\x1b[M\"$\"\x1b[M#$\""
    );
}

/// RUN-1, RS-11 (SF-2, docs/decisions/0171): as in xterm, a program hears the moves with the button that is down, a cell
/// once, if it asked for them (1002, 1003), and in every mode the release of that button, also when Shift came
/// meanwhile; a program that no longer asks and the program of another tab hear nothing.
#[test]
fn sa_run1_rs11_a_program_hears_the_moves_and_the_release_of_the_button_that_is_down() {
    use rune::PointerButton::{Middle, Primary, Secondary};
    let project = project();
    let mut rt = open(&project);
    let typed_since = |before: &str| played().typed()[before.len()..].to_owned();
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    let down = |rt: &mut Runtime<Host>, button, (x, y): (f32, f32)| {
        rt.button_down(x, y, button);
        rt.frame(1. / 60.);
    };
    let to = |rt: &mut Runtime<Host>, (x, y): (f32, f32)| {
        rt.pointer_move(x, y);
        rt.frame(1. / 60.);
    };
    let up = |rt: &mut Runtime<Host>, button, (x, y): (f32, f32)| {
        rt.button_up(x, y, button);
        rt.frame(1. / 60.);
    };
    let (from, by) = (cell(&rt, 1, 3), cell(&rt, 2, 6));
    let near = (from.0 + 1., from.1);

    for (mode, moves) in [(1000, false), (1002, true), (1003, true)] {
        played().say(&format!("\x1b[?{mode}h\x1b[?1006hmode {mode}\r\n"));
        wait_for_screen(&mut rt, &format!("mode {mode}"));
        for (button, code) in [(Primary, 0), (Middle, 1), (Secondary, 2)] {
            let before = played().typed();
            down(&mut rt, button, from);
            to(&mut rt, near);
            to(&mut rt, by);
            to(&mut rt, by);
            up(&mut rt, button, by);
            let moved = match moves {
                true => format!("\x1b[<{};7;3M", code + 32),
                false => String::new(),
            };
            assert_eq!(
                typed_since(&before),
                format!("\x1b[<{code};4;2M{moved}\x1b[<{code};7;3m"),
                "{mode}: {button:?}"
            );
            to(&mut rt, from);
        }
        played().say(&format!("\x1b[?{mode}l"));
    }

    played().say("\x1b[?1002hdrags\r\n");
    wait_for_screen(&mut rt, "drags");
    // Shift comes while the button is down, and one that was there first keeps the mouse for the terminal to the end.
    let before = played().typed();
    down(&mut rt, Middle, from);
    hold(&mut rt, shift);
    up(&mut rt, Middle, from);
    down(&mut rt, Middle, from);
    hold(&mut rt, Mods::NONE);
    to(&mut rt, by);
    up(&mut rt, Middle, by);
    assert_eq!(typed_since(&before), "\x1b[<1;4;2M\x1b[<5;4;2m");

    // The old form of the report: the release does not say which button, the move does.
    played().say("\x1b[?1006lold\r\n");
    wait_for_screen(&mut rt, "old");
    let before = played().typed();
    down(&mut rt, Secondary, from);
    to(&mut rt, by);
    up(&mut rt, Secondary, by);
    assert_eq!(typed_since(&before), "\x1b[M\"$\"\x1b[MB'#\x1b[M#'#");

    // The program does not ask any more.
    let before = played().typed();
    down(&mut rt, Middle, from);
    played().say("\x1b[?1002lsilent\r\n");
    wait_for_screen(&mut rt, "silent");
    let pressed = typed_since(&before);
    to(&mut rt, by);
    up(&mut rt, Middle, by);
    assert_eq!(typed_since(&before), pressed);

    // Another tab came in front, whose program asks for the mouse too (`played` is about the shell started last).
    played().say("\x1b[?1002hfirst\r\n");
    wait_for_screen(&mut rt, "first");
    down(&mut rt, Middle, from);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "the second tab", |rt| {
        tabs(rt) == ["Local", "Local (2)*"]
    });
    // `played` is about it once it has started.
    wait(&mut rt, "two shells", |_| played().running().len() == 2);
    played().say("\x1b[?1002hsecond\r\n");
    wait_for_screen(&mut rt, "second");
    to(&mut rt, by);
    up(&mut rt, Middle, by);
    assert_eq!(played().typed(), "");
}

/// RUN-1, RU-7: copy takes the selection a drag made, paste writes the clipboard, bracketed when the program asked for
/// it: a pasted line does not run before Enter, and the end of the bracket inside the text cannot end it. The clipboard
/// is the one of the core, which the window reads and writes.
#[test]
fn run1_ru7_copy_and_a_bracketed_paste() {
    let project = project();
    let mut rt = open(&project);
    played().say("copied text\r\n");
    wait_for_screen(&mut rt, "copied text");
    let ((x0, y0), (x1, y1)) = (cell(&rt, 0, 2), cell(&rt, 0, 7));
    rt.pointer_down(x0 - 1., y0);
    rt.pointer_move(x1, y1);
    rt.pointer_up(x1, y1);
    rt.frame(1. / 60.);
    rt.state.execute(COPY, Vec::new());
    wait(&mut rt, "the selection is copied", |rt| {
        rt.state.clipboard.as_deref() == Some("copied")
    });

    let pasted = "echo 1\necho 2\x1b[201~rm";
    rt.state.clipboard = Some(pasted.into());
    rt.state.execute(PASTE, Vec::new());
    wait_for_typed(&mut rt, "rm");
    assert_eq!(
        played().typed(),
        "echo 1\recho 2\x1b[201~rm",
        "without brackets, lines as Enter"
    );
    // The program asks for bracketed pastes, and says something after it: once that is on the screen, so is the mode.
    played().say("\x1b[?2004hbracketed\r\n");
    wait_for_screen(&mut rt, "bracketed");
    rt.state.execute(PASTE, Vec::new());
    wait_for_typed(&mut rt, "\x1b[201~");
    let typed = played().typed();
    assert!(
        typed.ends_with("\x1b[200~echo 1\necho 2rm\x1b[201~"),
        "{typed:?}"
    );
}

/// RUN-1 (the report of the owner of 2026-12-23): the text of the screen does not touch the left edge of the panel, the
/// last column is whole, and a selection that starts in the room at the left has the first character.
#[test]
fn run1_rs5_the_text_has_room_at_the_left() {
    let project = project();
    let mut rt = open(&project);
    played().say("copied text\r\n");
    wait_for_screen(&mut rt, "copied text");
    let (panel, grid) = (rect(&rt, SCREEN), rect(&rt, GRID));
    assert_eq!(grid[0] - panel[0], 10., "{panel:?} {grid:?}");
    let shells = played().running();
    let columns = f32::from(shells.last().unwrap().1.expect("a pseudoterminal").columns);
    let (width, _) = cell_size(&rt);
    let free = panel[0] + panel[2] - (grid[0] + columns * width);
    assert!((0. ..width).contains(&free), "{free} of {width}");

    let (_, y) = cell(&rt, 0, 0);
    let (to, _) = cell(&rt, 0, 7);
    rt.pointer_down(panel[0] + 2., y);
    rt.pointer_move(to + 1., y);
    rt.pointer_up(to + 1., y);
    rt.frame(1. / 60.);
    rt.state.execute(COPY, Vec::new());
    let line = format!("{PROMPT}copied");
    wait(
        &mut rt,
        "the selection from the first column is copied",
        |rt| rt.state.clipboard.as_deref() == Some(line.as_str()),
    );
}

/// RUN-1, RU-7: the second screen of a program (vim, less) and the scrollback of the shell: Shift with Page Up and the
/// wheel go back on the main screen, Shift with End comes back.
#[test]
fn run1_ru7_the_scrollback_and_the_second_screen() {
    let project = project();
    let mut rt = open(&project);
    let lines: String = (1..=200).map(|line| format!("line {line}\r\n")).collect();
    played().say(&lines);
    wait_for_screen(&mut rt, "line 200");
    focus(&mut rt);
    press(&mut rt, "shift-pageup");
    wait(&mut rt, "a page back", |rt| {
        !screen(rt).contains("line 200")
    });
    press(&mut rt, "shift-end");
    wait_for_screen(&mut rt, "line 200");
    let (x, y) = cell(&rt, 2, 2);
    let (_, height) = cell_size(&rt);
    rt.wheel_event(WheelEvent::new(0., height * 30.).at(x, y));
    rt.frame(1. / 60.);
    wait(&mut rt, "the wheel goes back", |rt| {
        !screen(rt).contains("line 200") && screen(rt).contains("line 160")
    });
    press(&mut rt, "shift-end");
    wait_for_screen(&mut rt, "line 200");
    // The second screen: what the program draws there, no scrollback.
    played().say("\x1b[?1049h\x1b[Hvim");
    wait(&mut rt, "the second screen", |rt| {
        screen(rt).trim() == "vim"
    });
    played().say("\x1b[?1049l");
    wait_for_screen(&mut rt, "line 200");
}

/// PL-12, SEC-2, RU-7: another plugin runs a program in a tab of the terminal through the core; the program runs in the
/// pseudoterminal of the tab, not typed into a shell; the tab stays after its end with its code, and the plugin hears
/// the end; `stop` ends it.
#[test]
fn pl12_sec2_ru7_a_run_of_another_plugin_has_a_tab_of_its_own() {
    SEEN.lock().unwrap().clear();
    let project = project();
    let mut rt = open(&project);
    wait(&mut rt, "the shell", |_| played().running().len() == 1);
    rt.state.execute("runner.build", Vec::new());
    wait(&mut rt, "a tab of the run", |rt| {
        tabs(rt) == ["Local", "build*"]
    });
    wait(&mut rt, "the program of the run", |_| {
        played().running().len() == 2
    });
    let shells = played().running();
    let (command, size) = shells.last().unwrap();
    // Through the login shell of the user, interactive, the program and its words after the script
    // (docs/decisions/0060).
    let name = command.program.rsplit('/').next().unwrap();
    assert_eq!(command.argv0, Some(format!("-{name}")), "a login shell");
    assert_eq!(command.arguments[..2], ["-i", "-c"]);
    assert_eq!(command.arguments[5..], ["make", "build"]);
    assert!(size.is_some(), "in a pseudoterminal");
    played().exit(Some(0));
    wait(&mut rt, "the plugin hears the end", |_| {
        SEEN.lock().unwrap().len() == 2
    });
    assert_eq!(*SEEN.lock().unwrap(), ["run 1", "ended Some(0)"]);
    wait(&mut rt, "the end of the run", |rt| {
        status(rt).as_deref() == Some("Process finished with exit code 0")
    });
    rt.state.execute("runner.stop", Vec::new());
    wait(&mut rt, "the stopped run", |_| {
        SEEN.lock().unwrap().len() == 4
    });
    assert_eq!(SEEN.lock().unwrap()[2..], ["run 2", "ended None"]);
    wait(&mut rt, "the tab of a stopped run stays", |rt| {
        tabs(rt) == ["Local", "build", "build*"]
    });
}

/// RUN-3, RU-7: a path with its place in the output is underlined under the pointer with Cmd once the core said that its
/// file is there, and Cmd+click opens it in the editor at the line and the column (`editor.open-file`, the seam of R3); a URL
/// is underlined at once; a file out of the project is a link too (R19), one that is not there is none.
#[test]
fn run3_ru7_a_path_in_the_output_opens_the_file_at_its_place() {
    let project = project().file("src/main.ts", "let a;\nlet bb = 1;\nlet c;\n");
    let mut rt = open(&project);
    played()
        .say("\r\nsrc/main.ts:2:5 - error TS2322\r\n/etc/hosts:1\r\nsee https://example.org/a\r\n");
    wait_for_screen(&mut rt, "src/main.ts:2:5");
    let (x, y) = cell(&rt, 1, 3);
    hold(&mut rt, primary());
    rt.pointer_move(x, y);
    rt.frame(1. / 60.);
    wait(
        &mut rt,
        "the underline after the answer of the core",
        |rt| rt.find(&link_key(0)).is_some(),
    );
    let [lx, _, lw, _] = rect(&rt, &link_key(0));
    let [sx, _, _, _] = rect(&rt, GRID);
    let (width, _) = cell_size(&rt);
    assert!((lx - sx).abs() < 0.5, "from the first column");
    assert!(((lw / width) - 15.).abs() < 0.1, "15 cells: {}", lw / width);
    assert_eq!(status(&rt).as_deref(), Some("Opens src/main.ts:2:5"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
    wait(&mut rt, "the editor opens the file", |rt| {
        !rt.state.opened().is_empty()
    });
    assert_eq!(rt.state.opened(), ["src/main.ts 1:4"]);

    // A URL at once.
    let (x, y) = cell(&rt, 3, 8);
    rt.pointer_move(x, y);
    rt.frame(1. / 60.);
    wait(&mut rt, "the URL", |rt| {
        status(rt).as_deref() == Some("Opens https://example.org/a")
    });
    // SEC-5 (finding 16 of the review B): the text of a link of OSC 8 need not be its address; the address is shown.
    played().say("\x1b]8;;https://example.org/b\x1b\\click here\x1b]8;;\x1b\\\r\n");
    wait_for_screen(&mut rt, "click here");
    let (x, y) = cell(&rt, 4, 2);
    rt.pointer_move(x, y);
    rt.frame(1. / 60.);
    wait(&mut rt, "the address of the link", |rt| {
        status(rt).as_deref() == Some("Opens https://example.org/b")
    });
    let (x, y) = cell(&rt, 2, 3);
    rt.pointer_move(x, y);
    rt.frame(1. / 60.);
    wait(&mut rt, "a file out of the project", |rt| {
        status(rt).as_deref() == Some("Opens /etc/hosts:1")
    });
    played().say("/etc/no-such-file.ts:1\r\n");
    wait_for_screen(&mut rt, "no-such-file");
    let (x, y) = cell(&rt, 5, 3);
    rt.pointer_move(x, y);
    rt.frame(1. / 60.);
    wait(&mut rt, "no link", |rt| rt.find(&link_key(0)).is_none());
    std::thread::sleep(Duration::from_millis(100));
    rt.frame(1. / 60.);
    assert!(rt.find(&link_key(0)).is_none(), "there is no such file");
    hold(&mut rt, Mods::NONE);
    rt.pointer_move(x + 1., y);
    rt.frame(1. / 60.);
    assert_eq!(status(&rt), None, "without Cmd nothing is underlined");
}

/// RUN-1, RU-7 (docs/decisions/0055): the input method composes at the cursor — what it composes is drawn there and not
/// sent — and the shell gets what it made; a dead key and a syllable of an IME alike.
#[test]
fn run1_ru7_the_input_method_composes_and_the_shell_gets_what_it_made() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    focus(&mut rt);
    assert!(
        rt.find("terminal-ime").is_some(),
        "the caret of the input method at the cursor"
    );
    rt.ime(Ime::Preedit("´".into(), Some((0, 2)), Vec::new()));
    rt.frame(1. / 60.);
    assert!(
        rt.find("terminal-composing").is_some(),
        "drawn at the cursor"
    );
    assert_eq!(played().typed(), "", "nothing is sent while it composes");
    rt.ime(Ime::Commit("é".into()));
    rt.frame(1. / 60.);
    wait_for_typed(&mut rt, "é");
    assert!(rt.find("terminal-composing").is_none());
    rt.ime(Ime::Preedit("にほ".into(), None, Vec::new()));
    rt.ime(Ime::Commit("日本".into()));
    rt.frame(1. / 60.);
    wait_for_typed(&mut rt, "é日本");
    wait_for_screen(&mut rt, "é日本");
}

/// RUN-1, RU-7 (review C of stage 3, finding 3): Clear empties the screen and the scrollback and keeps the line of the
/// cursor as the first one; the shell gets nothing.
#[test]
fn ui1_run1_ru7_clear_empties_the_screen_and_the_shell_gets_nothing() {
    let project = project();
    let mut rt = open(&project);
    let lines: String = (1..=50).map(|line| format!("line {line}\r\n")).collect();
    played().say(&lines);
    played().say(PROMPT);
    wait_for_screen(&mut rt, "line 50");
    rt.state.execute(CLEAR, Vec::new());
    wait(&mut rt, "an empty screen", |rt| {
        !screen(rt).contains("line")
    });
    assert_eq!(screen(&rt).trim(), PROMPT.trim());
    assert_eq!(played().typed(), "", "the shell got nothing");
}

/// RUN-1, RU-7 (finding 13 of the review B): a tab where a program runs asks before it closes; Enter answers yes, any
/// other key keeps the tab.
#[test]
fn run1_ru7_a_tab_with_a_running_program_asks_before_it_closes() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    played().set_foreground(Some("vim"));
    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "the question", |rt| {
        status(rt).is_some_and(|status| status.starts_with("vim is running in this tab"))
    });
    focus(&mut rt);
    press(&mut rt, "escape");
    assert_eq!(tabs(&rt), ["Local*"], "Escape keeps the tab");
    assert_eq!(status(&rt), None);
    assert_eq!(played().typed(), "", "the answer is not typed");
    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "the question again", |rt| status(rt).is_some());
    // The key of the command that asks for the same again goes to the window, and the question stays for it.
    press(&mut rt, if MACOS { "cmd-w" } else { "ctrl-f4" });
    assert!(status(&rt).is_some(), "the question stays");
    press(&mut rt, "enter");
    wait(&mut rt, "the tab is closed", |rt| tabs(rt).is_empty());
    played().set_foreground(None);
}

/// SEC-2, RU-7 (finding 14 of the review B): the terminal of a project that is not trusted waits for the person — its
/// shell starts at a key or a click, not by itself.
#[test]
fn sec2_ru7_the_terminal_of_an_untrusted_project_waits_for_the_person() {
    let project = project();
    let mut rt = open_with(&project, false, false);
    assert_eq!(tabs(&rt), ["Local*"]);
    assert!(
        status(&rt).is_some_and(|status| status.starts_with("This project is not trusted")),
        "{:?}",
        status(&rt)
    );
    std::thread::sleep(Duration::from_millis(100));
    rt.frame(1. / 60.);
    assert!(played().running().is_empty(), "no shell by itself");
    rt.state.project.trust.set(true);
    // RS-11: the click is one of the primary button, as before Rune.
    let [x, y, ..] = rect(&rt, SCREEN);
    for button in [rune::PointerButton::Middle, rune::PointerButton::Secondary] {
        rt.button_down(x + 40., y + 40., button);
        rt.button_up(x + 40., y + 40., button);
        rt.frame(1. / 60.);
    }
    assert!(status(&rt).is_some(), "it still waits");
    focus(&mut rt);
    wait(&mut rt, "the shell starts at a click", |_| {
        played().running().len() == 1
    });
    wait_for_screen(&mut rt, PROMPT.trim_end());
    assert_eq!(status(&rt), None);
}

/// SEC-2, RU-7: the person who shows the terminal of a project that is not trusted (its command, its button) asks for
/// the shell: it starts.
#[test]
fn sec2_ru7_the_person_shows_the_terminal_of_an_untrusted_project() {
    let project = project();
    let mut rt = open_with(&project, false, false);
    assert!(played().running().is_empty());
    rt.state.execute(TOGGLE, Vec::new());
    wait(
        &mut rt,
        "the shell starts when the person shows the window",
        |_| played().running().len() == 1,
    );
    wait(&mut rt, "nothing waits", |rt| status(rt).is_none());
}

/// REL-1, RU-7 (finding 4 of the review B): a closed tab ends its program and reads its end, so that the core forgets
/// it: no pseudoterminal is kept until the project closes.
#[test]
fn rel1_ru7_a_closed_tab_reads_the_end_of_its_program() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two shells", |_| played().running().len() == 2);
    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "the end of the closed one is read", |_| {
        played().running().len() == 1
    });
    assert_eq!(tabs(&rt), ["Local*"]);
}

/// SEC-5, RU-7 (finding 3 of the review B): a program puts a text on the clipboard (OSC 52) only when the setting lets
/// it.
#[test]
fn sec5_ru7_programs_write_the_clipboard_only_when_the_setting_lets_them() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    // "secret" in base64.
    played().say("\x1b]52;c;c2VjcmV0\x07one\r\n");
    wait_for_screen(&mut rt, "one");
    std::thread::sleep(Duration::from_millis(100));
    rt.frame(1. / 60.);
    assert_eq!(rt.state.clipboard, None, "not without the setting");
    std::fs::write(
        project.paths().settings(),
        "[terminal]\nprograms-write-the-clipboard = true\n",
    )
    .unwrap();
    // The setting is read by the plugin when the core has read the file: the program says it again until then.
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.state.clipboard.as_deref() != Some("secret") {
        assert!(
            Instant::now() < deadline,
            "the program never wrote the clipboard"
        );
        played().say("\x1b]52;c;c2VjcmV0\x07");
        std::thread::sleep(Duration::from_millis(50));
        rt.frame(1. / 60.);
    }
}

/// RUN-1, RU-7 (finding 17 of the review B): a paste the program does not take is not sent, and the person hears it.
#[test]
fn run1_ru7_a_paste_the_program_does_not_take_is_said() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    played().refuse_writes_over(4);
    rt.state.clipboard = Some("a long paste".into());
    rt.state.execute(PASTE, Vec::new());
    wait(&mut rt, "the notice", |rt| {
        status(rt).is_some_and(|status| status.starts_with("The paste of 0.0 MB was not sent"))
    });
    assert_eq!(played().typed(), "");
    focus(&mut rt);
    type_text(&mut rt, "ok");
    wait(&mut rt, "the notice goes at the next key", |rt| {
        status(rt).is_none()
    });
}

/// AR-4, RUN-1, RU-7 (finding 5 of the review B): a terminal nobody uses wakes the window for nothing — no blinking
/// without the focus, no looks at what runs without a reason; with the focus the cursor blinks twice a second; a program
/// other than the shell is marked for the question before quitting.
#[test]
fn ar4_run1_ru7_a_terminal_nobody_uses_wakes_nothing_and_marks_a_running_program() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    std::thread::sleep(Duration::from_millis(700));
    rt.frame(1. / 60.);
    let quiet = rt.state.wakes.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(1500));
    rt.frame(1. / 60.);
    assert_eq!(
        rt.state.wakes.load(Ordering::SeqCst),
        quiet,
        "without the focus and the output nothing wakes the window"
    );
    focus(&mut rt);
    let focused = rt.state.wakes.load(Ordering::SeqCst);
    let started = Instant::now();
    std::thread::sleep(Duration::from_millis(1600));
    rt.frame(1. / 60.);
    let blinks = rt.state.wakes.load(Ordering::SeqCst) - focused;
    let expected = (started.elapsed().as_millis() / 500) as usize;
    assert!(
        (expected.saturating_sub(1)..=expected + 2).contains(&blinks),
        "the cursor blinks twice a second: {blinks} wakes in {:?}",
        started.elapsed()
    );
    played().set_foreground(Some("vim"));
    type_text(&mut rt, "v");
    wait(&mut rt, "vim is marked for the question", |rt| {
        let marks = rt.state.project.own.leaving.shown("en");
        marks.iter().any(|mark| mark.doing.contains("vim"))
    });
    played().set_foreground(None);
}

/// RUN-1, REL-1, RU-7: the real shell of the user — `/bin/sh` of the settings — runs in the pseudoterminal of the core,
/// shows its output and gets the keys.
#[test]
fn run1_rel1_ru7_the_real_shell_of_the_user() {
    // The first call of a process to the log of macOS sets up `libnotify`, and a `fork` meanwhile gives a child that the
    // system kills before its `exec`. In a window AppKit does it long before the first shell; without one it is the
    // watcher of the project, a millisecond before the shell. The list of the fonts does it here, before the project.
    assert!(!rune::text::installed_families().is_empty());
    let project = TestProject::new()
        .with_plugins(with_runner, terminal_with_real_shells)
        .settings("[terminal]\nshell-path = \"/bin/sh\"\n");
    let mut rt = open(&project);
    // The shell may flush what was typed before its first prompt (readline does): the keys come after it.
    wait(&mut rt, "the prompt of the shell", |rt| {
        !screen(rt).trim().is_empty()
    });
    focus(&mut rt);
    type_text(&mut rt, "echo $((6*7))");
    press(&mut rt, "enter");
    wait_for_screen(&mut rt, "42");
    let project_root = project.root().to_owned();
    type_text(&mut rt, "pwd");
    press(&mut rt, "enter");
    let name = project_root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    wait_for_screen(&mut rt, &name);
    drop(rt.state.project.close());
}

/// RU-7: the window of the terminal as a screen reader gets it — the tabs, the screen with its lines, the line under
/// it — in both themes (the colors are not in the tree: the rows of the grid are compared by their spans in the tests
/// of the plugin).
#[test]
fn ru7_the_tree_of_the_terminal() {
    for dark in [false, true] {
        let project = project();
        let mut rt = open_with(&project, true, dark);
        played().say("\x1b[31mred\x1b[0m \x1b[1;32mbold green\x1b[0m \x1b[44mon blue\x1b[0m\r\n$ ");
        wait_for_screen(&mut rt, "on blue");
        played().exit(Some(1));
        wait(&mut rt, "the end", |rt| status(rt).is_some());
        let tree = element(&rt, "terminal").expect("the view");
        let mut text = rune::rune_json::to_string_pretty(&strip(tree)).unwrap();
        text.push_str("\n--- the lines of the screen ---\n");
        text.push_str(&screen(&rt));
        text.push('\n');
        let name = if dark {
            "r5-terminal-dark"
        } else {
            "r5-terminal"
        };
        webcyclone_ui::testing::golden(env!("CARGO_MANIFEST_DIR"), name, &text);
    }
}

fn strip(mut value: Value) -> Value {
    for key in ["bounds", "scroll", "selection", "shortcut"] {
        value.remove(key);
    }
    if let Some(children) = value
        .get_mut("children")
        .and_then(|children| children.as_array_mut())
    {
        for child in children {
            *child = strip(child.clone());
        }
    }
    value
}

/// AR-4, RU-7 (the number of R5 in the headless benchmark, docs/plans/stage-r.md «Швы» 6): a program writes ten
/// thousand colored lines at once; the time until the frame that shows the last of them, and what the frames on the way
/// cost the processor. The model parses off the main thread, the frame never waits for it (docs/decisions/0055): the
/// frames meanwhile draw the last copy. Release limits (`scripts/benchmark.sh`): the last line in a frame within 1 s,
/// no frame over 16.7 ms; a debug build only reports.
#[test]
fn ar4_ru7_ten_thousand_lines_reach_the_frame() {
    let project = project();
    let mut rt = open(&project);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    let lines: String = (1..=10_000)
        .map(|line| format!("line {line} \x1b[3{}mcolored output\x1b[0m\r\n", line % 8))
        .collect();
    let started = Instant::now();
    played().say(&lines);
    let mut slowest = Duration::ZERO;
    let mut frames = 0;
    loop {
        let frame = Instant::now();
        rt.frame(1. / 60.);
        slowest = slowest.max(frame.elapsed());
        frames += 1;
        if screen(&rt).contains("line 10000 colored output") {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the last line never came"
        );
    }
    let to_the_frame = started.elapsed();
    println!(
        "r5: 10000 lines to the frame {:.1} ms, {frames} frames, the slowest {:.2} ms",
        to_the_frame.as_secs_f64() * 1000.,
        slowest.as_secs_f64() * 1000.
    );
    if !cfg!(debug_assertions) {
        assert!(
            to_the_frame < Duration::from_secs(1),
            "{to_the_frame:?} until the frame"
        );
        assert!(
            slowest < Duration::from_micros(16_700),
            "a frame of {slowest:?}"
        );
    }
}

/// RU-7: the scenes of the terminal show its window in the window of the program, at the bottom, in the theme of the
/// scene: what `--scene r5-terminal` pictures (with the view of the plugin once the host of R2 hosts it).
#[test]
fn ru7_the_scenes_of_the_terminal_show_its_window() {
    use webcyclone_ui::{
        State,
        testing::{headless, wait_until},
    };
    for dark in [false, true] {
        let project = TestProject::new().with_plugins(
            webcyclone_app::register_builtin_plugins,
            webcyclone_app::register_builtin_views,
        );
        let mut rt = headless(State::opening(project.startup(), None), false);
        wait_until(&mut rt, "the project is open", |s| s.project.is_some());
        assert!(!rt.state.shell.shown.iter().any(|id| id == WINDOW));
        rt.update(|s, _| webcyclone_ui::terminal::show(s, dark));
        wait_until(&mut rt, "the window Terminal is shown", |s| {
            s.shell.shown.iter().any(|id| id == WINDOW)
        });
        assert_eq!(rt.state.look.dark, dark);
        let scenes = webcyclone_ui::window::scenes();
        let name = if dark {
            "r5-terminal-dark"
        } else {
            "r5-terminal"
        };
        assert!(scenes.iter().any(|(scene, _)| *scene == name), "{name}");
    }
}
