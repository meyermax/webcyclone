//! G28 (docs/decisions/0200): the page of a merge request in the window of the project, with a server of the test on this
//! machine: from the list to a difference, what the person does with it as the server hears it, and its branch in the
//! repository.

use std::path::Path;

use rune::{Key, Mods, Runtime};
use serde_json::{Value, json};
use tempfile::TempDir;
use webcyclone_builtin_git::{
    review::commands::{
        APPROVE, CHECKOUT, CREATE, MERGE, OPEN, RESOLVE, SHOW_IN_LOG, TAKE_APPROVAL_BACK,
        TOGGLE_VIEWED,
    },
    review::current::ITEM as OF_THE_BRANCH,
    review::mode::{COMMENT_HERE, MODE, NEXT_COMMENT, PROVIDER as OF_THE_MODE},
    views::diff::talk::{COMMENT as AT_A_LINE, SAY as SAY_AT_A_LINE, number_key, talk_key},
    views::review::{
        new::{CREATE_BUTTON, DESCRIPTION, REFUSAL, TITLE},
        page::{FILES, MERGE_NOW, MESSAGE, SQUASH, button_key, file_key, viewed_key},
        review_key,
    },
};
use webcyclone_core::{api::commands::Argument, line_changes::Kind as Change};
use webcyclone_ui::{
    State,
    editor::changes_view::{SHOW_DIFF, bar_key},
    shell::status_bar::item_key,
    testing::{TestProject, click, element, open_file, settle},
};

use crate::git_views::{
    diff::wait_for_differences,
    kit::{
        FILE, HEAD, execute, git, has, is_on_the_disk, press, type_text, wait_for, window, words,
        write,
    },
    reviews::{SECRET, log_in, log_in_there, merge_request, person, with_a_remote, with_reviews},
    server::Server,
};

const REVIEW: &str = "/api/v4/projects/shop%2Fsite/merge_requests/12";

/// [`HEAD`] with another line, as the branch of the merge request has it.
fn theirs() -> String {
    HEAD.replace("let b;", "let card;")
}

/// The repository on the server: the one of the project with the branch `card` of the merge request, which the project does
/// not have.
struct Remote {
    /// Where the other person works, and what the server gives.
    work: TempDir,
    bare: TempDir,
}

impl Remote {
    fn of(project: &TestProject) -> Self {
        let remote = Self {
            work: TempDir::new().expect("a directory"),
            bare: TempDir::new().expect("a directory"),
        };
        let root = project.root().to_str().expect("UTF-8");
        let bare = remote.bare.path().to_str().expect("UTF-8").to_owned();
        git(remote.bare.path(), &["init", "-q", "--bare", "."]);
        git(remote.work.path(), &["clone", "-q", root, "."]);
        git(remote.work.path(), &["remote", "set-url", "origin", &bare]);
        git(remote.work.path(), &["push", "-q", "origin", "main"]);
        git(remote.work.path(), &["switch", "-q", "-c", "card"]);
        remote.commit(&theirs());
        remote
    }

