use std::{sync::Arc, time::Duration};

use super::*;
use crate::testing::ManualRuntime;

const LIMIT: Duration = Duration::from_secs(30);

fn turns() -> (Arc<ManualRuntime>, Turns) {
    let runtime = ManualRuntime::new();
    let turns = Turns::with_limit(runtime.clone(), LIMIT);
    (runtime, turns)
}

/// Whether the wait has its turn, taken out of it.
fn got(runtime: &ManualRuntime, taking: &mut Taking) -> Option<Turn> {
    runtime.result(taking)
}

/// NAV-1, REL-1: one task of the whole process holds the turn; the next one gets it when the first gives it back.
#[test]
fn nav1_rel1_one_task_of_the_process_holds_the_turn_at_a_time() {
    let (runtime, turns) = turns();
    let (first, second) = (turns.of_project(true), turns.of_project(true));
    let mut a = first.take(false);
    let mut b = second.take(false);
    let mut c = first.take(false);
    let turn = got(&runtime, &mut a).expect("the first one that waits gets the turn");
    assert!(got(&runtime, &mut b).is_none(), "the second waits");
    assert!(
        got(&runtime, &mut c).is_none(),
        "the second task of the first project waits too"
    );
    assert!(turns.is_held());
    drop(turn);
    let turn = got(&runtime, &mut b).expect("the next one in the order they came");
    assert!(got(&runtime, &mut c).is_none());
    drop(turn);
    assert!(got(&runtime, &mut c).is_some(), "then the last one");
}

/// NAV-1: a task of a project that is not on the screen gets no turn, even when nobody holds it; once the project is
/// shown, it does.
#[test]
fn nav1_a_project_off_the_screen_gets_no_turn_until_it_is_shown() {
    let (runtime, turns) = turns();
    let behind = turns.of_project(false);
    let mut waiting = behind.take(false);
    assert!(got(&runtime, &mut waiting).is_none(), "not on the screen");
    assert!(!turns.is_held(), "nobody holds the turn meanwhile");
    assert!(behind.is_starting(), "it waits");
    behind.set_shown(true);
    assert!(got(&runtime, &mut waiting).is_some(), "shown: its turn");
}

/// NAV-1: the task of the active project goes first; the others in the order they came to wait.
#[test]
fn nav1_the_active_project_goes_first_then_the_order_of_arrival() {
    let (runtime, turns) = turns();
    let holding = turns.of_project(true);
    let (first, second, third) = (
        turns.of_project(true),
        turns.of_project(true),
        turns.of_project(true),
    );
    let mut held = holding.take(false);
    let turn = got(&runtime, &mut held).unwrap();
    let mut a = first.take(false);
    let mut b = second.take(false);
    let mut c = third.take(false);
    third.set_active(true);
    drop(turn);
    assert!(got(&runtime, &mut a).is_none());
    let turn = got(&runtime, &mut c).expect("the active project first");
    drop(turn);
    assert!(
        got(&runtime, &mut b).is_none(),
        "then the one that came first"
    );
    let turn = got(&runtime, &mut a).expect("the one that came first");
    drop(turn);
    assert!(got(&runtime, &mut b).is_some());
}

/// NAV-1: a project that leaves the screen while its task waits loses its place: shown again, it comes after the ones
/// that waited meanwhile.
#[test]
fn nav1_a_task_whose_project_leaves_the_screen_keeps_no_place() {
    let (runtime, turns) = turns();
    let holding = turns.of_project(true);
    let (first, second) = (turns.of_project(true), turns.of_project(true));
    let mut held = holding.take(false);
    let turn = got(&runtime, &mut held).unwrap();
    let mut a = first.take(false);
    let mut b = second.take(false);
    first.set_shown(false);
    first.set_shown(true);
    drop(turn);
    assert!(
        got(&runtime, &mut a).is_none(),
        "it came again after the second one"
    );
    let turn = got(&runtime, &mut b).unwrap();
    first.set_shown(false);
    drop(turn);
    assert!(
        got(&runtime, &mut a).is_none(),
        "off the screen, it gets nothing when the turn is free"
    );
    assert!(!turns.is_held());
}

/// NAV-1, AG-2: a task somebody waits for gets its turn as if its project were on the screen — marked while it waits,
/// or every task of the project at once.
#[test]
fn nav1_a_task_somebody_waits_for_gets_the_turn_off_the_screen() {
    let (runtime, turns) = turns();
    let behind = turns.of_project(false);
    let mut marked = behind.take(false);
    assert!(got(&runtime, &mut marked).is_none());
    behind.want(marked.ticket());
    let turn = got(&runtime, &mut marked).expect("wanted: its turn");
    drop(turn);
    let mut born_wanted = behind.take(true);
    assert!(got(&runtime, &mut born_wanted).is_some());
    let other = turns.of_project(false);
    let mut first = other.take(false);
    let mut second = other.take(false);
    other.want_all();
    let turn = got(&runtime, &mut first).expect("every task of the project");
    drop(turn);
    assert!(got(&runtime, &mut second).is_some());
}

