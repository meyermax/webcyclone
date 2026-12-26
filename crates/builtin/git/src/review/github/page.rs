//! What GitHub says of one pull request, and what the person does with it (G54, GT-196, docs/decisions/0200).

use serde_json::{Value, json};

use super::{
    super::{
        detail::{
            Act, Approvals, Detail, Merge, Obstacle, Pipeline, Progress, ReviewCommit, ReviewFile,
            Reviewer, Revisions, Verdict,
        },
        gitlab::{page::all, time},
        http::Method,
        model::{Person, Stage},
        server::{Server, Trouble, both, escaped},
    },
    common, person, repository, talk,
};
use crate::log::{ChangeKind, ChangedFile};

/// `repos/owner/shop/pulls/12`.
fn address(project: &str, number: u64) -> String {
    format!("{}/pulls/{number}", repository(project))
}

pub(in crate::review) async fn detail(
    server: &Server,
    project: &str,
    number: u64,
) -> Result<Detail, Trouble> {
    let (own, path) = (repository(project), address(project, number));
    let answer = server.ask(Method::Get, &path, None).await?;
    let value = answer.value;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let (base, head) = (text(&value["base"]["sha"]), text(&value["head"]["sha"]));
    // The difference begins where the branch left the target, not at the target as it is now.
    let compared = format!(
        "{own}/compare/{}...{}?per_page=1",
        escaped(&base),
        escaped(&head)
    );
    let checks = format!("{own}/commits/{}/check-runs?per_page=100", escaped(&head));
    let reviews = format!("{path}/reviews");
    let (compared, (checks, reviews)) = both(
        server.ask(Method::Get, &compared, None),
        both(
            server.ask(Method::Get, &checks, None),
            all(server, &reviews),
        ),
    )
    .await;
    let left_at = compared.map(|answer| text(&answer.value["merge_base_commit"]["sha"]));
    let revisions = Revisions {
        base: left_at
            .ok()
            .filter(|sha| !sha.is_empty())
            .unwrap_or(base.clone()),
        start: base,
        head,
    };
    let checks = checks.map_or(Value::Null, |answer| answer.value);
    let reviews = reviews.unwrap_or_default();
    detail_of(&value, revisions, &checks, &reviews, server.me.id).ok_or(Trouble::Unreadable)
}

fn detail_of(
    value: &Value,
    revisions: Revisions,
    checks: &Value,
    reviews: &[Value],
    me: u64,
) -> Option<Detail> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut review = common(value)?;
    if value["merged"].as_bool() == Some(true) {
        review.stage = Stage::Merged;
    }
    let (base, head) = (&value["base"], &value["head"]);
    (review.source, review.target) = (text(&head["ref"]), text(&base["ref"]));
    review.is_of_a_fork = head["repo"]["id"] != base["repo"]["id"];
    let state = value["mergeable_state"].as_str().unwrap_or_default();
    review.has_conflicts = state == "dirty";
    let is_open = review.stage == Stage::Open;
    let verdicts = verdicts(reviews);
    let said = |wanted: Verdict| verdicts.iter().filter(move |(_, own)| *own == wanted);
    let by: Vec<Person> = said(Verdict::Approved)
        .map(|(person, _)| person.clone())
        .collect();
    let asks_for_changes = said(Verdict::AsksForChanges).next().is_some();
    // Who is asked again is among the asked ones, whatever they said before.
    let asked = review.reviewers.iter().map(|person| Reviewer {
        person: person.clone(),
        verdict: Verdict::Waits,
    });
    let mut reviewers: Vec<Reviewer> = asked.collect();
    for (person, verdict) in &verdicts {
        let is_asked = reviewers.iter().any(|one| one.person.id == person.id);
        if !is_asked && person.id != review.author.id {
            reviewers.push(Reviewer {
                person: person.clone(),
                verdict: *verdict,
            });
        }
    }
    Some(Detail {
        description: text(&value["body"]),
        revisions,
        pipeline: pipeline(checks, &format!("{}/checks", review.address)),
        obstacles: match is_open {
            true => obstacles(state, review.is_draft, asks_for_changes),
            false => Vec::new(),
        },
        approvals: Some(Approvals {
            is_mine: by.iter().any(|person| person.id == me),
            may: is_open && review.author.id != me,
            may_take_back: false,
            left: 0,
            by,
        }),
        reviewers,
        // The checks that nobody demands may fail: `unstable`.
        can_merge: is_open && matches!(state, "clean" | "unstable" | "has_hooks"),
        squash: false,
        removes_source: base["repo"]["delete_branch_on_merge"].as_bool() == Some(true),
        is_rebasing: false,
        failure: None,
        review,
    })
}

