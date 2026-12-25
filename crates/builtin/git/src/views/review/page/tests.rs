//! The page of a merge request with a source of the test instead of a server (G28).

use std::sync::atomic::Ordering;

use rune::{Key, Runtime};

use super::{
    super::{
        super::testing::{
            FakeHost, Stage as Screened, click, double_click, element, focus, found, is_checked,
            is_selected, label, press, right_click, rows_of, run, settle, stage_of, words_of,
        },
        fake::{ADDRESS, Fake, logged_in, logged_out, person, review},
    },
    *,
};
use crate::{
    log::{ChangeKind, ChangedFile},
    review::{
        Place,
        commands::{LOG_IN, REQUEST},
        detail::{
            Approvals, Conversation, Detail, Entry, Merge, Note, Obstacle, Pipeline, Progress,
            ReviewCommit, ReviewFile, Reviewer, Revisions, Spot, Verdict,
        },
        model::{Person, Review, Stage},
        server::Trouble,
    },
};

struct Opened {
    rt: Runtime<Screened>,
    host: Rc<FakeHost>,
    source: Arc<Fake>,
}

fn somebody(id: u64, name: &str) -> Person {
    Person {
        id,
        ..person(&name.to_lowercase(), name)
    }
}

fn open_one() -> Detail {
    Detail {
        review: review(12, "Pay by card"),
        description: "Why: *people* ask for it".into(),
        revisions: Revisions {
            base: "b".repeat(40),
            start: "5".repeat(40),
            head: "e".repeat(40),
        },
        approvals: Some(Approvals {
            may: true,
            ..Approvals::default()
        }),
        can_merge: true,
        ..Detail::default()
    }
}

fn changed(path: &str) -> ReviewFile {
    ReviewFile {
        changed: ChangedFile {
            kind: ChangeKind::Modified,
            old_path: None,
            path: path.into(),
        },
        mark: format!("of {path}"),
    }
}

fn commit(id: &str, subject: &str) -> ReviewCommit {
    ReviewCommit {
        id: id.into(),
        parent: Some(format!("before {id}")),
        subject: subject.into(),
        author: "Petrov".into(),
        time: 1_700_000_000,
    }
}

fn opened_at(place: Place, set: impl FnOnce(&Fake)) -> Opened {
    let source = Arc::new(Fake::new(place));
    *source.detail.lock().unwrap() = Ok(open_one());
    set(&source);
    let view = Rc::new(ReviewPage::new(source.clone(), "12"));
    let (mut rt, host) = stage_of(view, (900., 700.), false);
    settle(&mut rt, 4);
    Opened { rt, host, source }
}

fn opened(set: impl FnOnce(&Fake)) -> Opened {
    opened_at(logged_in(), set)
}

fn detail_of(set: impl FnOnce(&mut Detail)) -> Opened {
    let mut detail = open_one();
    set(&mut detail);
    opened(|source| *source.detail.lock().unwrap() = Ok(detail))
}

impl Opened {
    fn files(&self) -> Vec<String> {
        let rows = rows_of(&self.rt, FILES);
        let rows = rows.iter().map(|row| words_of(&self.rt, row).join(" "));
        rows.collect()
    }

    fn has(&self, command: &str) -> bool {
        found(&self.rt, &button_key(command)).is_some()
    }

    fn acts(&self) -> Vec<Act> {
        std::mem::take(&mut *self.source.acts.lock().unwrap())
    }

    fn diffs(&self) -> Vec<(String, Vec<String>, usize)> {
        std::mem::take(&mut *self.source.diffs.lock().unwrap())
    }

    fn run_with(&mut self, command: &str, name: &str, value: &str) {
        let args = vec![Argument::new(name, value.to_owned())];
        self.rt.state.view.run(command, args).unwrap();
        self.rt.invalidate();
        settle(&mut self.rt, 3);
    }

