//! The tests of Quick Documentation beyond the answer of the language (N29, NV-23, NV-24, NV-26, docs/decisions/0186).

use std::time::{Duration, Instant};

use rune::PhysicalInput;
use webcyclone_core::{SettingsLayer, api::languages::Target};

use super::{
    super::documentation::{
        self, ADDRESS, EDIT_SOURCE, HIGHER, MORE, WIDER,
        window::{self, WINDOW},
    },
    super::package::latest::{self, Pace},
    tools::{finds, place, point_after, press_at},
    *,
};
use crate::{
    editor::code_view::menu::{MENU, item_key},
    testing::{click, press_keys},
};

const TEXT: &str = "import a from 'react';\nname;\nother;\n";
const PAGE: &str = "https://example.com/guide";

fn started(settings: &str) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new()
        .file("src/b.ts", "\n\nexport const name = 1;\n")
        .file(
            "node_modules/react/package.json",
            "{\"version\": \"19.1.0\", \"description\": \"Builds interfaces.\"}",
        );
    let project = match settings {
        "" => project,
        settings => project.settings(&format!("[editor]\n{settings}\n")),
    };
    let link = |rest: &str| format!("file://{}/{rest}", project.root().display());
    let contents = format!(
        "```typescript\nconst name: 1\n```\n\nSee [the guide]({PAGE}), [there]({}), [odd](command:run).",
        link("src/b.ts#L3,14")
    );
    let answers = Answers {
        hover: Some(HoverText {
            contents,
            range: None,
        }),
        ..Answers::default()
    };
    let (project, mut rt, language) = window_of(project, TEXT, answers);
    let there = place("src/b.ts", (2, 13), (2, 17));
    finds(&language, Target::Declaration, vec![there]);
    put_caret(&mut rt, TEXT.find("name").unwrap() + 2);
    language.forget_the_questions();
    (project, rt, language)
}

fn asked_for(rt: &mut Runtime<State>) {
    press_keys(rt, "f1");
    answered(rt);
    assert!(rt.presented(view::HOVER).is_some(), "the documentation");
}

fn is_shown(rt: &Runtime<State>) -> bool {
    rt.state.editor.language.hover().is_some()
}

/// The middle of a link by its words.
fn link(rt: &Runtime<State>, words: &str) -> (f32, f32) {
    let links = rt.elements().into_iter().filter(|it| it.role == "link");
    let link = links
        .into_iter()
        .find(|it| it.label.as_deref() == Some(words) || it.text.as_deref() == Some(words));
    let [x, y, width, height] = link.expect("the link").rect;
    (x + width / 2., y + height / 2.)
}

fn press_the_link(rt: &mut Runtime<State>, words: &str) {
    let (x, y) = link(rt, words);
    press_at(rt, x, y);
}

/// N29, NV-23: what the keys asked for stays while the pointer goes over the text, and goes with Escape; what the pointer
/// asked for goes with it.
#[test]
fn n29_nv23_the_documentation_that_was_asked_for_stays() {
    let (_project, mut rt, _language) = started("");
    asked_for(&mut rt);
    // Another name that the popup does not cover.
    let (x, y) = point_after(&rt, "imp");
    let [left, top, width, height] = rect(&rt, view::HOVER);
    let is_covered = (left..left + width).contains(&x) && (top..top + height).contains(&y);
    assert!(!is_covered);
    rt.pointer_move(x, y);
    settle(&mut rt, 90);
    // Not the one of the name under the pointer in its place.
    let is_the_same = |rt: &Runtime<State>| {
        let hover = rt.state.editor.language.hover();
        hover.is_some_and(|hover| hover.is_asked)
    };
    assert!(is_the_same(&rt), "it stays");
    let card = rect(&rt, view::HOVER);
    rt.pointer_move(card[0] + 20., card[1] + 10.);
    settle(&mut rt, 5);
    rt.pointer_move(x, y);
    settle(&mut rt, 90);
    assert!(is_the_same(&rt), "after the pointer was over it");
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(!is_shown(&rt));
}

