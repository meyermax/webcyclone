//! The keys of the default keymap where the person is (UI-1, stage R, docs/decisions/0161): the editor of R3, the
//! terminal of R5 and the windows of R1 and R2 answer the same keys each in its place. The tests of `main` they carry
//! over: `crates/app/tests/application/keyboard.rs`, `keymap.rs`, `terminal.rs`.

use std::collections::BTreeSet;

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::api::commands::Command;
use webcyclone_ui::{
    State,
    palettes::Kind,
    shell::Focus,
    testing::{click, open_file, press_keys, settle, wait_until},
};

use super::{place, project, rows, support, type_at_once, window};

/// Command with a character, as macOS sends it; Control elsewhere.
fn command(rt: &mut Runtime<State>, character: char) {
    let macos = cfg!(target_os = "macos");
    rt.key(KeyEvent {
        key: Key::Command(character),
        mods: Mods {
            cmd: true,
            logo: macos,
            ctrl: !macos,
            ..Mods::NONE
        },
    });
    settle(rt, 3);
}

/// RU-6, UI-1, ED-5: what is typed goes into the document in front; Cmd+S saves it, Cmd+W closes its tab and leaves the
/// other one, whose text takes the next letters.
#[cfg(target_os = "macos")]
#[test]
fn ru6_ui1_ed5_the_keys_of_the_editor_save_and_close_the_document_in_front() {
    let project = project().file("one.txt", "one\n").file("two.txt", "two\n");
    let mut rt = window(&project);
    open_file(&mut rt, "one.txt");
    open_file(&mut rt, "two.txt");
    type_at_once(&mut rt, "new ");
    settle(&mut rt, 3);
    assert_eq!(rt.state.editor.front().unwrap().edit.text, "new two\n");
    command(&mut rt, 's');
    let file = project.root().join("two.txt");
    wait_until(&mut rt, "the file is saved", |_| {
        std::fs::read_to_string(&file).unwrap() == "new two\n"
    });
    command(&mut rt, 'w');
    wait_until(&mut rt, "the tab is closed", |s| {
        place(s) == Some(("one.txt".into(), 0)) && s.editor.tabs.len() == 1
    });
    settle(&mut rt, 2);
    type_at_once(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(rt.state.editor.front().unwrap().edit.text, "xone\n");
}

/// RU-7, UI-1, RUN-1: in the terminal Cmd+T opens a tab and Cmd+W closes it, and the document of the editor stays; the
/// same Cmd+W in the editor closes the document and leaves the terminal.
#[cfg(target_os = "macos")]
#[test]
fn ru7_ui1_the_same_keys_belong_to_the_terminal_or_the_editor_by_the_focus() {
    let project = project()
        .file("one.txt", "one\n")
        .settings("[terminal]\nshell-path = \"/bin/sh\"\n");
    let mut rt = window(&project);
    open_file(&mut rt, "one.txt");
    let tabs = |rt: &Runtime<State>| {
        let keys = rt.elements().into_iter().filter_map(|element| element.key);
        keys.filter(|key| key.starts_with("terminal-close-tab-"))
            .count()
    };
    let wait_for_tabs = |rt: &mut Runtime<State>, count: usize| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while tabs(rt) != count {
            assert!(
                std::time::Instant::now() < deadline,
                "{} tabs instead of {count}",
                tabs(rt)
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            rt.frame(1. / 60.);
        }
    };
    click(&mut rt, "stripe-button-terminal.window");
    wait_for_tabs(&mut rt, 1);
    settle(&mut rt, 30);
    assert_eq!(
        *rt.state.shell.places.focus(),
        Focus::ToolWindow("terminal.window".into())
    );
    command(&mut rt, 't');
    wait_for_tabs(&mut rt, 2);
    command(&mut rt, 'w');
    wait_for_tabs(&mut rt, 1);
    assert_eq!(rt.state.editor.tabs.len(), 1, "the document stays");

    rt.update(webcyclone_ui::shell::focus_editors);
    settle(&mut rt, 3);
    command(&mut rt, 'w');
    wait_until(&mut rt, "the document closes", |s| s.editor.tabs.is_empty());
    assert_eq!(tabs(&rt), 1, "the terminal stays");
}

/// U4, UI-144: Cmd+F and Cmd+G are of the terminal where the focus is in it, also in the field of its search, and of the
/// editor elsewhere.
#[cfg(all(target_os = "macos", feature = "builtin-terminal"))]
#[test]
fn u4_ui144_find_belongs_to_the_terminal_or_the_editor_by_the_focus() {
    use webcyclone_builtin_terminal::views::{FIND_BAR, FIND_COUNT, FIND_FIELD, SCREEN};
    use webcyclone_ui::testing::element_text;

    let project = project()
        .file("one.txt", "one\n")
        // The terminal shows a line that is typed, `cat` says it once more.
        .settings("[terminal]\nshell-path = \"/bin/cat\"\n");
    let mut rt = window(&project);
    open_file(&mut rt, "one.txt");
    click(&mut rt, "stripe-button-terminal.window");
    let until = |rt: &mut Runtime<State>, what: &str, is_so: &dyn Fn(&Runtime<State>) -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !is_so(rt) {
            assert!(std::time::Instant::now() < deadline, "{what}");
            std::thread::sleep(std::time::Duration::from_millis(5));
            rt.frame(1. / 60.);
        }
    };
    until(&mut rt, "the screen", &|rt| rt.find(SCREEN).is_some());
    settle(&mut rt, 30);
    type_at_once(&mut rt, "aa aa");
    super::press(&mut rt, Key::Enter);
    command(&mut rt, 'f');
    until(&mut rt, "the bar", &|rt| rt.find(FIND_FIELD).is_some());
    assert!(rt.find("find-panel").is_none(), "not the one of the editor");
    settle(&mut rt, 3);
    type_at_once(&mut rt, "aa");
    let is_at = |rt: &Runtime<State>, count: &str| {
        let shown = element_text(rt, FIND_COUNT).unwrap_or_default();
        shown.contains(&format!("\"{count}\""))
    };
    until(&mut rt, "the last match", &|rt| is_at(rt, "4/4"));
    // The command is done before Escape: with the bar closed it would open it again.
    command(&mut rt, 'g');
    until(&mut rt, "round to the first match", &|rt| is_at(rt, "1/4"));
    assert!(rt.find("find-panel").is_none(), "nor for the next match");
    super::press(&mut rt, Key::Escape);
    until(&mut rt, "no bar", &|rt| rt.find(FIND_BAR).is_none());

    rt.update(webcyclone_ui::shell::focus_editors);
    settle(&mut rt, 3);
    command(&mut rt, 'f');
    assert!(rt.find("find-panel").is_some());
    assert!(rt.find(FIND_BAR).is_none());
}

