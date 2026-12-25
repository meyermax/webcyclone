//! What people say in a merge request of GitLab (G29, docs/decisions/0200): comments at once and drafts, answers, resolved
//! conversations, reactions and attached files.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::{
    super::{
        detail::{Conversation, Entry, Line, LineKind, Lines, Note, NoteId, Reaction, Say, Spot},
        http::Method,
        model::{Person, Time},
        server::{Server, Trouble, escaped},
    },
    page::{all, spot},
    person,
};

/// A draft has no time on the server: it is after everything that was said.
const LATER: Time = Time::MAX;
/// So many notes are asked for at once with their reactions, and so many times.
const NOTES: u32 = 50;
const PAGES: u32 = 20;

/// The drafts of the person; a server that does not know them has none.
pub(super) async fn drafts(server: &Server, path: &str) -> Vec<Value> {
    let drafts = all(server, &format!("{path}/draft_notes")).await;
    drafts.unwrap_or_default()
}

/// The drafts stand where they will be once they are sent: after the notes of their conversation, or in one of their own.
pub(super) fn add_drafts(entries: &mut Vec<Entry>, drafts: Vec<Value>) {
    for value in drafts {
        let Some(id) = value["id"].as_u64() else {
            continue;
        };
        let note = Note {
            id,
            author: Person::default(),
            body: value["note"].as_str().unwrap_or_default().to_owned(),
            created: LATER,
            is_edited: false,
            is_draft: true,
            reactions: Vec::new(),
        };
        let answered = value["discussion_id"].as_str();
        let mut conversations = entries.iter_mut().filter_map(|entry| match entry {
            Entry::Conversation(conversation) => Some(conversation),
            _ => None,
        });
        match conversations.find(|one| Some(one.id.as_str()) == answered) {
            Some(conversation) => conversation.notes.push(note),
            None => entries.push(Entry::Conversation(Conversation {
                id: format!("draft-{id}"),
                notes: vec![note],
                spot: spot_of_a_draft(&value["position"]),
                is_resolved: None,
            })),
        }
    }
}

/// A draft about the whole review has a place too, with nothing in it.
fn spot_of_a_draft(value: &Value) -> Option<Spot> {
    let spot = spot(value)?;
    (spot.old_line.is_some() || spot.new_line.is_some()).then_some(spot)
}

/// The reactions to all the notes, by the note: GitLab gives them together in GraphQL only. A server that does not leaves
/// the notes without them.
pub(super) async fn reactions(
    server: &Server,
    project: &str,
    number: u64,
) -> HashMap<u64, Vec<Reaction>> {
    let mut found = HashMap::new();
    let mut after = Value::Null;
    for _ in 0..PAGES {
        let question = question(project, number, &after);
        let Ok(answer) = server.graph(&question).await else {
            break;
        };
        let notes = &answer["data"]["project"]["mergeRequest"]["notes"];
        found.extend(reactions_of(notes));
        let page = &notes["pageInfo"];
        if page["hasNextPage"].as_bool() != Some(true) {
            break;
        }
        after = page["endCursor"].clone();
    }
    found
}

fn question(project: &str, number: u64, after: &Value) -> Value {
    json!({
        "query": format!(
            "query($path: ID!, $iid: String!, $after: String) {{ project(fullPath: $path) {{ \
             mergeRequest(iid: $iid) {{ notes(first: {NOTES}, after: $after) {{ \
             pageInfo {{ hasNextPage endCursor }} nodes {{ id awardEmoji {{ nodes {{ name \
             user {{ id username name }} }} }} }} }} }} }} }}"
        ),
        "variables": {"path": project, "iid": number.to_string(), "after": after},
    })
}

/// `gid://gitlab/DiffNote/12`: 12.
fn number_of(id: &Value) -> Option<u64> {
    id.as_str()?.rsplit('/').next()?.parse().ok()
}

fn reactions_of(notes: &Value) -> Vec<(u64, Vec<Reaction>)> {
    let notes = notes["nodes"].as_array().into_iter().flatten();
    let of = |note: &Value| {
        let mut reactions: Vec<Reaction> = Vec::new();
        for one in note["awardEmoji"]["nodes"].as_array().into_iter().flatten() {
            let Some(name) = one["name"].as_str() else {
                continue;
            };
            let text = |name: &str| one["user"][name].as_str().unwrap_or_default().to_owned();
            let by = Person {
                id: number_of(&one["user"]["id"]).unwrap_or_default(),
                login: text("username"),
                name: text("name"),
            };
            match reactions.iter_mut().find(|known| known.name == name) {
                Some(known) => known.by.push(by),
                None => reactions.push(Reaction {
                    name: name.to_owned(),
                    by: vec![by],
                }),
            }
        }
        Some((number_of(&note["id"])?, reactions)).filter(|(_, all)| !all.is_empty())
    };
    notes.filter_map(of).collect()
}

