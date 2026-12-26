//! The font of the code (UI-15, UI-20, docs/decisions/0141, 0142): the settings `editor.font-family`,
//! `editor.font-size` and `editor.line-spacing` in a window without a screen, as `main` tests them in
//! `crates/app/tests/application/editor_font.rs`. Rune measures the real fonts here; Menlo is on every Mac.

use rune::Runtime;
use webcyclone_core::{SettingsLayer, api::values::Value};

use super::*;
use crate::{
    editor::view::{PAD_Y, scroll_key},
    testing::{TestProject, headless, open_file, rect, settle, wait_until},
    window::State,
};

fn opened(settings: &str) -> (TestProject, Runtime<State>) {
    let lines: String = (0..40).map(|line| format!("let a{line};\n")).collect();
    let project = TestProject::new().file("a.txt", &lines).settings(settings);
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 1);
    open_file(&mut rt, "a.txt");
    (project, rt)
}

fn set(rt: &mut Runtime<State>, key: &str, value: impl Into<Value>) {
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    settings
        .set(SettingsLayer::User, key, value)
        .unwrap()
        .detach();
    let expected = CodeFont::read(&settings);
    wait_until(rt, "the font of the settings", |s| s.code_font == expected);
    settle(rt, 3);
}

/// The height of a line on the screen: how far the band of the caret goes from the first line to the second.
fn line_on_screen(rt: &mut Runtime<State>) -> f32 {
    let id = rt.state.editor.front().unwrap().id;
    let mut top = |line: usize| {
        rt.update(|s: &mut State, _| {
            let tab = s.editor.tab_mut(id).unwrap();
            let at = tab.edit.text.match_indices('\n').nth(line).unwrap().0;
            tab.edit.set_caret(at);
            s.editor.touched();
        });
        settle(rt, 2);
        rect(rt, &format!("editor-caret-line-{id}"))[1] - rect(rt, &scroll_key(id))[1]
    };
    let (first, third) = (top(0), top(2));
    assert!((first - PAD_Y).abs() < 0.5, "{first}");
    (third - first) / 2.
}

/// UI-15, UI-20: without the settings the font of the code is the one the program carries, at 13, with lines of 1.2
/// heights of the font: 18 points of JetBrains Mono at 13 (1.02 up and 0.3 down), so 22 — not 1.2 of its size.
#[test]
fn ru5_ui15_ui20_without_the_settings_the_font_of_the_code_is_the_standard_one() {
    let (_project, mut rt) = opened("");
    assert_eq!(rt.state.code_font, CodeFont::default());
    let (_, mono) = rt.font_families();
    assert!(mono.starts_with("\"JetBrains Mono NL\""), "{mono}");
    assert_eq!(rt.state.code_font.style().line_px(), 22.);
    assert_eq!(line_on_screen(&mut rt), 22.);
    let settings = &rt.state.project.as_ref().unwrap().settings;
    for key in FONT_SETTINGS {
        let default = settings.get(key.into()).unwrap();
        assert!(
            default == Value::Text(String::new()) || default == Value::Number(0.),
            "{key}: {default:?}"
        );
    }
}

/// UI-15 (the owner on question 2 of R0): the family of the settings is the font of the code at once, in the editor that
/// is open, a person may write its name as they like; without the settings the standard font comes back.
#[test]
fn ru5_ui15_the_font_of_the_settings_is_the_font_of_the_editor_at_once() {
    let (_project, mut rt) = opened("");
    set(&mut rt, FONT_FAMILY_SETTING, "menlo");
    set(&mut rt, FONT_SIZE_SETTING, 20.);
    set(&mut rt, LINE_SPACING_SETTING, 2.);
    let font = CodeFont {
        family: "Menlo".into(),
        size: 20.,
        spacing: 2.,
        ..CodeFont::default()
    };
    assert_eq!(rt.state.code_font, font);
    let look = &rt.state.look;
    assert_eq!(
        (look.code_family.as_str(), look.code_size),
        ("Menlo", 20.),
        "for the views of plugins"
    );
    let (sans, mono) = rt.font_families();
    assert_eq!(mono, "\"Menlo\", \"JetBrains Mono NL\"");
    assert_eq!(sans, "Inter", "the interface keeps its font");
    // Menlo at 20: 18.57 up and 4.72 down, 24 whole points, times 2.
    assert_eq!(line_on_screen(&mut rt), 48.);
    let id = rt.state.editor.front().unwrap().id;
    let gutter = rect(&rt, &format!("editor-gutter-{id}"))[2];

    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    for key in FONT_SETTINGS {
        settings.reset(SettingsLayer::User, key).unwrap().detach();
    }
    wait_until(&mut rt, "the standard font", |s| {
        s.code_font == CodeFont::default()
    });
    settle(&mut rt, 3);
    assert_eq!(line_on_screen(&mut rt), 22.);
    let narrow = rect(&rt, &format!("editor-gutter-{id}"))[2];
    assert!(
        narrow < gutter,
        "the numbers of the lines: {narrow} {gutter}"
    );
}