    /// The other person changes the file, commits and pushes; the id of the commit.
    fn commit(&self, text: &str) -> String {
        let work = self.work.path();
        std::fs::write(work.join(FILE), text).expect("written");
        git(work, &["commit", "-q", "-am", "The card"]);
        let branch = git(work, &["branch", "--show-current"]);
        git(work, &["push", "-q", "origin", branch.trim()]);
        // A server has a reference for every merge request.
        let number = "refs/heads/card:refs/merge-requests/12/head";
        git(work, &["push", "-q", "origin", number]);
        git(self.bare.path(), &["update-server-info"]);
        git(work, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    fn head(&self) -> String {
        let head = git(self.work.path(), &["rev-parse", "card"]);
        head.trim().to_owned()
    }
}

/// What the server says of the merge request 12 in full.
fn in_full(server: &Server, base: &str, head: &str) -> Value {
    let mut review = merge_request(server, 12, "Pay by card");
    let more = json!({
        "description": "People ask for it", "source_project_id": 3, "target_project_id": 3,
        "detailed_merge_status": "mergeable", "has_conflicts": false,
        "diff_refs": {"base_sha": base, "start_sha": base, "head_sha": head},
        "head_pipeline": {"status": "success", "web_url": format!("{}/p/5", server.address())},
        "user": {"can_merge": true}, "reviewers": [person(1, "ivanova", "Anna")],
    });
    for (name, value) in more.as_object().expect("an object") {
        review[name] = value.clone();
    }
    review
}

fn approvals(is_mine: bool) -> Value {
    json!({
        "approved_by": [], "approvals_left": 0,
        "user_has_approved": is_mine, "user_can_approve": !is_mine,
    })
}

struct Told {
    server: Server,
    project: TestProject,
    remote: Remote,
    base: String,
}

/// The server has the merge request with its files, and gives its repository.
fn told() -> Told {
    let server = Server::start();
    with_reviews(&server);
    let project = with_a_remote(&server);
    let remote = Remote::of(&project);
    let base = git(project.root(), &["rev-parse", "HEAD"]);
    let (base, head) = (base.trim().to_owned(), remote.head());
    server.give_the_repository("/shop/site.git", remote.bare.path());
    // The branch that the project is on has no merge request.
    let of_main = "?state=opened&scope=all&order_by=updated_at&per_page=1&source_branch=main";
    let list = REVIEW.trim_end_matches("/12");
    server.answer(&format!("GET {list}{of_main}"), 200, &json!([]));
    let get = |rest: &str, value: &Value| server.answer(&format!("GET {REVIEW}{rest}"), 200, value);
    get("?", &in_full(&server, &base, &head));
    get("/approvals", &approvals(false));
    get(
        "/diffs?",
        &json!([{
            "old_path": FILE, "new_path": FILE, "diff": "@@ -2 +2 @@\n-let b;\n+let card;\n",
            "new_file": false, "renamed_file": false, "deleted_file": false,
        }]),
    );
    get(
        "/commits?",
        &json!([{"id": head, "parent_ids": [base], "title": "The card", "author_name": "Peter"}]),
    );
    get("/discussions?", &json!([]));
    get("/resource_state_events?", &json!([]));
    Told {
        server,
        project,
        remote,
        base,
    }
}

/// The page of the merge request, opened from the list.
fn page(told: &Told) -> Runtime<State> {
    let mut rt = window(&told.project);
    log_in(&mut rt);
    click(&mut rt, &review_key(12));
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the files", |rt| has(rt, &viewed_key(0)));
    rt
}

fn current_branch(root: &Path) -> String {
    let branch = git(root, &["branch", "--show-current"]);
    branch.trim().to_owned()
}

/// GT-183: Enter in the list opens the page; a file opens in the common tab of a difference, whose new side the server gives
/// while the repository does not have the commit.
#[test]
fn g28_gt183_from_the_list_to_a_difference() {
    let told = told();
    let raw = format!(
        "GET /api/v4/projects/shop%2Fsite/repository/files/{}/raw?ref={}",
        FILE.replace('/', "%2F"),
        told.remote.head()
    );
    told.server.answer_text(&raw, 200, "", theirs());
    let mut rt = page(&told);
    let titles: Vec<String> = rt
        .state
        .editor
        .views
        .iter()
        .map(|tab| tab.title())
        .collect();
    assert_eq!(titles, ["!12 Pay by card"]);
    assert!(has(&rt, FILES));
    let asked = told.server.asked();
    assert!(asked.iter().all(|asked| asked.token == SECRET));
    // The reactions come by a question of GraphQL, which changes nothing.
    let reads = |what: &str| what.starts_with("GET ") || what == "POST /api/graphql";
    assert!(asked.iter().all(|asked| reads(&asked.what)), "{asked:?}");

    // The page is one tab, however often it is opened; without a number there is nothing to open.
    execute(&mut rt, OPEN, vec![Argument::new("number", "!12")]);
    execute(&mut rt, OPEN, vec![Argument::new("number", "twelve")]);
    assert_eq!(rt.state.editor.views.len(), 1);

    let file = (0..4).find(|row| words(&rt, &file_key(*row)).is_some_and(|row| !row.contains("1")));
    let file = file.expect("the row of the file");
    click(&mut rt, &file_key(file));
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for_differences(&mut rt, 1);
    assert!(told.server.was_asked("/repository/files/"));
    let known = git(
        told.project.root(),
        &["cat-file", "--batch-all-objects", "--batch-check"],
    );
    assert!(!known.contains(&told.remote.head()), "nothing was fetched");
}

/// GT-185: what the person says at a line of the difference goes to the server with the place of the line, and the
/// conversation that the server has then stands under it and on the page.
#[test]
fn g29_gt185_a_comment_at_a_line_of_the_difference() {
    let told = told();
    let (server, head) = (&told.server, told.remote.head());
    let raw = format!(
        "GET /api/v4/projects/shop%2Fsite/repository/files/{}/raw?ref={head}",
        FILE.replace('/', "%2F"),
    );
    server.answer_text(&raw, 200, "", theirs());
    let mut rt = page(&told);
    let file = (0..4).find(|row| words(&rt, &file_key(*row)).is_some_and(|row| !row.contains("1")));
    click(&mut rt, &file_key(file.expect("the row of the file")));
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for_differences(&mut rt, 1);
    // `let card;` in the place of `let b;`: the numbers begin a comment once the page has the conversations.
    let number = number_key(false, 1);
    wait_for(&mut rt, "the numbers", |rt| has(rt, &number));
    click(&mut rt, &number);
    wait_for(&mut rt, "the field", |rt| {
        has(rt, AT_A_LINE) && element(rt, AT_A_LINE).focused
    });
    type_text(&mut rt, "Why");
    server.asked();
    let place = json!({
        "position_type": "text", "base_sha": told.base, "start_sha": told.base, "head_sha": head,
        "old_path": FILE, "new_path": FILE, "new_line": 2,
    });
    let note = json!({
        "id": 7, "body": "Why", "author": person(1, "ivanova", "Anna"), "system": false,
        "created_at": "2026-12-20T10:00:00Z", "updated_at": "2026-12-20T10:00:00Z",
        "resolvable": true, "resolved": false, "position": place,
    });
    let now = json!([{"id": "d9", "individual_note": false, "notes": [note]}]);
    server.answer(&format!("GET {REVIEW}/discussions?"), 200, &now);
    server.answer(&format!("POST {REVIEW}/discussions"), 201, &json!({}));
    // The page may be closed by then: the difference reads itself what the server has.
    let mut views = rt.state.editor.views.iter();
    let page = views.find(|tab| tab.title() == "!12 Pay by card");
    let page = page.expect("the page").id;
    rt.update(|s, _| webcyclone_ui::editor::ask_to_close(&mut s.editor, page));
    settle(&mut rt, 2);
    assert!(!rt.state.editor.views.iter().any(|tab| tab.id == page));
    click(&mut rt, SAY_AT_A_LINE);
    wait_for(&mut rt, "the conversation under the line", |rt| {
        has(rt, &talk_key("d9")) && !has(rt, AT_A_LINE)
    });
    let asked = server.asked();
    let sent = asked
        .iter()
        .find(|asked| asked.what.starts_with("POST ") && asked.what.contains("/discussions"));
    let expected = json!({"body": "Why", "position": place});
    assert_eq!(sent.expect("the comment").body, expected);
}

/// The marks at the margin of [`FILE`]: the lines and what they are.
fn marks(rt: &Runtime<State>) -> Vec<(usize, Change)> {
    let tab = rt.state.editor.named(FILE).expect("the tab");
    let groups = tab.changes.groups().iter();
    groups
        .map(|group| (group.new.start, group.kind()))
        .collect()
}

/// What Review Mode has at the lines of [`FILE`].
fn notes(rt: &Runtime<State>) -> Vec<(u32, String)> {
    let project = rt.state.project.as_ref().expect("a project");
    let published = project.services.diagnostics.of(FILE).into_iter();
    let of_the_mode = published.filter(|published| published.provider == OF_THE_MODE);
    of_the_mode
        .flat_map(|published| published.diagnostics.to_vec())
        .map(|note| (note.range.start.line, note.message))
        .collect()
}

/// GT-186: in Review Mode the marks at the margin are the changes of the merge request, also Show Diff of one, and what is
/// said is at its lines, wherever the person moved them. A comment begins at the caret, goes to the server with the line
/// of the commit and is a note at once. The mode ends by its command and with the branch.
#[test]
fn g52_gt186_review_mode_in_the_editor() {
    let told = told();
    let (server, root) = (&told.server, told.project.root());
    let mut rt = page(&told);
    assert!(
        !has(&rt, &button_key(MODE)),
        "the files are of another branch"
    );
    let notified = |rt: &Runtime<State>, words: &str| {
        let project = rt.state.project.as_ref().expect("a project");
        let shown = project.services.notifications.shown("en").into_iter();
        shown
            .map(|shown| shown.text)
            .any(|text| text.contains(words))
    };
    execute(&mut rt, MODE, Vec::new());
    wait_for(&mut rt, "why there is no mode", |rt| {
        notified(rt, "no open merge request")
    });
    let place = json!({
        "position_type": "text", "base_sha": told.base, "start_sha": told.base,
        "head_sha": told.remote.head(), "old_path": FILE, "new_path": FILE, "new_line": 2,
    });
    let said = |id: u64, by: Value, body: &str| {
        let note = json!({
            "id": id, "body": body, "author": by, "system": false,
            "created_at": "2026-12-20T10:00:00Z", "updated_at": "2026-12-20T10:00:00Z",
            "resolvable": true, "resolved": false, "position": place,
        });
        json!({"id": format!("d{id}"), "individual_note": false, "notes": [note]})
    };
    let why = said(1, person(2, "petrov", "Peter"), "Why");
    let discussions = format!("GET {REVIEW}/discussions?");
    server.answer(&discussions, 200, &json!([why]));
    click(&mut rt, &button_key(CHECKOUT));
    wait_for(&mut rt, "the button of the mode", |rt| {
        has(rt, &button_key(MODE)) && current_branch(root) == "card"
    });
    // A line that is not committed, over all of them.
    write(&told.project, FILE, &format!("let mine;\n{}", theirs()));
    open_file(&mut rt, FILE);
    let of_head = [(0, Change::Added)];
    wait_for(&mut rt, "the marks against HEAD", |rt| marks(rt) == of_head);

    execute(&mut rt, MODE, Vec::new());
    wait_for(&mut rt, "the marks of the review", |rt| {
        marks(rt) == [(0, Change::Added), (2, Change::Modified)]
    });
    let first = [(2, "Peter: Why".to_owned())];
    wait_for(&mut rt, "the comment at its line", |rt| notes(rt) == first);
    let number = |rt: &Runtime<State>| {
        let project = rt.state.project.as_ref().expect("a project");
        let items = project.services.status_items.items("en").into_iter();
        let mut number = items.filter(|item| item.id == OF_THE_BRANCH);
        number.next().map(|item| item.text).unwrap_or_default()
    };
    wait_for(&mut rt, "the mode in the status bar", |rt| {
        number(rt) == "!12, Review Mode"
    });
    // Who wrote the lines that the marks compare with: the second one is not of the last commit of the branch there.
    wait_for(&mut rt, "the annotations of the target", |rt| {
        let tab = rt.state.editor.named(FILE).expect("the tab");
        let blamed = tab.parts.blame.blamed();
        let commit = blamed.and_then(|blamed| blamed.at(1));
        commit.is_some_and(|commit| told.base.starts_with(&commit.revision))
    });
    click(&mut rt, &bar_key(1));
    click(&mut rt, SHOW_DIFF);
    wait_for_differences(&mut rt, 2);
    open_file(&mut rt, FILE);

    execute(&mut rt, NEXT_COMMENT, Vec::new());
    wait_for(&mut rt, "the caret at the comment", |rt| {
        let front = rt.state.editor.front();
        front.is_some_and(|tab| tab.name == FILE && tab.caret_line == 2)
    });
    execute(&mut rt, COMMENT_HERE, Vec::new());
    wait_for(&mut rt, "the field in the difference", |rt| {
        has(rt, AT_A_LINE) && element(rt, AT_A_LINE).focused
    });
    type_text(&mut rt, "Because");
    let because = said(7, person(1, "ivanova", "Anna"), "Because");
    server.answer(&discussions, 200, &json!([why, because]));
    server.answer(&format!("POST {REVIEW}/discussions"), 201, &json!({}));
    server.asked();
    click(&mut rt, SAY_AT_A_LINE);
    wait_for(&mut rt, "both comments in the editor", |rt| {
        notes(rt) == [first[0].clone(), (2, "Anna: Because".to_owned())]
    });
    let asked = server.asked();
    let sent = asked
        .iter()
        .find(|asked| asked.what.starts_with("POST ") && asked.what.contains("/discussions"));
    let expected = json!({"body": "Because", "position": place});
    assert_eq!(sent.expect("the comment").body, expected);

    open_file(&mut rt, FILE);
    execute(&mut rt, MODE, Vec::new());
    wait_for(&mut rt, "the marks against HEAD again", |rt| {
        marks(rt) == of_head && notes(rt).is_empty() && number(rt) == "!12"
    });

    // The mode ends with the branch.
    execute(&mut rt, MODE, Vec::new());
    wait_for(&mut rt, "the mode again", |rt| notes(rt).len() == 2);
    git(root, &["checkout", "-q", "-f", "main"]);
    wait_for(&mut rt, "no mode on another branch", |rt| {
        marks(rt).is_empty() && notes(rt).is_empty()
    });
}

/// The commit is gone from the server and is not in the repository: the tab says why there is nothing to compare.
#[test]
fn g28_gt183_a_side_that_the_server_does_not_give() {
    let told = told();
    let raw = "GET /api/v4/projects/shop%2Fsite/repository/files/";
    let refusal = json!({"message": "500 Internal Server Error"});
    told.server.answer(raw, 500, &refusal);
    let mut rt = page(&told);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "why", |rt| {
        webcyclone_ui::testing::tree_text(rt).contains("The server answered with the error 500")
    });
}

/// GT-183: a file that is on neither side is one whose commit the server does not have any more: this is said, and the file
/// is not shown as one without differences.
#[test]
fn g28_gt183_the_commit_that_nobody_has() {
    let told = told();
    let added = json!([{
        "old_path": "card.txt", "new_path": "card.txt", "diff": "@@ -0,0 +1 @@\n+card\n",
        "new_file": true, "renamed_file": false, "deleted_file": false,
    }]);
    let files = format!("GET {REVIEW}/diffs?");
    told.server.answer(&files, 200, &added);
    let raw = "GET /api/v4/projects/shop%2Fsite/repository/files/";
    let refusal = json!({"message": "404 Commit Not Found"});
    told.server.answer(raw, 404, &refusal);
    let mut rt = page(&told);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "why", |rt| {
        webcyclone_ui::testing::tree_text(rt).contains("The repository has no such revision")
    });
}

