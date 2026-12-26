//! What GitLab says of one merge request, and what the person does with it (G28, docs/decisions/0200).

use serde_json::{Value, json};

use super::{
    super::{
        detail::{
            Act, Approvals, Conversation, Detail, Entry, Merge, Note, Obstacle, Pipeline, Progress,
            ReviewCommit, ReviewFile, Reviewer, Revisions, Spot, Verdict,
        },
        http::Method,
        model::{Person, Stage},
        server::{Server, Trouble, both, escaped},
    },
    person, review, talk, time,
};
use crate::log::{ChangeKind, ChangedFile};

/// The most of what one request brings, and how many of them are asked for one list: a merge request with more files or
/// conversations is read by nobody.
const PER_PAGE: u32 = 100;
const PAGES: u32 = 30;

/// `projects/group%2Fshop/merge_requests/12`.
fn address(project: &str, number: u64) -> String {
    format!("projects/{}/merge_requests/{number}", escaped(project))
}

pub(in crate::review) async fn detail(
    server: &Server,
    project: &str,
    number: u64,
) -> Result<Detail, Trouble> {
    let path = address(project, number);
    let own = format!("{path}?include_diverged_commits_count=true&include_rebase_in_progress=true");
    let approvals = format!("{path}/approvals");
    let reviewers = format!("{path}/reviewers");
    let own = server.ask(Method::Get, &own, None);
    let approvals = server.ask(Method::Get, &approvals, None);
    let reviewers = server.ask(Method::Get, &reviewers, None);
    let (own, (approvals, reviewers)) = both(own, both(approvals, reviewers)).await;
    // An old server does not know these addresses, and says less.
    let approvals = approvals
        .ok()
        .and_then(|answer| self::approvals(&answer.value));
    let verdicts = reviewers.map_or(Value::Null, |answer| answer.value);
    detail_of(&own?.value, approvals, &verdicts).ok_or(Trouble::Unreadable)
}

/// What the reviewers said: the server may know it, else only who approved.
fn reviewers(asked: &[Person], approvals: Option<&Approvals>, verdicts: &Value) -> Vec<Reviewer> {
    let verdicts: Vec<&Value> = verdicts.as_array().into_iter().flatten().collect();
    let verdict = |person: &Person| {
        let own = verdicts.iter();
        let mut own = own.filter(|one| one["user"]["id"].as_u64() == Some(person.id));
        match own.next().and_then(|one| one["state"].as_str()) {
            Some("approved") => Verdict::Approved,
            Some("requested_changes") => Verdict::AsksForChanges,
            Some("reviewed") => Verdict::Commented,
            Some(_) => Verdict::Waits,
            None => match approvals.is_some_and(|all| all.by.iter().any(|by| by.id == person.id)) {
                true => Verdict::Approved,
                false => Verdict::Waits,
            },
        }
    };
    let asked = asked.iter().map(|person| Reviewer {
        person: person.clone(),
        verdict: verdict(person),
    });
    asked.collect()
}

fn detail_of(value: &Value, approvals: Option<Approvals>, verdicts: &Value) -> Option<Detail> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let is = |name: &str| value[name].as_bool() == Some(true);
    let review = review(value)?;
    let revisions = &value["diff_refs"];
    let pipeline = [&value["head_pipeline"], &value["pipeline"]]
        .into_iter()
        .find_map(pipeline);
    // A server that does not know the long word has the short one.
    let state = value["detailed_merge_status"].as_str();
    let is_mergeable = match state {
        Some(state) => state == "mergeable",
        None => value["merge_status"].as_str() == Some("can_be_merged"),
    };
    let may = value["user"]["can_merge"].as_bool() != Some(false);
    Some(Detail {
        description: text(&value["description"]),
        revisions: Revisions {
            base: text(&revisions["base_sha"]),
            start: text(&revisions["start_sha"]),
            head: text(&revisions["head_sha"]),
        },
        pipeline,
        obstacles: match review.stage {
            Stage::Open => obstacles(value, state.unwrap_or_default(), approvals.as_ref(), may),
            _ => Vec::new(),
        },
        reviewers: reviewers(&review.reviewers, approvals.as_ref(), verdicts),
        approvals,
        can_merge: review.stage == Stage::Open && is_mergeable && may,
        squash: is("squash"),
        removes_source: is("force_remove_source_branch") || is("should_remove_source_branch"),
        is_rebasing: is("rebase_in_progress"),
        failure: value["merge_error"].as_str().map(str::to_owned),
        review,
    })
}

