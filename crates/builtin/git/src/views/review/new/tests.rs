//! The tab of a new merge request with a source of the test instead of a server (G30).

use std::sync::atomic::Ordering;

use rune::Runtime;

use super::{
    super::{
        super::testing::{
            FakeHost, Stage, click, element, focus, found, is_checked, is_off, label, press, run,
            settle, stage_of,
        },
        fake::{Fake, logged_in, logged_out},
    },
    *,
};

struct Opened {
    rt: Runtime<Stage>,
    host: Rc<FakeHost>,
    source: Arc<Fake>,
}

fn opened_at(place: Place, set: impl FnOnce(&mut Beginning)) -> Opened {
    let source = Arc::new(Fake::new(place));
    let mut beginning = Beginning {
        commits: 2,
        existing: None,
        new: NewReview {
            source: "card".into(),
            target: "main".into(),
            title: "Pay by card".into(),
            description: "- The card".into(),
            removes_source: true,
            ..NewReview::default()
        },
    };
    set(&mut beginning);
    *source.beginning.lock().unwrap() = beginning;
    let view = Rc::new(NewReviewPage::new(source.clone()));
    let (mut rt, host) = stage_of(view, (900., 900.), false);
    settle(&mut rt, 5);
    Opened { rt, host, source }
}

fn opened() -> Opened {
    opened_at(logged_in(), |_| {})
}

impl Opened {
    fn set(&mut self, choice: Choice, value: &str, name: &str) {
        let argument = |name: &str, value: &str| Argument::new(name, value.to_owned());
        let args = vec![
            argument(WHAT, choice.id()),
            argument(VALUE, value),
            argument(NAME, name),
            argument(LOGIN, &name.to_lowercase()),
        ];
        self.rt.state.view.run(NEW_SET, args).unwrap();
        self.rt.invalidate();
        settle(&mut self.rt, 4);
    }

    fn text(&self, key: &str) -> String {
        element(&self.rt, key).text.unwrap_or_default()
    }

    fn created(&self) -> Vec<NewReview> {
        std::mem::take(&mut *self.source.created.lock().unwrap())
    }
}

/// GT-189: the tab begins with the branch, the words of its commits and the habits of the project; Create sends all of it.
#[test]
fn g30_gt189_a_merge_request_is_created() {
    let mut window = opened();
    assert_eq!(window.text(TITLE), "Pay by card");
    assert_eq!(window.text(DESCRIPTION), "- The card");
    let is = |window: &Opened, flag| is_checked(&window.rt, &flag_key(flag)).unwrap();
    assert_eq!(is(&window, Flag::RemovesSource), "checked");
    assert_eq!(is(&window, Flag::Squash), "unchecked");
    click(&mut window.rt, &flag_key(Flag::Draft));
    click(&mut window.rt, &flag_key(Flag::RemovesSource));
    window.set(Choice::Assignees, "1", "Ann");
    window.set(Choice::Reviewers, "2", "Bob");
    window.set(Choice::Reviewers, "3", "Eve");
    window.set(Choice::Labels, "bug", "bug");
    // The same row takes one away, and so does its "×".
    window.set(Choice::Reviewers, "3", "Eve");
    click(&mut window.rt, &chosen_key(Choice::Labels, "bug"));
    window.set(Choice::Labels, "shop", "shop");
    assert!(found(&window.rt, &chosen_key(Choice::Reviewers, "3")).is_none());
    let cross = label(&window.rt, &chosen_key(Choice::Reviewers, "2"));
    assert_eq!(cross.as_deref(), Some("Take Bob away"));

    click(&mut window.rt, &choice_key(Choice::Labels));
    assert_eq!(window.host.take_ran(), [Choice::Labels.choose()]);
    run(&mut window.rt, Choice::Labels.choose());
    assert_eq!(window.source.state.offered().new.labels, ["shop"]);

    click(&mut window.rt, CREATE_BUTTON);
    assert_eq!(window.host.take_ran(), [CREATE_NOW]);
    run(&mut window.rt, CREATE_NOW);
    settle(&mut window.rt, 3);
    let created = window.created();
    let [new] = &created[..] else {
        panic!("{created:?}");
    };
    assert_eq!((&*new.source, &*new.target), ("card", "main"));
    assert_eq!(
        (&*new.title, &*new.description),
        ("Pay by card", "- The card")
    );
    assert!(new.is_draft && !new.squash && !new.removes_source);
    let ids = |people: &[Person]| -> Vec<u64> { people.iter().map(|one| one.id).collect() };
    assert_eq!(
        (ids(&new.assignees), ids(&new.reviewers)),
        (vec![1], vec![2])
    );
    assert_eq!(new.labels, ["shop"]);
    assert_eq!(new.reviewers[0].login, "bob", "GitHub knows people by it");
}

