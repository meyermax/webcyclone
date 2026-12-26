//! The window Push Commits (G24) with a source of the test instead of git: what it shows of a push, how the target is
//! changed, and what it sends.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use rune::{Key, Runtime};
use webcyclone_plugin_api::BoxFuture;

use super::{
    super::testing::{
        FakeHost, Stage, click, double_click, element, focus, found, is_checked, is_off,
        is_selected, label, press, rows_of, run, settle, stage_of, words_of,
    },
    *,
};
use crate::{
    branches::PushTarget,
    log::{ChangeKind, ChangedFile, LogState, ObjectId},
    push::{Goes, Order, Outgoing, Plan, Range, commands::CHOOSE_TARGET},
};

fn id(number: u8) -> ObjectId {
    ObjectId::from_bytes_or_panic(&[number; 20])
}

/// A push of `main` with two commits to `origin/main`, which has none that `main` does not.
fn plan() -> Plan {
    let commit = |number, subject: &str| Outgoing {
        id: id(number),
        subject: subject.into(),
        author: "Анна".into(),
    };
    Plan {
        repository: Some("/project".into()),
        branch: "main".into(),
        tip: id(2),
        stays: None,
        goes: Some(goes("origin", "main")),
        commits: vec![commit(2, "Second"), commit(1, "First")],
        more: false,
        oldest: Some(id(1)),
    }
}

fn goes(remote: &str, branch: &str) -> Goes {
    Goes {
        target: PushTarget {
            remote: remote.into(),
            branch: format!("refs/heads/{branch}"),
            set_upstream: false,
            shown: format!("{remote}/{branch}"),
            as_configured: false,
        },
        is_new: false,
        may_be_upstream: false,
        behind: 0,
        is_protected: false,
    }
}

struct Fake {
    plan: Mutex<Result<Plan, String>>,
    /// The readings of the plan: the branch and the target that was named.
    asked: Mutex<Vec<(String, Option<Destination>)>>,
    /// The readings wait for the news of `gate`.
    is_held: AtomicBool,
    gate: Arc<LogState>,
    opened: Mutex<Vec<(Range, String)>>,
    pushed: Mutex<Vec<Order>>,
    /// The other repositories, and the pushes of several.
    beside: Mutex<Vec<Plan>>,
    pushed_each: Mutex<Vec<Vec<Order>>>,
    /// The orders of Force Push and the keys of their windows.
    forced: Mutex<Vec<(Order, String)>>,
    closed: Mutex<Vec<String>>,
    news: Arc<LogState>,
}

impl PushSource for Fake {
    fn plan(
        &self,
        branch: &str,
        to: Option<Destination>,
    ) -> BoxFuture<'static, Result<Plan, String>> {
        self.asked.lock().unwrap().push((branch.into(), to.clone()));
        let mut plan = self.plan.lock().unwrap().clone();
        // A branch that the person named is not there yet.
        if let (Ok(plan), Some(to)) = (&mut plan, to) {
            plan.goes = Some(Goes {
                is_new: true,
                may_be_upstream: true,
                ..goes(&to.remote, &to.branch)
            });
        }
        let gate = self.is_held.load(Ordering::SeqCst);
        let gate = gate.then(|| (self.gate.clone(), self.gate.seen()));
        Box::pin(async move {
            if let Some((gate, seen)) = gate {
                gate.after(seen).await;
            }
            plan
        })
    }

    fn files(&self, range: Range) -> BoxFuture<'static, Result<Vec<ChangedFile>, String>> {
        let file = |kind, path: &str| ChangedFile {
            kind,
            path: path.into(),
            old_path: None,
        };
        let mut files = vec![file(ChangeKind::Added, "src/first.ts")];
        if range.newest == id(2) {
            files.push(file(ChangeKind::Modified, "src/shop/second.ts"));
        }
        if range.oldest == id(2) {
            files.remove(0);
        }
        Box::pin(async move { Ok(files) })
    }

    fn open_diff(&self, range: Range, file: &ChangedFile) {
        let opened = (range, file.path.clone());
        self.opened.lock().unwrap().push(opened);
    }

    fn push(&self, order: Order) {
        self.pushed.lock().unwrap().push(order);
    }

    fn beside(&self) -> BoxFuture<'static, Vec<Plan>> {
        let plans = self.beside.lock().unwrap().clone();
        Box::pin(async move { plans })
    }

    fn push_each(&self, orders: Vec<Order>) {
        self.pushed_each.lock().unwrap().push(orders);
    }

    fn push_by_force(&self, order: Order, key: &str) {
        self.forced.lock().unwrap().push((order, key.into()));
    }

    fn close(&self, key: &str) {
        self.closed.lock().unwrap().push(key.into());
    }

    fn news(&self) -> &Arc<LogState> {
        &self.news
    }
}