/// The last word of each reviewer: a comment does not take an approval back.
fn verdicts(reviews: &[Value]) -> Vec<(Person, Verdict)> {
    let mut verdicts: Vec<(Person, Verdict)> = Vec::new();
    for review in reviews {
        let Some(by) = person(&review["user"]) else {
            continue;
        };
        let verdict = match review["state"].as_str() {
            Some("APPROVED") => Verdict::Approved,
            Some("CHANGES_REQUESTED") => Verdict::AsksForChanges,
            Some("COMMENTED") => Verdict::Commented,
            Some("DISMISSED") => Verdict::Waits,
            _ => continue,
        };
        match verdicts.iter_mut().find(|(known, _)| known.id == by.id) {
            Some((_, Verdict::Approved | Verdict::AsksForChanges))
                if verdict == Verdict::Commented => {}
            Some((_, known)) => *known = verdict,
            None => verdicts.push((by, verdict)),
        }
    }
    verdicts
}

fn obstacles(state: &str, is_draft: bool, asks_for_changes: bool) -> Vec<Obstacle> {
    let mut found = Vec::new();
    if is_draft {
        found.push(Obstacle::Draft);
    }
    match state {
        "dirty" => found.push(Obstacle::Conflicts),
        "behind" => found.push(Obstacle::NeedsRebase(0)),
        "unknown" | "" => found.push(Obstacle::Checking),
        // The rules of the branch: a review, a check, a signature; the server does not say which.
        "blocked" if !asks_for_changes => found.push(Obstacle::Rules),
        _ => {}
    }
    if asks_for_changes {
        found.push(Obstacle::ChangesRequested);
    }
    found
}

/// All the checks of the last commit as one: one that failed says more than the ones that still run.
fn pipeline(checks: &Value, address: &str) -> Option<Pipeline> {
    let runs = checks["check_runs"].as_array()?;
    let is = |run: &Value, wanted: &[&str]| {
        let conclusion = run["conclusion"].as_str().unwrap_or_default();
        wanted.contains(&conclusion)
    };
    let has = |wanted: &[&str]| runs.iter().any(|run| is(run, wanted));
    let runs_now = runs.iter().any(|run| run["status"] == "in_progress");
    let waits = runs.iter().any(|run| run["status"] != "completed");
    let progress = match () {
        () if runs.is_empty() => return None,
        () if has(&["failure", "timed_out", "startup_failure"]) => Progress::Failed,
        () if has(&["action_required"]) => Progress::Manual,
        () if runs_now => Progress::Running,
        () if waits => Progress::Waiting,
        () if has(&["cancelled", "stale"]) => Progress::Cancelled,
        () if runs.iter().all(|run| is(run, &["skipped", "neutral"])) => Progress::Skipped,
        () => Progress::Passed,
    };
    Some(Pipeline {
        progress,
        address: address.to_owned(),
    })
}