/// N29, NV-24: a press on a link opens the page, or the place of a file; the address is shown under the pointer before, and
/// another link says that it leads nowhere.
#[test]
fn n29_nv24_the_links_of_the_documentation_open() {
    let (_project, mut rt, _language) = started("");
    asked_for(&mut rt);
    let (x, y) = link(&rt, "the guide");
    rt.pointer_move(x, y);
    settle(&mut rt, 2);
    let shown = rt.elements().into_iter();
    let mut shown = shown.filter(|it| it.key.as_deref() == Some(ADDRESS));
    assert_eq!(shown.next().and_then(|it| it.label).as_deref(), Some(PAGE));
    assert!(rt.take_url_requests().is_empty(), "nothing opens by itself");
    press_the_link(&mut rt, "the guide");
    assert_eq!(rt.take_url_requests(), [PAGE]);
    press_the_link(&mut rt, "odd");
    let note = rt.state.editor.language.tools.note().map(str::to_owned);
    assert!(note.is_some_and(|note| note.contains("command:run")));
    press_the_link(&mut rt, "there");
    wait_until(&mut rt, "the file of the link is in front", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/b.ts")
    });
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), "\n\nexport const ".len());
    assert!(!is_shown(&rt));
    assert!(rt.presented(ADDRESS).is_none(), "the address went too");
}

/// N29, SEC-1: a press of an agent on a link opens nothing.
#[test]
fn n29_sec1_only_a_person_opens_a_link() {
    let (_project, mut rt, _language) = started("");
    asked_for(&mut rt);
    let follow = |rt: &mut Runtime<State>| {
        rt.update(|s, tx| documentation::follow(s, PAGE, tx));
        rt.take_url_requests()
    };
    assert_eq!(
        webcyclone_core::for_agent(|| follow(&mut rt)),
        Vec::<String>::new()
    );
    assert_eq!(follow(&mut rt), [PAGE]);
}

/// N29, NV-23: F4 and the button Edit Source go to the declaration of the name; the button is there with the setting.
#[test]
fn n29_nv23_edit_source_goes_to_the_declaration() {
    let (_project, mut rt, _language) = started("documentation-toolbar = true");
    let is_there = |rt: &mut Runtime<State>| {
        wait_until(rt, "the declaration is in front", |s| {
            s.editor.front().is_some_and(|tab| tab.name == "src/b.ts")
        });
        open_file(rt, FILE);
        put_caret(rt, TEXT.find("name").unwrap() + 2);
    };
    asked_for(&mut rt);
    press_keys(&mut rt, "f4");
    is_there(&mut rt);
    asked_for(&mut rt);
    click(&mut rt, EDIT_SOURCE);
    is_there(&mut rt);
    assert!(!is_shown(&rt));
}

/// N29, NV-23: the menu of the documentation changes the size of its text and its settings; the documentation the pointer
/// asked for stays while the menu is open.
#[test]
fn n29_nv23_the_menu_of_the_documentation() {
    let (_project, mut rt, _language) = started("");
    let (x, y) = point_after(&rt, "\nna");
    rt.pointer_move(x, y);
    settle(&mut rt, 35);
    answered(&mut rt);
    assert!(rt.presented(EDIT_SOURCE).is_none());
    let height = |rt: &Runtime<State>| rect(rt, view::HOVER)[3];
    let before = height(&rt);
    click(&mut rt, MORE);
    settle(&mut rt, 2);
    assert!(rt.presented(MENU).is_some());
    let menu = rect(&rt, MENU);
    rt.pointer_move(menu[0] + menu[2] / 2., menu[1] + menu[3] - 8.);
    settle(&mut rt, 40);
    assert!(is_shown(&rt), "the menu keeps it");
    // The largest text, then the toolbar.
    click(&mut rt, &item_key(3));
    wait_until(&mut rt, "the text is larger", |s| {
        let settings = s.editor.link.as_ref().map(|link| &link.settings);
        documentation::text_size(settings) > webcyclone_view_api::UI_TEXT_SIZE
    });
    settle(&mut rt, 2);
    assert!(height(&rt) > before + 5., "{} {before}", height(&rt));
    click(&mut rt, MORE);
    settle(&mut rt, 2);
    click(&mut rt, &item_key(4));
    wait_until(&mut rt, "the toolbar is on", |s| {
        super::super::is_on(&s.editor, documentation::TOOLBAR)
    });
    settle(&mut rt, 2);
    assert!(rt.presented(EDIT_SOURCE).is_some());
}