struct Opened {
    rt: Runtime<Stage>,
    host: Rc<FakeHost>,
    source: Arc<Fake>,
}

/// The window of a branch with a plan, once it is read.
fn opened(plan: Result<Plan, String>, branch: &str) -> Opened {
    opened_beside(plan, branch, Vec::new())
}

/// The same in a project with other repositories that have something to push.
fn opened_beside(plan: Result<Plan, String>, branch: &str, beside: Vec<Plan>) -> Opened {
    let source = Arc::new(Fake {
        plan: Mutex::new(plan),
        asked: Mutex::default(),
        is_held: AtomicBool::new(false),
        gate: LogState::new(),
        opened: Mutex::default(),
        pushed: Mutex::default(),
        beside: Mutex::new(beside),
        pushed_each: Mutex::default(),
        forced: Mutex::default(),
        closed: Mutex::default(),
        news: LogState::new(),
    });
    let view = Rc::new(PushWindow::new(source.clone(), branch));
    let (mut rt, host) = stage_of(view, (1000., 600.), false);
    settle(&mut rt, 3);
    Opened { rt, host, source }
}

impl Opened {
    /// The words of the rows of a list.
    fn rows(&self, list: &str) -> Vec<String> {
        let rows = rows_of(&self.rt, list);
        let rows = rows.iter().map(|row| words_of(&self.rt, row).join(" "));
        rows.collect()
    }

    fn status(&self) -> String {
        label(&self.rt, STATUS).unwrap_or_default()
    }

    fn type_text(&mut self, text: &str) {
        for sign in text.chars() {
            press(&mut self.rt, Key::Text(sign.to_string()));
        }
    }

    /// Changes the name of the target in its field, and Enter.
    fn name_the_target(&mut self, name: &str) {
        run(&mut self.rt, EDIT_TARGET);
        settle(&mut self.rt, 2);
        // The whole name is selected: what is typed replaces it.
        self.type_text(name);
        press(&mut self.rt, Key::Enter);
        settle(&mut self.rt, 3);
    }

    fn pushed(&self) -> Vec<Order> {
        std::mem::take(&mut *self.source.pushed.lock().unwrap())
    }
}

/// GT-164: the window says the branch and its target, lists the commits, the newest first, and the files of all of them;
/// of a commit that is selected it lists the files of that one, and opens the difference of a file.
#[test]
fn g24_gt164_the_commits_and_their_files() {
    let mut window = opened(Ok(plan()), "");
    let line = element(&window.rt, TARGET);
    assert_eq!(
        words_of(&window.rt, &line).join(" "),
        "main → origin : main"
    );
    let commits = [
        "All commits 2".to_owned(),
        format!("Second Анна  {}", "02".repeat(4)),
        format!("First Анна  {}", "01".repeat(4)),
    ];
    assert_eq!(window.rows(COMMITS), commits);
    assert!(is_selected(&window.rt, &commit_key(0)));
    assert_eq!(
        window.rows(FILES),
        ["first.ts src", "second.ts src/shop"],
        "the files of all of them"
    );
    assert_eq!(window.status(), "Commits to push: 2");

    focus(&mut window.rt, COMMITS);
    press(&mut window.rt, Key::Down);
    assert!(is_selected(&window.rt, &commit_key(1)));
    assert_eq!(window.rows(FILES), ["second.ts src/shop"]);
    press(&mut window.rt, Key::Enter);
    assert!(element(&window.rt, FILES).focused, "on to the files");
    press(&mut window.rt, Key::Enter);
    click(&mut window.rt, &commit_key(0));
    double_click(&mut window.rt, &file_key(0));
    press(&mut window.rt, Key::Down);
    run(&mut window.rt, SHOW_DIFF);
    let of = |oldest, newest, path: &str| {
        let (oldest, newest) = (id(oldest), id(newest));
        (Range { oldest, newest }, path.to_owned())
    };
    assert_eq!(
        *window.source.opened.lock().unwrap(),
        [
            of(2, 2, "src/shop/second.ts"),
            of(1, 2, "src/first.ts"),
            of(1, 2, "src/shop/second.ts"),
        ]
    );
    press(&mut window.rt, Key::Left);
    assert!(element(&window.rt, COMMITS).focused, "back to the commits");
}