    fn words(&self, key: &str) -> String {
        words_of(&self.rt, &element(&self.rt, key)).join(" | ")
    }

    /// All that the page shows.
    fn all(&self) -> String {
        self.words(draw::ROOT)
    }
}

/// GT-183: the title, the branches, the author; the tab has the number and the title; to look at a review is to open it.
#[test]
fn g28_gt183_the_head_says_what_it_is() {
    let window = opened(|_| {});
    let head = window.words("git-review-head");
    for words in [
        "Pay by card",
        "!12",
        "Open",
        "Пётр Петров",
        "feature-12 → main",
    ] {
        assert!(head.contains(words), "{words}: {head}");
    }
    assert_eq!(window.rt.state.view.title(), "!12 Pay by card");
    let looked_at = window.source.opened.lock().unwrap().clone();
    assert_eq!(looked_at, [(12, 1_700_000_000)]);

    let long = detail_of(|detail| detail.review.title = "д".repeat(60));
    let title = long.rt.state.view.title();
    assert_eq!(title, format!("!12 {}…", "д".repeat(40)));
    let states = [
        (Stage::Open, true, "Draft"),
        (Stage::Merged, false, "Merged"),
        (Stage::Closed, false, "Closed"),
    ];
    for (stage, is_draft, words) in states {
        let window = detail_of(|detail| {
            (detail.review.stage, detail.review.is_draft) = (stage, is_draft);
        });
        assert_eq!(label(&window.rt, STATE).as_deref(), Some(words));
    }
}

/// GT-183: the files are a tree; Enter and a double click open the difference between the two commits, which goes through
/// the files in the order of the tree, and the file is viewed then.
#[test]
fn g28_gt183_the_files_and_their_differences() {
    let files = [
        "README.md",
        "src/pay/card.ts",
        "src/pay/cash.ts",
        "src/app.ts",
    ];
    let mut window = opened(|source| *source.files.lock().unwrap() = files.map(changed).into());
    assert_eq!(
        window.files(),
        [
            "src 3",
            "pay 2",
            "card.ts",
            "cash.ts",
            "app.ts",
            "README.md"
        ]
    );
    assert_eq!(label(&window.rt, files_tab()).as_deref(), Some("Files 4"));
    assert!(window.all().contains("Viewed: 0 of 4"));
    // The first file is selected, not its folder.
    assert!(is_selected(&window.rt, &file_key(2)));
    focus(&mut window.rt, FILES);
    press(&mut window.rt, Key::Down);
    press(&mut window.rt, Key::Enter);
    let between = format!("{}..{}", "b".repeat(40), "e".repeat(40));
    let order = [
        "src/pay/card.ts",
        "src/pay/cash.ts",
        "src/app.ts",
        "README.md",
    ];
    let order: Vec<String> = order.map(str::to_owned).into();
    assert_eq!(window.diffs(), [(between.clone(), order.clone(), 1)]);
    assert!(window.all().contains("Viewed: 1 of 4"));
    double_click(&mut window.rt, &file_key(5));
    assert_eq!(window.diffs(), [(between, order, 3)]);

    // A folder closes and opens by its arrow, Left and Right; Left on a file goes to its folder.
    click(&mut window.rt, &format!("{}-arrow", file_key(1)));
    assert_eq!(window.files(), ["src 3", "pay 2", "app.ts", "README.md"]);
    press(&mut window.rt, Key::Right);
    assert_eq!(window.files().len(), 6);
    press(&mut window.rt, Key::Down);
    press(&mut window.rt, Key::Left);
    assert!(is_selected(&window.rt, &file_key(1)));
    press(&mut window.rt, Key::Left);
    assert_eq!(window.files().len(), 4);
    assert!(window.diffs().is_empty());
}