/// N29, NV-23: the edges change the size of the popup, and the next one has it too.
#[test]
fn n29_nv23_the_documentation_has_the_size_a_person_gave_it() {
    let (_project, mut rt, _language) = started("");
    asked_for(&mut rt);
    settle(&mut rt, 2);
    let drag = |rt: &mut Runtime<State>, key: &str, by: (f32, f32)| {
        let [x, y, width, height] = rect(rt, key);
        let (x, y) = (x + width / 2., y + height / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x + by.0, y + by.1);
        rt.pointer_up(x + by.0, y + by.1);
        settle(rt, 2);
    };
    let [x, y, width, height] = rect(&rt, view::HOVER);
    drag(&mut rt, WIDER, (40., 0.));
    let wider = rect(&rt, view::HOVER);
    assert!((wider[2] - width - 40.).abs() < 1.5, "{wider:?} {width}");
    let name = point_after(&rt, "\nna");
    let away = if y < name.1 { -60. } else { 60. };
    drag(&mut rt, HIGHER, (0., away));
    let higher = rect(&rt, view::HOVER);
    assert!(
        (higher[3] - height - 60.).abs() < 1.5,
        "{higher:?} {height}"
    );
    assert!((higher[0] - x).abs() < 1.5);
    press_keys(&mut rt, "escape");
    asked_for(&mut rt);
    settle(&mut rt, 2);
    let again = rect(&rt, view::HOVER);
    assert!((again[2] - higher[2]).abs() < 1.5 && (again[3] - higher[3]).abs() < 1.5);

    // The next run of the program has it from the file of the projects, which may say any size.
    let kept = documentation::kept(&rt.state.editor).unwrap();
    let (_project, mut rt, _language) = started("");
    assert_eq!(documentation::kept(&rt.state.editor), None);
    rt.update(move |s, _| documentation::put_back(&mut s.editor, kept));
    asked_for(&mut rt);
    settle(&mut rt, 2);
    let later = rect(&rt, view::HOVER);
    assert!((later[2] - higher[2]).abs() < 1.5 && (later[3] - higher[3]).abs() < 1.5);
    rt.update(|s, _| documentation::put_back(&mut s.editor, [1e6, -4.]));
    assert_eq!(documentation::kept(&rt.state.editor), Some([1200., 60.]));
}

/// N29, NV-23: how long the pointer rests is a setting, and so is whether the documentation comes for it at all; the keys
/// work without it.
#[test]
fn n29_nv23_the_pointer_asks_after_the_delay_or_never() {
    let (_project, mut rt, language) = started("documentation-delay = 1500");
    let (x, y) = point_after(&rt, "\nna");
    rt.pointer_move(x, y);
    settle(&mut rt, 80);
    assert_eq!(language.asked(), [""; 0], "it has not rested yet");
    settle(&mut rt, 15);
    answered(&mut rt);
    assert_eq!(language.asked(), [format!("hover {FILE} 1:2")]);

    let (_project, mut rt, language) = started("documentation-on-mouse-move = false");
    rt.pointer_move(x, y);
    settle(&mut rt, 60);
    assert_eq!(language.asked(), [""; 0]);
    asked_for(&mut rt);
}

/// N29, NV-26: over the name of a package in an import there is what the package says of itself, without a question to
/// anybody outside: the version that is installed and the link to its page.
#[test]
fn n29_nv26_a_package_says_what_it_is() {
    let (_project, mut rt, _language) = started("");
    wait_until(&mut rt, "the text is read", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.structure().is_some())
    });
    put_caret(&mut rt, TEXT.find("act'").unwrap());
    asked_for(&mut rt);
    let card = element_text(&rt, view::HOVER).expect("the documentation");
    assert!(card.contains("19.1.0"), "{card}");
    assert!(card.contains("Builds interfaces."), "{card}");
    assert!(!card.contains("const name"), "{card}");
    assert!(rt.take_url_requests().is_empty());
    press_the_link(&mut rt, "https://www.npmjs.com/package/react");
    let page = "https://www.npmjs.com/package/react";
    assert_eq!(rt.take_url_requests(), [page]);
    // A key that is held means the declaration, as over any name.
    rt.physical_input(PhysicalInput::Modifiers(super::tools::cmd()));
    settle(&mut rt, 2);
    assert!(!is_shown(&rt));
}

/// A package manager of the tests, in a directory of its own: it says what it is given and writes down how it was called.
fn npm(answer: &str) -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt as _;

    let directory = tempfile::tempdir().unwrap();
    let (program, asked) = (directory.path().join("npm"), directory.path().join("asked"));
    let environment = directory.path().join("environment");
    let (asked, environment) = (asked.display(), environment.display());
    let of_corepack = "$COREPACK_ENABLE_NETWORK $COREPACK_ENABLE_DOWNLOAD_PROMPT";
    let script = format!(
        "#!/bin/sh\necho \"{of_corepack}\" > '{environment}'\necho \"$@\" >> '{asked}'\ncat <<'END'\n{answer}\nEND\nexit 1\n"
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    directory
}

fn calls_of(npm: &tempfile::TempDir) -> Vec<String> {
    let asked = std::fs::read_to_string(npm.path().join("asked")).unwrap_or_default();
    asked.lines().map(str::to_owned).collect()
}