/// GT-164: Push sends what the window shows and closes it; Cancel only closes it. The tab of a branch is closed by the
/// key it was opened with.
#[test]
fn g24_gt164_push_sends_what_is_shown() {
    let mut window = opened(Ok(plan()), "topic");
    let asked = window.source.asked.lock().unwrap().clone();
    assert_eq!(asked, [("topic".to_owned(), None)]);
    click(&mut window.rt, PUSH_BUTTON);
    click(&mut window.rt, CANCEL_BUTTON);
    assert_eq!(window.host.take_ran(), [PUSH_COMMITS, CANCEL]);
    assert_eq!(window.pushed(), [], "a button runs its command");
    run(&mut window.rt, PUSH_COMMITS);
    let order = Order {
        repository: Some("/project".into()),
        branch: "main".into(),
        target: goes("origin", "main").target,
        up_to: None,
    };
    assert_eq!(window.pushed(), [order]);
    assert_eq!(*window.source.closed.lock().unwrap(), ["topic"]);
    run(&mut window.rt, CANCEL);
    assert_eq!(window.pushed(), []);
    assert_eq!(*window.source.closed.lock().unwrap(), ["topic", "topic"]);
}

/// G8, GT-96: a part of a branch: the line says up to which commit, the bottom how many commits stay here, and the push
/// has the commit. Where only the configuration of git says the place, the person names a branch of the remote first.
#[test]
fn g8_gt96_a_part_of_a_branch() {
    let part = |stays| Plan {
        stays: Some(stays),
        ..plan()
    };
    let key = format!("main..{}", id(2));
    let mut window = opened(Ok(part(3)), &key);
    let line = element(&window.rt, TARGET);
    let line = words_of(&window.rt, &line).join(" ");
    assert_eq!(line, "main up to 02020202 → origin : main");
    let said = "Commits to push: 2. Later commits of the branch, which stay here: 3";
    assert_eq!(window.status(), said);
    run(&mut window.rt, PUSH_COMMITS);
    let pushed = window.pushed();
    assert_eq!((pushed.len(), pushed[0].up_to), (1, Some(id(2))));
    assert_eq!(*window.source.closed.lock().unwrap(), [key]);
    assert_eq!(opened(Ok(part(0)), "").status(), "Commits to push: 2");

    let mut there = part(3);
    (there.commits, there.oldest) = (Vec::new(), None);
    let window = opened(Ok(there), "");
    let said = "Nothing to push: origin/main has 02020202 already";
    assert_eq!(window.status(), said);
    assert!(is_off(&window.rt, PUSH_BUTTON));

    let mut configured = part(3);
    configured.goes.as_mut().unwrap().target.as_configured = true;
    let window = opened(Ok(configured), "");
    assert!(
        window
            .status()
            .starts_with("Git sends the whole branch to origin")
    );
    assert!(is_off(&window.rt, PUSH_BUTTON));
}

/// GT-164: the target is changed in place: the commits are looked for again, the branch is marked as new, and it becomes
/// the upstream only when the person says so. A name that git does not take stays in the field, and nothing is sent.
#[test]
fn g24_gt164_the_target_is_changed_in_place() {
    let mut window = opened(Ok(plan()), "");
    assert!(found(&window.rt, NEW).is_none());
    assert!(found(&window.rt, UPSTREAM).is_none(), "it is the upstream");
    window.name_the_target("a..b");
    assert_eq!(window.status(), "Git does not take this name for a branch");
    run(&mut window.rt, PUSH_COMMITS);
    assert_eq!(window.pushed(), [], "not with a name that is wrong");
    assert_eq!(window.source.asked.lock().unwrap().len(), 1);
    press(&mut window.rt, Key::Escape);
    let name = label(&window.rt, NAME);
    assert_eq!(name.as_deref(), Some("main"), "the one that was");

    window.name_the_target(" topic ");
    let to = Destination {
        remote: "origin".into(),
        branch: "topic".into(),
    };
    let asked = window.source.asked.lock().unwrap().last().cloned();
    assert_eq!(asked, Some((String::new(), Some(to))));
    assert_eq!(label(&window.rt, NAME).as_deref(), Some("topic"));
    assert_eq!(label(&window.rt, NEW).as_deref(), Some("New"));
    let is_on = |window: &Opened| is_checked(&window.rt, UPSTREAM);
    assert_eq!(is_on(&window).as_deref(), Some("unchecked"));
    click(&mut window.rt, UPSTREAM);
    assert_eq!(is_on(&window).as_deref(), Some("checked"));
    run(&mut window.rt, PUSH_COMMITS);
    let target = PushTarget {
        set_upstream: true,
        ..goes("origin", "topic").target
    };
    let branch = "main".to_owned();
    assert_eq!(
        window.pushed(),
        [Order {
            repository: Some("/project".into()),
            branch,
            target,
            up_to: None,
        }]
    );
}