/// GT-183: a mark says what the person has viewed: of a file, of all the files of a folder; a file that changed again is
/// not viewed.
#[test]
fn g28_gt183_the_marks_of_the_viewed_files() {
    let files = ["src/a.ts", "src/b.ts", "z.ts"];
    let mut window = opened(|source| *source.files.lock().unwrap() = files.map(changed).into());
    let mark = |window: &Opened, row| is_checked(&window.rt, &viewed_key(row)).unwrap();
    click(&mut window.rt, &viewed_key(1));
    assert_eq!(mark(&window, 1), "checked");
    assert_eq!(mark(&window, 0), "mixed", "one of the two");
    assert!(is_selected(&window.rt, &file_key(1)));
    assert!(element(&window.rt, FILES).focused);
    // Space is the command: on a folder it marks all of it.
    click(&mut window.rt, &file_key(0));
    run(&mut window.rt, TOGGLE_VIEWED);
    let marks: Vec<String> = (0..4).map(|row| mark(&window, row)).collect();
    assert_eq!(marks, ["checked", "checked", "checked", "unchecked"]);
    run(&mut window.rt, TOGGLE_VIEWED);
    assert_eq!(mark(&window, 2), "unchecked");
    right_click(&mut window.rt, &file_key(3));
    assert_eq!(window.host.take_menu(), [(TOGGLE_VIEWED.to_owned(), true)]);
    run(&mut window.rt, TOGGLE_VIEWED);
    assert_eq!(mark(&window, 3), "checked");

    window.source.files.lock().unwrap()[2].mark = "of another change".into();
    run(&mut window.rt, REFRESH);
    settle(&mut window.rt, 3);
    assert_eq!(mark(&window, 3), "unchecked");
}

/// GT-183: the changes of all the commits or of one of them, whose difference is with its parent.
#[test]
fn g28_gt183_the_changes_of_one_commit() {
    let mut window = opened(|source| {
        *source.files.lock().unwrap() = ["a.ts", "b.ts"].map(changed).into();
        *source.commits.lock().unwrap() = vec![commit("c2", "The sum"), commit("c1", "The card")];
        *source.of_a_commit.lock().unwrap() = vec![("c1".into(), vec![changed("b.ts")])];
    });
    let shown = |window: &Opened| label(&window.rt, &button_key(CHOOSE_COMMIT)).unwrap();
    assert_eq!(shown(&window), "Changes of: All Commits");
    click(&mut window.rt, &button_key(CHOOSE_COMMIT));
    assert_eq!(window.host.take_ran(), [CHOOSE_COMMIT]);
    run(&mut window.rt, CHOOSE_COMMIT);
    let offered = window.source.state.offered().commits;
    let offered: Vec<&str> = offered.iter().map(|commit| commit.id.as_str()).collect();
    assert_eq!(offered, ["c2", "c1"]);

    window.run_with(SHOW_COMMIT, COMMIT, "c1");
    assert_eq!(shown(&window), "Changes of: The card");
    assert_eq!(window.files(), ["b.ts"]);
    press(&mut window.rt, Key::Enter);
    let own = ("before c1..c1".to_owned(), vec!["b.ts".to_owned()], 0);
    assert_eq!(window.diffs(), [own]);
    window.run_with(SHOW_COMMIT, COMMIT, "");
    assert_eq!(window.files(), ["a.ts", "b.ts"]);
}