/// All that keeps a merge request from being merged: the server names the first reason only, the others are in its fields.
fn obstacles(
    value: &Value,
    state: &str,
    approvals: Option<&Approvals>,
    may: bool,
) -> Vec<Obstacle> {
    let mut found = Vec::new();
    let mut add = |is_so: bool, obstacle: Obstacle| {
        if is_so && !found.contains(&obstacle) {
            found.push(obstacle);
        }
    };
    let is = |name: &str, wanted: bool| value[name].as_bool() == Some(wanted);
    let behind = value["diverged_commits_count"].as_u64().unwrap_or_default() as u32;
    let missing = approvals.map_or(0, |approvals| approvals.left);
    let is_checked_now = ["checking", "unchecked", "preparing", "approvals_syncing"];
    add(is_checked_now.contains(&state), Obstacle::Checking);
    add(
        state == "draft_status" || is("draft", true),
        Obstacle::Draft,
    );
    add(
        state == "conflict" || is("has_conflicts", true),
        Obstacle::Conflicts,
    );
    add(state == "need_rebase", Obstacle::NeedsRebase(behind));
    let of_the_checks = [
        "ci_must_pass",
        "ci_still_running",
        "status_checks_must_pass",
    ];
    add(of_the_checks.contains(&state), Obstacle::Checks);
    let of_the_conversations =
        state == "discussions_not_resolved" || is("blocking_discussions_resolved", false);
    add(of_the_conversations, Obstacle::Conversations);
    add(
        state == "not_approved" || missing > 0,
        Obstacle::Approvals(missing),
    );
    add(state == "requested_changes", Obstacle::ChangesRequested);
    add(!may, Obstacle::NotAllowed);
    let is_known = matches!(
        state,
        "" | "mergeable"
            | "not_open"
            | "draft_status"
            | "conflict"
            | "need_rebase"
            | "discussions_not_resolved"
            | "not_approved"
            | "requested_changes"
    ) || is_checked_now.contains(&state)
        || of_the_checks.contains(&state);
    add(!is_known, Obstacle::Other(state.replace('_', " ")));
    found
}

fn approvals(value: &Value) -> Option<Approvals> {
    let by = value["approved_by"].as_array()?.iter();
    Some(Approvals {
        by: by.filter_map(|one| person(&one["user"])).collect(),
        left: value["approvals_left"].as_u64().unwrap_or_default() as u32,
        is_mine: value["user_has_approved"].as_bool() == Some(true),
        may: value["user_can_approve"].as_bool() == Some(true),
        may_take_back: true,
    })
}

fn pipeline(value: &Value) -> Option<Pipeline> {
    let progress = match value["status"].as_str()? {
        "running" | "canceling" => Progress::Running,
        "success" => Progress::Passed,
        "failed" => Progress::Failed,
        "canceled" => Progress::Cancelled,
        "skipped" => Progress::Skipped,
        "manual" => Progress::Manual,
        // `created`, `waiting_for_resource`, `preparing`, `pending`, `scheduled`.
        _ => Progress::Waiting,
    };
    Some(Pipeline {
        progress,
        address: value["web_url"].as_str().unwrap_or_default().to_owned(),
    })
}

/// All the parts of a list, page after page.
pub(in crate::review) async fn all(server: &Server, path: &str) -> Result<Vec<Value>, Trouble> {
    let mut found = Vec::new();
    let mut page = 1;
    for _ in 0..PAGES {
        let path = format!("{path}?per_page={PER_PAGE}&page={page}");
        let answer = server.ask(Method::Get, &path, None).await?;
        let Value::Array(part) = answer.value else {
            return Err(Trouble::Unreadable);
        };
        found.extend(part);
        match answer.next {
            Some(next) if next > page => page = next,
            _ => break,
        }
    }
    Ok(found)
}

