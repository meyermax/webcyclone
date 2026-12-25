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
    views::diff::talk::{COMMENT as AT_A_LINE, SAY as SAY_AT_A_LINE, number_key, talk_key},
    views::review::{
        new::{CREATE_BUTTON, DESCRIPTION, TITLE},
        page::{FILES, MERGE_NOW, MESSAGE, SQUASH, button_key, file_key, viewed_key},
        review_key,
    },
};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    shell::status_bar::item_key,
    testing::{TestProject, click, element, open_file},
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
    let asked = server.asked();
    let sent = asked.iter().find(|asked| asked.what.starts_with("POST "));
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

/// GT-189: the branch goes to the server first, then the merge request is created by what is in the fields, and its page
/// opens in the place of the tab.
#[test]
fn g30_gt189_a_merge_request_is_created_with_its_branch() {
    let told = told();
    let (server, root) = (&told.server, told.project.root());
    // The addresses to read from and to push to are apart: the server of the test gives a repository and takes none.
    let bare = told.remote.bare.path().to_str().expect("UTF-8");
    git(root, &["remote", "set-url", "--push", "origin", bare]);
    git(
        root,
        &[
            "fetch",
            "-q",
            bare,
            "+refs/heads/main:refs/remotes/origin/main",
        ],
    );
    git(root, &["switch", "-q", "-c", "sum"]);
    write(&told.project, FILE, "let sum;\n");
    git(
        root,
        &["commit", "-q", "-am", "Round the sum\n\nTo a cent."],
    );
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
    assert_eq!(element(&rt, TITLE).text.as_deref(), Some("Round the sum"));
    assert_eq!(
        element(&rt, DESCRIPTION).text.as_deref(),
        Some("To a cent.")
    );

    server.asked();
    let created = merge_request(server, 12, "Round the sum");
    server.answer(&format!("POST {list}"), 201, &created);
    click(&mut rt, CREATE_BUTTON);
    wait_for(&mut rt, "the page of the new one", |rt| has(rt, FILES));
    assert_eq!(rt.state.editor.views.len(), 1, "in the place of the tab");
    let there = git(told.remote.bare.path(), &["rev-parse", "refs/heads/sum"]);
    assert_eq!(there, git(root, &["rev-parse", "HEAD"]), "with its commits");
    let asked = server.asked();
    let sent = asked.iter().find(|asked| asked.what.starts_with("POST "));
    let body = &sent.expect("the creation").body;
    assert_eq!(
        (&body["source_branch"], &body["target_branch"]),
        (&json!("sum"), &json!("main"))
    );
    assert_eq!(body["title"], "Round the sum");
    assert_eq!(body["remove_source_branch"], true);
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

/// GT-190: work that is not committed is not lost: git refuses the checkout, and the window says why.
#[test]
fn g28_gt190_a_checkout_does_not_take_local_changes() {
    let told = told();
    let root = told.project.root();
    write(&told.project, FILE, "mine\n");
    let mut rt = page(&told);
    click(&mut rt, &button_key(CHECKOUT));
    wait_for(&mut rt, "the refusal", |rt| {
        webcyclone_ui::testing::tree_text(rt).contains("Your local changes would be overwritten")
    });
    assert!(is_on_the_disk(&told.project, FILE, "mine\n"));
    assert_eq!(current_branch(root), "main");
}