/// A window whose project has packages and this package manager, which is asked every so often.
fn with_packages(
    npm: &tempfile::TempDir,
    every: Duration,
) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new()
        .file(
            "package.json",
            r#"{"dependencies": {"react": "^19", "vite": "5"}}"#,
        )
        .file(
            "node_modules/react/package.json",
            r#"{"version": "19.1.0"}"#,
        )
        .with_user_path(format!("{}:/usr/bin:/bin", npm.path().display()));
    let (project, mut rt, language) = window_of(project, TEXT, Answers::default());
    rt.state.editor.parts.packages.pace = Some(Pace {
        first: Duration::ZERO,
        look: Duration::from_millis(5),
        every,
    });
    (project, rt, language)
}

fn trust(rt: &Runtime<State>, is_trusted: bool) {
    rt.state.project.as_ref().unwrap().trust.set(is_trusted);
}

/// N29, NV-26: the package manager is asked once after the project is trusted, and the documentation has the latest version
/// with the time of the check; nothing is asked for a name, and with the setting off nothing is said.
#[test]
fn n29_nv26_the_latest_version_of_a_package() {
    let npm = npm(r#"{"react": {"current": "19.1.0", "latest": "20.0.0"}}"#);
    let (_project, mut rt, _language) = with_packages(&npm, Duration::from_secs(3600));
    trust(&rt, false);
    settle(&mut rt, 20);
    std::thread::sleep(Duration::from_millis(50));
    assert!(calls_of(&npm).is_empty(), "nobody trusts the project");
    trust(&rt, true);
    let known = |s: &State, name: &str| s.editor.parts.packages.of(name).is_some();
    wait_until(&mut rt, "the versions", |s| known(s, "react"));
    assert!(known(&rt.state, "vite") && !known(&rt.state, "other"));
    wait_until(&mut rt, "the text is read", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.structure().is_some())
    });
    put_caret(&mut rt, TEXT.find("act'").unwrap());
    asked_for(&mut rt);
    let card = element_text(&rt, view::HOVER).expect("the documentation");
    for words in ["19.1.0", "Latest version: 20.0.0", "Just now"] {
        assert!(card.contains(words), "{words}: {card}");
    }
    std::thread::sleep(Duration::from_millis(100));
    settle(&mut rt, 2);
    assert_eq!(calls_of(&npm), ["outdated --json"], "once");
    // Corepack, which may stand for the manager, brings none that the person has not.
    let environment = std::fs::read_to_string(npm.path().join("environment")).unwrap();
    assert_eq!(environment, "0 0\n");
    let settings = &rt.state.project.as_ref().unwrap().settings;
    let off = settings.set(SettingsLayer::User, latest::SETTING, false);
    off.unwrap().detach();
    wait_until(&mut rt, "nothing is said", |s| !known(s, "react"));
}

/// N29, SEC-2: a manager that is asked again and again is not asked any more once the trust of the project is taken back, or
/// the setting is off; both let it be asked again. So long as three questions took, none comes.
#[test]
fn n29_sec2_nobody_is_asked_without_trust_or_against_the_setting() {
    let npm = npm("{}");
    let (_project, mut rt, _language) = with_packages(&npm, Duration::from_millis(20));
    let set = |rt: &Runtime<State>, is_on: bool| {
        let settings = &rt.state.project.as_ref().unwrap().settings;
        let set = settings.set(SettingsLayer::User, latest::SETTING, is_on);
        set.unwrap().detach();
    };
    trust(&rt, true);
    for what in ["trust", "setting"] {
        let switch = |rt: &Runtime<State>, is_on: bool| match what {
            "trust" => trust(rt, is_on),
            _ => set(rt, is_on),
        };
        let (began, before) = (Instant::now(), calls_of(&npm).len());
        wait_until(&mut rt, "it is asked again and again", |_| {
            calls_of(&npm).len() > before + 3
        });
        let took = began.elapsed().max(Duration::from_millis(100));
        switch(&rt, false);
        // The one that was under way ends.
        std::thread::sleep(took);
        settle(&mut rt, 2);
        let count = calls_of(&npm).len();
        std::thread::sleep(took * 2);
        settle(&mut rt, 2);
        assert_eq!(calls_of(&npm).len(), count, "without the {what}");
        switch(&rt, true);
    }
}

/// N29: a check that failed is not made again before the next day.
#[test]
fn n29_nv26_a_check_that_failed_waits_for_the_next_day() {
    let npm = npm("npm error code ENOTFOUND");
    let (_project, mut rt, _language) = with_packages(&npm, Duration::from_secs(3600));
    let began = Instant::now();
    trust(&rt, true);
    wait_until(&mut rt, "the check", |_| !calls_of(&npm).is_empty());
    // Whether it is due is looked at every few milliseconds.
    std::thread::sleep(began.elapsed().max(Duration::from_millis(100)) * 3);
    settle(&mut rt, 2);
    assert_eq!(calls_of(&npm).len(), 1);
}

