//! RU-6 with the built-in plugins (stage R, docs/decisions/0159): Search Everywhere over the sources of the plugin
//! `search`, the keys of the whole default keymap, More Tool Windows with the windows of the built-in plugins, and how
//! soon the list follows the last key. The tests of `main` they carry over: `crates/app/tests/application/search.rs`,
//! `crates/app/tests/application/keymap.rs`, `crates/app/tests/builtin/search.rs`.

#[path = "../support/mod.rs"]
mod support;

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::{
    TrustLevel,
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        search::{SearchKind, SearchTarget},
        values::ValueKind,
    },
    testing::{handlers, search_source},
};
use webcyclone_ui::{
    State,
    palettes::{self, Kind, Tab, Target, open::OPEN_FILE},
    testing::{TestProject, headless, settle, wait_until},
};

/// The files of `main`'s tests of search.
const FILES: [(&str, &str); 5] = [
    (
        "src/main.ts",
        "import { menu } from './components/MainMenu';\nmenu(); // needle\n",
    ),
    (
        "src/components/MainMenu.tsx",
        "export const MainMenu = () => null;\nexport function menu() { return 'needle'; }\n",
    ),
    (
        "docs/guide.md",
        "# Guide\n\nA NEEDLE in the guide.\nneedle again\n",
    ),
    (".gitignore", "build/\n"),
    ("build/main.js", "needle\n"),
];

fn project() -> TestProject {
    let mut project = support::project();
    for (path, text) in FILES {
        project = project.file(path, text);
    }
    project
}

fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 2);
    rt
}

fn open(rt: &mut Runtime<State>, kind: Kind) {
    rt.update(move |s, tx| palettes::open_palette(s, kind, tx));
    settle(rt, 2);
}

/// Types into the field of the palette, all keys at once: what a fast person types comes in one frame.
fn type_at_once(rt: &mut Runtime<State>, text: &str) {
    for character in text.chars() {
        rt.key(KeyEvent {
            key: Key::Text(character.to_string()),
            mods: Mods::NONE,
        });
    }
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::NONE,
    });
    rt.frame(1. / 60.);
}

fn rows(rt: &Runtime<State>) -> Vec<String> {
    palettes::labels(&rt.state)
}

fn note(rt: &Runtime<State>) -> Option<String> {
    rt.state.palettes.open.as_ref()?.note.clone()
}

/// The command `editor.open-file` as the station R3 gives it, if this build has no editor yet: its calls say the
/// arguments. With the editor of the build, `None`.
fn editor_of_the_test(rt: &mut Runtime<State>) -> Option<Arc<Mutex<Vec<String>>>> {
    let project = rt.state.project.as_ref().unwrap();
    if project.registry.find::<Command>(OPEN_FILE).is_some() {
        return None;
    }
    let calls: Arc<Mutex<Vec<String>>> = Arc::default();
    struct Open(Arc<Mutex<Vec<String>>>);
    impl webcyclone_core::api::command_handler::CommandHandler for Open {
        fn run(
            &self,
            _command: String,
            args: Vec<Argument>,
        ) -> webcyclone_core::api::BoxFuture<'_, Result<(), ApiError>> {
            let args: Vec<String> = args
                .into_iter()
                .map(|arg| format!("{}={:?}", arg.name, arg.value))
                .collect();
            self.0.lock().unwrap().push(args.join(" "));
            Box::pin(async { Ok(()) })
        }
    }
    let parameter = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: name == "path",
    };
    let mut plugin = webcyclone_core::testing::plugin(
        "editor",
        vec![
            Command {
                id: OPEN_FILE.into(),
                title_key: "title".into(),
                condition: None,
                parameters: vec![
                    parameter("path", ValueKind::Text),
                    parameter("line", ValueKind::Integer),
                    parameter("character", ValueKind::Integer),
                ],
            }
            .into(),
        ],
    );
    plugin.handlers.command_handler = Some(Arc::new(Open(calls.clone())));
    project
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .expect("the editor of the test");
    Some(calls)
}

/// NAV-6 (`main`: `nav6_a_file_is_found_by_its_name_and_enter_opens_it`): Go to File finds a file by its name, what
/// is typed at once is the query, the best match is first and highlighted; a file that git ignores is not listed;
/// Enter opens it with the command of the editor and closes the palette.
#[test]
fn ru6_nav6_a_file_is_found_by_its_name_and_enter_opens_it() {
    let project = project();
    let mut rt = window(&project);
    let opened = editor_of_the_test(&mut rt);
    rt.update(|s, tx| {
        let did = palettes::run(s, webcyclone_ui::plugin::GO_TO_FILE, Vec::new(), tx);
        assert!(matches!(did, webcyclone_ui::window::Done::Did(Ok(()))));
    });
    settle(&mut rt, 2);
    assert_eq!(
        rt.state.palettes.open.as_ref().unwrap().kind,
        Kind::Everywhere(Tab::Files)
    );
    assert_eq!(note(&rt).as_deref(), Some("Type what to look for"));
    type_at_once(&mut rt, "mainmenu");
    wait_until(&mut rt, "the file is found", |s| {
        palettes::labels(s).first().map(String::as_str) == Some("MainMenu.tsx")
    });
    let palette = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(palette.selected, Some(0));
    assert!(
        !rows(&rt).iter().any(|row| row == "main.js"),
        "ignored: {:?}",
        rows(&rt)
    );
    assert!(
        !palette.rows[0].matches.is_empty(),
        "what matched stands out"
    );
    press(&mut rt, Key::Enter);
    if let Some(opened) = opened {
        let calls = opened.clone();
        wait_until(&mut rt, "the editor opens it", move |_| {
            !calls.lock().unwrap().is_empty()
        });
        assert_eq!(
            opened.lock().unwrap().as_slice(),
            ["path=Text(\"src/components/MainMenu.tsx\")"]
        );
    }
    assert!(rt.state.palettes.open.is_none());
}

