//! The links of the subjects and the messages, and what is looked up of the selected commit (G13, docs/decisions/0197).

use super::*;
use crate::{
    jira::Progress,
    log::{
        about::{Containing, Signature, Verdict},
        issues::Issues,
    },
};

const JIRA: &str = r"[A-Z]+-\d+ ;; https://jira.example.com/browse/$0";
const TASK: &str = "https://jira.example.com/browse/PAY-12";

/// A window with three commits; the subject of the second one names a task.
fn with_a_task() -> Opened {
    let source = Fake::new();
    *source.issues.lock().unwrap() = Arc::new(Issues::of(&[JIRA.to_owned()]));
    source.commit_has(0, "Nothing here", &[(ChangeKind::Modified, "a.ts")]);
    let mut window = open_of(&source, (1200., 900.), false);
    source.start(refs(0));
    let mut part = flat(0, 3);
    part.commits[1].subject = "PAY-12: правка".into();
    source.give(Fed::Part(part));
    source.done();
    window.settle();
    window
}

fn opened_urls(window: &Opened) -> Vec<String> {
    std::mem::take(&mut *window.source.urls.lock().unwrap())
}

fn text_of(window: &Opened, key: &str) -> Option<String> {
    found(&window.rt, key)?.text
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// G13, GT-201: the number of a task in a subject opens its address, and the row is not selected by it; Tab does not stop
/// at the links of the rows. Another setting makes other links at once.
#[test]
fn g13_gt201_the_number_of_a_task_in_a_subject_is_a_link() {
    let mut window = with_a_task();
    window.click(TASK);
    assert_eq!(opened_urls(&window), [TASK]);
    assert_eq!(window.selected(), Some(0));
    window.click(&subject_key(0));
    assert!(opened_urls(&window).is_empty());

    focus(&mut window.rt, LIST);
    window.press(&[Key::Tab, Key::Enter]);
    assert!(opened_urls(&window).is_empty(), "the next place has it");

    *window.source.issues.lock().unwrap() = Arc::default();
    window.source.state.draw_again();
    window.settle();
    assert!(window.rt.find(TASK).is_none());
}

/// G13, GT-109, GT-201: in the message of a commit, and of each of several, a task and an address open in the browser, and
/// the hash of a commit selects it in the log; a hash in an address is a part of it.
#[test]
fn g13_the_links_of_a_message() {
    const OTHER_TASK: &str = "https://jira.example.com/browse/PAY-7";
    const PAGE: &str = "https://git.example.com/0000002";
    let mut window = with_a_task();
    let message = format!("PAY-7: reverts 0000002 of {PAGE}");
    let source = window.source.clone();
    source.commit_has(1, &message, &[(ChangeKind::Modified, "a.ts")]);
    let hashes = message.match_indices("0000002");
    let hashes = hashes.map(|(at, hash)| (at..at + hash.len(), id(2)));
    *source.hashes.lock().unwrap() = HashMap::from([(1, hashes.collect())]);
    window.click(&commit_key(1));
    window.click(OTHER_TASK);
    window.click(PAGE);
    assert_eq!(opened_urls(&window), [OTHER_TASK, PAGE]);
    assert_eq!(window.selected(), Some(1));
    window.press_with(also(), 2);
    assert_eq!(window.chosen(), (Some(2), vec![1, 2]));
    window.click(OTHER_TASK);
    assert_eq!(opened_urls(&window), [OTHER_TASK]);

    window.click(&commit_link(&id(2).to_string()));
    assert_eq!(window.chosen(), (Some(2), Vec::new()));
    assert!(opened_urls(&window).is_empty());
}

/// G13, GT-109: under the message stand the branches and the tags that have the commit: a few of them, and all with "Show
/// all". Another commit has a few again; of several commits nothing is looked up.
#[test]
fn g13_gt109_the_branches_and_the_tags_of_the_commit() {
    let mut window = with_a_task();
    let source = window.source.clone();
    let text = |window: &Opened| {
        [BRANCHES_WITH, TAGS_WITH].map(|key| text_of(window, key).unwrap_or_default())
    };
    assert_eq!(text(&window), ["", ""], "nobody can say");
    let have = |branches: &[&str], tags: &[&str]| {
        *source.containing.lock().unwrap() = Some(Containing {
            branches: names(branches),
            tags: names(tags),
        });
    };
    have(&["a", "b", "c", "d", "e", "f", "g"], &["v1"]);
    window.click(&commit_key(1));
    let few = "In 7 branches: a, b, c, d, e… Show all";
    assert_eq!(text(&window), [few, "In the tag v1"]);
    window.click(SHOW_ALL);
    let all = "In 7 branches: a, b, c, d, e, f, g";
    assert_eq!(text(&window), [all, "In the tag v1"]);
    window.click(&commit_key(2));
    assert_eq!(text(&window), [few, "In the tag v1"]);

    have(&["main"], &["v1", "v2"]);
    window.click(&commit_key(0));
    assert_eq!(text(&window), ["In the branch main", "In 2 tags: v1, v2"]);
    have(&[], &[]);
    window.click(&commit_key(1));
    assert_eq!(text(&window), ["In no branch", ""]);

    source.looked_up.lock().unwrap().clear();
    window.press_with(also(), 2);
    assert_eq!(text(&window), ["", ""]);
    assert!(source.looked_up.lock().unwrap().is_empty());
}

/// G13, GT-109: a branch that moved is asked for again, and what was known stays until the answer; the commit is not read
/// again for it.
#[test]
fn g13_gt109_the_branches_are_asked_for_again() {
    let mut window = with_a_task();
    let source = window.source.clone();
    let have = |branch: &str| {
        *source.containing.lock().unwrap() = Some(Containing {
            branches: names(&[branch]),
            tags: Vec::new(),
        });
    };
    have("main");
    window.click(&commit_key(1));
    have("topic");
    let mut moved = (*refs(0)).clone();
    moved.names.push(("refs/heads/topic".into(), id(0)));
    *source.refs.lock().unwrap() = Arc::new(moved);
    source.read.lock().unwrap().clear();
    source.looked_up.lock().unwrap().clear();
    source.held.hold();
    source.state.repository_changed();
    window.settle();
    let text = |window: &Opened| text_of(window, BRANCHES_WITH);
    assert_eq!(text(&window).as_deref(), Some("In the branch main"));
    source.held.let_go();
    window.settle();
    assert_eq!(text(&window).as_deref(), Some("In the branch topic"));
    assert_eq!(*source.looked_up.lock().unwrap(), ["containing 1"]);
    assert!(source.read.lock().unwrap().is_empty());
}

/// G13, GT-109: what the signature of a commit is worth stands under its message, the bad one in the color of an error; a
/// commit without one is not asked about.
#[test]
fn g13_gt109_the_signature_of_the_commit() {
    let mut window = with_a_task();
    let source = window.source.clone();
    window.click(&commit_key(1));
    assert_eq!(text_of(&window, SIGNATURE), None);
    assert_eq!(
        *source.looked_up.lock().unwrap(),
        ["containing 0", "containing 1"]
    );
    let look = Look::standard(false);
    let muted = look.muted();
    let (warning, error) = (look.color(ColorRole::Warning), look.color(ColorRole::Error));
    let all = [
        (Verdict::Good, "The signature is good", muted),
        (
            Verdict::UnknownKey,
            "The signature is good, but nobody said to trust its key",
            muted,
        ),
        (
            Verdict::Expired,
            "The signature is good, but it or its key has expired",
            warning,
        ),
        (
            Verdict::Revoked,
            "The signature is good, but its key was revoked",
            error,
        ),
        (
            Verdict::Bad,
            "The signature is bad: the commit is not the one that was signed",
            error,
        ),
        (
            Verdict::Unchecked,
            "Signed, but the signature cannot be checked here",
            muted,
        ),
        (
            Verdict::Untrusted,
            "Signed; signatures are not checked in a project that is not trusted",
            muted,
        ),
    ];
    for (at, (verdict, words, color)) in all.into_iter().enumerate() {
        let signer = "Анна <anna@example.org>";
        let known = verdict != Verdict::Untrusted;
        *source.signature.lock().unwrap() = Some(Signature {
            verdict,
            signer: if known { signer.into() } else { String::new() },
        });
        window.click(&commit_key(at % 3));
        // The color comes little by little.
        a_while(&mut window.rt);
        let line = element(&window.rt, SIGNATURE);
        let expected = match known {
            true => format!("{words}: {signer}"),
            false => words.to_owned(),
        };
        assert_eq!(line.text, Some(expected));
        assert_eq!(line.text_color, Some(color), "{words}");
    }
}

/// G55, GT-202: the issue that the message of the selected commit names stands under it with its status, what else there is
/// under the pointer; a press opens it. The next commit has none.
#[test]
fn g55_gt202_the_issue_of_a_commit() {
    let mut window = with_a_task();
    let source = window.source.clone();
    *source.cards.lock().unwrap() = vec![Card {
        key: "PAY-7".into(),
        title: "Pay by card".into(),
        kind: "Task".into(),
        status: "In Review".into(),
        progress: Progress::InProgress,
        assignee: "Ann".into(),
        address: "http://localhost/browse/PAY-7".into(),
    }];
    let files = [(ChangeKind::Modified, "a.ts")];
    source.commit_has(1, "PAY-7: the button", &files);
    source.commit_has(2, "Nothing here", &files);
    window.click(&commit_key(1));
    let key = issue_key("PAY-7");
    let spoken = label(&window.rt, &key).unwrap_or_default();
    for words in ["PAY-7", "Pay by card", "Task", "In Review", "Ann"] {
        assert!(spoken.contains(words), "{words}: {spoken}");
    }
    window.click(&key);
    assert_eq!(opened_urls(&window), ["http://localhost/browse/PAY-7"]);
    assert_eq!(window.selected(), Some(1));
    window.click(&commit_key(2));
    assert!(window.rt.find(&key).is_none());
}
