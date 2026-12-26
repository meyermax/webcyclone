//! What people say in a pull request of GitHub (G54, GT-196, docs/decisions/0200). There are two kinds of comments there: the
//! ones about the whole of it, and the ones at the lines, which stand in threads. The id of a conversation here says which it
//! is: `comment-12`; `thread-12-PRRT_x`, by the first comment and the thread, which only GraphQL knows; `review-12`.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::{
    super::{
        detail::{
            Conversation, Entry, Line, LineKind, Lines, Note, NoteId, Reaction, Revisions, Say,
            Spot,
        },
        gitlab::{page::all, time},
        http::Method,
        model::{Person, Stage},
        server::{Server, Trouble, both},
    },
    page::done,
    person, repository,
};
use webcyclone_plugin_api::texts::Message;

/// The names of the reactions there, and the ones that the timeline has.
const REACTIONS: [(&str, &str); 8] = [
    ("+1", "thumbsup"),
    ("-1", "thumbsdown"),
    ("laugh", "smile"),
    ("hooray", "tada"),
    ("confused", "confused"),
    ("heart", "heart"),
    ("rocket", "rocket"),
    ("eyes", "eyes"),
];

/// The threads of a pull request: whether they are resolved.
type Threads = HashMap<u64, (String, bool)>;

/// The conversations and the events, the oldest first.
pub(in crate::review) async fn timeline(
    server: &Server,
    project: &str,
    number: u64,
) -> Result<Vec<Entry>, Trouble> {
    let own = repository(project);
    let (events, comments) = (
        format!("{own}/issues/{number}/timeline"),
        format!("{own}/pulls/{number}/comments"),
    );
    let (events, (comments, threads)) = both(
        all(server, &events),
        both(all(server, &comments), threads(server, project, number)),
    )
    .await;
    let mut entries: Vec<Entry> = events?.iter().filter_map(event).collect();
    entries.extend(conversations(&comments?, &threads));
    entries.sort_by_key(Entry::time);
    Ok(entries)
}

/// The names of the number of a comment: GitHub takes the second one out of its schema, an older server of a company knows
/// only that one.
const NUMBERS: [&str; 2] = ["fullDatabaseId", "databaseId"];

/// Without the answer the threads are there, but nothing says whether they are resolved.
async fn threads(server: &Server, project: &str, number: u64) -> Threads {
    for name in NUMBERS {
        let Ok(answer) = server.graph(&of_threads(project, number, name)).await else {
            break;
        };
        // A server that does not know the name answers the whole question with an error.
        if let Some(threads) = threads_of(&answer, name) {
            return threads;
        }
    }
    Threads::new()
}

fn of_threads(project: &str, number: u64, name_of_number: &str) -> Value {
    let (owner, name) = project.split_once('/').unwrap_or((project, ""));
    json!({
        "query": format!(
            "query($owner: String!, $name: String!, $number: Int!) {{ \
             repository(owner: $owner, name: $name) {{ pullRequest(number: $number) {{ \
             reviewThreads(first: 100) {{ nodes {{ id isResolved \
             comments(first: 1) {{ nodes {{ {name_of_number} }} }} }} }} }} }} }}"
        ),
        "variables": {"owner": owner, "name": name, "number": number},
    })
}

/// `None`: the answer has no threads at all, not even an empty list of them.
fn threads_of(answer: &Value, name_of_number: &str) -> Option<Threads> {
    let threads = &answer["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"];
    let threads = threads.as_array()?.iter().filter_map(|thread| {
        let first = &thread["comments"]["nodes"][0][name_of_number];
        // The number is longer than the ones of GraphQL are: it comes as a string.
        let first = first.as_u64().or_else(|| first.as_str()?.parse().ok())?;
        let is_resolved = thread["isResolved"].as_bool()?;
        Some((first, (thread["id"].as_str()?.to_owned(), is_resolved)))
    });
    Some(threads.collect())
}

fn note(value: &Value) -> Option<Note> {
    let by = [&value["user"], &value["actor"]]
        .into_iter()
        .find_map(person);
    Some(Note {
        id: value["id"].as_u64()?,
        author: by.unwrap_or_default(),
        body: value["body"].as_str().unwrap_or_default().to_owned(),
        created: time(&value["created_at"]),
        is_edited: value["created_at"] != value["updated_at"] && value["updated_at"].is_string(),
        is_draft: false,
        reactions: reactions(&value["reactions"]),
    })
}