/// The files of a merge request, or of one of its commits.
pub(in crate::review) async fn files(
    server: &Server,
    project: &str,
    number: u64,
    commit: Option<&str>,
) -> Result<Vec<ReviewFile>, Trouble> {
    let path = match commit {
        Some(commit) => format!(
            "projects/{}/repository/commits/{}/diff",
            escaped(project),
            escaped(commit)
        ),
        None => format!("{}/diffs", address(project, number)),
    };
    let files = all(server, &path).await?;
    let mut files: Vec<ReviewFile> = files.iter().filter_map(file).collect();
    files.sort_by(|one, other| one.changed.path.cmp(&other.changed.path));
    Ok(files)
}

fn file(value: &Value) -> Option<ReviewFile> {
    let is = |name: &str| value[name].as_bool() == Some(true);
    let path = value["new_path"].as_str()?.to_owned();
    let old = value["old_path"].as_str().unwrap_or(&path).to_owned();
    let kind = match () {
        () if is("new_file") => ChangeKind::Added,
        () if is("deleted_file") => ChangeKind::Deleted,
        () if is("renamed_file") => ChangeKind::Renamed,
        () => ChangeKind::Modified,
    };
    let words = ["old_path", "new_path", "a_mode", "b_mode", "diff"];
    let words = words.map(|name| value[name].as_str().unwrap_or_default());
    Some(ReviewFile {
        mark: mark(&words.join("\n")),
        changed: ChangedFile {
            kind,
            old_path: (kind == ChangeKind::Renamed).then_some(old),
            path,
        },
    })
}