/// NAV-6 (`main`: `nav6_the_tab_of_text_finds_lines`, `nav7_enter_opens_the_place_of_the_match`): the tab of text
/// finds lines; Enter opens the file at the place of the match.
#[test]
fn ru6_nav6_the_tab_of_text_finds_lines_and_opens_the_place() {
    let project = project();
    let mut rt = window(&project);
    let opened = editor_of_the_test(&mut rt);
    open(&mut rt, Kind::Everywhere(Tab::Text));
    type_at_once(&mut rt, "needle again");
    wait_until(&mut rt, "the line is found", |s| {
        palettes::labels(s).iter().any(|row| row == "needle again")
    });
    let palette = rt.state.palettes.open.as_ref().unwrap();
    let row = palette
        .rows
        .iter()
        .position(|row| row.label == "needle again")
        .unwrap();
    let Target::Found(SearchTarget::Location(location)) = &palette.rows[row].target else {
        panic!("a place: {:?}", palette.rows[row].target);
    };
    assert_eq!(location.path, "docs/guide.md");
    assert_eq!(location.range.start.line, 3);
    rt.update(move |s, tx| palettes::choose(s, row, tx));
    if let Some(opened) = opened {
        let calls = opened.clone();
        wait_until(&mut rt, "the editor opens the place", move |_| {
            !calls.lock().unwrap().is_empty()
        });
        assert_eq!(
            opened.lock().unwrap().as_slice(),
            ["path=Text(\"docs/guide.md\") line=Integer(3) character=Integer(0)"]
        );
    }
}

/// NAV-6 (`main`: `nav6_the_results_do_not_blink_while_the_user_types`): while a source has not answered, the rows of
/// the query before stay on the screen; after a moment the palette says that it searches.
#[test]
fn ru6_nav6_the_results_do_not_blink_while_the_user_types() {
    let project = project();
    let mut rt = window(&project);
    // A source of files that never answers.
    let mut slow = webcyclone_core::testing::plugin(
        "slow",
        vec![search_source("slow.files", SearchKind::Files).into()],
    );
    slow.handlers = handlers(|_| std::future::pending());
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    registry.register(slow, TrustLevel::BuiltIn).unwrap();
    open(&mut rt, Kind::Everywhere(Tab::Files));
    type_at_once(&mut rt, "mainmenu");
    wait_until(&mut rt, "the file is found", |s| {
        palettes::labels(s).first().map(String::as_str) == Some("MainMenu.tsx")
    });
    let before = rows(&rt);
    type_at_once(&mut rt, "zzz");
    rt.frame(1. / 60.);
    assert_eq!(rows(&rt), before, "the rows stay");
    rt.frame(0.1);
    rt.frame(1. / 60.);
    assert!(rows(&rt).is_empty(), "{:?}", rows(&rt));
    assert_eq!(note(&rt).as_deref(), Some("Searching…"));
}