/// The server says how many there are, not whose.
fn reactions(value: &Value) -> Vec<Reaction> {
    let all = REACTIONS.iter().filter_map(|(own, name)| {
        let count = value[own].as_u64().filter(|count| *count > 0)?;
        Some(Reaction {
            name: (*name).to_owned(),
            by: vec![Person::default(); count as usize],
        })
    });
    all.collect()
}

/// The threads at the lines: a comment without `in_reply_to_id` begins one.
fn conversations(comments: &[Value], threads: &Threads) -> Vec<Entry> {
    let mut found: Vec<(u64, Conversation)> = Vec::new();
    for value in comments {
        let Some(own) = note(value) else {
            continue;
        };
        let first = value["in_reply_to_id"].as_u64().unwrap_or(own.id);
        if let Some((_, known)) = found.iter_mut().find(|(id, _)| *id == first) {
            known.notes.push(own);
            continue;
        }
        let thread = threads.get(&first);
        let id = match thread {
            Some((thread, _)) => format!("thread-{first}-{thread}"),
            None => format!("thread-{first}"),
        };
        let conversation = Conversation {
            id,
            notes: vec![own],
            spot: spot(value),
            is_resolved: thread.map(|(_, is_resolved)| *is_resolved),
        };
        found.push((first, conversation));
    }
    let found = found.into_iter();
    found.map(|(_, one)| Entry::Conversation(one)).collect()
}

fn spot(value: &Value) -> Option<Spot> {
    let path = value["path"].as_str()?.to_owned();
    // The line of a comment whose place is gone is the one it was written at, in the commit of that time.
    let line = [&value["line"], &value["original_line"]];
    let line = line.into_iter().find_map(Value::as_u64)?;
    let line = Some(line.checked_sub(1)? as usize);
    let is_old = value["side"].as_str() == Some("LEFT");
    let commit = match value["line"].is_u64() {
        true => &value["commit_id"],
        false => &value["original_commit_id"],
    };
    let commit = commit.as_str().unwrap_or_default();
    Some(Spot {
        old_path: path.clone(),
        path,
        old_line: line.filter(|_| is_old),
        new_line: line.filter(|_| !is_old),
        revisions: Revisions {
            head: commit.to_owned(),
            ..Revisions::default()
        },
    })
}

/// A part of the timeline that is not at a line; what says nothing to a reviewer is left out.
fn event(value: &Value) -> Option<Entry> {
    let by = [&value["actor"], &value["user"]]
        .into_iter()
        .find_map(person);
    let by = by.unwrap_or_default();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let when = time(&value["created_at"]);
    let did = |by: Person, did: Message, time| Some(Entry::Did { by, did, time });
    let stage = |stage| {
        Some(Entry::Stage {
            by: by.clone(),
            stage,
            time: when,
        })
    };
    match value["event"].as_str()? {
        "commented" => {
            let note = note(value)?;
            Some(Entry::Conversation(Conversation {
                id: format!("comment-{}", note.id),
                notes: vec![note],
                spot: None,
                is_resolved: None,
            }))
        }
        "reviewed" => reviewed(value, by),
        "committed" => {
            let author = Person {
                name: text(&value["author"]["name"]),
                ..Person::default()
            };
            let message = text(&value["message"]);
            let subject = message.lines().next().unwrap_or_default().to_owned();
            let time = time(&value["author"]["date"]);
            did(
                author,
                Message::new("review.did-commit").with("subject", subject),
                time,
            )
        }
        "closed" => stage(Stage::Closed),
        "merged" => stage(Stage::Merged),
        "reopened" => stage(Stage::Open),
        "review_requested" => {
            let asked = person(&value["requested_reviewer"]);
            let team = text(&value["requested_team"]["name"]);
            let name = asked.map_or(team, |person| person.shown().to_owned());
            did(
                by,
                Message::new("review.did-request").with("person", name),
                when,
            )
        }
        "renamed" => {
            let title = text(&value["rename"]["to"]);
            did(
                by,
                Message::new("review.did-rename").with("title", title),
                when,
            )
        }
        "head_ref_force_pushed" => did(by, Message::new("review.did-force-push"), when),
        "ready_for_review" => did(by, Message::new("review.did-make-ready"), when),
        "convert_to_draft" => did(by, Message::new("review.did-make-draft"), when),
        _ => None,
    }
}