/// GT-164: Push while the name is typed takes the name first, and nothing is sent until its commits are read.
#[test]
fn g24_gt164_nothing_is_sent_that_was_not_seen() {
    let mut window = opened(Ok(plan()), "");
    run(&mut window.rt, EDIT_TARGET);
    settle(&mut window.rt, 2);
    window.type_text("topic");
    window.source.is_held.store(true, Ordering::SeqCst);
    run(&mut window.rt, PUSH_COMMITS);
    settle(&mut window.rt, 2);
    assert_eq!(window.source.asked.lock().unwrap().len(), 2);
    assert!(is_off(&window.rt, PUSH_BUTTON));
    run(&mut window.rt, PUSH_COMMITS);
    assert_eq!(window.pushed(), [], "the commits are not read yet");
    window.source.gate.reload();
    settle(&mut window.rt, 3);
    assert!(!is_off(&window.rt, PUSH_BUTTON));
    run(&mut window.rt, PUSH_COMMITS);
    assert_eq!(window.pushed().len(), 1);
}

/// GT-164: a click on the remote shows the branches of the remotes; the chosen one is the target.
#[test]
fn g24_gt164_a_branch_of_another_remote_is_chosen() {
    let mut window = opened(Ok(plan()), "");
    click(&mut window.rt, REMOTE);
    click(&mut window.rt, NAME);
    assert_eq!(window.host.take_ran(), [CHOOSE_TARGET, EDIT_TARGET]);
    let arguments = vec![
        Argument::new(TO_REMOTE, "fork"),
        Argument::new(TO_BRANCH, "feature/a"),
    ];
    window.rt.state.view.run(PUSH_TO, arguments).unwrap();
    window.rt.invalidate();
    settle(&mut window.rt, 3);
    let line = element(&window.rt, TARGET);
    let words = words_of(&window.rt, &line).join(" ");
    assert!(words.starts_with("main → fork : feature/a New"), "{words}");
}

/// GT-164: the window says why nothing can be sent, and what the server will refuse; git's own target has no name to
/// change.
#[test]
fn g24_gt164_what_is_said_about_the_push() {
    let nothing = |change: &dyn Fn(&mut Goes)| {
        let mut plan = plan();
        plan.commits.clear();
        plan.oldest = None;
        change(plan.goes.as_mut().unwrap());
        plan
    };
    let nowhere = Plan {
        goes: None,
        ..nothing(&|_| {})
    };
    let mut refused = plan();
    refused.goes.as_mut().unwrap().behind = 3;
    let many = Plan {
        more: true,
        ..plan()
    };
    for (plan, said, can_push) in [
        (
            Ok(nothing(&|_| {})),
            "Nothing to push: origin/main has every commit of main",
            false,
        ),
        (
            Ok(nothing(&|goes| goes.is_new = true)),
            "The remote has all the commits: only the new branch origin/main is made",
            true,
        ),
        (
            Ok(nothing(&|goes| goes.target.as_configured = true)),
            "Where origin gets the commits is written in the configuration of git (remote.origin.push or push.default)",
            true,
        ),
        (
            Ok(nowhere),
            "There is nowhere to push: the repository has no remote. Add one with git remote add in a terminal",
            false,
        ),
        (
            Ok(refused),
            "The push will be refused: origin/main has commits that main does not (3). Update the project first",
            true,
        ),
        (Ok(many), "Commits to push: 2+", true),
        (
            Err("no such branch".to_owned()),
            "The commits to push cannot be read: no such branch",
            false,
        ),
    ] {
        let mut window = opened(plan, "");
        assert_eq!(window.status(), said);
        assert_eq!(is_off(&window.rt, PUSH_BUTTON), !can_push, "{said}");
        run(&mut window.rt, PUSH_COMMITS);
        assert_eq!(window.pushed().len(), usize::from(can_push), "{said}");
    }
    let configured = nothing(&|goes| goes.target.as_configured = true);
    let window = opened(Ok(configured), "");
    assert!(found(&window.rt, REMOTE).is_some());
    assert!(found(&window.rt, NAME).is_none(), "git finds it");
}