/// GT-183: the timeline has the description, the events and the conversations with their places and answers.
#[test]
fn g28_gt183_the_timeline() {
    let note = |id, author: &str, body: &str| Note {
        id,
        author: somebody(id, author),
        body: body.into(),
        created: 1_700_000_000,
        is_edited: id == 2,
    };
    let spot = Spot {
        path: "src/pay.ts".into(),
        old_path: "src/pay.ts".into(),
        old_line: None,
        new_line: Some(11),
        revisions: Revisions::default(),
    };
    let entries = vec![
        Entry::Event {
            by: somebody(1, "Ann"),
            what: "added 2 commits".into(),
            time: 1,
        },
        Entry::Conversation(Conversation {
            id: "d".into(),
            notes: vec![
                note(1, "Ann", "Why not a sum?"),
                note(2, "Bob", "It is one."),
            ],
            spot: Some(spot),
            is_resolved: Some(false),
        }),
        Entry::Stage {
            by: somebody(2, "Bob"),
            stage: Stage::Closed,
            time: 3,
        },
    ];
    let mut window = opened(|source| *source.timeline.lock().unwrap() = entries);
    assert!(found(&window.rt, TIMELINE).is_none());
    click(&mut window.rt, timeline_tab());
    assert!(element(&window.rt, TIMELINE).focused);
    let said = window.words(TIMELINE);
    let order = [
        "Why: *people* ask for it",
        "Ann added 2 commits",
        "src/pay.ts:12",
        "Unresolved",
        "Why not a sum?",
        "Bob",
        "edited",
        "It is one.",
        "Bob closed it",
    ];
    let mut from = 0;
    for words in order {
        let at = said[from..].find(words);
        from += at.unwrap_or_else(|| panic!("{words} after {from}: {said}"));
    }
    click(&mut window.rt, files_tab());
    assert!(element(&window.rt, FILES).focused);
    assert!(found(&window.rt, TIMELINE).is_none());
}

/// Only the last entries of a long timeline are laid out by themselves.
#[test]
fn g28_gt183_a_long_timeline_begins_with_its_last_entries() {
    let entries = (0..150).map(|number| Entry::Event {
        by: somebody(1, "Ann"),
        what: format!("event {number};"),
        time: number,
    });
    let entries: Vec<Entry> = entries.collect();
    let mut window = opened(|source| *source.timeline.lock().unwrap() = entries);
    click(&mut window.rt, timeline_tab());
    let has = |window: &Opened, at: usize| found(&window.rt, &format!("git-review-entry-{at}"));
    assert!(has(&window, 49).is_none() && has(&window, 50).is_some());
    assert_eq!(
        label(&window.rt, EARLIER).as_deref(),
        Some("Show earlier: 50")
    );
    click(&mut window.rt, EARLIER);
    assert!(has(&window, 0).is_some() && found(&window.rt, EARLIER).is_none());
}

/// GT-184: what the pipeline says with its page in the browser, and every reason why it cannot be merged.
#[test]
fn g28_gt184_the_checks_and_the_reasons() {
    let mut window = detail_of(|detail| {
        detail.can_merge = false;
        detail.pipeline = Some(Pipeline {
            progress: Progress::Failed,
            address: format!("{ADDRESS}/pipelines/5"),
        });
        detail.obstacles = vec![
            Obstacle::Conflicts,
            Obstacle::Conversations,
            Obstacle::Approvals(2),
            Obstacle::Other("jira missing".into()),
        ];
    });
    let head = window.words("git-review-head");
    for words in [
        "Pipeline failed",
        "Conflicts with the target branch",
        "Unresolved conversations",
        "Approvals needed: 2",
        "Not ready to merge: jira missing",
    ] {
        assert!(head.contains(words), "{words}: {head}");
    }
    assert!(!head.contains("Ready to merge"));
    assert!(!window.has(MERGE));
    click(&mut window.rt, &button_key(OPEN_PIPELINE));
    assert_eq!(window.host.take_ran(), [OPEN_PIPELINE]);
    run(&mut window.rt, OPEN_PIPELINE);
    let address = window.source.state.take_the_page();
    assert_eq!(address, Some(format!("{ADDRESS}/pipelines/5")));
    click(&mut window.rt, &button_key(RESOLVE));
    assert_eq!(window.host.take_ran(), [RESOLVE]);
    run(&mut window.rt, RESOLVE);
    let selected = window.source.state.selected().unwrap();
    assert_eq!((selected.number, &*selected.target), (12, "main"));

    // The branch of a fork is not one that the person pushes to.
    let fork = detail_of(|detail| {
        detail.review.is_of_a_fork = true;
        detail.obstacles = vec![Obstacle::Conflicts];
    });
    assert!(!fork.has(RESOLVE));
    let ready = opened(|_| {});
    assert!(ready.words("git-review-head").contains("Ready to merge"));
}

