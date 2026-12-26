//! The question of an agent as the person sees it (L13, docs/decisions/0212, section 10).

use std::time::Instant;

use futures_lite::future::{block_on, poll_once};
use rune::Runtime;

use super::{command, key, opened, with_t};
use crate::{
    agent_questions::{LINES, Question, TOO_EARLY, Waiting},
    shell::cards::{ALLOW_KEY, DENY_KEY, GO_TO_QUESTION, QUESTION_KEY, SHOW_KEY},
    testing::{click, element, element_text, focused, settle, wait_until},
    window::State,
};

fn asks(rt: &mut Runtime<State>, what: &str, lines: Vec<String>) -> Waiting {
    let project = rt.state.project.as_ref().unwrap();
    let question = Question::new("claude-code", what, lines).unwrap();
    let waiting = project.agent_questions.ask(question, rt.state.bell.clone());
    let what = what.to_owned();
    wait_until(rt, "the question", move |s| {
        let front = s.shell.cards.question.as_ref();
        front.is_some_and(|front| front.question.what() == what)
    });
    settle(rt, 60);
    waiting
}

fn long_ago() -> Instant {
    Instant::now()
        .checked_sub(TOO_EARLY)
        .expect("the computer runs longer")
}

/// The question is there since then: how long a frame takes on a busy computer does not matter.
fn stands_since(rt: &mut Runtime<State>, since: Instant) {
    let front = rt.state.shell.cards.question.as_mut();
    front.expect("a question").since = since;
}

fn answer(waiting: &Waiting) -> Option<Option<bool>> {
    block_on(poll_once(waiting.answer()))
}

/// L13: the card says who asks what, with all of the files; a press right after it came is not taken for a consent, and each
/// button answers the question that it stands under.
#[test]
fn l13_ui16_the_question_of_an_agent_is_a_card() {
    let project = with_t();
    let mut rt = opened(&project);
    let lines: Vec<String> = (0..LINES + 3).map(|n| format!("src/{n}.ts: 1")).collect();
    let first = asks(&mut rt, "Rename `a` to `b`", lines);
    let text = element_text(&rt, QUESTION_KEY).unwrap();
    for words in [
        "claude-code asks",
        "Rename `a` to `b`",
        "src/0.ts: 1",
        "src/202.ts: 1",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }
    assert!(rt.find(SHOW_KEY).is_none(), "there is nothing to show");
    let height = element(&rt, QUESTION_KEY).rect[3];
    assert!(height < 360., "the list scrolls in the card: {height}");

    stands_since(&mut rt, Instant::now() + TOO_EARLY);
    click(&mut rt, ALLOW_KEY);
    assert_eq!(answer(&first), None, "it has just come");
    let second = asks_behind(&mut rt);
    stands_since(&mut rt, long_ago());
    click(&mut rt, ALLOW_KEY);
    assert_eq!(answer(&first), Some(Some(true)));
    // The next one is there at once, and the same press again does not reach it.
    settle(&mut rt, 2);
    stands_since(&mut rt, Instant::now() + TOO_EARLY);
    assert!(
        element_text(&rt, QUESTION_KEY)
            .unwrap()
            .contains("Run the tests")
    );
    click(&mut rt, ALLOW_KEY);
    assert_eq!(answer(&second), None);
    click(&mut rt, DENY_KEY);
    assert_eq!(
        answer(&second),
        Some(Some(false)),
        "to refuse is never too early"
    );
    settle(&mut rt, 90);
    assert!(rt.find(QUESTION_KEY).is_none());
}

fn asks_behind(rt: &mut Runtime<State>) -> Waiting {
    let project = rt.state.project.as_ref().unwrap();
    let question = Question::new("claude-code", "Run the tests", Vec::new()).unwrap();
    let waiting = project.agent_questions.ask(question, rt.state.bell.clone());
    settle(rt, 2);
    waiting
}

/// L13: the card does not take the keyboard; a command gives it to the button that does no harm. The question of an agent
/// that gave up goes.
#[test]
fn l13_ui11_the_question_is_answered_with_the_keyboard() {
    let project = with_t();
    let mut rt = opened(&project);
    let before = focused(&mut rt);
    let waiting = asks(&mut rt, "Run the tests", Vec::new());
    assert_eq!(focused(&mut rt), before);
    command(&mut rt, GO_TO_QUESTION);
    settle(&mut rt, 2);
    assert_eq!(focused(&mut rt).as_deref(), Some(DENY_KEY));
    key(&mut rt, rune::Key::Enter);
    assert_eq!(answer(&waiting), Some(Some(false)));

    let waiting = asks(&mut rt, "Run it", Vec::new());
    drop(waiting);
    wait_until(&mut rt, "it goes", |s| s.shell.cards.question.is_none());
}