pub(super) fn add_reactions(entries: &mut [Entry], mut reactions: HashMap<u64, Vec<Reaction>>) {
    for entry in entries {
        if let Entry::Conversation(conversation) = entry {
            for note in &mut conversation.notes {
                note.reactions = reactions.remove(&note.id).unwrap_or_default();
            }
        }
    }
}

/// `path`: the address of the merge request.
pub(super) async fn say(server: &Server, path: &str, say: &Say) -> Result<(), Trouble> {
    if let Say::React {
        note,
        name,
        me,
        is_there: false,
        ..
    } = say
    {
        let path = format!("{path}/notes/{note}/award_emoji");
        let own = all(server, &path).await?;
        let mut own = own.iter().filter(|one| {
            one["name"].as_str() == Some(name) && one["user"]["id"].as_u64() == Some(*me)
        });
        // It may be gone already.
        let Some(id) = own.next().and_then(|one| one["id"].as_u64()) else {
            return Ok(());
        };
        let path = format!("{path}/{id}");
        server.ask(Method::Delete, &path, None).await?;
        return Ok(());
    }
    // The page offers it on GitHub only.
    if let Say::AskForChanges { .. } = say {
        return Err(Trouble::NotFound);
    }
    let (method, rest, body) = request(say);
    server
        .ask(method, &format!("{path}{rest}"), Some(&body))
        .await?;
    Ok(())
}

fn request(say: &Say) -> (Method, String, Value) {
    match say {
        Say::New {
            spot,
            body,
            is_draft,
        } => {
            let (rest, name) = match is_draft {
                true => ("/draft_notes", "note"),
                false => ("/discussions", "body"),
            };
            let mut said = json!({name: body});
            if let Some(lines) = spot {
                said["position"] = position(lines);
            }
            (Method::Post, rest.into(), said)
        }
        Say::Answer {
            conversation,
            body,
            is_draft: true,
        } => (
            Method::Post,
            "/draft_notes".into(),
            json!({"note": body, "in_reply_to_discussion_id": conversation}),
        ),
        Say::Answer {
            conversation, body, ..
        } => (
            Method::Post,
            format!("/discussions/{}/notes", escaped(conversation)),
            json!({"body": body}),
        ),
        Say::Edit { note, body } => {
            let name = match note {
                NoteId::Draft(_) => "note",
                NoteId::Said { .. } => "body",
            };
            (Method::Put, of_a_note(note), json!({name: body}))
        }
        Say::Delete(note) => (Method::Delete, of_a_note(note), json!({})),
        Say::Resolve {
            conversation,
            is_resolved,
        } => (
            Method::Put,
            format!("/discussions/{}", escaped(conversation)),
            json!({"resolved": is_resolved}),
        ),
        Say::React { note, name, .. } => (
            Method::Post,
            format!("/notes/{note}/award_emoji"),
            json!({"name": name}),
        ),
        Say::SendDrafts => (Method::Post, "/draft_notes/bulk_publish".into(), json!({})),
        // Not by this way: `say`.
        Say::AskForChanges { .. } => (Method::Get, String::new(), Value::Null),
    }
}

fn of_a_note(note: &NoteId) -> String {
    match note {
        NoteId::Draft(id) => format!("/draft_notes/{id}"),
        NoteId::Said { conversation, note } => {
            format!("/discussions/{}/notes/{note}", escaped(conversation))
        }
    }
}

/// The place of a conversation: at its last line, and where it begins when there are several.
fn position(lines: &Lines) -> Value {
    let (first, last) = (&lines.first, &lines.last);
    let mut position = json!({
        "position_type": "text",
        "base_sha": lines.revisions.base,
        "start_sha": lines.revisions.start,
        "head_sha": lines.revisions.head,
        "old_path": lines.old_path,
        "new_path": lines.path,
    });
    // A line that both sides have is said by both numbers.
    if last.kind != LineKind::Added {
        position["old_line"] = (last.old + 1).into();
    }
    if last.kind != LineKind::Removed {
        position["new_line"] = (last.new + 1).into();
    }
    if first != last {
        position["line_range"] = json!({
            "start": end_of(&lines.path, first),
            "end": end_of(&lines.path, last),
        });
    }
    position
}