/// GT-184, GT-187: who reviews it and what they said; one who said something is asked to look again.
#[test]
fn g28_gt187_the_reviewers() {
    let mut window = detail_of(|detail| {
        let one = |id, name, verdict| Reviewer {
            person: somebody(id, name),
            verdict,
        };
        detail.reviewers = vec![
            one(1, "Ann", Verdict::Approved),
            one(2, "Bob", Verdict::Waits),
        ];
        let by = vec![somebody(1, "Ann"), somebody(3, "Eve")];
        detail.approvals = Some(Approvals {
            by,
            ..Approvals::default()
        });
    });
    let of = |window: &Opened, id| label(&window.rt, &reviewer_key(id)).unwrap();
    assert_eq!(of(&window, 1), "Ann: approved");
    assert_eq!(of(&window, 2), "Bob: did not review yet");
    assert_eq!(of(&window, 3), "Eve: approved", "without being asked");
    let again = |id| format!("{}-again", reviewer_key(id));
    assert!(found(&window.rt, &again(2)).is_none());
    assert!(found(&window.rt, &again(3)).is_none());
    click(&mut window.rt, &again(1));
    assert_eq!(window.acts(), [Act::AskAgain(1)]);

    click(&mut window.rt, &button_key(REVIEW_MYSELF));
    assert_eq!(window.host.take_ran(), [REVIEW_MYSELF]);
    run(&mut window.rt, REVIEW_MYSELF);
    assert_eq!(window.acts(), [Act::Reviewers(vec![1, 2, 7])]);
    settle(&mut window.rt, 3);
    window.run_with(TOGGLE_REVIEWER, PERSON, "2");
    assert_eq!(window.acts(), [Act::Reviewers(vec![1])]);
    window.run_with(ASK_AGAIN, PERSON, "2");
    assert!(window.acts().is_empty(), "who said nothing has the request");
    click(&mut window.rt, &button_key(REQUEST));
    assert_eq!(window.host.take_ran(), [REQUEST]);
    run(&mut window.rt, REQUEST);
    assert_eq!(window.source.state.offered().reviewers.len(), 2);

    // Nobody reviews what they made.
    let own = detail_of(|detail| detail.review.author = person("ivanova", "Анна Иванова"));
    assert!(own.has(REQUEST) && !own.has(REVIEW_MYSELF));
}

/// GT-187: the approval is of the last commit that the person saw, and is taken back.
#[test]
fn g28_gt187_the_approval() {
    let mut window = opened(|_| {});
    assert!(window.has(APPROVE) && !window.has(TAKE_APPROVAL_BACK));
    run(&mut window.rt, TAKE_APPROVAL_BACK);
    assert!(window.acts().is_empty(), "there is none");
    click(&mut window.rt, &button_key(APPROVE));
    assert_eq!(window.host.take_ran(), [APPROVE]);
    let mut approved = open_one();
    approved.approvals = Some(Approvals {
        is_mine: true,
        may: false,
        ..Approvals::default()
    });
    *window.source.detail.lock().unwrap() = Ok(approved);
    run(&mut window.rt, APPROVE);
    let head = "e".repeat(40);
    assert_eq!(window.acts(), [Act::Approve { head }]);
    settle(&mut window.rt, 4);
    // It is read again by itself.
    assert!(window.has(TAKE_APPROVAL_BACK) && !window.has(APPROVE));
    run(&mut window.rt, TAKE_APPROVAL_BACK);
    assert_eq!(window.acts(), [Act::TakeApprovalBack]);
}