/// GT-183: what the person has viewed is there in the next window, until the file changes.
#[test]
fn g28_gt183_the_viewed_files_are_remembered() {
    let told = told();
    let is_viewed =
        |rt: &Runtime<State>| webcyclone_ui::testing::tree_text(rt).contains("Viewed: 1 of 1");
    let mut rt = page(&told);
    assert!(!is_viewed(&rt));
    execute(&mut rt, TOGGLE_VIEWED, Vec::new());
    wait_for(&mut rt, "the mark", is_viewed);
    crate::git_views::kit::quit(rt);
    let mut rt = window(&told.project);
    // The keychain of a test is gone with its window.
    log_in(&mut rt);
    execute(&mut rt, OPEN, vec![Argument::new("number", "12")]);
    wait_for(&mut rt, "the mark in the next window", is_viewed);
}

/// GT-187, GT-188: an approval and a merge are asked for by a press, of the commit that the person saw; the page is read
/// again after them.
#[test]
fn g28_gt187_gt188_what_the_server_hears() {
    let told = told();
    let server = &told.server;
    let head = told.remote.head();
    let mut rt = page(&told);
    server.asked();
    server.answer(&format!("POST {REVIEW}/approve"), 201, &json!({}));
    server.answer(&format!("GET {REVIEW}/approvals"), 200, &approvals(true));
    click(&mut rt, &button_key(APPROVE));
    wait_for(&mut rt, "the approval", |rt| {
        has(rt, &button_key(TAKE_APPROVAL_BACK))
    });
    // The page asks for its notes with a POST of its own.
    let asked = server.asked();
    let approve = format!("POST {REVIEW}/approve");
    let sent = asked.iter().find(|asked| asked.what.starts_with(&approve));
    assert_eq!(sent.expect("the approval").body, json!({"sha": head}));

    click(&mut rt, &button_key(MERGE));
    wait_for(&mut rt, "the fields of the merge", |rt| has(rt, MESSAGE));
    let merge = format!("PUT {REVIEW}/merge");
    assert!(!server.was_asked(&merge), "not before the button");
    type_text(&mut rt, "Cards");
    click(&mut rt, SQUASH);
    let mut merged = in_full(server, &told.base, &head);
    merged["state"] = "merged".into();
    server.answer(&format!("GET {REVIEW}?"), 200, &merged);
    server.answer(&format!("PUT {REVIEW}/merge"), 200, &merged);
    click(&mut rt, MERGE_NOW);
    wait_for(&mut rt, "the merged one", |rt| {
        !has(rt, MERGE_NOW) && !has(rt, &button_key(MERGE))
    });
    let asked = server.asked();
    let sent = asked.iter().find(|asked| asked.what.starts_with("PUT "));
    let expected = json!({
        "sha": head, "squash": true, "should_remove_source_branch": false,
        "squash_commit_message": "Cards",
    });
    assert_eq!(sent.expect("the merge").body, expected);
}