/// A review with words is a conversation, one without them says its verdict only.
fn reviewed(value: &Value, by: Person) -> Option<Entry> {
    let when = time(&value["submitted_at"]);
    let words = value["body"].as_str().unwrap_or_default();
    let key = match value["state"].as_str()?.to_ascii_lowercase().as_str() {
        "approved" => "review.did-approve",
        "changes_requested" => "review.did-ask-for-changes",
        // Its comments stand at their lines.
        "commented" if words.is_empty() => return None,
        "commented" => "review.did-comment",
        _ => return None,
    };
    if words.is_empty() {
        let did = Message::new(key);
        return Some(Entry::Did {
            by,
            did,
            time: when,
        });
    }
    let id = value["id"].as_u64()?;
    Some(Entry::Conversation(Conversation {
        id: format!("review-{id}"),
        notes: vec![Note {
            id,
            author: by,
            body: words.to_owned(),
            created: when,
            is_edited: false,
            is_draft: false,
            reactions: Vec::new(),
        }],
        spot: None,
        is_resolved: None,
    }))
}

pub(super) async fn say(
    server: &Server,
    project: &str,
    number: u64,
    say: &Say,
) -> Result<(), Trouble> {
    if let Say::Resolve {
        conversation,
        is_resolved,
    } = say
    {
        let thread = conversation.splitn(3, '-').nth(2);
        let thread = thread.ok_or(Trouble::NotFound)?;
        return done(&server.graph(&resolution(thread, *is_resolved)).await?);
    }
    let (method, rest, body) = request(number, say).ok_or(Trouble::NotFound)?;
    let path = format!("{}/{rest}", repository(project));
    server.ask(method, &path, Some(&body)).await?;
    Ok(())
}

fn resolution(thread: &str, is_resolved: bool) -> Value {
    let name = match is_resolved {
        true => "resolveReviewThread",
        false => "unresolveReviewThread",
    };
    json!({
        "query": format!(
            "mutation($id: ID!) {{ {name}(input: {{threadId: $id}}) {{ thread {{ isResolved }} }} }}"
        ),
        "variables": {"id": thread},
    })
}

/// The comments of a conversation: `pulls` at the lines, `issues` about the whole.
fn of_comments(conversation: &str) -> Option<&'static str> {
    match conversation.split_once('-')?.0 {
        "thread" => Some("pulls"),
        "comment" => Some("issues"),
        _ => None,
    }
}

/// `None`: GitHub has no such thing, and the page does not offer it.
fn request(number: u64, say: &Say) -> Option<(Method, String, Value)> {
    let about_all = |body: &str| {
        let path = format!("issues/{number}/comments");
        (Method::Post, path, json!({"body": body}))
    };
    Some(match say {
        Say::New { is_draft: true, .. } | Say::Answer { is_draft: true, .. } => return None,
        Say::New {
            spot: None, body, ..
        } => about_all(body),
        Say::New {
            spot: Some(lines),
            body,
            ..
        } => {
            let mut said = at_the_lines(lines);
            said["body"] = body.as_str().into();
            (Method::Post, format!("pulls/{number}/comments"), said)
        }
        Say::Answer {
            conversation, body, ..
        } => match conversation.split('-').collect::<Vec<_>>()[..] {
            ["thread", first, ..] => (
                Method::Post,
                format!("pulls/{number}/comments/{first}/replies"),
                json!({"body": body}),
            ),
            // There are no answers to these: the next comment is one.
            _ => about_all(body),
        },
        Say::Edit {
            note: NoteId::Said { conversation, note },
            body,
        } => {
            let path = format!("{}/comments/{note}", of_comments(conversation)?);
            (Method::Patch, path, json!({"body": body}))
        }
        Say::Delete(NoteId::Said { conversation, note }) => {
            let path = format!("{}/comments/{note}", of_comments(conversation)?);
            (Method::Delete, path, json!({}))
        }
        Say::React {
            conversation,
            note,
            name,
            is_there: true,
            ..
        } => {
            let mut known = REACTIONS.iter();
            let (own, _) = known.find(|(_, known)| known == name)?;
            let path = format!("{}/comments/{note}/reactions", of_comments(conversation)?);
            (Method::Post, path, json!({"content": own}))
        }
        Say::AskForChanges { head, body } => (
            Method::Post,
            format!("pulls/{number}/reviews"),
            json!({"commit_id": head, "event": "REQUEST_CHANGES", "body": body}),
        ),
        _ => return None,
    })
}

