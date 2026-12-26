//! The tab with the plan of commits made anew (G11, G12, docs/decisions/0197), on the source of the tests: what it shows,
//! what is chosen and what is started. What git does with a plan: `crates/app/tests/builtin/git/rewrite.rs`.

use super::*;
use crate::{
    history::{
        rewrite::{Act, DOWN, Entry, Kind, RESET, REWRITE_TAB, Rewrite, SHOW_COMMANDS, START, UP},
        show::CLOSE,
    },
    views::{PLAN, PLAN_COMMANDS, PLAN_MESSAGE, PLAN_PUSHED, plan_key},
};

fn planned(kind: Kind, acts: &[(&str, Act)]) -> Rewrite {
    let entries = acts.iter().map(|(subject, act)| Entry {
        commit: id(subject.len() as u32).to_string(),
        subject: (*subject).to_owned(),
        message: format!("{subject}\n\nMore"),
        act: *act,
        written: None,
    });
    Rewrite {
        kind,
        base: Some(id(77).to_string()),
        head: id(0).to_string(),
        entries: entries.collect(),
        pushed: 0,
    }
}

fn with(plan: Rewrite) -> Opened {
    let mut window = open_with(5, (1200., 800.), false);
    window.source.state.ask_rewrite(plan);
    window.settle();
    window
}

fn field(window: &Opened) -> Option<String> {
    found(&window.rt, PLAN_MESSAGE)?.text
}

/// What becomes of the commits, as the rows say it.
fn rows(window: &Opened) -> Vec<String> {
    let rows = rows_of(&window.rt, PLAN).into_iter();
    rows.map(|row| row.label.unwrap_or_default()).collect()
}

fn started(window: &Opened) -> Vec<Rewrite> {
    std::mem::take(&mut *window.source.rewritten.lock().unwrap())
}

fn front(window: &Opened) -> String {
    window.rt.state.view.content_tabs().unwrap().selected
}

/// G11, GT-103: Edit Commit Message has a tab with the message only, which has the focus; an empty one does not start.
/// Saved, the plan has the message and the tab is gone.
#[test]
fn g11_gt103_the_message_is_written_in_a_tab() {
    let mut window = with(planned(
        Kind::Message,
        &[("One", Act::Reword), ("Two!", Act::Pick)],
    ));
    assert_eq!(front(&window), REWRITE_TAB);
    assert_eq!(field(&window).as_deref(), Some("One\n\nMore"));
    assert!(found(&window.rt, PLAN).is_none(), "no list");
    assert!(found(&window.rt, PLAN_PUSHED).is_none());
    window.click(PLAN_MESSAGE);
    window.press(&[Key::Home]);
    let all = KeyEvent {
        key: Key::Text("a".into()),
        mods: also(),
    };
    window.rt.key(all);
    window.press(&[Key::Backspace]);
    assert_eq!(field(&window).as_deref(), Some(""));
    window.host.take_ran();
    window.click(START);
    assert!(window.host.take_ran().is_empty(), "off without a message");
    run(&mut window.rt, START);
    assert!(started(&window).is_empty());
    assert_eq!(front(&window), REWRITE_TAB);
    window.click(PLAN_MESSAGE);
    window.type_text("Better");
    window.settle();
    assert_eq!(field(&window).as_deref(), Some("Better"));
    window.click(START);
    assert_eq!(window.host.take_ran(), [START]);
    run(&mut window.rt, START);
    window.settle();
    let done = started(&window);
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].message(0).as_deref(), Some("Better"));
    assert_eq!(front(&window), "log");
    assert_eq!(window.chosen(), (Some(0), Vec::new()));
}

/// G11, G12: a window as low as it opens has the buttons, and the last line of the message above them; what has no room is
/// reached by scrolling.
#[test]
fn g11_g12_the_buttons_stay_in_a_low_window() {
    let message = planned(Kind::Message, &[("One", Act::Reword)]);
    let list = planned(
        Kind::List,
        &[
            ("One", Act::Reword),
            ("Two!", Act::Pick),
            ("Three", Act::Pick),
        ],
    );
    let (width, height) = (800., 196.);
    for (plan, has_a_list) in [(message, false), (list, true)] {
        let mut window = open_with(5, (width, height), false);
        window.source.state.ask_rewrite(plan);
        window.settle();
        for key in [START, CLOSE] {
            let [_, top, _, high] = window.rect(key);
            assert!(high > 10. && top + high <= height, "{key}: {top} {high}");
        }
        let start = window.rect(START)[1];
        let [_, top, _, high] = window.rect(PLAN_MESSAGE);
        assert!(high > 40., "two lines are seen: {high}");
        match has_a_list {
            false => assert!(top + high <= start, "{top} {high} above {start}"),
            true => assert!(window.rect(PLAN)[3] > 40., "two commits are seen"),
        }
    }
}