/// GT-190: the branch is fetched and checked out with its upstream; a second time it only goes forward.
#[test]
fn g28_gt190_the_branch_is_checked_out() {
    let told = told();
    let root = told.project.root();
    let mut rt = page(&told);
    let number = item_key(OF_THE_BRANCH);
    assert!(!has(&rt, &number), "the branch main has none");
    click(&mut rt, &button_key(CHECKOUT));
    wait_for(&mut rt, "the branch", |_| {
        is_on_the_disk(&told.project, FILE, &theirs()) && current_branch(root) == "card"
    });
    // Its number is beside the branch then, and opens the page.
    wait_for(&mut rt, "the number", |rt| has(rt, &number));
    assert!(webcyclone_ui::testing::tree_text(&rt).contains("!12"));
    assert!(told.server.was_asked("source_branch=card"));
    open_file(&mut rt, FILE);
    assert!(!has(&rt, &button_key(CHECKOUT)));
    click(&mut rt, &number);
    wait_for(&mut rt, "the page", |rt| has(rt, &button_key(CHECKOUT)));
    let upstream = git(root, &["rev-parse", "--abbrev-ref", "card@{upstream}"]);
    assert_eq!(upstream.trim(), "origin/card");

    let newer = theirs().replace("let c;", "let cards;");
    told.remote.commit(&newer);
    click(&mut rt, &button_key(CHECKOUT));
    wait_for(&mut rt, "the new commit", |_| {
        is_on_the_disk(&told.project, FILE, &newer)
    });

    // The log shows the branch as the server has it, and nothing is checked out.
    git(root, &["switch", "-q", "main"]);
    wait_for(&mut rt, "no number", |rt| !has(rt, &number));
    click(&mut rt, &button_key(SHOW_IN_LOG));
    wait_for(&mut rt, "the log", |rt| has(rt, "git-log"));
    assert_eq!(current_branch(root), "main");
}

