//! The question whether the person trusts the project (SEC-2).

use rune::{Key, KeyEvent, Mods};

use super::*;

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
    // The person goes to the button and presses it.
    desk.run(TRUST_PROJECT);
    for key in [Key::Tab, Key::Tab, text(" ")] {
        desk.front().rt.key(KeyEvent {
            key,
            mods: Mods::NONE,
        });
        desk.settle(2);
    }
    desk.wait("the project is trusted", is_trusted);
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
