//! The question whether the person trusts the project (SEC-2).

use rune::{Key, KeyEvent, Mods};

use webcyclone_core::{Trusted, TrustedProjects};
use webcyclone_view_api::CHECKED;

use super::{
    together::{command, program_of, start, with_a_process},
    *,
};
use crate::{
    projects::{
        desk::Making,
        trust::{
            page::{ADD_ID, PAGE_ID, forget_key},
            strip_hide_key, strip_key, strip_trust_key,
        },
    },
    settings_window::{self, Page},
    testing::{focused, open_file},
};

fn asked(desk: &mut Desk) -> bool {
    desk.front().rt.find(TRUST_QUESTION_ID).is_some()
}

fn is_trusted(desk: &mut Desk) -> bool {
    let project = desk.front().rt.state.project.as_ref().expect("a project");
    project.trust.is_trusted()
}

/// SEC-2, UI-8: the project is trusted when the person says so, in every window that opens it from then on, also in the
/// next run; until then it is not. The question says the name and the directory. Another project stays as it was.
#[test]
fn rs3_sec2_the_project_is_trusted_when_the_person_says_so_and_stays_trusted() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    assert!(!is_trusted(&mut desk));
    desk.run(TRUST_PROJECT);
    let says = element_text(&desk.front().rt, "trust-dialog").expect("the question");
    for text in ["Trust the project a?", a.root().to_str().unwrap()] {
        assert!(says.contains(text), "{text}: {says}");
    }
    click(&mut desk.front().rt, KEEP_UNTRUSTED_ID);
    desk.settle(20);
    assert!(!asked(&mut desk) && !is_trusted(&mut desk));

    desk.run(TRUST_PROJECT);
    click(&mut desk.front().rt, TRUST_ID);
    desk.wait("the project is trusted", is_trusted);
    desk.settle(20);
    assert!(!asked(&mut desk));
    // Nothing to ask any more.
    desk.run(TRUST_PROJECT);
    assert!(!asked(&mut desk));
    desk.open(b.root());
    assert!(!is_trusted(&mut desk));
    desk.wait("the file says it", |_| {
        let file = Some(person.paths().trusted_projects());
        let trusted = webcyclone_core::TrustedProjects::new(file);
        trusted.contains(a.root()).unwrap_or_default()
    });
    desk.quit();

    let mut desk = Desk::start(&person, Some(a.root()));
    desk.wait("trusted from the start", is_trusted);
}

/// SEC-2: what the person types while the question comes trusts nothing: only the button does, by the pointer or by the
/// space bar once the focus was brought to it.
#[test]
fn rs3_sec2_no_key_typed_while_the_question_appears_trusts_the_project() {
    let person = Person::new();
    let a = Directory::new("a").file("f.ts", "let a;\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    let text = |text: &str| Key::Text(text.into());
    let typed: Vec<(&str, Vec<KeyEvent>)> = {
        let plain = |key: Key| KeyEvent {
            key,
            mods: Mods::NONE,
        };
        let tab = || plain(Key::Tab);
        let back = || KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift: true,
                ..Mods::NONE
            },
        };
        let command = KeyEvent {
            key: Key::Enter,
            mods: Mods {
                cmd: true,
                logo: true,
                ..Mods::NONE
            },
        };
        vec![
            ("enter", vec![plain(Key::Enter)]),
            ("space", vec![plain(text(" "))]),
            ("abc", ["a", "b", "c"].map(|key| plain(text(key))).to_vec()),
            ("escape", vec![plain(Key::Escape)]),
            ("tab enter", vec![tab(), plain(Key::Enter)]),
            ("tab space", vec![tab(), plain(text(" "))]),
            ("shift-tab enter", vec![back(), plain(Key::Enter)]),
            ("tab tab enter", vec![tab(), tab(), plain(Key::Enter)]),
            ("cmd-enter", vec![command]),
        ]
    };
    for (name, keys) in typed {
        desk.run(TRUST_PROJECT);
        assert!(asked(&mut desk), "{name}");
        for key in keys {
            desk.front().rt.key(key);
            desk.settle(2);
        }
        desk.settle(20);
        assert!(!is_trusted(&mut desk), "{name}");
        let closes = name.ends_with("enter") && name != "cmd-enter" || name == "escape";
        assert!(!(closes && asked(&mut desk)), "{name} closes the question");
        if asked(&mut desk) {
            click(&mut desk.front().rt, KEEP_UNTRUSTED_ID);
            desk.settle(20);
        }
    }
    // The person goes to the button and presses it: over the check box of the folder and Cancel.
    ask_with_the_folder(&mut desk);
    for key in [Key::Tab, Key::Tab, Key::Tab, text(" ")] {
        desk.front().rt.key(KeyEvent {
            key,
            mods: Mods::NONE,
        });
        desk.settle(2);
    }
    desk.wait("the project is trusted", is_trusted);
}

