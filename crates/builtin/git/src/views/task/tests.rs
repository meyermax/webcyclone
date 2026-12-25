//! The tab of a task with a source of the test instead of Jira and a repository (R33).

use std::sync::Mutex;

use super::{
    super::testing::{click, element, found, label, press, settle, stage_of},
    *,
};
use crate::jira::Card;

type Opened = Result<(), Message>;

struct FakeTasks {
    opening: Mutex<Option<Result<Opening, Trouble>>>,
    ordered: Mutex<Vec<Order>>,
    answers: Mutex<Vec<Opened>>,
    chosen: Mutex<Vec<(&'static str, String)>>,
    left: Mutex<Vec<String>>,
}

impl TaskSource for FakeTasks {
    fn opening(&self, key: &str) -> BoxFuture<'static, Result<Opening, Trouble>> {
        assert_eq!(key, "SHOP-12");
        let opening = self.opening.lock().unwrap().take().expect("asked once");
        Box::pin(async move { opening })
    }

    fn open(&self, order: Order) -> BoxFuture<'static, Opened> {
        self.ordered.lock().unwrap().push(order);
        let answer = self.answers.lock().unwrap().pop().unwrap_or(Ok(()));
        Box::pin(async move { answer })
    }

    fn choose(&self, list: &'static str, key: &str) {
        self.chosen.lock().unwrap().push((list, key.to_owned()));
    }

    fn leave(&self, key: &str) {
        self.left.lock().unwrap().push(key.to_owned());
    }
}

fn card() -> Card {
    Card {
        key: "SHOP-12".into(),
        title: "Pay by card".into(),
        kind: "Task".into(),
        status: "To Do".into(),
        ..Card::default()
    }
}

fn source_of(opening: Result<Opening, Trouble>, answers: Vec<Opened>) -> Arc<FakeTasks> {
    Arc::new(FakeTasks {
        opening: Mutex::new(Some(opening)),
        ordered: Mutex::default(),
        answers: Mutex::new(answers),
        chosen: Mutex::default(),
        left: Mutex::default(),
    })
}

fn opening(branch: &str) -> Opening {
    Opening {
        card: card(),
        branch: branch.into(),
        branches: vec!["main".into(), "SHOP-12".into(), "other".into()],
        current: "main".into(),
    }
}

fn argument(name: &str, value: &str) -> Argument {
    Argument::new(name, value.to_owned())
}

/// RN-116: a new branch begins from the chosen one, the issue gets the chosen state, and a refusal keeps the tab as it is.
#[test]
fn r33_rn116_a_new_branch_and_a_new_state() {
    let refusal = Message::new("tasks.failed").with("reason", "no");
    let source = source_of(Ok(opening("SHOP-12-pay")), vec![Err(refusal)]);
    let page = Rc::new(TaskPage::new(source.clone(), "SHOP-12"));
    let view: Rc<dyn NativeView> = page.clone();
    let (mut rt, host) = stage_of(view, (600., 500.), false);
    settle(&mut rt, 3);
    assert_eq!(page.title(), "SHOP-12");
    assert_eq!(label(&rt, ISSUE).as_deref(), Some("SHOP-12 Pay by card"));
    assert!(element(&rt, BRANCH).focused);
    assert_eq!(element(&rt, BRANCH).text.as_deref(), Some("SHOP-12-pay"));
    assert_eq!(label(&rt, STATUS).as_deref(), Some("A new branch is made"));
    assert_eq!(
        label(&rt, FROM_BUTTON).as_deref(),
        Some("Begins from: main")
    );
    let step = label(&rt, STEP_BUTTON).unwrap();
    assert_eq!(step, "New state of the issue: Leave as It Is");

    // The buttons are commands of the registry; the lists are about this issue.
    for button in [FROM_BUTTON, STEP_BUTTON, OPEN_BUTTON] {
        click(&mut rt, button);
    }
    assert_eq!(host.take_ran(), [CHOOSE_FROM, CHOOSE_STEP, OPEN_NOW]);
    page.run(CHOOSE_FROM, Vec::new()).unwrap();
    page.run(CHOOSE_STEP, Vec::new()).unwrap();
    let key = || "SHOP-12".to_owned();
    let chosen = [(CHOOSE_FROM, key()), (CHOOSE_STEP, key())];
    assert_eq!(*source.chosen.lock().unwrap(), chosen);

    let set = |what: &str, value: &str, title: &str| {
        let arguments = [(WHAT, what), (VALUE, value), (NAME, title)];
        let arguments = arguments.map(|(name, value)| argument(name, value));
        page.run(SET, arguments.to_vec()).unwrap();
    };
    set(FROM, "refs/remotes/origin/main", "origin/main");
    set(STEP, "21", "In Progress");
    settle(&mut rt, 3);
    let from = label(&rt, FROM_BUTTON).unwrap();
    assert_eq!(from, "Begins from: origin/main");
    assert!(label(&rt, STEP_BUTTON).unwrap().ends_with("In Progress"));
    page.run(OPEN_NOW, Vec::new()).unwrap();
    settle(&mut rt, 3);
    let order = Order {
        card: card(),
        branch: "SHOP-12-pay".into(),
        from: Some("refs/remotes/origin/main".into()),
        step: Some("21".into()),
    };
    assert_eq!(
        *source.ordered.lock().unwrap(),
        std::slice::from_ref(&order)
    );
    let refusal = label(&rt, REFUSAL);
    assert_eq!(refusal.as_deref(), Some("The task was not opened: no"));

    // Again without a step: nothing of the first try is left but what was chosen.
    set(STEP, "", "");
    page.run(OPEN_NOW, Vec::new()).unwrap();
    settle(&mut rt, 3);
    let order = Order {
        step: None,
        ..order
    };
    assert_eq!(source.ordered.lock().unwrap().last(), Some(&order));
    assert!(found(&rt, REFUSAL).is_none());
    click(&mut rt, CANCEL_BUTTON);
    assert_eq!(*source.left.lock().unwrap(), ["SHOP-12"]);
    assert!(page.run("git.commit", Vec::new()).is_err());
}