/// GT-164: a commit, a fetch or another branch reads the window again; the selected commit stays, or all of them are
/// selected when it is not sent any more.
#[test]
fn g24_gt164_the_window_follows_the_repository() {
    let mut window = opened(Ok(plan()), "");
    focus(&mut window.rt, COMMITS);
    press(&mut window.rt, Key::End);
    assert!(is_selected(&window.rt, &commit_key(2)));
    let change = |window: &mut Opened, change: &dyn Fn(&mut Plan)| {
        change(window.source.plan.lock().unwrap().as_mut().unwrap());
        window.source.news.repository_changed();
        settle(&mut window.rt, 3);
    };
    change(&mut window, &|plan| {
        plan.tip = id(3);
        plan.commits.insert(
            0,
            Outgoing {
                id: id(3),
                subject: "Third".into(),
                author: "Анна".into(),
            },
        );
    });
    assert_eq!(window.rows(COMMITS).len(), 4);
    assert!(is_selected(&window.rt, &commit_key(3)), "First as before");
    change(&mut window, &|plan| {
        plan.commits.truncate(1);
        plan.oldest = Some(id(3));
    });
    assert_eq!(window.rows(COMMITS).len(), 2);
    assert!(is_selected(&window.rt, &commit_key(0)));
}

/// GT-165, GT-166: the arrow beside Push has Force Push, for a branch that the remote has and that is not protected; it
/// is there also when there is no commit to push. The window stays: the person is asked first.
#[test]
fn g25_gt165_force_push_is_behind_the_arrow() {
    let available = |change: &dyn Fn(&mut Goes)| {
        let mut plan = plan();
        change(plan.goes.as_mut().unwrap());
        let mut window = opened(Ok(plan), "topic");
        click(&mut window.rt, MORE_BUTTON);
        let menu = window.host.take_menu();
        assert_eq!(menu.len(), 1);
        assert_eq!(menu[0].0, FORCE);
        run(&mut window.rt, FORCE);
        let forced = std::mem::take(&mut *window.source.forced.lock().unwrap());
        assert_eq!(forced.len(), usize::from(menu[0].1), "the command too");
        assert_eq!(window.source.closed.lock().unwrap().len(), 0);
        assert_eq!(window.pushed(), []);
        menu[0].1
    };
    assert!(available(&|_| {}));
    assert!(!available(&|goes| goes.is_protected = true));
    assert!(!available(&|goes| goes.is_new = true));
    assert!(!available(&|goes| goes.target.as_configured = true));

    let mut behind = plan();
    behind.commits.clear();
    behind.oldest = None;
    behind.goes.as_mut().unwrap().behind = 2;
    let mut window = opened(Ok(behind), "topic");
    assert!(is_off(&window.rt, PUSH_BUTTON));
    focus(&mut window.rt, MORE_BUTTON);
    press(&mut window.rt, Key::Enter);
    assert_eq!(window.host.take_ran(), [FORCE], "the keyboard has no menu");
    run(&mut window.rt, FORCE);
    let order = Order {
        repository: Some("/project".into()),
        branch: "main".into(),
        target: goes("origin", "main").target,
        up_to: None,
    };
    let forced = std::mem::take(&mut *window.source.forced.lock().unwrap());
    assert_eq!(forced, [(order, "topic".to_owned())]);
}

/// One commit on `topic` of another repository of the project.
fn library() -> Plan {
    Plan {
        repository: Some("/project/library".into()),
        branch: "topic".into(),
        tip: id(3),
        stays: None,
        goes: Some(goes("origin", "topic")),
        commits: vec![Outgoing {
            id: id(3),
            subject: "Third".into(),
            author: "Анна".into(),
        }],
        more: false,
        oldest: Some(id(3)),
    }
}

fn order_of(plan: &Plan) -> Order {
    Order {
        repository: plan.repository.clone(),
        branch: plan.branch.clone(),
        target: plan.goes.clone().unwrap().target,
        up_to: plan.up_to(),
    }
}