/// REL-1: a task that does not give the turn back holds it for the limit and no longer; its turn, dropped later, does
/// not end the turn of the next one.
#[test]
fn rel1_the_limit_takes_the_turn_back_from_a_task_that_keeps_it() {
    let (runtime, turns) = turns();
    let (first, second) = (turns.of_project(true), turns.of_project(true));
    let mut a = first.take(false);
    let mut b = second.take(false);
    let kept = got(&runtime, &mut a).unwrap();
    runtime.advance(LIMIT - Duration::from_millis(1));
    assert!(got(&runtime, &mut b).is_none(), "before the limit it waits");
    assert!(kept.is_held());
    runtime.advance(Duration::from_millis(1));
    assert!(!kept.is_held(), "the limit took it back");
    let next = got(&runtime, &mut b).expect("the next one after the limit");
    drop(kept);
    assert!(next.is_held(), "the old turn dropped late ends nothing");
}

/// REL-1: a closed project leaves the queue with the task that waits and the turn it holds.
#[test]
fn rel1_a_closed_project_leaves_the_queue_with_its_turn() {
    let (runtime, turns) = turns();
    let (closing, waiting, last) = (
        turns.of_project(true),
        turns.of_project(true),
        turns.of_project(true),
    );
    let mut held = closing.take(false);
    let turn = got(&runtime, &mut held).unwrap();
    let mut gone = waiting.take(false);
    let mut next = last.take(false);
    waiting.close();
    closing.close();
    assert!(!turn.is_held(), "the turn of the closed project ended");
    assert!(
        got(&runtime, &mut gone).is_none(),
        "the closed one gets nothing"
    );
    assert!(got(&runtime, &mut next).is_some(), "the queue goes on");
    assert!(!waiting.is_starting());
    // A task of the closed project that asks now gets nothing either.
    let mut late = waiting.take(true);
    assert!(got(&runtime, &mut late).is_none());
    drop(turn);
}

/// REL-1: a wait that is dropped leaves the queue; one dropped after its turn was given gives it back.
#[test]
fn rel1_a_dropped_wait_leaves_the_queue_and_gives_back_what_it_got() {
    let (runtime, turns) = turns();
    let project = turns.of_project(true);
    let mut a = project.take(false);
    let turn = got(&runtime, &mut a).unwrap();
    let b = project.take(false);
    let mut c = project.take(false);
    drop(b);
    drop(turn);
    let given = got(&runtime, &mut c).expect("the dropped one is skipped");
    drop(given);
    let d = project.take(false);
    assert!(turns.is_held(), "given to the new one before it looked");
    drop(d);
    assert!(!turns.is_held(), "given back with the wait");
    assert!(!project.is_starting());
}

/// AR-4 (docs/decisions/0066): no timer and no task while nobody holds the turn; one timer while somebody does.
#[test]
fn ar4_no_timer_waits_while_nobody_holds_the_turn() {
    let (runtime, turns) = turns();
    let behind = turns.of_project(false);
    let mut waiting = behind.take(false);
    runtime.run();
    assert_eq!(runtime.timers(), 0, "a task that waits off the screen");
    behind.set_shown(true);
    let turn = got(&runtime, &mut waiting).unwrap();
    assert_eq!(runtime.timers(), 1, "the limit of the turn");
    drop(turn);
    runtime.run();
    assert_eq!(runtime.timers(), 0, "the start is over: the timer is gone");
}

/// AG-2: whoever waits for a project to settle hears when none of its tasks waits for the turn or holds it.
#[test]
fn ag2_a_project_settles_when_its_starts_are_over() {
    let (runtime, turns) = turns();
    let project = turns.of_project(false);
    let mut settled = Box::pin(project.settled());
    assert_eq!(runtime.result(&mut settled), Some(()), "nothing starts");
    let mut waiting = project.take(false);
    let mut settled = Box::pin(project.settled());
    assert_eq!(runtime.result(&mut settled), None, "a task waits");
    project.want_all();
    let turn = got(&runtime, &mut waiting).unwrap();
    assert_eq!(runtime.result(&mut settled), None, "it holds the turn");
    drop(turn);
    assert_eq!(runtime.result(&mut settled), Some(()));
}

/// AG-2, AR-4: a wait for a project to settle within a limit says whether it did; its timer goes with it.
#[test]
fn ag2_ar4_a_wait_within_a_limit_says_whether_the_project_settled_and_leaves_no_timer() {
    let (runtime, turns) = turns();
    let project = turns.of_project(true);
    let mut taking = project.take(false);
    let turn = got(&runtime, &mut taking).unwrap();
    let mut late = Box::pin(project.settled_within(Duration::from_secs(4)));
    assert_eq!(runtime.result(&mut late), None);
    runtime.advance(Duration::from_secs(4));
    assert_eq!(
        runtime.result(&mut late),
        Some(false),
        "not within the limit"
    );
    let mut settling = Box::pin(project.settled_within(Duration::from_secs(4)));
    assert_eq!(runtime.result(&mut settling), None);
    drop(turn);
    assert_eq!(runtime.result(&mut settling), Some(true), "settled");
    drop(settling);
    drop(late);
    runtime.run();
    assert_eq!(runtime.timers(), 0, "no timer stays");
}