fn end_of(path: &str, line: &Line) -> Value {
    let mut end = json!({"line_code": code_of(path, line)});
    if line.kind != LineKind::Added {
        end["old_line"] = (line.old + 1).into();
    }
    if line.kind != LineKind::Removed {
        end["new_line"] = (line.new + 1).into();
    }
    match line.kind {
        LineKind::Added => end["type"] = "new".into(),
        LineKind::Removed => end["type"] = "old".into(),
        LineKind::Same => {}
    }
    end
}

/// The name of a line on the server: the SHA-1 of the path and both numbers, also for a line that one side does not have.
fn code_of(path: &str, line: &Line) -> String {
    let mut hasher = gix::hash::hasher(gix::hash::Kind::Sha1);
    hasher.update(path.as_bytes());
    // SHA-1 fails only for a text made to have the sum of another one.
    let sum = hasher.try_finalize().map(|sum| sum.to_string());
    let sum = sum.unwrap_or_default();
    format!("{sum}_{}_{}", line.old + 1, line.new + 1)
}

/// Gives a file to the project; the Markdown that shows it.
pub(in crate::review) async fn upload(
    server: &Server,
    project: &str,
    file: &str,
) -> Result<String, Trouble> {
    let path = format!("projects/{}/uploads", escaped(project));
    let answer = server.upload(&path, file).await?;
    let markdown = answer["markdown"].as_str().ok_or(Trouble::Unreadable)?;
    Ok(markdown.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::detail::Revisions;

    fn note(id: u64) -> Note {
        Note {
            id,
            author: Person::default(),
            body: String::new(),
            created: 1,
            is_edited: false,
            is_draft: false,
            reactions: Vec::new(),
        }
    }

    fn line(old: usize, new: usize, kind: LineKind) -> Line {
        Line { old, new, kind }
    }

    fn at(first: Line, last: Line) -> Lines {
        Lines {
            path: "a.ts".into(),
            old_path: "old.ts".into(),
            first,
            last,
            revisions: Revisions {
                base: "b1".into(),
                start: "s1".into(),
                head: "h1".into(),
            },
        }
    }

    #[test]
    fn g29_gt185_the_place_of_a_comment() {
        let added = line(4, 5, LineKind::Added);
        let place = position(&at(added, added));
        assert_eq!(
            place,
            json!({
                "position_type": "text", "base_sha": "b1", "start_sha": "s1", "head_sha": "h1",
                "old_path": "old.ts", "new_path": "a.ts", "new_line": 6,
            })
        );
        let removed = line(4, 5, LineKind::Removed);
        let place = position(&at(removed, removed));
        assert_eq!(
            (&place["old_line"], &place["new_line"]),
            (&json!(5), &Value::Null)
        );
        let same = line(4, 5, LineKind::Same);
        let place = position(&at(same, same));
        assert_eq!(
            (&place["old_line"], &place["new_line"]),
            (&json!(5), &json!(6))
        );

        let several = position(&at(line(2, 2, LineKind::Same), added));
        let range = &several["line_range"];
        // As `printf a.ts | shasum` says it.
        let code = "02699cd6ca65aa6819d7e387678d8ea5359b5e59_5_6";
        assert_eq!(range["end"]["line_code"], code);
        assert_eq!(
            (&range["end"]["type"], &range["end"]["new_line"]),
            (&json!("new"), &json!(6))
        );
        assert_eq!(range["end"]["old_line"], Value::Null);
        assert_eq!(range["start"]["type"], Value::Null, "a line of both sides");
        assert_eq!(
            (&range["start"]["old_line"], &range["start"]["new_line"]),
            (&json!(3), &json!(3))
        );
    }

    #[test]
    fn g29_gt185_what_the_person_says_as_the_server_hears_it() {
        let new = |is_draft| Say::New {
            spot: None,
            body: "Why?".into(),
            is_draft,
        };
        let (method, rest, body) = request(&new(false));
        assert_eq!((method, &*rest), (Method::Post, "/discussions"));
        assert_eq!(body, json!({"body": "Why?"}));
        let (_, rest, body) = request(&new(true));
        assert_eq!((&*rest, body), ("/draft_notes", json!({"note": "Why?"})));
        let answer = |is_draft| Say::Answer {
            conversation: "d1".into(),
            body: "So".into(),
            is_draft,
        };
        let (_, rest, body) = request(&answer(false));
        assert_eq!(
            (&*rest, body),
            ("/discussions/d1/notes", json!({"body": "So"}))
        );
        let (_, rest, body) = request(&answer(true));
        let draft = json!({"note": "So", "in_reply_to_discussion_id": "d1"});
        assert_eq!((&*rest, body), ("/draft_notes", draft));

        let said = NoteId::Said {
            conversation: "d1".into(),
            note: 7,
        };
        let edit = |note: NoteId| Say::Edit {
            note,
            body: "Other".into(),
        };
        let (method, rest, body) = request(&edit(said.clone()));
        assert_eq!((method, &*rest), (Method::Put, "/discussions/d1/notes/7"));
        assert_eq!(body, json!({"body": "Other"}));
        let (_, rest, body) = request(&edit(NoteId::Draft(5)));
        assert_eq!((&*rest, body), ("/draft_notes/5", json!({"note": "Other"})));
        let (method, rest, _) = request(&Say::Delete(said));
        assert_eq!(
            (method, &*rest),
            (Method::Delete, "/discussions/d1/notes/7")
        );
        let (method, rest, body) = request(&Say::Resolve {
            conversation: "d1".into(),
            is_resolved: true,
        });
        assert_eq!((method, &*rest), (Method::Put, "/discussions/d1"));
        assert_eq!(body, json!({"resolved": true}));
        let (_, rest, body) = request(&Say::React {
            conversation: "d1".into(),
            note: 7,
            name: "heart".into(),
            me: 1,
            is_there: true,
        });
        assert_eq!(
            (&*rest, body),
            ("/notes/7/award_emoji", json!({"name": "heart"}))
        );
        let (_, rest, _) = request(&Say::SendDrafts);
        assert_eq!(rest, "/draft_notes/bulk_publish");
    }

    #[test]
    fn g29_gt185_the_drafts_stand_in_their_conversations() {
        let said = Conversation {
            id: "d1".into(),
            notes: vec![note(1)],
            spot: None,
            is_resolved: Some(false),
        };
        let mut entries = vec![Entry::Conversation(said)];
        let drafts = vec![
            json!({"id": 5, "note": "An answer", "discussion_id": "d1"}),
            json!({"id": 6, "note": "About a line", "discussion_id": null, "position": {
                "base_sha": "b", "start_sha": "s", "head_sha": "h",
                "old_path": "a.ts", "new_path": "a.ts", "old_line": null, "new_line": 3,
            }}),
            json!({"id": 7, "note": "About all", "position": {
                "new_path": "", "old_path": "", "old_line": null, "new_line": null,
            }}),
        ];
        add_drafts(&mut entries, drafts);
        let of = |at: usize| match &entries[at] {
            Entry::Conversation(conversation) => conversation,
            _ => panic!("no conversation"),
        };
        assert_eq!(entries.len(), 3);
        assert_eq!(of(0).notes.len(), 2);
        assert!(of(0).notes[1].is_draft && !of(0).is_draft());
        assert!(of(1).is_draft());
        assert_eq!(of(1).spot.as_ref().unwrap().new_line, Some(2));
        assert_eq!(of(2).spot, None);
        assert_eq!(
            entries[1].time(),
            Time::MAX,
            "after everything that was said"
        );
    }

    #[test]
    fn g29_gt185_the_reactions_by_the_note() {
        let one = |name: &str, id: u64, login: &str| {
            let id = format!("gid://gitlab/User/{id}");
            json!({"name": name, "user": {"id": id, "username": login, "name": login}})
        };
        let notes = json!({"nodes": [
            {"id": "gid://gitlab/DiffNote/1", "awardEmoji": {"nodes": [
                one("thumbsup", 7, "ann"), one("heart", 7, "ann"), one("thumbsup", 8, "bob"),
            ]}},
            {"id": "gid://gitlab/Note/2", "awardEmoji": {"nodes": []}},
        ]});
        let found = reactions_of(&notes);
        assert_eq!(found.len(), 1);
        let (id, reactions) = &found[0];
        assert_eq!(*id, 1);
        let names: Vec<(&str, usize)> = reactions
            .iter()
            .map(|one| (one.name.as_str(), one.by.len()))
            .collect();
        assert_eq!(names, [("thumbsup", 2), ("heart", 1)]);
        assert_eq!(reactions[0].by[1].id, 8);
        let mut entries = vec![Entry::Conversation(Conversation {
            id: "d1".into(),
            notes: vec![note(1), note(2)],
            spot: None,
            is_resolved: None,
        })];
        add_reactions(&mut entries, found.into_iter().collect());
        let Entry::Conversation(said) = &entries[0] else {
            panic!("no conversation");
        };
        assert_eq!(said.notes[0].reactions.len(), 2);
        assert!(said.notes[1].reactions.is_empty());
    }
}