/// NAV-6 (the threshold of docs/decisions/0028): the list of Go to File follows the last key within 100 ms — from the
/// key to the frame that shows the file —, measured on the real threads of the core. The median of several runs, so
/// that one slow moment of a loaded machine does not decide.
#[test]
fn ru6_nav6_the_list_follows_the_last_key_within_100_ms() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, Kind::Everywhere(Tab::Files));
    // The first search reads the files of the project; the person types after that.
    type_at_once(&mut rt, "guide");
    wait_until(&mut rt, "the files are read", |s| {
        palettes::labels(s).first().map(String::as_str) == Some("guide.md")
    });
    let mut times = Vec::new();
    for query in ["mainmenu", "guide", "maints", "mainmenu", "guide"] {
        rt.update(|s, _| {
            let palette = s.palettes.open.as_mut().unwrap();
            palette.query = rune::TextEdit::new("");
        });
        rt.frame(1. / 60.);
        let wanted = match query {
            "guide" => "guide.md",
            "maints" => "main.ts",
            _ => "MainMenu.tsx",
        };
        type_at_once(&mut rt, &query[..query.len() - 1]);
        rt.frame(1. / 60.);
        let pressed = Instant::now();
        type_at_once(&mut rt, &query[query.len() - 1..]);
        loop {
            rt.frame(1. / 60.);
            let shown = palettes::labels(&rt.state);
            if shown.first().map(String::as_str) == Some(wanted) {
                break;
            }
            assert!(
                pressed.elapsed() < Duration::from_secs(10),
                "{query}: {shown:?}"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        times.push(pressed.elapsed());
    }
    times.sort();
    let median = times[times.len() / 2];
    println!("from the last key to the list: {times:?}, median {median:?}");
    assert!(median <= Duration::from_millis(100), "{times:?}");
}

/// UI-1 (`main`: `ui1_gpui_reads_the_default_keymaps_as_the_core_does`): every binding of the default keymap and of the
/// built-in plugins in force is a chord Rune matches, or a double tap.
#[test]
fn ru6_ui1_rune_reads_every_binding_of_the_built_in_plugins() {
    let project = project();
    let mut rt = window(&project);
    wait_until(&mut rt, "the keymap of the built-in plugins", |s| {
        let keymap = s.palettes.bindings().unwrap().keymap();
        keymap
            .bindings()
            .iter()
            .any(|binding| binding.command.starts_with("git."))
    });
    let keymap = rt.state.palettes.bindings().unwrap().keymap().clone();
    let mut chords = 0;
    for binding in keymap.bindings() {
        if binding.keys.doubled_modifier().is_some() {
            continue;
        }
        for keystroke in binding.keys.keystrokes() {
            assert!(
                palettes::keys::chord(keystroke).is_some(),
                "{} of {}",
                binding.keys,
                binding.command
            );
            chords += 1;
        }
    }
    // The bindings of the built-in plugins of this build; the editor and its keys come with the station R3.
    assert!(chords > 60, "{chords}");
}

/// UI-19: More Tool Windows lists the windows of the built-in plugins, the left column first.
#[test]
fn ru6_ui19_more_tool_windows_lists_the_windows_of_the_build() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, Kind::ToolWindows);
    let listed = rows(&rt);
    assert_eq!(
        listed.first().map(String::as_str),
        Some("Project"),
        "{listed:?}"
    );
    for title in ["Git", "Terminal"] {
        assert!(listed.iter().any(|row| row == title), "{title}: {listed:?}");
    }
}

/// RU-6: a palette is frosted glass over the window in both themes, as the program draws it without a window (`--tree`
/// of Rune): it blurs what is under it, its fill lets it through, its corners are round and clipped, it casts a shadow,
/// and its field has the focus.
#[test]
fn ru6_a_palette_is_frosted_glass_in_both_themes() {
    for (scene, dark) in [("r4-find-action", false), ("r4-find-action-dark", true)] {
        let config = tempfile::tempdir().unwrap();
        let tree = config.path().join("tree.json");
        support::run(
            config.path(),
            &[&support::sample()],
            &[
                "--scene",
                scene,
                "--tree",
                tree.to_str().unwrap(),
                "--settle",
            ],
        );
        let tree: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&tree).unwrap()).unwrap();
        let elements = tree["elements"].as_array().expect("the elements");
        let element = |key: &str| {
            elements
                .iter()
                .find(|element| element["key"] == key)
                .unwrap_or_else(|| panic!("{scene}: no {key}"))
        };
        let card = element(palettes::FIND_ACTION_ID);
        assert!(
            card["backdropBlur"].as_f64().unwrap() >= 20.,
            "{scene}: {card}"
        );
        let fill = card["fill"].as_str().unwrap();
        let alpha = u8::from_str_radix(&fill[7..9], 16).unwrap();
        assert!(
            (128..240).contains(&alpha),
            "{scene}: half seen through: {fill}"
        );
        let red = u8::from_str_radix(&fill[1..3], 16).unwrap();
        assert_eq!(red < 128, dark, "{scene}: the fill of the theme: {fill}");
        assert_eq!(card["radius"], 12.);
        assert_eq!(card["clips"], true);
        assert!(!card["shadows"].as_array().unwrap().is_empty());
        assert_eq!(element(palettes::QUERY_ID)["focused"], true, "{scene}");
    }
}

/// QA-3 (`main`: `qa3_notice_names_the_source_of_the_default_keymaps`): the default keymaps that the keys of the window
/// come from name their source, and `NOTICE` names it with its license.
#[test]
fn ru6_qa3_notice_names_the_source_of_the_default_keymaps() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let notice = std::fs::read_to_string(root.join("NOTICE")).expect("NOTICE exists");
    for text in [
        "https://github.com/l0ng-ai/openidea",
        "5006e1934da26a991b6369120aef39681755a997",
        "Copyright 2026 OpenIDEA contributors",
        "crates/core/keymaps",
    ] {
        assert!(notice.contains(text), "{text}");
    }
    for file in ["default-macos.toml", "default-windows-linux.toml"] {
        let path = root.join("crates/core/keymaps").join(file);
        let text = std::fs::read_to_string(path).expect("the keymap is readable");
        assert!(
            text.contains("# OpenIDEA, navigate.findAction (see NOTICE)."),
            "{file}"
        );
    }
}