/// RU-6, NAV-7: Recent Files lists the documents of the editor but the current one, the one before it first, and Enter
/// goes back to it.
#[test]
fn ru6_nav7_recent_files_go_back_to_the_document_before() {
    let project = project().file("one.txt", "one\n").file("two.txt", "two\n");
    let mut rt = window(&project);
    for name in ["src/main.ts", "one.txt", "two.txt"] {
        open_file(&mut rt, name);
    }
    settle(&mut rt, 3);
    press_keys(&mut rt, "cmd-e");
    assert_eq!(
        rt.state.palettes.open.as_ref().unwrap().kind,
        Kind::RecentFiles
    );
    assert_eq!(rows(&rt), ["one.txt", "main.ts"]);
    super::press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the document before", |s| {
        place(s) == Some(("one.txt".into(), 0))
    });
    assert!(rt.state.palettes.open.is_none());
}

/// UI-1, RU-6: the bindings of the default keymap whose command this branch does not have yet, as `main` has them all:
/// what the next stage brings back (`support::waiting`). A binding whose command is there needs no parameter.
#[test]
fn ru6_ui1_the_default_keys_without_an_action_yet_are_known() {
    let project = support::project();
    let rt = window(&project);
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    let file =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/keymaps/default-macos.toml");
    let keymap: toml::Table = std::fs::read_to_string(file).unwrap().parse().unwrap();
    let mut without = BTreeSet::new();
    let mut with = 0;
    for binding in keymap["bindings"].as_array().unwrap() {
        let command = binding["command"].as_str().unwrap();
        match registry.find::<Command>(command) {
            Some(found) => {
                let is_action = webcyclone_core::is_action(&found.value);
                assert!(is_action, "{command} has parameters");
                with += 1;
            }
            None => {
                let keys = binding["keys"].as_str().unwrap();
                without.insert(format!("{command} {keys}"));
            }
        }
    }
    assert!(with > 20, "{with}");
    let waiting: BTreeSet<String> = support::waiting::lines().map(str::to_owned).collect();
    assert_eq!(without, waiting);
}

/// UI-1, RUN-1 (`main`: `ui1_run1_no_binding_writes_from_the_terminal`): while the focus is in the terminal no binding
/// runs an action of git, nor one that writes to the repository, to the files or to the network: Cmd with a letter means
/// there what it means in the terminals of the system. Cmd+K there clears the terminal.
#[cfg(all(feature = "builtin-git", feature = "builtin-terminal"))]
#[test]
fn ru7_ui1_run1_no_binding_writes_from_the_terminal() {
    use webcyclone_core::{KeymapStore, api::keymap::Platform};

    let project = support::project();
    let rt = window(&project);
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    let mut terminal = webcyclone_core::ContextKeys::new();
    terminal.add("main-window");
    terminal.add("terminal");
    terminal.set("tool-window", "terminal.window");
    terminal.set("tool-window-content", "native");
    let writes = webcyclone_builtin_git::keys::WRITES;
    for write in writes {
        assert!(registry.find::<Command>(write).is_some(), "{write}");
    }
    let runtime = webcyclone_core::testing::ManualRuntime::new();
    let mut cmd_k = Vec::new();
    for platform in [Platform::Macos, Platform::Linux, Platform::Windows] {
        let keymap = KeymapStore::new(registry.clone(), runtime.clone(), platform, None).keymap();
        for binding in keymap.bindings() {
            let when = binding.when.as_ref();
            if !when.is_none_or(|when| when.holds(&terminal)) {
                continue;
            }
            let (command, keys) = (binding.command.as_str(), binding.keys.to_string());
            assert!(
                !writes.contains(&command) && !command.starts_with("git."),
                "{platform:?}: {command} on {keys}"
            );
            if platform == Platform::Macos && keys == "cmd-k" {
                cmd_k.push(command.to_owned());
            }
        }
    }
    assert_eq!(cmd_k, ["terminal.clear"]);
}