/// GT-179: with several repositories each has a row with its flag, its branch and its target. A press shows the commits of
/// one; Push sends the ones that have their flag in one go.
#[test]
fn g51_gt179_the_repositories_with_something_to_push() {
    let mut window = opened_beside(Ok(plan()), "", vec![library()]);
    let each = |window: &Opened| std::mem::take(&mut *window.source.pushed_each.lock().unwrap());
    assert_eq!(
        window.rows(REPOSITORIES),
        [
            "project 2 main → origin/main",
            "library 1 topic → origin/topic"
        ]
    );
    assert!(is_selected(&window.rt, &repository_key(0)));
    assert_eq!(window.rows(COMMITS)[0], "All commits 2");
    let is_on = |window: &Opened, at| is_checked(&window.rt, &repository_flag_key(at));
    assert_eq!(is_on(&window, 1).as_deref(), Some("checked"));
    run(&mut window.rt, PUSH_COMMITS);
    let (own, there) = (order_of(&plan()), order_of(&library()));
    assert_eq!(each(&window), [vec![own.clone(), there.clone()]]);
    assert_eq!(window.pushed(), [], "in one go");

    click(&mut window.rt, &repository_key(1));
    assert_eq!(
        window.rows(COMMITS),
        [
            "All commits 1".to_owned(),
            format!("Third Анна  {}", "03".repeat(4))
        ]
    );
    assert_eq!(window.rows(FILES), ["first.ts src"]);
    let both = "Commits to push: 3, repositories: 2";
    assert_eq!(window.status(), both, "of both, whichever is shown");
    let line = element(&window.rt, TARGET);
    let line = words_of(&window.rt, &line).join(" ");
    assert_eq!(line, "topic → origin/topic", "of the one that is shown");
    click(&mut window.rt, &repository_flag_key(0));
    assert_eq!(window.status(), "Commits to push: 1, repositories: 1");
    assert_eq!(is_on(&window, 0).as_deref(), Some("unchecked"));
    assert!(
        is_selected(&window.rt, &repository_key(1)),
        "it stays shown"
    );
    run(&mut window.rt, PUSH_COMMITS);
    assert_eq!(each(&window), [vec![there]]);

    focus(&mut window.rt, REPOSITORIES);
    press(&mut window.rt, Key::Text(" ".into()));
    assert_eq!(is_on(&window, 1).as_deref(), Some("unchecked"));
    run(&mut window.rt, PUSH_COMMITS);
    assert_eq!(each(&window), Vec::<Vec<Order>>::new(), "nothing is chosen");
    assert_eq!(window.status(), "Nothing is chosen to push");
    press(&mut window.rt, Key::Up);
    press(&mut window.rt, Key::Text(" ".into()));
    run(&mut window.rt, PUSH_COMMITS);
    assert_eq!(each(&window), [vec![own]]);
    press(&mut window.rt, Key::Right);
    assert!(element(&window.rt, COMMITS).focused);
    press(&mut window.rt, Key::Left);
    assert!(element(&window.rt, REPOSITORIES).focused);
}

/// GT-179: the repository of the window is on no branch: the others are pushed without it. A branch that the person chose
/// is of one repository, and so is a project with one.
#[test]
fn g51_gt179_what_has_no_list_of_repositories() {
    let detached = Err("HEAD is not on a branch".to_owned());
    let mut window = opened_beside(detached, "", vec![library()]);
    assert_eq!(
        window.rows(REPOSITORIES),
        ["library 1 topic → origin/topic"]
    );
    assert_eq!(window.rows(COMMITS)[0], "All commits 1");
    run(&mut window.rt, PUSH_COMMITS);
    let each = window.source.pushed_each.lock().unwrap().clone();
    assert_eq!(each, [vec![order_of(&library())]]);

    let of_a_branch = opened_beside(Ok(plan()), "topic", vec![library()]);
    assert!(found(&of_a_branch.rt, REPOSITORIES).is_none());
    assert!(found(&opened(Ok(plan()), "").rt, REPOSITORIES).is_none());
}

/// GT-179: the target is changed for the repository of the window: its line comes back for it.
#[test]
fn g51_gt179_the_target_is_of_the_repository_of_the_window() {
    let mut window = opened_beside(Ok(plan()), "", vec![library()]);
    click(&mut window.rt, &repository_key(1));
    window.name_the_target("other");
    assert!(is_selected(&window.rt, &repository_key(0)));
    assert_eq!(label(&window.rt, NAME).as_deref(), Some("other"));
}
