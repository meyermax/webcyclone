//! What WebCyclone asks before a plugin gets something, as the person sees and answers it (PL-15, docs/decisions/0214).

use std::time::Instant;

use futures_lite::future::{block_on, poll_once};
use rune::Runtime;
use webcyclone_core::api::{errors::ApiError, themes::ColorRole};

use super::{command, key, opened, with_t};
use crate::{
    consents::{Answer, Choice, Consent, Given, Risk, Waiting},
    look::TITLE_BAR_HEIGHT,
    messages::{Message, MessageKind},
    questions::TOO_EARLY,
    shell::{
        cards::{DENY_KEY, GO_TO_QUESTION, NOT_USED_KEY, close_key},
        consents::{ALLOW_KEY, CONSENT_KEY, KEEPS_KEY, MORE_KEY, REFUSE_KEY, choice_key, list_key},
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

/// A plugin that wants so many things: four places, and programs.
fn many(count: usize) -> Consent {
    let mut many = consent();
    many.choices = (0..count)
        .map(|n| match n < 4 {
            true => Choice::new(&format!("Read the files in ~/.cache/acme-remote/{n}")),
            false => Choice::new(&format!(
                "Run acme-{n} with your rights: the plugin says what it does, and it can reach any of your files, not \
                 only the ones named here (High risk)"
            )),
        })
        .collect();
    many
}

/// The list of the question in front.
fn the_list(rt: &Runtime<State>) -> rune::ElementInfo {
    let shown = rt.state.shell.cards.consent.as_ref();
    element(rt, &list_key(shown.expect("a question").front.number))
}

/// How many things of `count` end below the edge of the list, by where they are drawn.
fn below(rt: &Runtime<State>, count: usize) -> usize {
    let list = the_list(rt);
    let edge = list.rect[1] + list.rect[3];
    let ends = (0..count).map(|at| element(rt, &choice_key(at)).rect);
    ends.filter(|[_, y, _, height]| y + height > edge).count()
}

fn more(rt: &Runtime<State>) -> Option<String> {
    rt.find(MORE_KEY)?;
    element(rt, MORE_KEY).label
}

fn may_allow(rt: &Runtime<State>) -> bool {
    !element(rt, ALLOW_KEY).disabled
}

/// PL-15, UI-3 (docs/decisions/0214, the remark of the owner, 28.12): the card takes the free height of the window before
/// its list scrolls: seven things are all there, and nothing says that there is more.
#[test]
fn s7_ui3_a_question_takes_the_free_height_of_the_window() {
    let project = with_t();
    for size in [(1300., 830.), (960., 600.)] {
        let mut rt = opened(&project);
        rt.set_viewport(size, 2.);
        let _waiting = asks(&mut rt, many(7));
        assert_eq!((below(&rt, 7), more(&rt)), (0, None), "{size:?}");
        stands_long(&mut rt);
        click(&mut rt, &choice_key(6));
        settle(&mut rt, 2);
        assert!(may_allow(&rt), "{size:?}");
    }
}

/// The same with more things than fit, in a window of a usual size and in the smallest one: what is below the edge is
/// counted and the bar is there without the pointer. Allow is no answer until the end of the list was in sight.
#[test]
fn s7_pl15_ui3_what_does_not_fit_is_counted_and_seen_before_the_answer() {
    let project = with_t();
    for (size, count) in [((1300., 830.), 20), ((960., 600.), 20), ((960., 600.), 12)] {
        let mut rt = opened(&project);
        rt.set_viewport(size, 2.);
        let waiting = asks(&mut rt, many(count));
        let [_, top, _, height] = element(&rt, CONSENT_KEY).rect;
        assert!(top >= TITLE_BAR_HEIGHT && top + height <= size.1);
        let hidden = below(&rt, count);
        assert!(hidden > 0, "{size:?}, {count}");
        assert_eq!(more(&rt), Some(format!("{hidden} More Below")), "{size:?}");
        let area = format!("{}-scroll-area/scroll-bar", the_list(&rt).key.unwrap());
        let elements = rt.elements();
        let bar = elements.into_iter().find(|it| it.path.ends_with(&area));
        assert!(bar.expect("a bar").opacity > 0.9, "{size:?}");

        stands_long(&mut rt);
        click(&mut rt, &choice_key(0));
        settle(&mut rt, 2);
        assert!(!may_allow(&rt), "a part of it was not shown");
        click(&mut rt, ALLOW_KEY);
        assert_eq!(said(&waiting), None);
        let mut pages = 0;
        while more(&rt).is_some() {
            let before = below(&rt, count);
            click(&mut rt, MORE_KEY);
            settle(&mut rt, 60);
            assert!(below(&rt, count) < before, "{size:?}: {pages}");
            pages += 1;
        }
        assert_eq!(below(&rt, count), 0);
        assert!(may_allow(&rt));
        // Back at the first one: there is more below, and the answer is still one.
        rt.update(|_, tx| tx.scroll_into_view(choice_key(0)));
        settle(&mut rt, 60);
        assert_eq!(more(&rt), Some(format!("{hidden} More Below")));
        assert!(may_allow(&rt));
        click(&mut rt, ALLOW_KEY);
        let mut choices = vec![false; count];
        choices[0] = true;
        let keeps = false;
        assert_eq!(
            said(&waiting),
            Some(Some(Answer::Allowed(Given { choices, keeps })))
        );

        // The next question begins anew: nobody has seen its end.
        let _next = asks(&mut rt, many(count));
        stands_long(&mut rt);
        click(&mut rt, &choice_key(0));
        settle(&mut rt, 2);
        assert!(more(&rt).is_some() && !may_allow(&rt));
    }
}

/// UI-3: a place that is a link has the place it leads to beside it. That may be long and without a space, and all of it
/// is there: what a person allows is not cut.
#[test]
fn s7_ui3_a_long_mark_stays_in_the_card() {
    let project = with_t();
    let mut rt = opened(&project);
    let place = format!("/Volumes/{}", "sample-host%2Fhome%2Fann".repeat(12));
    let mut linked = consent();
    linked.choices[1].marks.push(format!("A link to {place}"));
    let _waiting = asks(&mut rt, linked);
    let shown = format!("Change the files of the project (A link to {place})");
    let elements = rt.elements().into_iter();
    let row = elements
        .filter(|it| it.text.as_deref() == Some(&shown))
        .last();
    let row = row.expect("the whole place");
    let width = row.text_size.expect("a text")[0];
    assert!(width <= row.rect[2] + 0.5, "{width} in {:?}", row.rect);
    let ([left, _, across, _], [x, _, own, _]) = (element(&rt, CONSENT_KEY).rect, row.rect);
    assert!(left <= x && x + own <= left + across);
}

/// UI-3 (docs/decisions/0214): what a question only names is a list too, and another card takes its part of the window.
#[test]
fn s7_ui3_lines_and_other_cards_stay_in_the_window() {
    let project = with_t();
    let mut rt = opened(&project);
    rt.set_viewport((960., 600.), 2.);
    let error = |n: usize| ApiError {
        code: "sample.error".into(),
        place: format!("settings.toml, line {n}"),
        message: "a value that nobody reads".into(),
        expected: "another one".into(),
        fix: "correct it".into(),
        source: None,
    };
    let message = Message {
        kind: MessageKind::NotUsed,
        errors: vec![error(1)],
    };
    rt.update(|s, _| s.shell.cards.message(message, 0.));
    settle(&mut rt, 60);
    let mut install = consent();
    install.choices.clear();
    install.lines = (0..40)
        .map(|n| format!("It asks for the thing {n}"))
        .collect();
    let waiting = asks(&mut rt, install);
    let [_, top, _, height] = element(&rt, CONSENT_KEY).rect;
    let other = element(&rt, NOT_USED_KEY).rect;
    assert!(top >= TITLE_BAR_HEIGHT, "{top}");
    assert!(top + height <= other[1] && other[1] + other[3] <= 600.);
    assert!(more(&rt).is_some() && !may_allow(&rt));
    stands_long(&mut rt);
    while more(&rt).is_some() {
        click(&mut rt, MORE_KEY);
        settle(&mut rt, 60);
    }
    click(&mut rt, ALLOW_KEY);
    assert!(matches!(said(&waiting), Some(Some(Answer::Allowed(_)))));
}