/// RN-116: a branch that is there is checked out, so it begins from nothing; Enter in the field opens the task, and without a
/// name nothing is opened.
#[test]
fn r33_rn116_a_branch_that_is_there() {
    let source = source_of(Ok(opening("SHOP-12")), Vec::new());
    let page = Rc::new(TaskPage::new(source.clone(), "SHOP-12"));
    let (mut rt, _host) = stage_of(page, (600., 500.), true);
    settle(&mut rt, 3);
    let status = |rt: &rune::Runtime<_>| label(rt, STATUS).unwrap();
    assert_eq!(status(&rt), "The branch is there: it is checked out");
    assert!(found(&rt, FROM_BUTTON).is_none());
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    let order = Order {
        card: card(),
        branch: "SHOP-12".into(),
        from: None,
        step: None,
    };
    assert_eq!(*source.ordered.lock().unwrap(), [order]);

    let source = source_of(Ok(opening("main")), Vec::new());
    let page = TaskPage::new(source.clone(), "SHOP-12");
    let (mut rt, _host) = stage_of(Rc::new(page), (600., 500.), false);
    settle(&mut rt, 3);
    assert_eq!(status(&rt), "The task is on the current branch");

    let source = source_of(Ok(opening(" ")), Vec::new());
    let page = Rc::new(TaskPage::new(source.clone(), "SHOP-12"));
    let (mut rt, host) = stage_of(page.clone(), (600., 500.), false);
    settle(&mut rt, 3);
    click(&mut rt, OPEN_BUTTON);
    page.run(OPEN_NOW, Vec::new()).unwrap();
    settle(&mut rt, 3);
    assert!(host.take_ran().is_empty(), "the button is idle");
    assert!(source.ordered.lock().unwrap().is_empty());
}

/// The server does not know the issue: the tab says so and offers nothing.
#[test]
fn r33_rn116_an_issue_that_is_not_there() {
    let source = source_of(Err(Trouble::NotFound), Vec::new());
    let page = TaskPage::new(source, "SHOP-12");
    let (mut rt, _host) = stage_of(Rc::new(page), (600., 500.), false);
    settle(&mut rt, 3);
    let words = label(&rt, REFUSAL).unwrap();
    assert!(words.starts_with("Jira has no such issue"), "{words}");
    assert!(found(&rt, OPEN_BUTTON).is_none() && found(&rt, BRANCH).is_none());
}