/// The tab of a new merge request for the branch `sum`, which has a commit and is not on the server. Its commits go to the
/// address `push`: the ones to read from and to push to are apart, as the server of the test gives a repository and takes none.
fn a_new_one(told: &Told, push: &str) -> Runtime<State> {
    let (server, root) = (&told.server, told.project.root());
    git(root, &["remote", "set-url", "--push", "origin", push]);
    let bare = told.remote.bare.path().to_str().expect("UTF-8");
    let main = "+refs/heads/main:refs/remotes/origin/main";
    git(root, &["fetch", "-q", bare, main]);
    git(root, &["switch", "-q", "-c", "sum"]);
    write(&told.project, FILE, "let sum;\n");
    let message = "Round the sum\n\nTo a cent.";
    git(root, &["commit", "-q", "-am", message]);
    let habits = json!({"default_branch": "main", "remove_source_branch_after_merge": true});
    server.answer("GET /api/v4/projects/shop%2Fsite", 200, &habits);
    let list = REVIEW.trim_end_matches("/12");
    server.answer(&format!("GET {list}?"), 200, &json!([]));
    let mut rt = window(&told.project);
    execute(&mut rt, CREATE, Vec::new());
    wait_for(&mut rt, "the way to the login", |rt| {
        has(rt, "git-new-review-log-in")
    });
    click(&mut rt, "git-new-review-log-in");
    with_reviews(server);
    log_in_there(&mut rt);
    server.answer(&format!("GET {list}?"), 200, &json!([]));
    wait_for(&mut rt, "the fields", |rt| has(rt, CREATE_BUTTON));
    server.asked();
    let created = merge_request(server, 12, "Round the sum");
    server.answer(&format!("POST {list}"), 201, &created);
    rt
}