/// Asks the question when the window knows the home of the person: from then on it offers the folder.
fn ask_with_the_folder(desk: &mut Desk) {
    desk.wait("the folder is offered", |desk| {
        if asked(desk) {
            click(&mut desk.front().rt, KEEP_UNTRUSTED_ID);
            desk.settle(2);
        }
        desk.run(TRUST_PROJECT);
        desk.front().rt.find(TRUST_FOLDER_ID).is_some()
    });
}

fn is_of(desk: &mut Desk, root: &Path) -> bool {
    let project = desk.project(root).rt.state.project.as_ref();
    project.expect("a project").trust.is_trusted()
}

/// What the file of the person trusts.
fn kept(person: &Person) -> Vec<Trusted> {
    TrustedProjects::new(Some(person.paths().trusted_projects())).list()
}

/// Three projects, the first two in one folder.
fn neighbours() -> ([Directory; 2], [PathBuf; 3]) {
    let one = Directory::new("a").file("f.ts", "let a;\n");
    let other = Directory::new("c").file("f.ts", "let c;\n");
    let (a, c) = (one.root().to_owned(), other.root().to_owned());
    let b = a.with_file_name("b");
    std::fs::create_dir(&b).unwrap();
    ([one, other], [a, b, c])
}

/// U51, UI-181: with the check box every project of the folder is trusted, the ones that are open too; without it the
/// question trusts the one project, as before.
#[test]
fn u51_ui181_the_question_trusts_the_folder_of_the_project() {
    let person = Person::new();
    let (_directories, [a, b, c]) = neighbours();
    let folder = a.parent().unwrap().to_owned();
    let mut desk = Desk::start(&person, Some(&a));
    desk.open(&b);
    desk.open(&c);
    let key = desk.key_of(&a);
    desk.focus(&key);
    ask_with_the_folder(&mut desk);
    let says = element(&desk.front().rt, TRUST_FOLDER_ID).label.unwrap();
    assert!(says.contains(folder.to_str().unwrap()), "{says}");
    let is_on = |desk: &mut Desk| {
        let mark = element(&desk.front().rt, TRUST_FOLDER_ID).test_id;
        mark.as_deref() == Some(CHECKED)
    };
    assert!(!is_on(&mut desk), "nobody chose it");
    click(&mut desk.front().rt, TRUST_FOLDER_ID);
    desk.settle(2);
    assert!(is_on(&mut desk));
    assert!(!is_of(&mut desk, &a), "a check box is no answer");
    click(&mut desk.front().rt, TRUST_ID);
    desk.wait("both projects are trusted", |desk| {
        is_of(desk, &a) && is_of(desk, &b)
    });
    desk.settle(20);
    assert!(!is_of(&mut desk, &c), "in another folder");
    desk.wait("the file has the folder", |_| {
        kept(&person) == [Trusted::Folder(folder.clone())]
    });

    let key = desk.key_of(&c);
    desk.focus(&key);
    ask_with_the_folder(&mut desk);
    click(&mut desk.front().rt, TRUST_ID);
    desk.wait("the third is trusted", |desk| is_of(desk, &c));
    desk.wait("the file has the project alone", |_| {
        kept(&person).contains(&Trusted::Project(c.clone()))
    });
}

fn show_the_page(desk: &mut Desk) {
    desk.front()
        .rt
        .update(|s, tx| settings_window::open_at(s, Page::TRUSTED, tx));
    desk.settle(3);
}

fn page(desk: &mut Desk) -> String {
    element_text(&desk.front().rt, PAGE_ID).unwrap()
}

/// U51, UI-181: the page says what is trusted, and a press takes the trust back at once, in the window of another project
/// too; what another line trusts stays.
#[test]
fn u51_ui181_the_trust_is_taken_back_on_the_page() {
    let person = Person::new();
    let (_directories, [a, b, c]) = neighbours();
    let folder = a.parent().unwrap().to_owned();
    let trusted = TrustedProjects::new(Some(person.paths().trusted_projects()));
    for what in [
        Trusted::Folder(folder.clone()),
        Trusted::Project(b.clone()),
        Trusted::Project(c.clone()),
    ] {
        futures_lite::future::block_on(trusted.trust(what)).unwrap();
    }
    let mut desk = Desk::start(&person, Some(&a));
    desk.open(&b);
    desk.open(&c);
    desk.wait("all are trusted", |desk| {
        [&a, &b, &c].iter().all(|root| is_of(desk, root))
    });
    show_the_page(&mut desk);
    desk.wait("the lines are there", |desk| {
        desk.front().rt.find(&forget_key(2)).is_some()
    });
    let says = page(&mut desk);
    for text in ["Every project in this folder", c.to_str().unwrap()] {
        assert!(says.contains(text), "{text}: {says}");
    }
    let of_this = "The open project is trusted by it";
    // One line: a screen reader has it in the description and in the text.
    assert_eq!(says.matches(of_this).count(), 2, "{says}");
    // The lines are the projects and then the folders.
    let at = kept(&person)
        .iter()
        .position(|line| *line == Trusted::Folder(folder.clone()));
    click(&mut desk.front().rt, &forget_key(at.unwrap()));
    desk.wait("the first is trusted no more", |desk| !is_of(desk, &a));
    desk.settle(20);
    assert!(is_of(&mut desk, &b), "it has a line of its own");
    assert!(is_of(&mut desk, &c));
    assert_eq!(focused(&mut desk.front().rt).as_deref(), Some(ADD_ID));
    assert!(!page(&mut desk).contains("Every project in this folder"));
    desk.wait("the file has the two projects", |_| {
        kept(&person) == [Trusted::Project(b.clone()), Trusted::Project(c.clone())]
    });
}