/// G11: commits that a server has are told about; Cancel leaves everything as it is.
#[test]
fn g11_the_pushed_commits_and_cancel() {
    let mut plan = planned(Kind::Message, &[("One", Act::Pick), ("Two!", Act::Squash)]);
    plan.pushed = 2;
    let mut window = with(plan);
    let both = "One\n\nMore\n\nTwo!\n\nMore";
    assert_eq!(field(&window).as_deref(), Some(both));
    let words = element(&window.rt, PLAN_PUSHED).text.unwrap();
    let expected = "Some of these commits are on a server already: 2.";
    assert!(words.starts_with(expected), "{words}");
    window.click(CLOSE);
    run(&mut window.rt, CLOSE);
    window.settle();
    assert_eq!(front(&window), "log");
    assert!(started(&window).is_empty());
}

/// G12, GT-107: the plan is a list, the oldest commit first; the letters and the buttons choose what becomes of the
/// selected one, its place changes, and the message of the commit that others go into is under the list. Reset takes all of
/// it back; the commands of git are shown; Start Rebasing gives the plan.
#[test]
fn g12_gt107_the_plan_is_a_list() {
    let mut window = with(planned(
        Kind::List,
        &[
            ("One", Act::Pick),
            ("Two!", Act::Pick),
            ("Three", Act::Pick),
        ],
    ));
    let first = ["Pick, One", "Pick, Two!", "Pick, Three"];
    assert_eq!(rows(&window), first);
    assert_eq!(window.focused().as_deref(), Some(PLAN));
    assert_eq!(field(&window), None, "no message to write");
    let letter = |window: &mut Opened, letter: &str| {
        window.press(&[Key::Text(letter.into())]);
    };
    letter(&mut window, "s");
    assert_eq!(rows(&window), first, "nothing before it to go into");
    window.press(&[Key::Down, Key::Down]);
    letter(&mut window, "s");
    assert_eq!(rows(&window)[2], "Squash, Three");
    let both = "Two!\n\nMore\n\nThree\n\nMore";
    assert_eq!(field(&window).as_deref(), Some(both));
    letter(&mut window, "f");
    assert_eq!(field(&window), None, "a fixup has no message");
    window.press(&[Key::Up]);
    letter(&mut window, "r");
    assert_eq!(field(&window).as_deref(), Some("Two!\n\nMore"));
    run(&mut window.rt, UP);
    window.settle();
    assert_eq!(rows(&window), ["Reword, Two!", "Pick, One", "Fixup, Three"]);
    assert!(is_selected(&window.rt, &plan_key(0)), "it goes along");
    run(&mut window.rt, UP);
    run(&mut window.rt, DOWN);
    run(&mut window.rt, DOWN);
    window.settle();
    assert_eq!(rows(&window), ["Pick, One", "Fixup, Three", "Reword, Two!"]);
    letter(&mut window, "e");
    window.press(&[Key::Up]);
    letter(&mut window, "d");
    let changed = ["Pick, One", "Drop, Three", "Stop to Edit, Two!"];
    assert_eq!(rows(&window), changed);

    window.host.take_ran();
    window.click(Act::Pick.command());
    window.click(SHOW_COMMANDS);
    assert_eq!(window.host.take_ran(), [Act::Pick.command(), SHOW_COMMANDS]);
    run(&mut window.rt, SHOW_COMMANDS);
    window.settle();
    let commands = element(&window.rt, PLAN_COMMANDS).text.unwrap();
    let short = |number: u32| id(number).to_hex_with_len(8).to_string();
    let expected = format!(
        "git rebase --interactive {}\npick {}\ndrop {}\npick {}\nbreak\n",
        short(77),
        short(3),
        short(5),
        short(4)
    );
    assert_eq!(commands, expected);
    run(&mut window.rt, START);
    window.settle();
    let acts = |plan: &Rewrite| plan.entries.iter().map(|it| it.act).collect::<Vec<_>>();
    let done = started(&window);
    assert_eq!(acts(&done[0]), [Act::Pick, Act::Drop, Act::Stop]);

    window.source.state.ask_rewrite(done[0].clone());
    window.settle();
    letter(&mut window, "r");
    run(&mut window.rt, RESET);
    window.settle();
    assert_eq!(rows(&window), changed);
}