/// GT-188: Merge… asks for the message, the squash and the branch first; the server hears of the commit that was seen.
#[test]
fn g28_gt188_the_merge() {
    let mut window = detail_of(|detail| detail.removes_source = true);
    click(&mut window.rt, &button_key(MERGE));
    assert_eq!(window.host.take_ran(), [MERGE]);
    run(&mut window.rt, MERGE);
    assert!(window.acts().is_empty(), "nothing before the button");
    assert!(element(&window.rt, MESSAGE).focused);
    let is = |window: &Opened, key| is_checked(&window.rt, key).unwrap();
    assert_eq!(is(&window, SQUASH), "unchecked");
    assert_eq!(is(&window, REMOVE_SOURCE), "checked", "as the author wants");
    assert_eq!(label(&window.rt, MERGE_NOW).as_deref(), Some("Merge"));
    press(&mut window.rt, Key::Escape);
    assert!(found(&window.rt, MERGE_NOW).is_none());

    run(&mut window.rt, MERGE);
    click(&mut window.rt, SQUASH);
    click(&mut window.rt, REMOVE_SOURCE);
    assert_eq!(
        label(&window.rt, MERGE_NOW).as_deref(),
        Some("Squash and Merge")
    );
    *window.source.refusal.lock().unwrap() = Some(Trouble::Refused {
        status: 409,
        words: "SHA does not match".into(),
    });
    click(&mut window.rt, MERGE_NOW);
    settle(&mut window.rt, 3);
    let merge = Merge {
        head: "e".repeat(40),
        message: None,
        squash: true,
        removes_source: false,
    };
    assert_eq!(window.acts(), [Act::Merge(merge)]);
    // The fields stay as they were with the reason, and go with the merge.
    let why = label(&window.rt, REFUSAL).unwrap();
    assert!(why.contains("SHA does not match"), "{why}");
    assert_eq!(is(&window, SQUASH), "checked");
    click(&mut window.rt, MERGE_NOW);
    settle(&mut window.rt, 3);
    assert_eq!(window.acts().len(), 1);
    assert!(found(&window.rt, MERGE_NOW).is_none());
    assert!(found(&window.rt, REFUSAL).is_none());
}

/// GT-188: only what can be done now is offered, and the commands do nothing else.
#[test]
fn g28_gt188_what_can_be_done_now() {
    let acts = |window: &mut Opened| -> Vec<Act> {
        let mut done = Vec::new();
        for command in [REBASE, CLOSE, REOPEN, POST, MERGE] {
            run(&mut window.rt, command);
            settle(&mut window.rt, 3);
            done.extend(window.acts());
        }
        done
    };
    let mut draft = detail_of(|detail| {
        detail.can_merge = false;
        detail.review.is_draft = true;
        detail.obstacles = vec![Obstacle::Draft, Obstacle::NeedsRebase(3)];
    });
    let title = "Pay by card".to_owned();
    assert!(draft.has(REBASE) && draft.has(CLOSE) && draft.has(POST));
    assert!(!draft.has(REOPEN) && !draft.has(MERGE));
    let head = draft.words("git-review-head");
    assert!(head.contains("Needs a rebase, commits behind: 3"), "{head}");
    let done = acts(&mut draft);
    assert_eq!(done, [Act::Rebase, Act::Close, Act::Post { title }]);
    assert!(found(&draft.rt, MERGE_NOW).is_none());

    let mut closed = detail_of(|detail| {
        (detail.review.stage, detail.can_merge) = (Stage::Closed, false);
    });
    assert!(closed.has(REOPEN) && !closed.has(CLOSE) && !closed.has(APPROVE));
    assert_eq!(acts(&mut closed), [Act::Reopen]);
    let mut merged = detail_of(|detail| {
        (detail.review.stage, detail.can_merge) = (Stage::Merged, false);
    });
    assert!(!merged.has(REOPEN) && !merged.has(CLOSE));
    assert!(acts(&mut merged).is_empty());
    assert!(merged.has(CHECKOUT) && merged.has(SHOW_IN_LOG));
}

