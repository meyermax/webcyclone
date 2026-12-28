//! What WebCyclone asks before a plugin gets something, as the person sees and answers it (PL-15, docs/decisions/0214).

use std::time::Instant;

use futures_lite::future::{block_on, poll_once};
use rune::Runtime;
use webcyclone_core::api::themes::ColorRole;

use super::{command, key, opened, with_t};
use crate::{
    consents::{Answer, Choice, Consent, Given, Risk, Waiting},
    questions::TOO_EARLY,
    shell::{
        cards::{DENY_KEY, GO_TO_QUESTION, close_key},
        consents::{ALLOW_KEY, CONSENT_KEY, KEEPS_KEY, REFUSE_KEY, choice_key},
    },
    testing::{click, element, element_text, focused, settle, wait_until},
    window::State,
};

fn consent() -> Consent {
    let choice = |text: &str, words, risk| {
        let mut choice = Choice::new(text).with_words(words);
        choice.risk = risk;
        if risk == Risk::High {
            choice.marks.push("High risk".into());
        }
        choice
    };
    let mut read = choice(
        "Read the files of the project",
        Some("To find them"),
        Risk::Ordinary,
    );
    read.comes_with = Some(1);
    Consent {
        about: "permissions acme.asker".into(),
        title: "Allow Asker to do this?".into(),
        who: vec!["Asker (acme.asker) 1.2.0".into()],
        choices: vec![
            read,
            choice("Change the files of the project", None, Risk::Caution),
            choice("Run sh with your rights", None, Risk::High),
        ],
        note: "It gets only what you tick.".into(),
        keeps: Some(("Also for its later code".into(), false)),
        allow: "Allow".into(),
        refuse: "Don't Allow".into(),
        ..Consent::default()
    }
}

fn asks(rt: &mut Runtime<State>, consent: Consent) -> Waiting {
    let project = rt.state.project.as_ref().unwrap();
    let title = consent.title.clone();
    let waiting = project.consents.ask(consent, rt.state.bell.clone());
    wait_until(rt, "the question", move |s| {
        let shown = s.shell.cards.consent.as_ref();
        shown.is_some_and(|shown| shown.front.question.title == title)
    });
    settle(rt, 60);
    waiting
}

/// The question is there since then: how long a frame takes on a busy computer does not matter.
fn stands_since(rt: &mut Runtime<State>, since: Instant) {
    let shown = rt.state.shell.cards.consent.as_mut();
    shown.expect("a question").front.since = since;
}

fn stands_long(rt: &mut Runtime<State>) {
    let long_ago = Instant::now().checked_sub(TOO_EARLY);
    stands_since(rt, long_ago.expect("the computer runs longer"));
}

fn said(waiting: &Waiting) -> Option<Option<Answer>> {
    block_on(poll_once(waiting.answer()))
}

