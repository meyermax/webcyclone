//! What GitLab says of one merge request, and what the person does with it (G28, docs/decisions/0200).

use futures_lite::future::zip;
use serde_json::{Value, json};

use super::{
    super::{
        detail::{
            Act, Approvals, Conversation, Detail, Entry, Merge, Note, Obstacle, Pipeline, Progress,
            ReviewCommit, ReviewFile, Revisions, Spot,
        },
        http::Method,
        model::Stage,
        server::{Server, Trouble, escaped},
    },
    person, review, time,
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
    let own = server.ask(Method::Get, &own, None);
    let approvals = server.ask(Method::Get, &approvals, None);
    let (own, approvals) = zip(own, approvals).await;
    // A server without approvals does not know the address.
    let approvals = approvals.ok().and_then(|answer| self::approvals(&answer.value));
    detail_of(&own?.value, approvals).ok_or(Trouble::Unreadable)
}

fn detail_of(value: &Value, approvals: Option<Approvals>) -> Option<Detail> {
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
        approvals,
        can_merge: review.stage == Stage::Open && is_mergeable && may,
        squash: is("squash"),
        removes_source: is("force_remove_source_branch") || is("should_remove_source_branch"),
        is_of_a_fork: value["source_project_id"] != value["target_project_id"],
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
    add(state == "draft_status" || is("draft", true), Obstacle::Draft);
    add(state == "conflict" || is("has_conflicts", true), Obstacle::Conflicts);
    add(state == "need_rebase", Obstacle::NeedsRebase(behind));
    let of_the_checks = ["ci_must_pass", "ci_still_running", "status_checks_must_pass"];
    add(of_the_checks.contains(&state), Obstacle::Checks);
    let of_the_conversations =
        state == "discussions_not_resolved" || is("blocking_discussions_resolved", false);
    add(of_the_conversations, Obstacle::Conversations);
    add(state == "not_approved" || missing > 0, Obstacle::Approvals(missing));
    add(state == "requested_changes", Obstacle::ChangesRequested);
    add(!may, Obstacle::NotAllowed);
    let is_known = matches!(
        state,
        "" | "mergeable" | "not_open" | "draft_status" | "conflict" | "need_rebase"
            | "discussions_not_resolved" | "not_approved" | "requested_changes"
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
async fn all(server: &Server, path: &str) -> Result<Vec<Value>, Trouble> {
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
    let (said, stages) = zip(all(server, &said), all(server, &stages)).await;
    let mut entries: Vec<Entry> = said?.iter().filter_map(discussion).collect();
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
    })
}

fn spot(value: &Value) -> Option<Spot> {
    let text = |name: &str| value[name].as_str().unwrap_or_default().to_owned();
    let line = |name: &str| value[name].as_u64()?.checked_sub(1).map(|line| line as usize);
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
    let (method, rest, body) = request(act);
    let path = format!("{}{rest}", address(project, number));
    server.ask(method, &path, Some(&body)).await?;
    Ok(())
}

fn request(act: &Act) -> (Method, &'static str, Value) {
    match act {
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