/// UI-15: a family the computer does not have leaves the standard font, and the person is told why; the size is used all
/// the same; setting such a value is refused. A size or a spacing out of its range is refused with its own words.
#[test]
fn ru5_ui15_a_value_that_cannot_be_used_leaves_the_standard_one_and_says_why() {
    let (_project, mut rt) =
        opened("[editor]\nfont-family = \"No Such Mono\"\nfont-size = 14\nline-spacing = 5\n");
    wait_until(&mut rt, "the card", |s| !s.shell.cards.not_used.is_empty());
    wait_until(&mut rt, "the size is used", |s| s.code_font.size == 14.);
    assert_eq!(
        rt.state.code_font,
        CodeFont {
            size: 14.,
            ..CodeFont::default()
        }
    );
    let messages = rt.state.project.as_ref().unwrap().messages.on_screen();
    let messages = format!("{messages:?}");
    for said in [
        "the font family \\\"No Such Mono\\\" is not on this computer, the standard font is used",
        "the spacing is 5, the editor takes a number from 0.6 to 3, or 0 for the standard spacing",
    ] {
        assert!(messages.contains(said), "{messages}");
    }
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    for (key, value) in [
        (FONT_FAMILY_SETTING, Value::from("")),
        (FONT_SIZE_SETTING, Value::from(0.)),
        (LINE_SPACING_SETTING, Value::from(0.)),
    ] {
        let standard = settings.set(SettingsLayer::User, key, value);
        assert!(standard.is_ok(), "{key}: the standard one is a value");
    }
    for (key, value, message) in [
        (
            FONT_FAMILY_SETTING,
            Value::from("Other Mono"),
            "the font family \"Other Mono\" is not on this computer, the standard font is used; the editor takes the \
             name of a family as Font Book shows it",
        ),
        (
            FONT_SIZE_SETTING,
            Value::from(200.),
            "the size is 200, the editor takes a number from 6 to 72, or 0 for the standard size",
        ),
        (
            LINE_SPACING_SETTING,
            Value::from(0.3),
            "the spacing is 0.3, the editor takes a number from 0.6 to 3, or 0 for the standard spacing",
        ),
    ] {
        let error = settings
            .set(SettingsLayer::User, key, value)
            .err()
            .expect("refused");
        assert_eq!(
            (error.code.as_str(), error.message.as_str()),
            ("settings.value-refused", message)
        );
    }
}

/// UI-15: a name stands for the family of the computer that is written so, then for one that differs in its capital
/// letters, then for one the program carries, also under the name the reference gives it.
#[test]
fn ru5_ui15_the_name_of_a_family_is_found_as_a_person_writes_it() {
    let installed = ["IBM Plex Mono", "Menlo", "MENLO"].map(str::to_owned);
    let found = |name: &str| resolved(&installed, name);
    assert_eq!(found("ibm plex mono").as_deref(), Some("IBM Plex Mono"));
    assert_eq!(found(" Menlo ").as_deref(), Some("Menlo"));
    assert_eq!(found("MENLO").as_deref(), Some("MENLO"));
    assert_eq!(found("jetbrains mono nl").as_deref(), Some(CODE_FAMILY));
    assert_eq!(found("JetBrains Mono").as_deref(), Some(CODE_FAMILY));
    assert_eq!(found("inter").as_deref(), Some("Inter"));
    assert_eq!(found("No Such Mono"), None);
    let with_its_own = ["JetBrains Mono".to_owned()];
    assert_eq!(
        resolved(&with_its_own, "jetbrains mono").as_deref(),
        Some("JetBrains Mono"),
        "the one of the computer first"
    );
}

/// UI-15, RS-3: the list of the families for the window Settings: the ones the program carries first and once, the
/// standard one before the other, then only the monospaced ones of the computer.
#[test]
fn ru5_rs3_ui15_the_list_of_the_families_has_the_standard_one_first() {
    let families = code_families();
    assert_eq!(families[..2], [CODE_FAMILY, "IBM Plex Mono"]);
    for carried in CARRIED {
        let same = families.iter().filter(|name| *name == carried);
        assert_eq!(same.count(), 1, "{carried}");
    }
    assert!(families.iter().any(|name| name == "Menlo"), "{families:?}");
    for proportional in ["Helvetica", "Times New Roman"] {
        assert!(
            !families.iter().any(|name| name == proportional),
            "{families:?}"
        );
    }
}