/// PL-15, UI-16 (docs/decisions/0214): the card says who asks for what, each thing with its check box, and the words of the
/// plugin as its words. Nothing is ticked before and nothing is agreed to by a press that comes at once.
#[test]
fn s7_pl15_ui16_each_thing_has_its_check_box() {
    let project = with_t();
    let mut rt = opened(&project);
    let waiting = asks(&mut rt, consent());
    let words = element_text(&rt, CONSENT_KEY).unwrap();
    for part in [
        "Allow Asker to do this?",
        "Asker (acme.asker) 1.2.0",
        "Read the files of the project",
        "The plugin says: “To find them”",
        "Run sh with your rights (High risk)",
        "Also for its later code",
        "Don't Allow",
    ] {
        assert!(words.contains(part), "{part}: {words}");
    }
    let is_ticked = |rt: &Runtime<State>, at| {
        let shown = rt.state.shell.cards.consent.as_ref().unwrap();
        shown.is_given(at)
    };
    assert!(!(0..3).any(|at| is_ticked(&rt, at)));

    // A program reaches more than a directory, and it looks so; a button that does nothing looks like none that does.
    let look = rt.state.look.clone();
    let color_of = |rt: &Runtime<State>, words: &str| {
        let elements = rt.elements().into_iter();
        let mut words = elements.filter(|it| it.text.as_deref() == Some(words));
        words.next().and_then(|it| it.text_color)
    };
    let program = color_of(&rt, "Run sh with your rights (High risk)");
    assert_eq!(program, Some(look.color(ColorRole::Error)));
    let files = color_of(&rt, "Change the files of the project");
    assert_eq!(files, Some(look.color(ColorRole::Warning)));
    let is_pale = |rt: &Runtime<State>| element(rt, ALLOW_KEY).fill.a < look.accent().a / 2.;
    assert!(is_pale(&rt));

    stands_since(&mut rt, Instant::now() + TOO_EARLY);
    click(&mut rt, &choice_key(1));
    assert!(!is_ticked(&rt, 1), "it has just come");
    stands_long(&mut rt);
    click(&mut rt, ALLOW_KEY);
    assert_eq!(said(&waiting), None, "there is nothing to agree to");
    click(&mut rt, &choice_key(1));
    assert!(is_ticked(&rt, 0) && is_ticked(&rt, 1) && !is_ticked(&rt, 2));
    click(&mut rt, &choice_key(0));
    assert!(is_ticked(&rt, 0), "who changes files reads them");
    // The color of a button changes little by little.
    settle(&mut rt, 60);
    assert!(!is_pale(&rt), "there is something to agree to");
    click(&mut rt, KEEPS_KEY);
    settle(&mut rt, 2);
    click(&mut rt, ALLOW_KEY);
    let given = Given {
        choices: vec![true, true, false],
        keeps: true,
    };
    assert_eq!(said(&waiting), Some(Some(Answer::Allowed(given))));
    settle(&mut rt, 90);
    assert!(rt.find(CONSENT_KEY).is_none());
}

/// PL-15 (docs/decisions/0214): the card does not take the keyboard; a command gives it to the button that gives nothing,
/// of the question of an agent first. The cross is no answer.
#[test]
fn s7_pl15_ui11_the_question_is_answered_with_the_keyboard() {
    let project = with_t();
    let mut rt = opened(&project);
    let before = focused(&mut rt);
    let waiting = asks(&mut rt, consent());
    assert_eq!(focused(&mut rt), before);
    let agent = {
        let project = rt.state.project.as_ref().unwrap();
        let question = crate::agent_questions::Question::new("claude", "Run it", Vec::new());
        let bell = rt.state.bell.clone();
        project.agent_questions.ask(question.unwrap(), bell)
    };
    wait_until(&mut rt, "both", |s| s.shell.cards.question.is_some());
    settle(&mut rt, 60);
    command(&mut rt, GO_TO_QUESTION);
    settle(&mut rt, 2);
    assert_eq!(focused(&mut rt).as_deref(), Some(DENY_KEY));
    let (above, below) = (element(&rt, DENY_KEY), element(&rt, REFUSE_KEY));
    assert!(
        above.rect[1] < below.rect[1],
        "the agent waits: it is above"
    );
    drop(agent);
    wait_until(&mut rt, "one", |s| s.shell.cards.question.is_none());
    settle(&mut rt, 60);
    command(&mut rt, GO_TO_QUESTION);
    settle(&mut rt, 2);
    assert_eq!(focused(&mut rt).as_deref(), Some(REFUSE_KEY));
    key(&mut rt, rune::Key::Enter);
    assert_eq!(said(&waiting), Some(Some(Answer::Refused)));

    let waiting = asks(&mut rt, consent());
    click(&mut rt, &close_key(CONSENT_KEY));
    assert_eq!(said(&waiting), Some(None), "closed without an answer");
}

/// UI-3 (docs/decisions/0214): a long question stays in a small window: its list scrolls.
#[test]
fn s7_ui3_a_long_question_fits_a_small_window() {
    let project = with_t();
    let mut rt = opened(&project);
    rt.set_viewport((960., 600.), 2.);
    let mut long = consent();
    long.choices = (0..40)
        .map(|n| Choice::new(&format!("Run the program number {n} with your rights")))
        .collect();
    let _waiting = asks(&mut rt, long);
    let [_, top, _, height] = element(&rt, CONSENT_KEY).rect;
    assert!(top >= 0. && top + height <= 600., "{top} + {height}");
    let allow = element(&rt, ALLOW_KEY).rect;
    assert!(allow[1] + allow[3] <= 600., "{allow:?}");
}