/// GT-189: the branch goes to the server first, then the merge request is created by what is in the fields, and its page
/// opens in the place of the tab.
#[test]
fn g30_gt189_a_merge_request_is_created_with_its_branch() {
    let told = told();
    let bare = told.remote.bare.path();
    let mut rt = a_new_one(&told, bare.to_str().expect("UTF-8"));
    assert_eq!(element(&rt, TITLE).text.as_deref(), Some("Round the sum"));
    assert_eq!(
        element(&rt, DESCRIPTION).text.as_deref(),
        Some("To a cent.")
    );

    click(&mut rt, CREATE_BUTTON);
    wait_for(&mut rt, "the page of the new one", |rt| has(rt, FILES));
    assert_eq!(rt.state.editor.views.len(), 1, "in the place of the tab");
    let there = git(bare, &["rev-parse", "refs/heads/sum"]);
    let here = git(told.project.root(), &["rev-parse", "HEAD"]);
    assert_eq!(there, here, "with its commits");
    let asked = told.server.asked();
    let sent = asked.iter().find(|asked| asked.what.starts_with("POST "));
    let body = &sent.expect("the creation").body;
    assert_eq!(
        (&body["source_branch"], &body["target_branch"]),
        (&json!("sum"), &json!("main"))
    );
    assert_eq!(body["title"], "Round the sum");
    assert_eq!(body["remove_source_branch"], true);
}

