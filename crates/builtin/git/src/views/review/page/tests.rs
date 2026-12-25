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
    jira::Card,
    log::{ChangeKind, ChangedFile},
    review::{
        Place,
        commands::{LOG_IN, REQUEST},
        detail::{
            Approvals, Conversation, Detail, Entry, Merge, Note, NoteId, Obstacle, Pipeline,
            Progress, Reaction, ReviewCommit, ReviewFile, Reviewer, Revisions, Spot, Verdict,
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
        is_draft: false,
        reactions: Vec::new(),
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
    assert_eq!(window.acts(), [Act::AskAgain(somebody(1, "Ann"))]);

    click(&mut window.rt, &button_key(REVIEW_MYSELF));
    assert_eq!(window.host.take_ran(), [REVIEW_MYSELF]);
    run(&mut window.rt, REVIEW_MYSELF);
    let ids = |window: &Opened| match &window.acts()[..] {
        [Act::Reviewers(people)] => people.iter().map(|one| one.id).collect::<Vec<u64>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(ids(&window), [1, 2, 7]);
    settle(&mut window.rt, 3);
    window.run_with(TOGGLE_REVIEWER, PERSON, "2");
    assert_eq!(ids(&window), [1]);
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
        may_take_back: true,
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

// The conversations (G29).

fn note(id: u64, author: Person, body: &str) -> Note {
    Note {
        id,
        author,
        body: body.into(),
        created: 1_700_000_000,
        is_edited: false,
        is_draft: false,
        reactions: Vec::new(),
    }
}

fn conversation(id: &str, notes: Vec<Note>, is_resolved: Option<bool>) -> Entry {
    Entry::Conversation(Conversation {
        id: id.into(),
        notes,
        spot: None,
        is_resolved,
    })
}

/// The timeline with these entries, in front.
fn talking(entries: Vec<Entry>) -> Opened {
    let mut window = opened(|source| {
        *source.timeline.lock().unwrap() = entries;
        *source.people.lock().unwrap() = vec![somebody(1, "Ann"), somebody(2, "Bob")];
    });
    click(&mut window.rt, timeline_tab());
    window
}

impl Opened {
    fn type_text(&mut self, text: &str) {
        for sign in text.chars() {
            press(&mut self.rt, Key::Text(sign.to_string()));
        }
    }

    fn says(&self) -> Vec<Say> {
        let acts = self.acts().into_iter();
        let says = acts.map(|act| match act {
            Act::Say(say) => say,
            other => panic!("{other:?}"),
        });
        says.collect()
    }
}

/// GT-185: a comment about the whole review and an answer, at once or as a draft; the field goes once it is said.
#[test]
fn g29_gt185_a_comment_an_answer_and_a_draft() {
    let said = conversation("d1", vec![note(1, somebody(1, "Ann"), "Why?")], Some(false));
    let mut window = talking(vec![said]);
    click(&mut window.rt, ADD);
    assert_eq!(window.host.take_ran(), [WRITE]);
    run(&mut window.rt, WRITE);
    assert!(element(&window.rt, COMMENT).focused);
    click(&mut window.rt, SAY);
    assert!(window.acts().is_empty(), "nothing is written");
    assert!(element(&window.rt, COMMENT).focused, "it waits for words");
    window.type_text("Good");
    click(&mut window.rt, SAY);
    settle(&mut window.rt, 3);
    let new = Say::New {
        spot: None,
        body: "Good".into(),
        is_draft: false,
    };
    assert_eq!(window.says(), [new]);
    assert!(found(&window.rt, COMMENT).is_none());
    assert!(element(&window.rt, TIMELINE).focused, "the keys go on");

    click(&mut window.rt, &answer_key("d1"));
    assert!(element(&window.rt, COMMENT).focused);
    let field = element(&window.rt, COMMENT).text.unwrap_or_default();
    assert_eq!(field, "", "not what was said before");
    window.type_text("So");
    // The server refuses: what is written stays.
    *window.source.refusal.lock().unwrap() = Some(Trouble::Forbidden("locked".into()));
    click(&mut window.rt, SAY_LATER);
    settle(&mut window.rt, 3);
    assert!(label(&window.rt, REFUSAL).unwrap().contains("locked"));
    assert_eq!(element(&window.rt, COMMENT).text.as_deref(), Some("So"));
    let answer = Say::Answer {
        conversation: "d1".into(),
        body: "So".into(),
        is_draft: true,
    };
    assert_eq!(window.says(), [answer]);
    assert!(
        element(&window.rt, COMMENT).focused,
        "to be changed and said again"
    );
    press(&mut window.rt, Key::Escape);
    assert!(found(&window.rt, COMMENT).is_none());
    assert!(element(&window.rt, TIMELINE).focused);
}

/// GT-185: the server is slow: what the person writes before it answers stays, and so do the fields of the merge.
#[test]
fn g29_gt185_an_answer_takes_only_what_was_said() {
    let said = conversation("d1", vec![note(1, somebody(1, "Ann"), "Why?")], Some(false));
    let mut window = talking(vec![said]);
    click(&mut window.rt, ADD);
    run(&mut window.rt, WRITE);
    window.type_text("Good");
    window.source.is_held.store(true, Ordering::SeqCst);
    click(&mut window.rt, SAY);
    settle(&mut window.rt, 3);
    assert_eq!(window.says().len(), 1);
    click(&mut window.rt, &answer_key("d1"));
    settle(&mut window.rt, 60);
    window.type_text("So");
    window.source.is_held.store(false, Ordering::SeqCst);
    window.source.gate.repository_changed();
    settle(&mut window.rt, 60);
    assert_eq!(element(&window.rt, COMMENT).text.as_deref(), Some("So"));

    // The same field with more in it.
    window.source.is_held.store(true, Ordering::SeqCst);
    click(&mut window.rt, SAY);
    settle(&mut window.rt, 3);
    window.type_text("!");
    window.source.is_held.store(false, Ordering::SeqCst);
    window.source.gate.repository_changed();
    settle(&mut window.rt, 60);
    assert_eq!(element(&window.rt, COMMENT).text.as_deref(), Some("So!"));
    assert_eq!(window.says().len(), 1);

    run(&mut window.rt, MERGE);
    settle(&mut window.rt, 60);
    assert!(found(&window.rt, MESSAGE).is_some());
    click(&mut window.rt, SAY);
    settle(&mut window.rt, 60);
    assert_eq!(window.says().len(), 1);
    assert!(found(&window.rt, COMMENT).is_none(), "it is said");
    let merge = found(&window.rt, MESSAGE);
    assert!(merge.is_some(), "the merge waits for the person");
}

/// GT-185: the person edits and deletes their own notes only; a deletion is asked for twice.
#[test]
fn g29_gt185_the_notes_of_the_person() {
    let me = person("ivanova", "Анна Иванова");
    let notes = vec![note(1, somebody(1, "Ann"), "Why?"), note(2, me, "So")];
    let mut window = talking(vec![conversation("d1", notes, None)]);
    assert!(found(&window.rt, &edit_key(1)).is_none());
    assert!(found(&window.rt, &delete_key(1)).is_none());
    assert!(found(&window.rt, &resolve_key("d1")).is_none());
    click(&mut window.rt, &edit_key(2));
    // What stood under the note moves down to give the field its place: a person does not press before that.
    settle(&mut window.rt, 60);
    assert_eq!(element(&window.rt, COMMENT).text.as_deref(), Some("So"));
    assert!(found(&window.rt, SAY_LATER).is_none(), "it is said already");
    window.type_text("!");
    click(&mut window.rt, SAY);
    settle(&mut window.rt, 3);
    let own = NoteId::Said {
        conversation: "d1".into(),
        note: 2,
    };
    let says = window.says();
    let [Say::Edit { note, body }] = &says[..] else {
        let rects = [COMMENT, SAY, TIMELINE].map(|key| found(&window.rt, key).map(|one| one.rect));
        panic!("{says:?} {rects:?} {}", window.words(TIMELINE));
    };
    assert_eq!(*note, own);
    assert!(body.contains('!') && body.contains("So"), "{body}");

    click(&mut window.rt, &delete_key(2));
    assert!(window.acts().is_empty(), "not at the first press");
    let title = label(&window.rt, &delete_key(2));
    assert_eq!(title.as_deref(), Some("Delete for Good"));
    click(&mut window.rt, &delete_key(2));
    assert_eq!(window.says(), [Say::Delete(own)]);
}

/// GT-185: a conversation is resolved and opened again; what waits for an answer is shown alone, or nothing is.
#[test]
fn g29_gt185_the_resolved_conversations() {
    let ann = || somebody(1, "Ann");
    let entries = vec![
        Entry::Event {
            by: ann(),
            what: "added 1 commit".into(),
            time: 1,
        },
        conversation("d1", vec![note(1, ann(), "Why?")], Some(false)),
        conversation("d2", vec![note(2, ann(), "When?")], Some(true)),
    ];
    let mut window = talking(entries);
    click(&mut window.rt, &resolve_key("d1"));
    let resolve = |conversation: &str, is_resolved| Say::Resolve {
        conversation: conversation.into(),
        is_resolved,
    };
    assert_eq!(window.says(), [resolve("d1", true)]);
    settle(&mut window.rt, 3);
    click(&mut window.rt, &resolve_key("d2"));
    assert_eq!(window.says(), [resolve("d2", false)]);
    settle(&mut window.rt, 3);

    let has = |window: &Opened| {
        let said = window.words(TIMELINE);
        ["added 1 commit", "Why?", "When?"].map(|words| said.contains(words))
    };
    assert_eq!(has(&window), [true, true, true]);
    let shown = |shows| shows_key(shows);
    assert_eq!(
        is_checked(&window.rt, &shown(Shows::All)).as_deref(),
        Some("checked")
    );
    click(&mut window.rt, &shown(Shows::Unresolved));
    assert_eq!(has(&window), [false, true, false]);
    click(&mut window.rt, &shown(Shows::Nothing));
    assert_eq!(has(&window), [true, false, false]);
}

/// GT-185: the drafts are the person's own until they are sent together.
#[test]
fn g29_gt185_the_drafts_are_sent_together() {
    let draft = |id| Note {
        is_draft: true,
        ..note(id, Person::default(), "Later")
    };
    let entries = vec![
        conversation(
            "d1",
            vec![note(1, somebody(1, "Ann"), "Why?"), draft(5)],
            Some(true),
        ),
        conversation("draft-6", vec![draft(6)], None),
    ];
    let mut window = talking(entries);
    let said = window.words(&note_key(5));
    assert!(
        said.contains("Анна Иванова") && said.contains("Draft"),
        "{said}"
    );
    assert!(found(&window.rt, &answer_key("draft-6")).is_none());
    click(&mut window.rt, &shows_key(Shows::Unresolved));
    assert!(found(&window.rt, &note_key(5)).is_some(), "it waits too");
    let send = button_key(SEND_DRAFTS);
    assert_eq!(label(&window.rt, &send).as_deref(), Some("Send drafts: 2"));
    click(&mut window.rt, &send);
    assert_eq!(window.host.take_ran(), [SEND_DRAFTS]);
    run(&mut window.rt, SEND_DRAFTS);
    assert_eq!(window.says(), [Say::SendDrafts]);

    let mut quiet = talking(Vec::new());
    assert!(found(&quiet.rt, &send).is_none());
    run(&mut quiet.rt, SEND_DRAFTS);
    assert!(quiet.acts().is_empty(), "there is nothing to send");
}

/// GT-185: a reaction says who left it; a press leaves the same one or takes one's own back.
#[test]
fn g29_gt185_the_reactions() {
    let me = person("ivanova", "Анна Иванова");
    let reaction = |name: &str, by| Reaction {
        name: name.into(),
        by,
    };
    let liked = Note {
        reactions: vec![
            reaction("thumbsup", vec![somebody(1, "Ann"), me.clone()]),
            reaction("crab", vec![somebody(1, "Ann")]),
        ],
        ..note(1, somebody(2, "Bob"), "Done")
    };
    let mut window = talking(vec![conversation("d1", vec![liked], None)]);
    let key = react_key(1, "thumbsup");
    assert!(window.words(&key).contains("👍 2"));
    assert_eq!(
        label(&window.rt, &key).as_deref(),
        Some("thumbsup: Ann, Анна Иванова")
    );
    assert_eq!(is_checked(&window.rt, &key).as_deref(), Some("checked"));
    let crab = react_key(1, "crab");
    assert_eq!(is_checked(&window.rt, &crab).as_deref(), Some("unchecked"));
    let react = |name: &str, is_there| Say::React {
        conversation: "d1".into(),
        note: 1,
        name: name.into(),
        me: me.id,
        is_there,
    };
    click(&mut window.rt, &key);
    assert_eq!(window.says(), [react("thumbsup", false)]);
    settle(&mut window.rt, 3);
    click(&mut window.rt, &crab);
    assert_eq!(window.says(), [react("crab", true)]);
    settle(&mut window.rt, 3);
    let heart = react_key(1, "heart");
    assert!(found(&window.rt, &heart).is_none());
    click(&mut window.rt, &react_menu_key(1));
    click(&mut window.rt, &heart);
    assert_eq!(window.says(), [react("heart", true)]);
}

/// GT-185: `@` offers the people of the project; Enter takes one, Escape hides them and then leaves the field.
#[test]
fn g29_gt185_the_people_after_the_sign() {
    let mut window = talking(Vec::new());
    run(&mut window.rt, WRITE);
    window.type_text("Ask @");
    settle(&mut window.rt, 3);
    assert_eq!(
        label(&window.rt, &offer_key(0)).as_deref(),
        Some("Ann  @ann")
    );
    assert!(is_selected(&window.rt, &offer_key(0)));
    press(&mut window.rt, Key::Down);
    assert!(is_selected(&window.rt, &offer_key(1)));
    press(&mut window.rt, Key::Enter);
    let field = |window: &Opened| element(&window.rt, COMMENT).text.unwrap_or_default();
    assert!(field(&window).starts_with("Ask @bob"), "{}", field(&window));
    assert!(found(&window.rt, &offer_key(0)).is_none());
    window.type_text("or @an");
    assert!(found(&window.rt, &offer_key(1)).is_none(), "only one fits");
    press(&mut window.rt, Key::Escape);
    assert!(found(&window.rt, &offer_key(0)).is_none());
    assert!(found(&window.rt, COMMENT).is_some());
    press(&mut window.rt, Key::Escape);
    assert!(found(&window.rt, COMMENT).is_none());
}

/// GT-185: a file goes to the server and its Markdown into the field; without a field there is nowhere to put it.
#[test]
fn g29_gt185_a_file_is_attached() {
    let mut window = talking(Vec::new());
    window.run_with(ATTACH_FILE, TEXT, "shot.png");
    assert!(found(&window.rt, COMMENT).is_none());
    run(&mut window.rt, WRITE);
    window.type_text("See ");
    click(&mut window.rt, &button_key(ATTACH));
    assert_eq!(window.host.take_ran(), [ATTACH]);
    window.run_with(ATTACH_FILE, TEXT, "shot.png");
    settle(&mut window.rt, 3);
    let field = element(&window.rt, COMMENT).text.unwrap_or_default();
    assert_eq!(field, "See ![shot.png](/uploads/shot.png)");
    *window.source.refusal.lock().unwrap() = Some(Trouble::NoConnection("no file".into()));
    window.run_with(ATTACH_FILE, TEXT, "gone.png");
    settle(&mut window.rt, 3);
    assert!(label(&window.rt, REFUSAL).unwrap().contains("no file"));
}

/// GT-185: the place of a conversation opens the difference of its file.
#[test]
fn g29_gt185_the_place_opens_the_difference() {
    let spot = Spot {
        path: "src/b.ts".into(),
        old_path: "src/b.ts".into(),
        old_line: None,
        new_line: Some(2),
        revisions: Revisions::default(),
    };
    let said = Entry::Conversation(Conversation {
        id: "d1".into(),
        notes: vec![note(1, somebody(1, "Ann"), "Why?")],
        spot: Some(spot),
        is_resolved: None,
    });
    let mut window = opened(|source| {
        *source.timeline.lock().unwrap() = vec![said];
        *source.files.lock().unwrap() = ["src/a.ts", "src/b.ts"].map(changed).into();
    });
    click(&mut window.rt, timeline_tab());
    assert_eq!(
        label(&window.rt, &spot_key("d1")).as_deref(),
        Some("src/b.ts:3")
    );
    click(&mut window.rt, &spot_key("d1"));
    let diffs = window.diffs();
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].2, 1, "the second file");
}

/// G55, GT-202: the issue that the title names says what it is under the pointer, and a press opens it.
#[test]
fn g55_gt202_the_issue_of_a_merge_request() {
    let card = Card {
        key: "SHOP-12".into(),
        title: "Pay by card".into(),
        kind: "Task".into(),
        status: "In Review".into(),
        progress: crate::jira::Progress::InProgress,
        assignee: "Ann".into(),
        address: "http://localhost/browse/SHOP-12".into(),
    };
    let mut window = opened(|source| {
        *source.cards.lock().unwrap() = vec![card];
        let detail = &mut *source.detail.lock().unwrap();
        detail.as_mut().unwrap().review.title = "SHOP-12: cards".into();
    });
    let key = issue_key("SHOP-12");
    let words = window.words(&key);
    assert!(
        words.contains("Pay by card") && words.contains("In Review"),
        "{words}"
    );
    let spoken = label(&window.rt, &key).unwrap();
    assert!(
        spoken.contains("Task, In Review") && spoken.contains("Ann"),
        "{spoken}"
    );
    click(&mut window.rt, &key);
    assert_eq!(
        window.host.take_ran(),
        [crate::review::commands::OPEN_ISSUE]
    );
    let page = window.source.state.take_the_page();
    assert_eq!(page.as_deref(), Some("http://localhost/browse/SHOP-12"));
    let plain = opened(|_| {});
    assert!(found(&plain.rt, &key).is_none());
}

// GitHub (G54): the page is the same, what the server does not have is not offered.

fn on_github(place: Place) -> Place {
    match place {
        Place::LoggedIn(mut project) => {
            project.account.kind = webcyclone_plugin_api::hosting::Kind::GitHub;
            Place::LoggedIn(project)
        }
        other => other,
    }
}

/// GT-196: Request Changes asks for the words; there are no drafts one by one, no files, no approval to take back.
#[test]
fn g54_gt196_the_page_of_a_pull_request() {
    let mut window = opened_at(on_github(logged_in()), |source| {
        let detail = &mut *source.detail.lock().unwrap();
        let approvals = Approvals {
            is_mine: true,
            may: true,
            ..Approvals::default()
        };
        detail.as_mut().unwrap().approvals = Some(approvals);
        let did = webcyclone_plugin_api::texts::Message::new("review.did-force-push");
        *source.timeline.lock().unwrap() = vec![
            Entry::Did {
                by: somebody(1, "Ann"),
                did,
                time: 1,
            },
            conversation(
                "review-9",
                vec![note(9, person("ivanova", "Анна"), "No")],
                None,
            ),
        ];
    });
    assert_eq!(window.rt.state.view.title(), "#12 Pay by card");
    assert!(!window.has(TAKE_APPROVAL_BACK) && !window.has(REVIEW_MYSELF));
    click(&mut window.rt, timeline_tab());
    let said = window.words(TIMELINE);
    assert!(
        said.contains("Ann replaced the commits of the branch"),
        "{said}"
    );
    assert!(
        found(&window.rt, &edit_key(9)).is_none(),
        "the words of a review"
    );
    assert!(found(&window.rt, &react_menu_key(9)).is_none());

    click(&mut window.rt, &button_key(ASK_FOR_CHANGES));
    assert_eq!(window.host.take_ran(), [ASK_FOR_CHANGES]);
    run(&mut window.rt, ASK_FOR_CHANGES);
    assert!(element(&window.rt, COMMENT).focused);
    assert!(found(&window.rt, SAY_LATER).is_none());
    assert!(!window.has(ATTACH));
    window.type_text("No");
    click(&mut window.rt, SAY);
    let asked = Say::AskForChanges {
        head: "e".repeat(40),
        body: "No".into(),
    };
    assert_eq!(window.says(), [asked]);

    let mut gitlab = opened(|_| {});
    assert!(!gitlab.has(ASK_FOR_CHANGES));
    run(&mut gitlab.rt, ASK_FOR_CHANGES);
    assert!(found(&gitlab.rt, COMMENT).is_none());
}

/// Another reviewer is asked alone: who has answered already is not asked again by it.
#[test]
fn g54_gt196_a_reviewer_is_asked_alone() {
    let mut window = opened_at(on_github(logged_in()), |source| {
        let detail = &mut *source.detail.lock().unwrap();
        let one = |id, name, verdict| Reviewer {
            person: somebody(id, name),
            verdict,
        };
        detail.as_mut().unwrap().reviewers = vec![
            one(1, "Ann", Verdict::Approved),
            one(2, "Bob", Verdict::Waits),
        ];
    });
    let eve = [(PERSON, "3"), (LOGIN, "eve")];
    let args = eve.map(|(name, value)| Argument::new(name, value.to_owned()));
    window
        .rt
        .state
        .view
        .run(TOGGLE_REVIEWER, args.into())
        .unwrap();
    let acts = window.acts();
    let [Act::Reviewers(people)] = &acts[..] else {
        panic!("{acts:?}");
    };
    let logins: Vec<&str> = people.iter().map(|one| one.login.as_str()).collect();
    assert_eq!(logins, ["bob", "eve"]);
    settle(&mut window.rt, 3);
}