/// The files of a pull request, or of one of its commits.
pub(in crate::review) async fn files(
    server: &Server,
    project: &str,
    number: u64,
    commit: Option<&str>,
) -> Result<Vec<ReviewFile>, Trouble> {
    let values = match commit {
        Some(commit) => {
            let path = format!("{}/commits/{}", repository(project), escaped(commit));
            let answer = server.ask(Method::Get, &path, None).await?;
            answer.value["files"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        }
        None => all(server, &format!("{}/files", address(project, number))).await?,
    };
    let mut files: Vec<ReviewFile> = values.iter().filter_map(file).collect();
    files.sort_by(|one, other| one.changed.path.cmp(&other.changed.path));
    Ok(files)
}

fn file(value: &Value) -> Option<ReviewFile> {
    let path = value["filename"].as_str()?.to_owned();
    let status = value["status"].as_str().unwrap_or_default();
    let kind = match status {
        "added" => ChangeKind::Added,
        "removed" => ChangeKind::Deleted,
        "renamed" => ChangeKind::Renamed,
        "copied" => ChangeKind::Copied,
        _ => ChangeKind::Modified,
    };
    let old = value["previous_filename"].as_str().map(str::to_owned);
    // The sum of the new text: the same change has the same one.
    let sum = value["sha"].as_str().unwrap_or_default();
    Some(ReviewFile {
        mark: format!("{status} {sum}"),
        changed: ChangedFile {
            kind,
            old_path: old.filter(|_| matches!(kind, ChangeKind::Renamed | ChangeKind::Copied)),
            path,
        },
    })
}

/// The commits of a pull request, the newest first: the server has the oldest first.
pub(in crate::review) async fn commits(
    server: &Server,
    project: &str,
    number: u64,
) -> Result<Vec<ReviewCommit>, Trouble> {
    let commits = all(server, &format!("{}/commits", address(project, number))).await?;
    Ok(newest_first(&commits))
}

fn newest_first(commits: &[Value]) -> Vec<ReviewCommit> {
    commits.iter().rev().filter_map(commit).collect()
}

fn commit(value: &Value) -> Option<ReviewCommit> {
    let own = &value["commit"];
    let message = own["message"].as_str().unwrap_or_default();
    Some(ReviewCommit {
        id: value["sha"].as_str()?.to_owned(),
        parent: value["parents"][0]["sha"].as_str().map(str::to_owned),
        subject: message.lines().next().unwrap_or_default().to_owned(),
        author: own["author"]["name"].as_str().unwrap_or_default().into(),
        time: time(&own["author"]["date"]),
    })
}

/// The bytes of a file in a commit; `None`: it is not there.
pub(in crate::review) async fn text(
    server: &Server,
    project: &str,
    commit: &str,
    path: &str,
) -> Result<Option<Vec<u8>>, Trouble> {
    let path: Vec<String> = path.split('/').map(escaped).collect();
    let path = format!(
        "{}/contents/{}?ref={}",
        repository(project),
        path.join("/"),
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
    let path = address(project, number);
    match act {
        Act::Say(say) => return talk::say(server, project, number, say).await,
        Act::Post { .. } => return post(server, &path).await,
        Act::Reviewers(wanted) => return set_reviewers(server, &path, wanted).await,
        Act::Merge(merge) => {
            let (method, rest, body) = request(act)?;
            server
                .ask(method, &format!("{path}{rest}"), Some(&body))
                .await?;
            if merge.removes_source {
                remove_the_branch(server, project, &path).await;
            }
            return Ok(());
        }
        _ => {}
    }
    let (method, rest, body) = request(act)?;
    server
        .ask(method, &format!("{path}{rest}"), Some(&body))
        .await?;
    Ok(())
}

fn request(act: &Act) -> Result<(Method, &'static str, Value), Trouble> {
    Ok(match act {
        Act::Approve { head } => (
            Method::Post,
            "/reviews",
            json!({"commit_id": head, "event": "APPROVE"}),
        ),
        // The target comes into the branch: GitHub does not rebase it.
        Act::Rebase => (Method::Put, "/update-branch", json!({})),
        Act::Close => (Method::Patch, "", json!({"state": "closed"})),
        Act::Reopen => (Method::Patch, "", json!({"state": "open"})),
        Act::AskAgain(person) => (
            Method::Post,
            "/requested_reviewers",
            json!({"reviewers": [person.login]}),
        ),
        Act::Merge(Merge {
            head,
            message,
            squash,
            ..
        }) => {
            let method = if *squash { "squash" } else { "merge" };
            let mut body = json!({"sha": head, "merge_method": method});
            if let Some(message) = message {
                // The first line is the title of the commit.
                let (title, rest) = message.split_once('\n').unwrap_or((message, ""));
                body["commit_title"] = title.trim().into();
                body["commit_message"] = rest.trim().into();
            }
            (Method::Put, "/merge", body)
        }
        // The page does not offer it.
        Act::TakeApprovalBack => return Err(Trouble::NotFound),
        Act::Post { .. } | Act::Reviewers(_) | Act::Say(_) => return Err(Trouble::NotFound),
    })
}

/// A draft becomes ready in GraphQL only.
async fn post(server: &Server, path: &str) -> Result<(), Trouble> {
    let answer = server.ask(Method::Get, path, None).await?;
    let id = &answer.value["node_id"];
    let question = json!({
        "query": "mutation($id: ID!) { markPullRequestReadyForReview(input: {pullRequestId: $id}) \
                  { pullRequest { isDraft } } }",
        "variables": {"id": id},
    });
    done(&server.graph(&question).await?)
}

/// A refusal in GraphQL is an answer with the status 200.
pub(super) fn done(answer: &Value) -> Result<(), Trouble> {
    let errors = answer["errors"].as_array().into_iter().flatten();
    let words: Vec<&str> = errors
        .filter_map(|error| error["message"].as_str())
        .collect();
    match words.is_empty() {
        true => Ok(()),
        false => Err(Trouble::Refused {
            status: 200,
            words: words.join("; "),
        }),
    }
}

/// The server adds and takes away: what differs from the ones who are asked now.
async fn set_reviewers(server: &Server, path: &str, wanted: &[Person]) -> Result<(), Trouble> {
    let answer = server.ask(Method::Get, path, None).await?;
    let now = answer.value["requested_reviewers"].as_array().cloned();
    let now: Vec<Person> = now.unwrap_or_default().iter().filter_map(person).collect();
    let without = |people: &[Person], others: &[Person]| -> Vec<String> {
        let people = people.iter();
        let people = people.filter(|one| others.iter().all(|other| other.id != one.id));
        people.map(|one| one.login.clone()).collect()
    };
    let path = format!("{path}/requested_reviewers");
    let changes = [
        (Method::Post, without(wanted, &now)),
        (Method::Delete, without(&now, wanted)),
    ];
    for (method, logins) in changes {
        if !logins.is_empty() {
            let body = json!({"reviewers": logins});
            server.ask(method, &path, Some(&body)).await?;
        }
    }
    Ok(())
}

/// The branch that goes after the merge of a pull request. The one of a fork stays, and so does the main branch of the
/// repository, which a pull request into a branch of a release may come from.
fn branch_to_remove(value: &Value) -> Option<&str> {
    let (base, head) = (&value["base"], &value["head"]);
    let repository = base["repo"]["id"].as_u64()?;
    let is_own = head["repo"]["id"].as_u64() == Some(repository);
    let stays = [&base["ref"], &base["repo"]["default_branch"]];
    let branch = head["ref"].as_str().filter(|branch| !branch.is_empty())?;
    (is_own && stays.iter().all(|one| *one != branch)).then_some(branch)
}

/// The merge is done: a branch that is not deleted is no trouble of it.
async fn remove_the_branch(server: &Server, project: &str, path: &str) {
    let Ok(answer) = server.ask(Method::Get, path, None).await else {
        return;
    };
    if let Some(branch) = branch_to_remove(&answer.value) {
        let branch: Vec<String> = branch.split('/').map(escaped).collect();
        let path = format!(
            "{}/git/refs/heads/{}",
            repository(project),
            branch.join("/")
        );
        let _ = server.ask(Method::Delete, &path, None).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one() -> Value {
        json!({
            "number": 12, "title": "Pay by card", "state": "open", "draft": false,
            "merged": false, "body": "Why", "html_url": "http://localhost/pull/12",
            "user": {"id": 5, "login": "petrov"},
            "requested_reviewers": [{"id": 8, "login": "bob"}],
            "mergeable_state": "clean",
            "base": {"ref": "main", "sha": "b", "repo": {"id": 1, "delete_branch_on_merge": true}},
            "head": {"ref": "card", "sha": "h", "repo": {"id": 1}},
        })
    }

    fn said(id: u64, login: &str, state: &str) -> Value {
        json!({"user": {"id": id, "login": login}, "state": state})
    }

    fn of(value: &Value, reviews: &[Value]) -> Detail {
        detail_of(value, Revisions::default(), &Value::Null, reviews, 7).unwrap()
    }

    #[test]
    fn g54_gt196_a_pull_request_as_the_server_says_it() {
        let reviews = [
            said(7, "ann", "APPROVED"),
            said(7, "ann", "COMMENTED"),
            said(8, "bob", "CHANGES_REQUESTED"),
            said(9, "eve", "COMMENTED"),
            said(5, "petrov", "COMMENTED"),
        ];
        let detail = of(&one(), &reviews);
        assert_eq!(
            (&*detail.review.source, &*detail.review.target),
            ("card", "main")
        );
        assert!(detail.can_merge && detail.removes_source && !detail.review.is_of_a_fork);
        let approvals = detail.approvals.unwrap();
        assert!(approvals.is_mine && approvals.may && !approvals.may_take_back);
        // Bob was asked again; the author is no reviewer.
        let verdicts = detail.reviewers.iter();
        let verdicts: Vec<(&str, Verdict)> = verdicts
            .map(|one| (one.person.login.as_str(), one.verdict))
            .collect();
        assert_eq!(
            verdicts,
            [
                ("bob", Verdict::Waits),
                ("ann", Verdict::Approved),
                ("eve", Verdict::Commented),
            ]
        );
        assert_eq!(detail.obstacles, [Obstacle::ChangesRequested]);
        assert_eq!(detail.pipeline, None);

        // Nobody approves what is their own.
        let mut own = one();
        own["user"] = json!({"id": 7, "login": "ann"});
        assert!(!of(&own, &[]).approvals.unwrap().may);

        let mut fork = one();
        fork["head"]["repo"]["id"] = 2.into();
        assert!(of(&fork, &[]).review.is_of_a_fork);
        let mut merged = one();
        merged["merged"] = true.into();
        merged["state"] = "closed".into();
        let merged = of(&merged, &[]);
        assert_eq!(merged.review.stage, Stage::Merged);
        assert!(!merged.can_merge && merged.obstacles.is_empty());
        assert!(!merged.approvals.unwrap().may);
    }

    #[test]
    fn g54_gt196_why_it_cannot_be_merged() {
        let state = |state: &str| {
            let mut value = one();
            value["mergeable_state"] = state.into();
            let detail = of(&value, &[]);
            (detail.can_merge, detail.obstacles)
        };
        assert_eq!(state("clean"), (true, vec![]));
        assert_eq!(state("unstable"), (true, vec![]));
        assert_eq!(state("dirty"), (false, vec![Obstacle::Conflicts]));
        assert_eq!(state("behind"), (false, vec![Obstacle::NeedsRebase(0)]));
        assert_eq!(state("blocked"), (false, vec![Obstacle::Rules]));
        assert_eq!(state("unknown"), (false, vec![Obstacle::Checking]));
        // The rules of the branch are not named beside the reviewer who asks for changes: that is what they say.
        let mut value = one();
        value["mergeable_state"] = "blocked".into();
        let detail = of(&value, &[said(9, "eve", "CHANGES_REQUESTED")]);
        assert_eq!(detail.obstacles, [Obstacle::ChangesRequested]);
    }

    #[test]
    fn g54_gt196_the_checks_as_one() {
        let of = |runs: &[(&str, &str)]| {
            let runs = runs.iter();
            let runs: Vec<Value> = runs
                .map(|(status, conclusion)| json!({"status": status, "conclusion": conclusion}))
                .collect();
            pipeline(&json!({"check_runs": runs}), "a").map(|one| one.progress)
        };
        let done = "completed";
        assert_eq!(of(&[]), None);
        assert_eq!(
            of(&[(done, "success"), (done, "skipped")]),
            Some(Progress::Passed)
        );
        assert_eq!(of(&[(done, "skipped")]), Some(Progress::Skipped));
        let failed = [("in_progress", ""), (done, "failure")];
        assert_eq!(of(&failed), Some(Progress::Failed), "it says more");
        assert_eq!(of(&[(done, "timed_out")]), Some(Progress::Failed));
        assert_eq!(
            of(&[("in_progress", ""), ("queued", "")]),
            Some(Progress::Running)
        );
        assert_eq!(
            of(&[("queued", ""), (done, "success")]),
            Some(Progress::Waiting)
        );
        assert_eq!(of(&[(done, "action_required")]), Some(Progress::Manual));
        assert_eq!(of(&[(done, "cancelled")]), Some(Progress::Cancelled));
    }

    #[test]
    fn g54_gt196_the_files_and_the_commits() {
        let renamed = json!({
            "filename": "b.ts", "previous_filename": "a.ts", "status": "renamed", "sha": "1f",
        });
        let renamed = file(&renamed).unwrap();
        assert_eq!(renamed.changed.kind, ChangeKind::Renamed);
        assert_eq!(renamed.changed.old_path.as_deref(), Some("a.ts"));
        assert_eq!(renamed.mark, "renamed 1f");
        let gone = file(&json!({"filename": "b.ts", "status": "removed", "sha": "1f"})).unwrap();
        assert_eq!(gone.changed.kind, ChangeKind::Deleted);
        let one = commit(&json!({
            "sha": "c1", "parents": [{"sha": "p1"}, {"sha": "p2"}],
            "commit": {"message": "Pay\n\nWhy", "author": {"name": "Ann", "date": ""}},
        }));
        let one = one.unwrap();
        assert_eq!((&*one.subject, one.parent.as_deref()), ("Pay", Some("p1")));
        let all = [json!({"sha": "old"}), json!({"sha": "new"})];
        let all: Vec<String> = newest_first(&all).into_iter().map(|one| one.id).collect();
        assert_eq!(all, ["new", "old"]);
    }

    #[test]
    fn g54_gt196_what_the_person_does_as_the_server_hears_it() {
        let head = "h1".to_owned();
        let (method, path, body) = request(&Act::Approve { head: head.clone() }).unwrap();
        assert_eq!((method, path), (Method::Post, "/reviews"));
        assert_eq!(body, json!({"commit_id": "h1", "event": "APPROVE"}));
        let merge = Act::Merge(Merge {
            head,
            message: Some("Pay\n\nWhy".into()),
            squash: true,
            removes_source: true,
        });
        let (method, path, body) = request(&merge).unwrap();
        assert_eq!((method, path), (Method::Put, "/merge"));
        let expected = json!({
            "sha": "h1", "merge_method": "squash", "commit_title": "Pay", "commit_message": "Why",
        });
        assert_eq!(body, expected);
        let (method, path, body) = request(&Act::Close).unwrap();
        assert_eq!(
            (method, path, body),
            (Method::Patch, "", json!({"state": "closed"}))
        );
        assert!(request(&Act::TakeApprovalBack).is_err());
        assert_eq!(done(&json!({"data": {}})), Ok(()));
        let refused = done(&json!({"errors": [{"message": "No"}]}));
        assert!(matches!(refused, Err(Trouble::Refused { words, .. }) if words == "No"));
    }

    #[test]
    fn g54_gt196_the_branch_that_goes_after_the_merge() {
        let merged = |from: u64, branch: &str, target: &str| {
            json!({
                "base": {"ref": target, "repo": {"id": 1, "default_branch": "main"}},
                "head": {"ref": branch, "repo": {"id": from}},
            })
        };
        let goes = |value: &Value| branch_to_remove(value).map(str::to_owned);
        assert_eq!(
            goes(&merged(1, "feature/card", "main")).unwrap(),
            "feature/card"
        );
        assert_eq!(goes(&merged(2, "feature/card", "main")), None, "a fork");
        assert_eq!(goes(&merged(1, "main", "release")), None, "the main branch");
        assert_eq!(goes(&merged(1, "release", "release")), None);
        let mut gone = merged(1, "feature/card", "main");
        gone["head"]["repo"] = Value::Null;
        assert_eq!(goes(&gone), None, "the fork is deleted");
        assert_eq!(goes(&Value::Null), None);
    }
}