/// U51: a folder chosen on the page is trusted by its real path; one with everything of the person is not, and the page
/// says why.
#[test]
fn u51_ui181_a_folder_is_trusted_from_the_page() {
    let person = Person::new();
    let (_directories, [a, _, _]) = neighbours();
    let folder = a.parent().unwrap().to_owned();
    let mut desk = Desk::start(&person, Some(&a));
    show_the_page(&mut desk);
    assert!(page(&mut desk).contains("You trust no project yet."));
    let choose = |desk: &mut Desk, folder: PathBuf| {
        click(&mut desk.front().rt, ADD_ID);
        desk.front().rt.resolve_file_dialog(Some(folder)).unwrap();
        desk.settle(3);
    };
    desk.wait("the window knows the home", |desk| {
        choose(desk, "/".into());
        page(desk).contains("holds everything you have")
    });
    assert!(!is_of(&mut desk, &a));
    assert!(kept(&person).is_empty());
    choose(&mut desk, folder.join("a/../."));
    desk.wait("the project is trusted", |desk| is_of(desk, &a));
    desk.settle(3);
    let says = page(&mut desk);
    assert!(!says.contains("holds everything you have"), "{says}");
    assert!(says.contains("The open project is trusted by it"), "{says}");
    desk.wait("the file has the folder", |_| {
        kept(&person) == [Trusted::Folder(folder.clone())]
    });
}

/// U51, UI-181: the strip comes when something of the project did not run, not before; it asks the question, goes when the
/// person hides it, and when the project is trusted.
#[test]
fn u51_ui181_the_strip_tells_that_programs_do_not_run() {
    let person = Person::new();
    let [a, b, _] = three();
    let making = Making {
        plugins: with_a_process,
        ..Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(a.root()), making);
    desk.open(b.root());
    for (project, hides) in [(&a, true), (&b, false)] {
        let root = project.root();
        let key = desk.key_of(root);
        desk.focus(&key);
        open_file(&mut desk.front().rt, "f.ts");
        desk.settle(20);
        let tab = desk.front().rt.state.editor.front().unwrap().id;
        let is_there = |desk: &mut Desk| desk.front().rt.find(&strip_key(tab)).is_some();
        assert!(!is_there(&mut desk), "nothing was refused");
        let own = program_of(root);
        start(&mut desk, root, command(&own, &[])).expect_err("not trusted");
        desk.wait("the strip", is_there);
        click(&mut desk.front().rt, &strip_trust_key(tab));
        desk.settle(2);
        assert!(asked(&mut desk));
        match hides {
            true => {
                click(&mut desk.front().rt, KEEP_UNTRUSTED_ID);
                desk.settle(20);
                assert!(is_there(&mut desk));
                click(&mut desk.front().rt, &strip_hide_key(tab));
                desk.settle(2);
            }
            false => {
                click(&mut desk.front().rt, TRUST_ID);
                desk.wait("the strip goes", |desk| !is_there(desk));
                assert!(is_of(&mut desk, root));
            }
        }
        assert!(!is_there(&mut desk));
    }
}

/// SEC-2: one question at a time; a mark inside the project does not trust it.
#[test]
fn rs3_sec2_one_question_at_a_time_and_no_mark_of_the_project() {
    let person = Person::new();
    let a = Directory::new("a")
        .file("f.ts", "let a;\n")
        .file(".webcyclone/trusted-projects.toml", "projects = [\".\"]\n")
        .file(".webcyclone/settings.toml", "[projects]\ntrusted = true\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.settle(30);
    assert!(!is_trusted(&mut desk));
    desk.run(TRUST_PROJECT);
    desk.run(TRUST_PROJECT);
    let elements = desk.front().rt.elements().into_iter();
    let questions = elements.filter(|element| element.key.as_deref() == Some(TRUST_QUESTION_ID));
    assert_eq!(questions.count(), 1);
    assert!(element(&desk.front().rt, TRUST_QUESTION_ID).focused);
}