fn at_the_lines(lines: &Lines) -> Value {
    let end = |line: &Line| match line.kind {
        LineKind::Removed => (line.old + 1, "LEFT"),
        _ => (line.new + 1, "RIGHT"),
    };
    let (line, side) = end(&lines.last);
    let mut said = json!({
        "commit_id": lines.revisions.head, "path": lines.path, "line": line, "side": side,
    });
    if lines.first != lines.last {
        let (line, side) = end(&lines.first);
        said["start_line"] = line.into();
        said["start_side"] = side.into();
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: u64, answers: Option<u64>) -> Value {
        json!({
            "id": id, "in_reply_to_id": answers, "body": format!("Words {id}"),
            "user": {"id": 5, "login": "petrov"}, "path": "a.ts", "line": 12, "side": "RIGHT",
            "commit_id": "h1", "reactions": {"+1": 2, "heart": 0, "total_count": 2},
            "created_at": "2026-12-20T10:00:00Z", "updated_at": "2026-12-20T10:00:00Z",
        })
    }

    fn answer_with(name: &str, number: &Value) -> Value {
        json!({"data": {"repository": {"pullRequest": {"reviewThreads": {"nodes": [
            {"id": "PRRT_a-b", "isResolved": true, "comments": {"nodes": [{name: number}]}},
        ]}}}}})
    }

    #[test]
    fn g54_gt196_the_number_of_a_comment_has_two_names() {
        let expected = Threads::from([(1 << 40, ("PRRT_a-b".to_owned(), true))]);
        let long = json!((1_u64 << 40).to_string());
        let of = |name: &str, number: &Value| threads_of(&answer_with(name, number), name);
        assert_eq!(of("fullDatabaseId", &long), Some(expected.clone()));
        assert_eq!(of("databaseId", &json!(1_u64 << 40)), Some(expected));
        // An older server: the whole question is an error, and the other name is tried.
        let unknown = json!({"errors": [{"message": "Field 'fullDatabaseId' doesn't exist"}]});
        assert_eq!(threads_of(&unknown, "fullDatabaseId"), None);
        let nothing = json!({"data": {"repository": {"pullRequest": {"reviewThreads": {
            "nodes": [],
        }}}}});
        assert_eq!(threads_of(&nothing, "fullDatabaseId"), Some(Threads::new()));
        for name in NUMBERS {
            let asked = of_threads("owner/shop", 12, name);
            let words = asked["query"].as_str().unwrap();
            assert!(words.contains(&format!("nodes {{ {name} }}")), "{words}");
            assert_eq!(words.matches('{').count(), words.matches('}').count());
            let expected = json!({"owner": "owner", "name": "shop", "number": 12});
            assert_eq!(asked["variables"], expected);
        }
    }

    #[test]
    fn g54_gt196_the_threads_at_the_lines() {
        let answer = answer_with("fullDatabaseId", &json!("1"));
        let threads = threads_of(&answer, "fullDatabaseId").unwrap();
        let comments = [comment(1, None), comment(2, None), comment(3, Some(1))];
        let found = conversations(&comments, &threads);
        let [Entry::Conversation(one), Entry::Conversation(other)] = &found[..] else {
            panic!("{found:?}");
        };
        assert_eq!((&*one.id, one.notes.len()), ("thread-1-PRRT_a-b", 2));
        assert_eq!(one.is_resolved, Some(true));
        assert_eq!((&*other.id, other.is_resolved), ("thread-2", None));
        let spot = one.spot.as_ref().unwrap();
        assert_eq!((spot.new_line, spot.old_line), (Some(11), None));
        let reactions = &one.notes[0].reactions;
        assert_eq!(reactions.len(), 1);
        assert_eq!(
            (&*reactions[0].name, reactions[0].by.len()),
            ("thumbsup", 2)
        );
        let mut gone = comment(4, None);
        gone["line"] = Value::Null;
        gone["original_line"] = 7.into();
        gone["original_commit_id"] = "h0".into();
        gone["side"] = "LEFT".into();
        let spot = super::spot(&gone).unwrap();
        assert_eq!((spot.old_line, spot.new_line), (Some(6), None));
        assert_eq!(spot.revisions.head, "h0", "the commit it was written at");
    }

    #[test]
    fn g54_gt196_the_events_of_the_timeline() {
        let actor = json!({"id": 5, "login": "petrov"});
        let of = |mut value: Value| {
            value["actor"] = actor.clone();
            event(&value)
        };
        let Some(Entry::Did { did, .. }) = of(json!({
            "event": "review_requested", "requested_reviewer": {"id": 7, "login": "ann"},
        })) else {
            panic!("no event");
        };
        assert_eq!(
            (&*did.key, &*did.arguments[0].value),
            ("review.did-request", "ann")
        );
        let closed = of(json!({"event": "closed"}));
        assert!(matches!(
            closed,
            Some(Entry::Stage {
                stage: Stage::Closed,
                ..
            })
        ));
        assert_eq!(of(json!({"event": "subscribed"})), None);
        let review = |state: &str, body: &str| {
            of(json!({"event": "reviewed", "id": 9, "state": state, "body": body}))
        };
        assert!(matches!(review("approved", ""), Some(Entry::Did { .. })));
        assert_eq!(
            review("commented", ""),
            None,
            "its comments are at the lines"
        );
        let Some(Entry::Conversation(said)) = review("changes_requested", "No") else {
            panic!("no conversation");
        };
        assert_eq!((&*said.id, &*said.notes[0].body), ("review-9", "No"));
    }

    #[test]
    fn g54_gt196_what_the_person_says_as_the_server_hears_it() {
        let answer = |conversation: &str| Say::Answer {
            conversation: conversation.into(),
            body: "So".into(),
            is_draft: false,
        };
        let path = |say: &Say| request(12, say).map(|(_, path, _)| path);
        let thread = "thread-1-PRRT_a-b";
        let replies = Some("pulls/12/comments/1/replies".to_owned());
        assert_eq!(path(&answer(thread)), replies);
        let comments = Some("issues/12/comments".to_owned());
        assert_eq!(path(&answer("comment-3")), comments);
        let said = |conversation: &str| NoteId::Said {
            conversation: conversation.into(),
            note: 3,
        };
        let edit = Say::Edit {
            note: said(thread),
            body: "Other".into(),
        };
        assert_eq!(path(&edit), Some("pulls/comments/3".into()));
        let delete = Say::Delete(said("comment-3"));
        assert_eq!(path(&delete), Some("issues/comments/3".into()));
        assert_eq!(path(&Say::Delete(said("review-3"))), None);
        let react = Say::React {
            conversation: "comment-3".into(),
            note: 3,
            name: "tada".into(),
            me: 7,
            is_there: true,
        };
        let (_, _, body) = request(12, &react).unwrap();
        assert_eq!(body, json!({"content": "hooray"}));
        let draft = Say::New {
            spot: None,
            body: "Later".into(),
            is_draft: true,
        };
        assert!(request(12, &draft).is_none(), "there are no drafts");
        let asked = resolution("PRRT_a-b", false);
        assert!(
            asked["query"]
                .as_str()
                .unwrap()
                .contains("unresolveReviewThread")
        );

        let line = |old, new, kind| Line { old, new, kind };
        let lines = Lines {
            path: "a.ts".into(),
            old_path: "a.ts".into(),
            first: line(2, 2, LineKind::Removed),
            last: line(3, 4, LineKind::Added),
            revisions: Revisions {
                head: "h1".into(),
                ..Revisions::default()
            },
        };
        let expected = json!({
            "commit_id": "h1", "path": "a.ts", "line": 5, "side": "RIGHT",
            "start_line": 3, "start_side": "LEFT",
        });
        assert_eq!(at_the_lines(&lines), expected);
    }
}