/// FNV-1a: it is kept between the runs of the program, so it is the same in all of them.
fn mark(text: &str) -> String {
    let mark = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |mark, byte| {
        (mark ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{mark:016x}")
}

/// The commits of a merge request, the newest first.
pub(in crate::review) async fn commits(
    server: &Server,
    project: &str,
    number: u64,
) -> Result<Vec<ReviewCommit>, Trouble> {
    let path = format!("{}/commits", address(project, number));
    let commits = all(server, &path).await?;
    Ok(commits.iter().filter_map(commit).collect())
}

fn commit(value: &Value) -> Option<ReviewCommit> {
    let text = |name: &str| value[name].as_str().unwrap_or_default().to_owned();
    Some(ReviewCommit {
        id: value["id"].as_str()?.to_owned(),
        parent: value["parent_ids"][0].as_str().map(str::to_owned),
        subject: text("title"),
        author: text("author_name"),
        time: time(&value["authored_date"]),
    })
}

/// The conversations and the events, the oldest first.
pub(in crate::review) async fn timeline(
    server: &Server,
    project: &str,
    number: u64,
) -> Result<Vec<Entry>, Trouble> {
    let path = address(project, number);
    let (said, stages) = (
        format!("{path}/discussions"),
        format!("{path}/resource_state_events"),
    );
    let main = both(all(server, &said), all(server, &stages));
    let more = both(
        talk::drafts(server, &path),
        talk::reactions(server, project, number),
    );
    let ((said, stages), (drafts, reactions)) = both(main, more).await;
    let mut entries: Vec<Entry> = said?.iter().filter_map(discussion).collect();
    talk::add_reactions(&mut entries, reactions);
    talk::add_drafts(&mut entries, drafts);
    // A server without these events still has the conversations.
    entries.extend(stages.unwrap_or_default().iter().filter_map(stage));
    entries.sort_by_key(Entry::time);
    Ok(entries)
}

fn stage(value: &Value) -> Option<Entry> {
    Some(Entry::Stage {
        by: person(&value["user"]).unwrap_or_default(),
        stage: match value["state"].as_str()? {
            "closed" => Stage::Closed,
            "merged" => Stage::Merged,
            "reopened" => Stage::Open,
            _ => return None,
        },
        time: time(&value["created_at"]),
    })
}

fn discussion(value: &Value) -> Option<Entry> {
    let all = value["notes"].as_array()?;
    let first = all.first()?;
    if first["system"].as_bool() == Some(true) {
        return Some(Entry::Event {
            by: person(&first["author"]).unwrap_or_default(),
            what: event(first["body"].as_str().unwrap_or_default()),
            time: time(&first["created_at"]),
        });
    }
    let mut resolvable = all
        .iter()
        .filter(|note| note["resolvable"].as_bool() == Some(true))
        .peekable();
    let is_resolved = resolvable
        .peek()
        .is_some()
        .then(|| resolvable.all(|note| note["resolved"].as_bool() == Some(true)));
    Some(Entry::Conversation(Conversation {
        id: value["id"].as_str()?.to_owned(),
        notes: all.iter().filter_map(note).collect(),
        spot: spot(&first["position"]),
        is_resolved,
    }))
    .filter(|entry| !matches!(entry, Entry::Conversation(one) if one.notes.is_empty()))
}

pub(super) fn note(value: &Value) -> Option<Note> {
    let (created, updated) = (time(&value["created_at"]), time(&value["updated_at"]));
    Some(Note {
        id: value["id"].as_u64()?,
        author: person(&value["author"]).unwrap_or_default(),
        body: value["body"].as_str().unwrap_or_default().to_owned(),
        created,
        // To resolve a conversation changes the time too, but not in the same way on every server: a minute is no edit.
        is_edited: updated > created + 60 && value["resolvable"].as_bool() != Some(true),
        is_draft: false,
        reactions: Vec::new(),
    })
}

pub(super) fn spot(value: &Value) -> Option<Spot> {
    let text = |name: &str| value[name].as_str().unwrap_or_default().to_owned();
    let line = |name: &str| {
        value[name]
            .as_u64()?
            .checked_sub(1)
            .map(|line| line as usize)
    };
    let path = value["new_path"].as_str()?.to_owned();
    Some(Spot {
        old_path: value["old_path"].as_str().unwrap_or(&path).to_owned(),
        path,
        old_line: line("old_line"),
        new_line: line("new_line"),
        revisions: Revisions {
            base: text("base_sha"),
            start: text("start_sha"),
            head: text("head_sha"),
        },
    })
}

/// The first line of an event without its marks: `added **2 commits**` and a list in HTML under it.
fn event(body: &str) -> String {
    let line = body.lines().next().unwrap_or_default();
    line.replace("**", "").replace('`', "").trim().to_owned()
}

/// The bytes of a file in a commit; `None`: it is not there.
pub(in crate::review) async fn text(
    server: &Server,
    project: &str,
    commit: &str,
    path: &str,
) -> Result<Option<Vec<u8>>, Trouble> {
    let path = format!(
        "projects/{}/repository/files/{}/raw?ref={}",
        escaped(project),
        escaped(path),
        escaped(commit)
    );
    match server.bytes(&path).await {
        Ok(bytes) => Ok(Some(bytes)),
        Err(Trouble::NotFound) => Ok(None),
        Err(trouble) => Err(trouble),
    }
}

/// Does what the person asked for.
pub(in crate::review) async fn act(
    server: &Server,
    project: &str,
    number: u64,
    act: &Act,
) -> Result<(), Trouble> {
    match act {
        Act::AskAgain(person) => {
            return ask_again(server, project, number, person.id).await;
        }
        Act::Say(say) => return talk::say(server, &address(project, number), say).await,
        _ => {}
    }
    let (method, rest, body) = request(act);
    let path = format!("{}{rest}", address(project, number));
    server.ask(method, &path, Some(&body)).await?;
    Ok(())
}

/// The one thing that GitLab has in GraphQL only.
async fn ask_again(
    server: &Server,
    project: &str,
    number: u64,
    person: u64,
) -> Result<(), Trouble> {
    let answer = server
        .graph(&question_again(project, number, person))
        .await?;
    let refused = [
        &answer["errors"],
        &answer["data"]["mergeRequestReviewerRereview"]["errors"],
    ];
    let words = refused.into_iter().filter_map(Value::as_array).flatten();
    let words = words.filter_map(|error| error.as_str().or(error["message"].as_str()));
    let words: Vec<&str> = words.collect();
    match words.is_empty() {
        true => Ok(()),
        false => Err(Trouble::Refused {
            status: 200,
            words: words.join("; "),
        }),
    }
}

fn question_again(project: &str, number: u64, person: u64) -> Value {
    json!({
        "query": "mutation($input: MergeRequestReviewerRereviewInput!) \
                  { mergeRequestReviewerRereview(input: $input) { errors } }",
        "variables": {"input": {
            "projectPath": project,
            "iid": number.to_string(),
            "userId": format!("gid://gitlab/User/{person}"),
        }},
    })
}

fn request(act: &Act) -> (Method, &'static str, Value) {
    match act {
        // Not by this way: `ask_again`, `talk::say`.
        Act::AskAgain(_) | Act::Say(_) => (Method::Get, "", Value::Null),
        // An empty list is said by a zero.
        Act::Reviewers(people) if people.is_empty() => {
            (Method::Put, "", json!({"reviewer_ids": [0]}))
        }
        Act::Reviewers(people) => {
            let ids: Vec<u64> = people.iter().map(|person| person.id).collect();
            (Method::Put, "", json!({"reviewer_ids": ids}))
        }
        Act::Approve { head } => (Method::Post, "/approve", json!({"sha": head})),
        Act::TakeApprovalBack => (Method::Post, "/unapprove", json!({})),
        Act::Rebase => (Method::Put, "/rebase", json!({})),
        Act::Close => (Method::Put, "", json!({"state_event": "close"})),
        Act::Reopen => (Method::Put, "", json!({"state_event": "reopen"})),
        Act::Post { title } => (Method::Put, "", json!({"title": title})),
        Act::Merge(Merge {
            head,
            message,
            squash,
            removes_source,
        }) => {
            let mut body = json!({
                "sha": head, "squash": squash, "should_remove_source_branch": removes_source,
            });
            if let Some(message) = message {
                // With a squash the commit of the changes has the message, the one of the merge its own.
                let name = match squash {
                    true => "squash_commit_message",
                    false => "merge_commit_message",
                };
                body[name] = message.as_str().into();
            }
            (Method::Put, "/merge", body)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one() -> Value {
        json!({
            "iid": 12, "title": "Draft: Pay by card", "draft": true, "state": "opened",
            "source_branch": "card", "target_branch": "main",
            "source_project_id": 3, "target_project_id": 3,
            "author": {"id": 5, "username": "petrov", "name": "Petrov"},
            "reviewers": [
                {"id": 7, "username": "ivanova", "name": "Ivanova"},
                {"id": 8, "username": "sidorov", "name": "Sidorov"},
            ],
            "description": "Why",
            "diff_refs": {"base_sha": "b1", "start_sha": "s1", "head_sha": "h1"},
            "head_pipeline": {"status": "running", "web_url": "http://localhost/p/5"},
            "detailed_merge_status": "draft_status", "has_conflicts": true,
            "blocking_discussions_resolved": false, "diverged_commits_count": 4,
            "squash": true, "force_remove_source_branch": true,
            "user": {"can_merge": true},
        })
    }

    #[test]
    fn g28_gt183_a_merge_request_as_the_server_says_it() {
        let approvals = json!({
            "approved_by": [{"user": {"id": 8, "username": "sidorov", "name": "Sidorov"}}],
            "approvals_left": 1, "user_has_approved": false, "user_can_approve": true,
        });
        let detail = detail_of(&one(), super::approvals(&approvals), &Value::Null).unwrap();
        assert_eq!(detail.review.title, "Pay by card");
        assert!(!detail.review.is_of_a_fork);
        let revisions = Revisions {
            base: "b1".into(),
            start: "s1".into(),
            head: "h1".into(),
        };
        assert_eq!(detail.revisions, revisions);
        let pipeline = detail.pipeline.unwrap();
        assert_eq!(pipeline.progress, Progress::Running);
        assert_eq!(pipeline.address, "http://localhost/p/5");
        assert!(detail.squash && detail.removes_source && !detail.is_rebasing);
        assert!(!detail.can_merge);
        // The server names one reason, the others are in its fields.
        assert_eq!(
            detail.obstacles,
            [
                Obstacle::Draft,
                Obstacle::Conflicts,
                Obstacle::Conversations,
                Obstacle::Approvals(1),
            ]
        );
        let verdicts = detail.reviewers.iter().map(|one| one.verdict);
        let verdicts: Vec<Verdict> = verdicts.collect();
        assert_eq!(verdicts, [Verdict::Waits, Verdict::Approved]);

        let said = json!([
            {"user": {"id": 7}, "state": "requested_changes"},
            {"user": {"id": 8}, "state": "reviewed"},
        ]);
        let detail = detail_of(&one(), None, &said).unwrap();
        let verdicts = detail.reviewers.iter().map(|one| one.verdict);
        let verdicts: Vec<Verdict> = verdicts.collect();
        assert_eq!(verdicts, [Verdict::AsksForChanges, Verdict::Commented]);
        assert_eq!(detail.approvals, None);
    }

    #[test]
    fn g28_gt184_why_it_cannot_be_merged() {
        let of = |status: &str, may: bool| {
            let value = json!({"diverged_commits_count": 4});
            obstacles(&value, status, None, may)
        };
        assert!(of("mergeable", true).is_empty());
        assert_eq!(of("mergeable", false), [Obstacle::NotAllowed]);
        assert_eq!(of("need_rebase", true), [Obstacle::NeedsRebase(4)]);
        assert_eq!(of("ci_still_running", true), [Obstacle::Checks]);
        assert_eq!(of("checking", true), [Obstacle::Checking]);
        assert_eq!(of("not_approved", true), [Obstacle::Approvals(0)]);
        assert_eq!(of("requested_changes", true), [Obstacle::ChangesRequested]);
        let other = Obstacle::Other("jira association missing".into());
        assert_eq!(of("jira_association_missing", true), [other]);

        // What is merged waits for nothing, whatever the fields say.
        let mut merged = one();
        merged["state"] = "merged".into();
        let detail = detail_of(&merged, None, &Value::Null).unwrap();
        assert!(detail.obstacles.is_empty());
        // An old server has only the short word.
        let mut old = json!({"merge_status": "can_be_merged", "draft": false});
        for name in ["iid", "title", "state", "source_branch", "target_branch"] {
            old[name] = one()[name].clone();
        }
        assert!(detail_of(&old, None, &Value::Null).unwrap().can_merge);
        old["user"]["can_merge"] = false.into();
        let forbidden = detail_of(&old, None, &Value::Null).unwrap();
        assert!(!forbidden.can_merge, "the person may not");
        old["user"]["can_merge"] = true.into();
        old["merge_status"] = "cannot_be_merged".into();
        assert!(!detail_of(&old, None, &Value::Null).unwrap().can_merge);
    }

    #[test]
    fn g28_gt183_a_file_and_the_mark_of_its_change() {
        let value = json!({
            "old_path": "a.ts", "new_path": "b.ts", "renamed_file": true, "new_file": false,
            "deleted_file": false, "diff": "@@ -1 +1 @@\n-a\n+b\n",
        });
        let one = file(&value).unwrap();
        assert_eq!(one.changed.kind, ChangeKind::Renamed);
        assert_eq!(one.changed.old_path.as_deref(), Some("a.ts"));
        assert_eq!(one.changed.path, "b.ts");
        assert_eq!(file(&value).unwrap().mark, one.mark);
        let mut again = value.clone();
        again["diff"] = "@@ -1 +1 @@\n-a\n+c\n".into();
        assert_ne!(file(&again).unwrap().mark, one.mark);
        again["renamed_file"] = false.into();
        again["new_file"] = true.into();
        let new = file(&again).unwrap().changed;
        assert_eq!((new.kind, new.old_path), (ChangeKind::Added, None));
        // The known value of the algorithm: a mark is kept between the versions of the program.
        assert_eq!(mark(""), "cbf29ce484222325");
        assert_eq!(mark("a"), "af63dc4c8601ec8c");
    }

    #[test]
    fn g28_gt183_the_conversations_and_the_events() {
        let note = |body: &str, resolved: bool| {
            json!({
                "id": 1, "body": body, "author": {"id": 5, "username": "petrov"},
                "created_at": "2026-12-20T10:00:00Z", "updated_at": "2026-12-20T10:00:00Z",
                "resolvable": true, "resolved": resolved, "system": false,
                "position": {
                    "base_sha": "b1", "start_sha": "s1", "head_sha": "h1",
                    "old_path": "a.ts", "new_path": "a.ts", "old_line": null, "new_line": 12,
                },
            })
        };
        let value = json!({"id": "d1", "notes": [note("Why?", true), note("So", false)]});
        let Some(Entry::Conversation(said)) = discussion(&value) else {
            panic!("no conversation");
        };
        assert_eq!(said.is_resolved, Some(false), "one of them is not");
        assert_eq!(said.notes.len(), 2);
        let spot = said.spot.unwrap();
        assert_eq!((spot.new_line, spot.old_line), (Some(11), None));
        assert_eq!(spot.revisions.head, "h1");

        // Some servers write the note a moment after they have made it.
        let edited = |updated: &str, resolvable: bool| {
            let mut value = note("Why?", false);
            value["resolvable"] = resolvable.into();
            value["updated_at"] = updated.into();
            super::note(&value).unwrap().is_edited
        };
        assert!(!edited("2026-12-20T10:00:40Z", false));
        assert!(edited("2026-12-20T10:05:00Z", false));
        assert!(!edited("2026-12-20T10:05:00Z", true), "it may be resolved");

        let mut event = note("added **2 commits**\n\n<ul><li>…</li></ul>", false);
        event["system"] = true.into();
        let Some(Entry::Event { what, .. }) = discussion(&json!({"id": "e", "notes": [event]}))
        else {
            panic!("no event");
        };
        assert_eq!(what, "added 2 commits");
        assert_eq!(discussion(&json!({"id": "e", "notes": []})), None);
        let closed = json!({"state": "closed", "created_at": "2026-12-20T10:00:00Z"});
        assert!(matches!(
            stage(&closed),
            Some(Entry::Stage {
                stage: Stage::Closed,
                ..
            })
        ));
    }

    #[test]
    fn g28_gt188_what_the_person_does_as_the_server_hears_it() {
        let head = "h1".to_owned();
        let (method, path, body) = request(&Act::Approve { head: head.clone() });
        assert_eq!((method, path), (Method::Post, "/approve"));
        assert_eq!(body, json!({"sha": "h1"}));
        let merge = |message: Option<&str>, squash| {
            Act::Merge(Merge {
                head: head.clone(),
                message: message.map(str::to_owned),
                squash,
                removes_source: true,
            })
        };
        let (method, path, body) = request(&merge(None, false));
        assert_eq!((method, path), (Method::Put, "/merge"));
        let plain = json!({"sha": "h1", "squash": false, "should_remove_source_branch": true});
        assert_eq!(body, plain);
        let (.., body) = request(&merge(Some("Pay"), true));
        assert_eq!(body["squash_commit_message"], "Pay");
        assert_eq!(body["merge_commit_message"], Value::Null);
        let (.., body) = request(&merge(Some("Pay"), false));
        assert_eq!(body["merge_commit_message"], "Pay");
        let person = |id| Person {
            id,
            ..Person::default()
        };
        let (.., body) = request(&Act::Reviewers(vec![person(7), person(8)]));
        assert_eq!(body, json!({"reviewer_ids": [7, 8]}));
        let (.., body) = request(&Act::Reviewers(Vec::new()));
        assert_eq!(body, json!({"reviewer_ids": [0]}), "nobody");
        let asked = question_again("team/shop", 12, 7);
        let input = &asked["variables"]["input"];
        assert_eq!(input["userId"], "gid://gitlab/User/7");
        assert_eq!(
            (&input["iid"], &input["projectPath"]),
            (&json!("12"), &json!("team/shop"))
        );
    }
}