/// While the server is at one thing, no other one is asked for.
#[test]
fn g28_gt188_one_thing_after_another() {
    let mut window = opened(|_| {});
    window.source.is_held.store(true, Ordering::SeqCst);
    run(&mut window.rt, CLOSE);
    assert_eq!(window.acts(), [Act::Close]);
    assert_eq!(
        label(&window.rt, STATUS).as_deref(),
        Some("The server is at it…")
    );
    assert!(!window.has(CLOSE) && window.has(CHECKOUT));
    run(&mut window.rt, APPROVE);
    assert!(window.acts().is_empty());
}

/// GT-184: the state is asked for again while the checks run, and only then; what cannot be read leaves what there is.
#[test]
fn g28_gt184_the_state_is_followed_while_the_checks_run() {
    let running = |progress| {
        let mut detail = open_one();
        detail.pipeline = Some(Pipeline {
            progress,
            address: String::new(),
        });
        detail
    };
    let mut window = opened(|source| {
        *source.detail.lock().unwrap() = Ok(running(Progress::Running));
    });
    assert!(window.all().contains("Pipeline is running"));
    assert!(!window.has(OPEN_PIPELINE), "there is no page to open");
    *window.source.detail.lock().unwrap() = Ok(running(Progress::Passed));
    window.rt.frame(20.);
    settle(&mut window.rt, 3);
    assert!(window.all().contains("Pipeline is running"), "not so soon");
    window.rt.frame(15.);
    settle(&mut window.rt, 3);
    assert!(window.all().contains("Pipeline passed"));
    let looked_at = window.source.opened.lock().unwrap().len();
    window.rt.frame(60.);
    settle(&mut window.rt, 3);
    assert_eq!(window.source.opened.lock().unwrap().len(), looked_at);

    *window.source.detail.lock().unwrap() = Err(Trouble::NoConnection("no route".into()));
    run(&mut window.rt, REFRESH);
    settle(&mut window.rt, 3);
    assert!(window.all().contains("Pay by card"));
    assert!(label(&window.rt, REFUSAL).unwrap().contains("no route"));
}

/// Without an account the page leads to the login, and it is read once there is one.
#[test]
fn g28_gt181_the_page_without_an_account() {
    let mut window = opened_at(logged_out(), |_| {});
    let words = "Log in to the server of the project to see its merge requests";
    assert_eq!(label(&window.rt, STATUS).as_deref(), Some(words));
    click(&mut window.rt, &button_key(LOG_IN));
    assert_eq!(window.host.take_ran(), [LOG_IN]);
    *window.source.place.lock().unwrap() = Ok(logged_in());
    window.source.state.place_changed();
    settle(&mut window.rt, 4);
    assert!(window.all().contains("Pay by card"));

    let gone = opened(|source| *source.detail.lock().unwrap() = Err(Trouble::NotFound));
    let why = label(&gone.rt, STATUS).unwrap();
    assert!(why.starts_with("The server has no such project"), "{why}");
    assert!(gone.has(REFRESH));
}

#[test]
fn g28_gt190_the_commands_are_about_the_page_in_front() {
    let mut window = detail_of(|detail| {
        detail.review = Review {
            is_of_a_fork: true,
            ..review(12, "Pay by card")
        };
    });
    for command in [BROWSE, COPY_ADDRESS, CHECKOUT, SHOW_IN_LOG] {
        window.source.state.select(None);
        click(&mut window.rt, &button_key(command));
        assert_eq!(window.host.take_ran(), [command]);
        run(&mut window.rt, command);
        let selected = window.source.state.selected().unwrap();
        assert_eq!((selected.number, selected.is_of_a_fork), (12, true));
        assert_eq!(selected.source, "feature-12");
    }
}
