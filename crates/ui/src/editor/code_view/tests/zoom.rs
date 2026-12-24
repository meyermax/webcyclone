//! The size of the code by keys and by the wheel in the window (E50), and its ligatures (E51).

use rune::{Mods, Runtime, WheelEvent};
use webcyclone_core::{SettingsLayer, api::values::Value};

use super::ran;
use crate::{
    editor::{
        code_view::zoom::RESET,
        tests::{open, window},
        view::{PAD_Y, scroll_key, text_key},
    },
    fonts::{CODE_SIZE, CodeFont, FONT_SIZE_SETTING},
    testing::{TestProject, press_keys, rect, settle, wait_until},
    window::State,
};

fn started(settings: &str) -> (TestProject, Runtime<State>) {
    let text = "call();\n".repeat(600);
    let project = TestProject::new()
        .file("a.ts", &text)
        .file("b.ts", &text)
        .settings(settings);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    settle(&mut rt, 2);
    (project, rt)
}

fn size(rt: &Runtime<State>) -> f32 {
    rt.state.code_font.size
}

fn front(rt: &Runtime<State>) -> u64 {
    rt.state.editor.front().unwrap().id
}

/// The row at the top of the viewport of the tab in front, a part of it too, as the text is drawn.
fn top(rt: &Runtime<State>) -> f32 {
    let id = front(rt);
    let scrolled = rect(rt, &scroll_key(id))[1] - rect(rt, &text_key(id))[1];
    (scrolled - PAD_Y) / rt.state.code_font.style().line_px()
}

/// The wheel over the text with the keys of Cmd and Ctrl held, or without them.
fn turn(rt: &mut Runtime<State>, notches: f32, held: bool) {
    let [x, y, ..] = rect(rt, &scroll_key(front(rt)));
    let mut event = WheelEvent::new(0., notches * 40.).at(x + 200., y + 100.);
    event.ticks = Some(notches);
    event.mods = Mods {
        cmd: held,
        ctrl: held,
        ..Mods::default()
    };
    rt.wheel_event(event);
    settle(rt, 4);
}

/// E50, ED-151, UI-107: the keys make the letters a point larger and smaller, the text at the top stays, in the tab behind
/// too; Reset Font Size and a change of the setting go back to the setting.
#[test]
fn e50_ed151_ui107_the_keys_change_the_size_of_the_code() {
    let (_project, mut rt) = started("");
    let [x, y, ..] = rect(&rt, &scroll_key(front(&rt)));
    rt.wheel(x + 200., y + 100., -4000.);
    settle(&mut rt, 4);
    let before = top(&rt);
    assert!(before > 100., "{before}");
    let first = front(&rt);
    open(&mut rt, "b.ts");
    settle(&mut rt, 2);
    let (larger, smaller) = match cfg!(target_os = "macos") {
        true => ("ctrl-shift-.", "ctrl-shift-,"),
        false => ("alt-shift-.", "alt-shift-,"),
    };
    let behind = |rt: &Runtime<State>| {
        let tab = rt.state.editor.tab(first).unwrap();
        (rt.state.code_font.style().line_px(), tab.scroll.get()[1])
    };
    let mut trail = vec![behind(&rt)];
    for step in 1..=4 {
        press_keys(&mut rt, larger);
        wait_until(&mut rt, "larger", |s| {
            s.code_font.size == CODE_SIZE + step as f32
        });
        settle(&mut rt, 3);
        trail.push(behind(&rt));
    }
    let id = front(&rt);
    let height = rect(&rt, &text_key(id))[3];
    let rows = rt.state.editor.front().unwrap().lines as f32;
    let line = rt.state.code_font.style().line_px();
    assert!(
        (height - rows * line - 2. * PAD_Y).abs() < 2.,
        "the lines are higher"
    );
    open(&mut rt, "a.ts");
    settle(&mut rt, 4);
    trail.push(behind(&rt));
    let now = top(&rt);
    assert!((now - before).abs() < 0.2, "{now} and {before}: {trail:?}");
    // The numbers are beside their lines.
    let row = now as usize + 1;
    let number = rect(&rt, &format!("line-{row}"))[1] - rect(&rt, &text_key(first))[1];
    let expected = PAD_Y + row as f32 * line;
    assert!((number - expected).abs() < 0.5, "{number} and {expected}");
    press_keys(&mut rt, smaller);
    wait_until(&mut rt, "smaller", |s| s.code_font.size == CODE_SIZE + 3.);
    settle(&mut rt, 4);
    assert!((top(&rt) - before).abs() < 0.2, "{} and {before}", top(&rt));
    ran(&mut rt, RESET, Vec::new());
    assert_eq!(size(&rt), CODE_SIZE);

    press_keys(&mut rt, larger);
    wait_until(&mut rt, "larger", |s| s.code_font.size == CODE_SIZE + 1.);
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let set = settings.set(SettingsLayer::User, FONT_SIZE_SETTING, Value::Number(20.));
    set.unwrap().detach();
    wait_until(&mut rt, "the size of the setting", |s| {
        s.code_font.size == 20.
    });
}

/// E50: the sizes end where the setting ends.
#[test]
fn e50_the_size_has_limits() {
    assert_eq!(CodeFont::resized(71.5, 1.), 72.);
    assert_eq!(CodeFont::resized(6., -1.), 6.);
    assert_eq!(CodeFont::resized(13., -1.), 12.);
}

/// E50, ED-151: the wheel with Cmd changes the size when the setting says so, and only then; without Cmd it scrolls.
#[test]
fn e50_ed151_the_wheel_with_cmd() {
    let (_project, mut rt) = started("[editor]\nwheel-changes-font-size = true\n");
    turn(&mut rt, 1., true);
    turn(&mut rt, 1., true);
    assert_eq!(size(&rt), CODE_SIZE + 2.);
    turn(&mut rt, -1., true);
    assert_eq!(size(&rt), CODE_SIZE + 1.);
    assert!(top(&rt) <= 0.01, "the text is not scrolled");
    turn(&mut rt, -3., false);
    assert_eq!(size(&rt), CODE_SIZE + 1.);
    assert!(top(&rt) > 1., "scrolled");

    let (_project, mut rt) = started("");
    turn(&mut rt, 1., true);
    assert_eq!(size(&rt), CODE_SIZE);
}

/// E51, ED-152: with the setting the text is drawn with the features that join its signs, a long one without them; without
/// it no text has them.
#[test]
fn e51_ed152_the_ligatures_of_a_text() {
    let features = |settings: &str, lines: usize| {
        let text = "a => b;\n".repeat(lines - 1);
        let project = TestProject::new().file("a.ts", &text).settings(settings);
        let mut rt = window(&project);
        open(&mut rt, "a.ts");
        settle(&mut rt, 2);
        let painted = rt.frame_snapshot(1. / 60.).snapshot;
        let of_the_code = painted.commands.iter().find_map(|command| match command {
            rune::PaintCommand::Text(run) if run.display.contains("=>") => Some(run.style.features),
            _ => None,
        });
        of_the_code.expect("the text is painted")
    };
    let on = "[editor]\nligatures = true\n";
    let joined = features(on, 2_000);
    assert!(
        joined.contains("'liga' 1") && joined.contains("'calt' 1"),
        "{joined}"
    );
    assert_eq!(features(on, 2_001), "");
    assert_eq!(features("", 10), "");
}