/// RS-3: the other family of the code comes with the program: a computer without it takes the name, and the text is drawn
/// with its letters, which are as wide as 0.6 of their size.
#[test]
fn rs3_ui15_the_other_family_the_program_carries_is_used_without_being_installed() {
    assert_eq!(
        resolved(&[], "ibm plex mono").as_deref(),
        Some(OTHER_CODE_FAMILY)
    );
    let (_project, mut rt) = opened("");
    set(&mut rt, FONT_SIZE_SETTING, 20.);
    set(&mut rt, FONT_FAMILY_SETTING, "IBM Plex Mono");
    let (_, mono) = rt.font_families();
    assert_eq!(mono, "\"IBM Plex Mono\", \"JetBrains Mono NL\"");
    // 1.025 up and 0.275 down at 20: 21 and 6 whole points, times 1.2 as a line of the editor.
    assert_eq!(line_on_screen(&mut rt), 32.);
}

/// UI-15, UI-17: the size of the code is not the size of the interface.
#[test]
fn ru5_ui15_the_font_does_not_touch_the_texts_of_the_interface() {
    let (_project, mut rt) = opened("");
    let before = rect(&rt, "status-bar");
    set(&mut rt, FONT_SIZE_SETTING, 40.);
    assert_eq!(rect(&rt, "status-bar"), before);
}

/// UI-112 (U58): the interface has a font of its own to choose, at once and without a change of the font of the code; what it
/// has no letters for is drawn by the standard one, which comes back when the setting goes.
#[test]
fn u58_ui112_the_interface_has_the_font_of_its_setting() {
    let (_project, mut rt) = opened("[ui]\nfont-family = \"helvetica\"\n");
    let (sans, mono) = rt.font_families();
    assert_eq!(sans, "\"Helvetica\", \"Inter\"", "from the start");
    assert_eq!(mono, "\"JetBrains Mono NL\", \"JetBrains Mono NL\"");
    assert_eq!(rt.state.code_font, CodeFont::default());
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let layer = SettingsLayer::User;
    settings
        .set(layer, UI_FONT_SETTING, "Times New Roman")
        .unwrap()
        .detach();
    wait_until(&mut rt, "the other one", |s| {
        s.interface_family == "Times New Roman"
    });
    settle(&mut rt, 3);
    assert_eq!(rt.font_families().0, "\"Times New Roman\", \"Inter\"");
    // The list has a check of its own, which names the font of the interface.
    let refused = settings.set(layer, UI_FONT_SETTING, "No Such Sans").err();
    let refused = refused.expect("refused");
    assert!(
        refused.expected.contains("or Inter, which comes with"),
        "{refused:?}"
    );
    settings.reset(layer, UI_FONT_SETTING).unwrap().detach();
    wait_until(&mut rt, "the standard one", |s| {
        s.interface_family == "Inter"
    });
    settle(&mut rt, 3);
    assert_eq!(rt.font_families().0, "Inter");
}

/// UI-15, UI-112: a family that the program carries and that is installed on the computer too is one line of its list, at the
/// top.
#[test]
fn u58_ui15_a_family_that_is_installed_too_is_in_the_list_once() {
    let installed = [
        (".SF NS", false),
        ("Helvetica", false),
        (OTHER_CODE_FAMILY, true),
        ("Inter", false),
        (CODE_FAMILY, true),
        ("Menlo", true),
    ];
    let families = Families::with(&installed);
    assert_eq!(
        families.interface,
        [
            "Inter",
            "Helvetica",
            "IBM Plex Mono",
            "JetBrains Mono NL",
            "Menlo"
        ]
    );
    assert_eq!(
        families.code,
        ["JetBrains Mono NL", "IBM Plex Mono", "Menlo"]
    );
}

/// UI-112: the interface is chosen from every family of the computer that Font Book shows, the standard one first and once.
#[test]
fn u58_ui112_the_interface_is_chosen_from_every_family() {
    let families = Families::of_the_computer();
    assert_eq!(families.code, code_families());
    assert_eq!(families.interface[0], "Inter");
    let inter = families.interface.iter().filter(|name| *name == "Inter");
    assert_eq!(inter.count(), 1);
    for name in ["Helvetica", "Menlo"] {
        assert!(families.interface.iter().any(|it| it == name), "{name}");
    }
    assert!(!families.interface.iter().any(|name| name.starts_with('.')));
}