/// N29: the next check is a day later, also when there was no answer; then the documentation has the installed version, as
/// it is.
#[test]
fn n29_nv26_a_check_without_an_answer() {
    let npm = npm("npm error code ENOTFOUND");
    let (_project, mut rt, _language) = with_packages(&npm, Duration::from_millis(40));
    trust(&rt, true);
    wait_until(&mut rt, "the next day", |_| calls_of(&npm).len() > 1);
    settle(&mut rt, 2);
    assert_eq!(rt.state.editor.parts.packages.of("react"), None);
}

/// N29, NV-23, NV-24: the second press of the keys moves the documentation into the tool window, which was not there before;
/// the documentation of another name comes there while it is shown, Back and Forward go between the two, Edit Source goes to
/// the declaration, and the text keeps the focus.
#[test]
fn n29_nv23_the_second_press_moves_the_documentation_into_its_window() {
    let (_project, mut rt, language) = started("");
    let page = |rt: &Runtime<State>| {
        let kept = &rt.state.editor.language.documentation.window;
        kept.pages
            .borrow()
            .shown()
            .map(|page| page.markdown.clone())
    };
    let is_in_registry = |rt: &Runtime<State>| {
        let registry = &rt.state.project.as_ref().unwrap().registry;
        registry
            .find::<webcyclone_core::api::tool_windows::ToolWindow>(WINDOW)
            .is_some()
    };
    asked_for(&mut rt);
    assert!(!is_in_registry(&rt));
    press_keys(&mut rt, "f1");
    wait_until(&mut rt, "the window", |s| s.shell.places.is_shown(WINDOW));
    settle(&mut rt, 4);
    assert!(is_in_registry(&rt) && !is_shown(&rt));
    let first = page(&rt).expect("the page");
    assert!(first.contains("const name: 1"), "{first}");
    assert!(rt.presented(&format!("{}-0", window::PAGE)).is_some());
    let words: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|element| element.role == "link")
        .filter_map(|element| element.label)
        .collect();
    assert!(words.iter().any(|word| word == "the guide"), "{words:?}");

    language.says(|answers| {
        answers.hover = Some(HoverText {
            contents: "The other one".into(),
            range: None,
        });
    });
    put_caret(&mut rt, TEXT.find("other").unwrap() + 1);
    press_keys(&mut rt, "f1");
    answered(&mut rt);
    wait_until(&mut rt, "the page of the other name", |s| {
        let kept = &s.editor.language.documentation.window;
        let pages = kept.pages.borrow();
        pages
            .shown()
            .is_some_and(|page| page.markdown == "The other one")
    });
    settle(&mut rt, 2);
    assert!(!is_shown(&rt), "no popup over the text");
    click(&mut rt, window::BACK);
    settle(&mut rt, 2);
    assert_eq!(page(&rt).as_ref(), Some(&first));
    click(&mut rt, window::FORWARD);
    settle(&mut rt, 2);
    assert_eq!(page(&rt).as_deref(), Some("The other one"));
    let at = caret(&rt);
    click(&mut rt, window::BACK);
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), at);
    click(&mut rt, window::SOURCE);
    wait_until(&mut rt, "the declaration is in front", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/b.ts")
    });
}

/// N29: the menu of the popup moves it into the window too, and the command of the window shows and hides it.
#[test]
fn n29_nv23_the_menu_and_the_command_show_the_window() {
    let (_project, mut rt, _language) = started("");
    rt.update(|s, tx| {
        crate::editor::run(s, window::TOGGLE, Vec::new(), tx);
    });
    wait_until(&mut rt, "the empty window", |s| {
        s.shell.places.is_shown(WINDOW)
    });
    settle(&mut rt, 2);
    rt.update(|s, tx| {
        crate::editor::run(s, window::TOGGLE, Vec::new(), tx);
    });
    wait_until(&mut rt, "hidden again", |s| {
        !s.shell.places.is_shown(WINDOW)
    });
    open_file(&mut rt, FILE);
    put_caret(&mut rt, TEXT.find("name").unwrap() + 2);
    asked_for(&mut rt);
    click(&mut rt, MORE);
    settle(&mut rt, 2);
    click(&mut rt, &item_key(7));
    wait_until(&mut rt, "the window", |s| s.shell.places.is_shown(WINDOW));
    settle(&mut rt, 2);
    assert!(!is_shown(&rt));
}