/// GT-189: a branch that could not be sent makes no merge request, which would be of nothing or of old commits; the tab says
/// why and keeps what is written, and the next press goes on once the way is there.
#[test]
fn g30_gt189_a_branch_that_was_not_sent_makes_no_merge_request() {
    let told = told();
    let nowhere = told.remote.work.path().join("nowhere");
    let mut rt = a_new_one(&told, nowhere.to_str().expect("UTF-8"));
    click(&mut rt, CREATE_BUTTON);
    wait_for(&mut rt, "why it is not created", |rt| has(rt, REFUSAL));
    let asked = told.server.asked();
    let is_a_creation = |what: &str| what.starts_with("POST ") && !what.ends_with("/graphql");
    assert!(!asked.iter().any(|asked| is_a_creation(&asked.what)));
    assert_eq!(element(&rt, TITLE).text.as_deref(), Some("Round the sum"));

    let bare = told.remote.bare.path().to_str().expect("UTF-8");
    let root = told.project.root();
    git(root, &["remote", "set-url", "--push", "origin", bare]);
    click(&mut rt, CREATE_BUTTON);
    wait_for(&mut rt, "the page of the new one", |rt| has(rt, FILES));
}

/// GT-190: the branch of a fork is not in the project: it comes by the number of the merge request, and nothing is pushed
/// to it.
#[test]
fn g28_gt190_the_branch_of_a_fork() {
    let told = told();
    let root = told.project.root();
    let mut fork = in_full(&told.server, &told.base, &told.remote.head());
    fork["source_project_id"] = 4.into();
    told.server.answer(&format!("GET {REVIEW}?"), 200, &fork);
    let mut rt = page(&told);
    click(&mut rt, &button_key(CHECKOUT));
    wait_for(&mut rt, "the branch", |_| {
        current_branch(root) == "review/12"
    });
    wait_for(&mut rt, "the files", |_| {
        is_on_the_disk(&told.project, FILE, &theirs())
    });
    let config = std::fs::read_to_string(root.join(".git/config")).expect("read");
    assert!(!config.contains("review/12"), "{config}");
}