/// GT-189: another branch brings its own words, but not over the ones that the person typed.
#[test]
fn g30_gt189_another_branch_keeps_what_is_typed() {
    let mut window = opened();
    window.set(Choice::Source, "cash", "cash");
    assert_eq!(window.text(TITLE), "Of cash");
    let title = label(&window.rt, &choice_key(Choice::Source));
    assert_eq!(title.as_deref(), Some("Source branch: cash"));
    focus(&mut window.rt, TITLE);
    press(&mut window.rt, Key::Text("!".into()));
    let typed = window.text(TITLE);
    assert!(typed.contains('!'));
    window.set(Choice::Source, "coins", "coins");
    assert_eq!(window.text(TITLE), typed);
    window.set(Choice::Template, "Bug", "Bug");
    assert_eq!(window.text(DESCRIPTION), "The text of Bug");
    window.set(Choice::Source, "cash", "cash");
    assert_eq!(window.text(DESCRIPTION), "The text of Bug");
}

/// What cannot be created says why, and is not asked for; what the server refuses stays with its reason.
#[test]
fn g30_gt189_why_it_is_not_created() {
    let reasons = [
        ("", "main", "Title", "The project is on no branch"),
        (
            "main",
            "main",
            "Title",
            "The source and the target are the same branch",
        ),
        ("card", "main", " ", "Write a title"),
    ];
    for (source, target, title, why) in reasons {
        let mut window = opened_at(logged_in(), |beginning| {
            let new = &mut beginning.new;
            (new.source, new.target) = (source.into(), target.into());
            new.title = title.into();
        });
        assert!(is_off(&window.rt, CREATE_BUTTON), "{why}");
        assert_eq!(label(&window.rt, STATUS).as_deref(), Some(why));
        run(&mut window.rt, CREATE_NOW);
        settle(&mut window.rt, 3);
        assert!(window.created().is_empty(), "{why}");
    }
    let mut window = opened();
    *window.source.refusal.lock().unwrap() = Some(Trouble::NotPushed);
    run(&mut window.rt, CREATE_NOW);
    settle(&mut window.rt, 3);
    let refusal = label(&window.rt, REFUSAL).unwrap();
    assert!(refusal.starts_with("The branch was not sent"), "{refusal}");
    assert_eq!(window.text(TITLE), "Pay by card");
    assert_eq!(window.created().len(), 1);
    run(&mut window.rt, CREATE_NOW);
    settle(&mut window.rt, 3);
    assert!(found(&window.rt, REFUSAL).is_none());
}

/// While it is created the button waits: one press is one merge request.
#[test]
fn g30_gt189_one_press_is_one_merge_request() {
    let mut window = opened();
    window.source.is_held.store(true, Ordering::SeqCst);
    run(&mut window.rt, CREATE_NOW);
    run(&mut window.rt, CREATE_NOW);
    assert_eq!(window.created().len(), 1);
    assert!(is_off(&window.rt, CREATE_BUTTON));
    let status = label(&window.rt, STATUS).unwrap();
    assert_eq!(status, "Sending the branch and creating it…");
}

#[test]
fn g30_gt189_the_branch_that_has_one_and_the_tab_without_an_account() {
    let mut window = opened_at(logged_in(), |beginning| beginning.existing = Some(12));
    let words = label(&window.rt, EXISTING).unwrap();
    assert_eq!(words, "The branch has !12 already: open it");
    click(&mut window.rt, EXISTING);
    assert_eq!(*window.source.opened.lock().unwrap(), [(12, 0)]);
    click(&mut window.rt, CANCEL_BUTTON);
    assert_eq!(window.source.left.load(Ordering::SeqCst), 1);

    let mut out = opened_at(logged_out(), |_| {});
    assert!(found(&out.rt, CREATE_BUTTON).is_none());
    assert!(
        label(&out.rt, STATUS)
            .unwrap()
            .starts_with("Log in to the server")
    );
    *out.source.place.lock().unwrap() = Ok(logged_in());
    out.source.state.place_changed();
    settle(&mut out.rt, 5);
    assert_eq!(out.text(TITLE), "Pay by card");
}
