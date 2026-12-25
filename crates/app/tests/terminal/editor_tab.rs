//! A tab of the terminal as a tab of the editors (U28, UI-148, docs/decisions/0190), in the whole window of the program:
//! the window Terminal and the editors are beside each other, and the shells are played.

use webcyclone_builtin_terminal::{
    NAME, NEXT_PANE, OPEN_AS_EDITOR_TAB, RENAME_TAB_TO, RETURN_TO_WINDOW, SPLIT_RIGHT, TAB,
    UNSPLIT,
    views::{FIND_FIELD, in_editor_tab, in_slot},
};
use webcyclone_ui::{
    State,
    testing::{focused, headless, press_keys, quit, settle, tree_text, until_open},
    tool_windows::menu_item_key,
};

use super::*;

/// Cmd+W, as it closes a tab of the editors.
const CLOSE: &str = if MACOS { "cmd-w" } else { "ctrl-f4" };

/// Frames until `condition` holds of the window.
pub fn until(rt: &mut Runtime<State>, what: &str, condition: impl Fn(&mut Runtime<State>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition(rt) {
        assert!(Instant::now() < deadline, "waited in vain: {what}");
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn execute(rt: &Runtime<State>, command: &str, args: Vec<Argument>) {
    let project = rt.state.project.as_ref().expect("a project");
    let done = project.runner.execute_by_person(command.into(), args);
    done.unwrap_or_else(|error| panic!("{command}: {error:?}"));
}

/// The window of the program with the window Terminal, whose first screen has the keys.
pub fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    rt.state.project.as_ref().unwrap().trust.set(true);
    execute(&rt, TOGGLE, Vec::new());
    until(&mut rt, "the prompt of the shell", |rt| {
        rt.find(SCREEN).is_some() && screen_of(rt, SCREEN).contains(PROMPT.trim_end())
    });
    has_the_keys(&mut rt, SCREEN);
    rt
}

pub fn has_the_keys(rt: &mut Runtime<State>, key: &str) {
    until(rt, &format!("the focus in {key}"), |rt| {
        focused(rt).as_deref() == Some(key)
    });
}

fn is_shown(rt: &Runtime<State>) -> bool {
    rt.state.shell.shown.iter().any(|id| id == WINDOW)
}

/// The tab in front of the window goes to the editors by its keys: what it was opened with there.
fn to_the_editors(rt: &mut Runtime<State>) -> String {
    let before = rt.state.editor.views.len();
    press_keys(rt, "alt-shift-enter");
    until(rt, "a tab of the editors", |rt| {
        rt.state.editor.views.len() == before + 1
    });
    let tab = rt.state.editor.front_view().expect("in front").key.clone();
    has_the_keys(rt, &in_editor_tab(SCREEN, &tab));
    tab
}

fn title(rt: &Runtime<State>) -> String {
    let tab = rt.state.editor.front_view();
    tab.expect("a tab of the terminal in front").title()
}

/// Opens the menu of a screen and chooses the command in it.
fn choose(rt: &mut Runtime<State>, screen: &str, menu: &str, command: &str) {
    let (x, y) = rt.find(screen).expect("the screen");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    let item = menu_item_key(menu, command);
    until(rt, "the menu", |rt| rt.find(&item).is_some());
    settle(rt, 2);
    webcyclone_ui::testing::click(rt, &item);
}

/// UI-148: the tab goes to the editors with what runs in it, has the whole room there and goes on, and the same keys take
/// it back. The program does not get these keys.
#[test]
fn u28_ui148_a_tab_goes_to_the_editors_and_back() {
    let project = project();
    let mut rt = window(&project);
    execute(&rt, NEW_TAB, Vec::new());
    until(&mut rt, "the second shell", |rt| {
        tabs(rt) == ["Local", "Local (2)*"] && played().running().len() == 2
    });
    played().say("hello\r\n");
    until(&mut rt, "its output", |rt| {
        screen_of(rt, SCREEN).contains("hello")
    });
    let rows = || played().running()[1].1.expect("a pseudoterminal").rows;
    let in_the_window = rows();

    let tab = to_the_editors(&mut rt);
    let there = in_editor_tab(SCREEN, &tab);
    assert_eq!(title(&rt), "Local (2)");
    assert!(screen_of(&rt, &there).contains("hello"));
    assert!(is_shown(&rt), "the window has another tab");
    assert_eq!(tabs(&rt), ["Local*"]);
    assert!(!screen_of(&rt, SCREEN).contains("hello"));
    assert_eq!(played().typed(), "", "the keys are the ones of the program");
    until(&mut rt, "the room of the editors", |_| {
        rows() > in_the_window
    });
    webcyclone_ui::testing::type_text(&mut rt, "ls");
    until(&mut rt, "the keys", |_| played().typed() == "ls");
    played().say("there\r\n");
    until(&mut rt, "the output goes on", |rt| {
        screen_of(rt, &there).contains("there")
    });

    press_keys(&mut rt, "alt-shift-enter");
    until(&mut rt, "the tab is back", |rt| {
        rt.state.editor.views.is_empty() && tabs(rt) == ["Local", "Local (2)*"]
    });
    has_the_keys(&mut rt, SCREEN);
    assert_eq!(played().typed(), "ls");
    assert_eq!(played().running().len(), 2, "the same shells");
    played().say("back\r\n");
    until(&mut rt, "the output goes on in the window", |rt| {
        let shown = screen_of(rt, SCREEN);
        ["hello", "there", "back"]
            .iter()
            .all(|it| shown.contains(it))
    });
    until(&mut rt, "the room of the window", |_| {
        rows() == in_the_window
    });
}

/// UI-148: the window hides without tabs and is shown again with the one that comes back; the menus of the screens have
/// both moves. A window that is shown meanwhile has a shell of its own.
#[test]
fn u28_ui148_the_last_tab_hides_the_window() {
    let project = project();
    let mut rt = window(&project);
    choose(&mut rt, SCREEN, WINDOW, OPEN_AS_EDITOR_TAB);
    until(&mut rt, "a tab of the editors alone", |rt| {
        rt.state.editor.views.len() == 1 && !is_shown(rt)
    });
    let tab = &rt.state.editor.views[0];
    let (key, content) = (
        tab.key.clone(),
        webcyclone_ui::editor::views::content_key(tab.id),
    );
    let there = in_editor_tab(SCREEN, &key);
    has_the_keys(&mut rt, &there);
    settle(&mut rt, 90);
    assert!(!is_shown(&rt));
    assert_eq!(played().running().len(), 1);

    choose(&mut rt, &there, &content, RETURN_TO_WINDOW);
    until(&mut rt, "the window with its tab", |rt| {
        rt.state.editor.views.is_empty() && is_shown(rt)
    });
    has_the_keys(&mut rt, SCREEN);
    assert_eq!(tabs(&rt), ["Local*"]);
    assert_eq!(played().running().len(), 1);

    to_the_editors(&mut rt);
    execute(&rt, TOGGLE, Vec::new());
    until(&mut rt, "a shell of the window", |rt| {
        rt.find(SCREEN).is_some() && tabs(rt) == ["Local (2)*"]
    });
    assert_eq!(rt.state.editor.views.len(), 1);
    // A split of the window has nothing to do with the tab of the editors, and the other way round.
    has_the_keys(&mut rt, SCREEN);
    execute(&rt, SPLIT_RIGHT, Vec::new());
    until(&mut rt, "two terminals in the window", |rt| {
        rt.find(&in_slot(SCREEN, 1)).is_some()
    });
    let beside = in_editor_tab(&in_slot(SCREEN, 1), &key);
    assert!(rt.find(&beside).is_none());
}

/// UI-148, RUN-1: a program that runs asks before its tab closes, as in the window, and is among what the end of the
/// project would end; a shell that waits for a command goes at once.
#[test]
fn u28_ui148_a_tab_of_the_editors_closes() {
    let project = project();
    let mut rt = window(&project);
    let marks = |rt: &Runtime<State>| {
        let project = rt.state.project.as_ref().expect("a project");
        let marks = project.own.leaving.shown("en").into_iter();
        marks.map(|mark| mark.doing).collect::<Vec<_>>().join("; ")
    };
    let asks = |rt: &mut Runtime<State>| tree_text(rt).contains("npm is running in this tab");
    to_the_editors(&mut rt);
    played().set_foreground(Some("npm"));
    webcyclone_ui::testing::type_text(&mut rt, "n");
    until(&mut rt, "npm is marked", |rt| marks(rt).contains("npm"));

    press_keys(&mut rt, CLOSE);
    until(&mut rt, "the question", asks);
    assert_eq!(rt.state.editor.views.len(), 1);
    press_keys(&mut rt, "escape");
    until(&mut rt, "no", |rt| !asks(rt));
    assert_eq!(played().typed(), "n");
    press_keys(&mut rt, CLOSE);
    until(&mut rt, "the question again", asks);
    assert_eq!(rt.state.editor.views.len(), 1);
    press_keys(&mut rt, CLOSE);
    until(&mut rt, "the program ends with the tab", |rt| {
        rt.state.editor.views.is_empty() && played().running().is_empty()
    });
    until(&mut rt, "nothing runs", |rt| marks(rt).is_empty());

    // Enter answers too.
    execute(&rt, TOGGLE, Vec::new());
    until(&mut rt, "a new shell", |_| played().running().len() == 1);
    has_the_keys(&mut rt, SCREEN);
    to_the_editors(&mut rt);
    press_keys(&mut rt, CLOSE);
    until(&mut rt, "the question of the new one", asks);
    press_keys(&mut rt, "enter");
    until(&mut rt, "Enter closes", |rt| {
        rt.state.editor.views.is_empty() && played().running().is_empty()
    });

    played().set_foreground(None);
    execute(&rt, TOGGLE, Vec::new());
    until(&mut rt, "a shell", |_| played().running().len() == 1);
    has_the_keys(&mut rt, SCREEN);
    to_the_editors(&mut rt);
    press_keys(&mut rt, CLOSE);
    until(&mut rt, "at once", |rt| {
        rt.state.editor.views.is_empty() && played().running().is_empty()
    });
}

/// UI-148, UI-154: the shell that ends closes its tab of the editors if the setting says so.
#[test]
fn u28_ui154_an_ended_shell_closes_its_tab_of_the_editors() {
    let project = project().settings("[terminal]\nclose-on-exit = true\n");
    let mut rt = window(&project);
    to_the_editors(&mut rt);
    played().exit(Some(0));
    until(&mut rt, "the tab closes", |rt| {
        rt.state.editor.views.is_empty()
    });
    settle(&mut rt, 10);
    assert!(!is_shown(&rt), "nothing comes back");
}

/// UI-148: the commands of a terminal work in a tab of the editors, on that terminal; the ones about the tabs of the
/// window are done by the window.
#[test]
fn u28_ui148_the_commands_of_a_tab_of_the_editors() {
    let project = project();
    let mut rt = window(&project);
    execute(&rt, NEW_TAB, Vec::new());
    until(&mut rt, "the second shell", |_| {
        played().running().len() == 2
    });
    played().say("hello\r\n");
    until(&mut rt, "its output", |rt| {
        screen_of(rt, SCREEN).contains("hello")
    });
    let tab = to_the_editors(&mut rt);
    let there = in_editor_tab(SCREEN, &tab);
    let field = in_editor_tab(FIND_FIELD, &tab);

    // The search has its bar in this tab, by its keys.
    press_keys(&mut rt, if MACOS { "cmd-f" } else { "ctrl-shift-f" });
    has_the_keys(&mut rt, &field);
    assert!(rt.find(FIND_FIELD).is_none(), "not in the window");
    webcyclone_ui::testing::type_text(&mut rt, "hello");
    until(&mut rt, "the match", |rt| tree_text(rt).contains("1/1"));
    press_keys(&mut rt, "escape");
    has_the_keys(&mut rt, &there);
    assert!(rt.find(&field).is_none());

    // The names: of the tab in front, and of one of the window by its number.
    let name = |name: &str| Argument::new(NAME, name);
    execute(&rt, RENAME_TAB_TO, vec![name("work")]);
    until(&mut rt, "the name of the tab", |rt| title(rt) == "work");
    assert_eq!(tabs(&rt), ["Local*"]);
    execute(
        &rt,
        RENAME_TAB_TO,
        vec![name("first"), Argument::new(TAB, 0_i64)],
    );
    until(&mut rt, "the name in the window", |rt| {
        tabs(rt) == ["first*"]
    });
    assert_eq!(title(&rt), "work");

    // A terminal beside this one, in the same tab.
    execute(&rt, SPLIT_RIGHT, Vec::new());
    let beside = in_editor_tab(&in_slot(SCREEN, 1), &tab);
    has_the_keys(&mut rt, &beside);
    assert_eq!(tabs(&rt), ["first*"]);
    assert!(rt.find(&in_slot(SCREEN, 1)).is_none());
    execute(&rt, NEXT_PANE, Vec::new());
    has_the_keys(&mut rt, &there);
    // The window has one terminal in its tab: there is nothing to unsplit.
    execute(&rt, UNSPLIT, Vec::new());
    execute(&rt, NEW_TAB, Vec::new());
    until(&mut rt, "a new tab is one of the window", |rt| {
        tabs(rt).len() == 2
    });
    assert_eq!(rt.state.editor.views.len(), 1);
    assert!(rt.find(&beside).is_some());

    // Both terminals go back with their name.
    has_the_keys(&mut rt, &there);
    press_keys(&mut rt, "alt-shift-enter");
    until(&mut rt, "one tab with both", |rt| {
        tabs(rt).last().is_some_and(|tab| tab == "work*") && rt.find(&in_slot(SCREEN, 1)).is_some()
    });
    has_the_keys(&mut rt, SCREEN);
}

/// UI-148, UI-154: the tab of the editors has the mark of the bell until somebody looks at it.
#[test]
fn u28_ui154_the_bell_marks_a_tab_of_the_editors() {
    let project = project();
    let mut rt = window(&project);
    execute(&rt, NEW_TAB, Vec::new());
    until(&mut rt, "the second shell", |_| {
        played().running().len() == 2
    });
    let tab = to_the_editors(&mut rt);
    execute(&rt, TOGGLE, Vec::new());
    has_the_keys(&mut rt, SCREEN);
    played().say("\x07");
    until(&mut rt, "the mark", |rt| title(rt) == "• Local (2)");
    webcyclone_ui::testing::click(&mut rt, &in_editor_tab(SCREEN, &tab));
    until(&mut rt, "somebody looks", |rt| title(rt) == "Local (2)");
}

/// UI-148, UI-147: the tabs of the editors come back as tabs of the window with their output.
#[test]
fn u28_ui147_a_tab_of_the_editors_comes_back_in_the_window() {
    let project = project();
    let mut rt = window(&project);
    execute(&rt, NEW_TAB, Vec::new());
    until(&mut rt, "the second shell", |_| {
        played().running().len() == 2
    });
    has_the_keys(&mut rt, SCREEN);
    webcyclone_ui::testing::type_text(&mut rt, "x");
    played().say("in the editors\r\n");
    until(&mut rt, "its output", |rt| {
        screen_of(rt, SCREEN).contains("in the editors")
    });
    to_the_editors(&mut rt);
    quit(&mut rt.state);
    drop(rt);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !played().running().is_empty() {
        assert!(Instant::now() < deadline, "a shell goes on");
        std::thread::sleep(Duration::from_millis(5));
    }

    let mut rt = window(&project);
    assert_eq!(tabs(&rt), ["Local*", "Local (2)"]);
    assert!(rt.state.editor.views.is_empty());
    execute(&rt, NEXT_TAB, Vec::new());
    until(&mut rt, "what it had", |rt| {
        screen_of(rt, SCREEN).contains("in the editors")
    });
}

/// UI-148: a plugin stops its run wherever the tab is.
#[test]
fn u28_ui148_a_run_is_stopped_in_the_editors() {
    SEEN.lock().unwrap().clear();
    let project = project();
    let mut rt = window(&project);
    execute(&rt, "runner.build", Vec::new());
    until(&mut rt, "the run", |rt| {
        SEEN.lock().unwrap().len() == 1 && tabs(rt) == ["Local", "build*"]
    });
    has_the_keys(&mut rt, SCREEN);
    to_the_editors(&mut rt);
    assert_eq!(title(&rt), "build");
    let run = SEEN.lock().unwrap()[0].clone();
    let run = run.strip_prefix("run ").unwrap().parse().unwrap();
    let project = rt.state.project.as_ref().unwrap();
    let runner = project.registry.host_of(&project.host, "runner");
    runner.terminals.stop(run).unwrap();
    until(&mut rt, "the end of the run", |_| {
        SEEN.lock().unwrap().len() == 2
    });
    assert_eq!(SEEN.lock().unwrap()[1], "ended None");
    assert_eq!(rt.state.editor.views.len(), 1, "the tab stays");
}