/// GT-184: Resolve… checks the branch out and merges the target into it, so the conflicts are the ones of any merge.
#[test]
fn g28_gt184_the_conflicts_are_resolved_here() {
    let told = told();
    let root = told.project.root();
    // The target changed the same line on the server.
    git(told.remote.work.path(), &["switch", "-q", "main"]);
    told.remote.commit(&HEAD.replace("let b;", "let cash;"));
    let mut conflict = in_full(&told.server, &told.base, &told.remote.head());
    conflict["has_conflicts"] = true.into();
    conflict["detailed_merge_status"] = "conflict".into();
    told.server
        .answer(&format!("GET {REVIEW}?"), 200, &conflict);
    let mut rt = page(&told);
    assert!(!has(&rt, &button_key(MERGE)));
    click(&mut rt, &button_key(RESOLVE));
    wait_for(&mut rt, "the merge", |_| {
        root.join(".git/MERGE_HEAD").exists()
    });
    assert_eq!(current_branch(root), "card");
    let merged = std::fs::read_to_string(root.join(FILE)).expect("read");
    assert!(merged.contains("<<<<<<<"), "{merged}");
}

/// GT-190: a branch that is there already gets the commits that came since then, and no commit is made for it.
#[test]
fn g28_gt190_a_branch_that_is_there_already() {
    let told = told();
    let root = told.project.root();
    git(root, &["branch", "card"]);
    let mut rt = page(&told);
    click(&mut rt, &button_key(CHECKOUT));
    wait_for(&mut rt, "the new commits", |_| {
        current_branch(root) == "card" && is_on_the_disk(&told.project, FILE, &theirs())
    });
    let head = git(root, &["rev-parse", "HEAD"]);
    assert_eq!(head.trim(), told.remote.head());
}

/// GT-190: work that is not committed is not lost: git refuses the checkout, and the window says why; Smart Checkout takes the
/// work along (G2).
#[test]
fn g28_gt190_a_checkout_does_not_take_local_changes() {
    let told = told();
    let root = told.project.root();
    write(&told.project, FILE, "mine\n");
    let mut rt = page(&told);
    click(&mut rt, &button_key(CHECKOUT));
    wait_for(&mut rt, "the refusal", |rt| {
        let words = "card is not checked out: it would overwrite your changes in";
        webcyclone_ui::testing::tree_text(rt).contains(words)
    });
    assert!(is_on_the_disk(&told.project, FILE, "mine\n"));
    assert_eq!(current_branch(root), "main");
    execute(&mut rt, "git.smart-checkout", Vec::new());
    wait_for(&mut rt, "the branch", |_| current_branch(root) == "card");
    let upstream = git(root, &["rev-parse", "--abbrev-ref", "card@{upstream}"]);
    assert_eq!(upstream.trim(), "origin/card");
}
