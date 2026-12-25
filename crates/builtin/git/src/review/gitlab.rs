//! What GitLab says of its merge requests, by version 4 of its programs (G27, docs/decisions/0200).

use serde_json::Value;

pub(super) mod new;
pub(super) mod page;
pub(super) mod talk;

use super::{
    http::Method,
    model::{Filter, Label, Mine, Page, Person, Review, Stage, Time},
    server::{Server, Trouble, escaped},
};

/// How many merge requests a page of the list has.
const PER_PAGE: u32 = 50;

/// The person whose token it is.
pub(super) async fn me(server: &Server) -> Result<Person, Trouble> {
    let answer = server.ask(Method::Get, "user", None).await?;
    person(&answer.value).ok_or(Trouble::Unreadable)
}

pub(super) async fn reviews(
    server: &Server,
    project: &str,
    me: &str,
    filter: &Filter,
    page: u32,
) -> Result<Page, Trouble> {
    let path = list(project, me, filter, page);
    let answer = server.ask(Method::Get, &path, None).await?;
    let all = answer.value.as_array().ok_or(Trouble::Unreadable)?;
    Ok(Page {
        reviews: all.iter().filter_map(review).collect(),
        next: answer.next,
    })
}

/// The list of a project; `me` is the login of the person.
fn list(project: &str, me: &str, filter: &Filter, page: u32) -> String {
    let state = match filter.stage {
        Some(Stage::Open) => "opened",
        Some(Stage::Merged) => "merged",
        Some(Stage::Closed) => "closed",
        None => "all",
    };
    let of_mine = |mine: Mine| (filter.mine == Some(mine)).then(|| me.to_owned());
    let people = [
        (
            "author_username",
            of_mine(Mine::Own).or(filter.author.clone()),
        ),
        (
            "assignee_username",
            of_mine(Mine::Assigned).or(filter.assignee.clone()),
        ),
        (
            "reviewer_username",
            of_mine(Mine::ToReview).or(filter.reviewer.clone()),
        ),
        ("labels", filter.label.clone()),
        (
            "search",
            Some(filter.text.trim().to_owned()).filter(|text| !text.is_empty()),
        ),
    ];
    let mut path = format!(
        "projects/{}/merge_requests?state={state}&scope=all&order_by=updated_at&with_labels_details=true&per_page={PER_PAGE}&page={page}",
        escaped(project)
    );
    for (name, value) in people {
        if let Some(value) = value {
            path.push_str(&format!("&{name}={}", escaped(&value)));
        }
    }
    path
}

/// The open merge request of a branch: the one that changed last.
pub(super) async fn of_a_branch(
    server: &Server,
    project: &str,
    branch: &str,
) -> Result<Option<u64>, Trouble> {
    let path = format!(
        "projects/{}/merge_requests?state=opened&scope=all&order_by=updated_at&per_page=1&source_branch={}",
        escaped(project),
        escaped(branch)
    );
    let answer = server.ask(Method::Get, &path, None).await?;
    Ok(answer.value[0]["iid"].as_u64())
}

/// The people of a project, for the filters: the first hundred.
pub(super) async fn people(server: &Server, project: &str) -> Result<Vec<Person>, Trouble> {
    let path = format!("projects/{}/users?per_page=100", escaped(project));
    let answer = server.ask(Method::Get, &path, None).await?;
    let all = answer.value.as_array().ok_or(Trouble::Unreadable)?;
    Ok(all.iter().filter_map(person).collect())
}

/// The labels of a project and of its groups, for the filter.
pub(super) async fn labels(server: &Server, project: &str) -> Result<Vec<Label>, Trouble> {
    let path = format!("projects/{}/labels?per_page=100", escaped(project));
    let answer = server.ask(Method::Get, &path, None).await?;
    let all = answer.value.as_array().ok_or(Trouble::Unreadable)?;
    Ok(all.iter().filter_map(label).collect())
}

fn review(value: &Value) -> Option<Review> {
    let text = |name: &str| value[name].as_str().unwrap_or_default().to_owned();
    let people = |name: &str| -> Vec<Person> {
        let people = value[name].as_array().into_iter().flatten();
        people.filter_map(person).collect()
    };
    let labels = value["labels"].as_array().into_iter().flatten();
    let is_draft = value["draft"]
        .as_bool()
        .or(value["work_in_progress"].as_bool());
    let title = text("title");
    // The mark of a draft is a part of its title on the server; the list says it apart.
    let title = match is_draft {
        Some(true) => without_the_mark(&title).to_owned(),
        _ => title,
    };
    Some(Review {
        number: value["iid"].as_u64()?,
        title,
        stage: match value["state"].as_str()? {
            "merged" => Stage::Merged,
            "closed" => Stage::Closed,
            // `locked`: it is being merged now.
            _ => Stage::Open,
        },
        is_draft: is_draft == Some(true),
        has_conflicts: value["has_conflicts"].as_bool() == Some(true),
        is_new: false,
        author: person(&value["author"]).unwrap_or_default(),
        assignees: people("assignees"),
        reviewers: people("reviewers"),
        labels: labels.filter_map(label).collect(),
        source: text("source_branch"),
        target: text("target_branch"),
        is_of_a_fork: value["source_project_id"] != value["target_project_id"],
        created: time(&value["created_at"]),
        updated: time(&value["updated_at"]),
        comments: value["user_notes_count"].as_u64().unwrap_or_default() as u32,
        address: text("web_url"),
    })
}

/// The title of a draft without `Draft:`, `[Draft]` or `(Draft)` before it.
fn without_the_mark(title: &str) -> &str {
    for mark in ["draft:", "[draft]", "(draft)"] {
        if let Some((start, rest)) = title.split_at_checked(mark.len())
            && start.eq_ignore_ascii_case(mark)
        {
            return rest.trim_start();
        }
    }
    title
}

pub(super) fn person(value: &Value) -> Option<Person> {
    Some(Person {
        id: value["id"].as_u64()?,
        login: value["username"].as_str()?.to_owned(),
        name: value["name"].as_str().unwrap_or_default().to_owned(),
    })
}

/// With `with_labels_details` a label is an object, on a server that does not know it a name.
fn label(value: &Value) -> Option<Label> {
    let name = value.as_str().or(value["name"].as_str())?;
    Some(Label {
        name: name.to_owned(),
        color: value["color"].as_str().and_then(color),
    })
}

/// `#428BCA`, `#abc`.
pub(super) fn color(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    let digits: Vec<u8> = digits
        .chars()
        .map(|digit| digit.to_digit(16).map(|digit| digit as u8))
        .collect::<Option<_>>()?;
    match digits[..] {
        [r, g, b] => Some([r * 17, g * 17, b * 17]),
        [a, b, c, d, e, f] => Some([a * 16 + b, c * 16 + d, e * 16 + f]),
        _ => None,
    }
}

/// `2026-12-25T09:41:18.123+05:00`; the start of time for what is no time.
pub(super) fn time(value: &Value) -> Time {
    let text = value.as_str().unwrap_or_default();
    let time: Result<jiff::Timestamp, _> = text.parse();
    time.map_or(0, |time| time.as_second())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn g27_gt182_the_list_is_asked_for_by_its_filters() {
        let of = |filter: Filter, page| list("group/team/shop", "ivanova", &filter, page);
        let start = "projects/group%2Fteam%2Fshop/merge_requests?state=";
        let rest = "&scope=all&order_by=updated_at&with_labels_details=true&per_page=50&page=";
        let expected = format!("{start}opened{rest}1");
        assert_eq!(of(Filter::default(), 1), expected);
        let mine = |mine, stage| Filter {
            mine: Some(mine),
            stage,
            // The quick filter is stronger.
            reviewer: Some("petrov".into()),
            ..Filter::default()
        };
        let to_review = of(mine(Mine::ToReview, Some(Stage::Merged)), 2);
        assert_eq!(
            to_review,
            format!("{start}merged{rest}2&reviewer_username=ivanova")
        );
        let assigned = of(mine(Mine::Assigned, None), 1);
        let both = "&assignee_username=ivanova&reviewer_username=petrov";
        assert_eq!(assigned, format!("{start}all{rest}1{both}"));
        let searched = Filter {
            text: " a&b ".into(),
            stage: Some(Stage::Closed),
            mine: Some(Mine::Own),
            label: Some("to do".into()),
            ..Filter::default()
        };
        let expected = "&author_username=ivanova&labels=to%20do&search=a%26b";
        assert_eq!(of(searched, 1), format!("{start}closed{rest}1{expected}"));
    }

    #[test]
    fn g27_gt182_a_merge_request_is_read() {
        let of = |id: u64, login: &str, name: &str| json!({"id": id, "username": login, "name": name, "state": "active"});
        let value = json!({
            "iid": 12, "title": "Draft: Pay by card", "state": "opened", "draft": true, "has_conflicts": true,
            "author": of(1, "ivanova", "M. Ivanova"), "assignees": [of(2, "petrov", "")], "reviewers": [],
            "labels": [{"name": "bug", "color": "#D9534F"}, "old"],
            "source_branch": "card", "target_branch": "main", "user_notes_count": 3,
            "created_at": "2026-12-24T10:00:00.000Z", "updated_at": "2026-12-25T09:00:00.500+05:00",
            "web_url": "https://gitlab.example.com/a/b/-/merge_requests/12",
        });
        let person = |id, login: &str, name: &str| Person {
            id,
            login: login.into(),
            name: name.into(),
        };
        let expected = Review {
            number: 12,
            title: "Pay by card".into(),
            stage: Stage::Open,
            is_draft: true,
            has_conflicts: true,
            is_new: false,
            author: person(1, "ivanova", "M. Ivanova"),
            assignees: vec![person(2, "petrov", "")],
            reviewers: Vec::new(),
            labels: vec![
                Label {
                    name: "bug".into(),
                    color: Some([0xd9, 0x53, 0x4f]),
                },
                Label {
                    name: "old".into(),
                    color: None,
                },
            ],
            source: "card".into(),
            target: "main".into(),
            is_of_a_fork: false,
            created: 1_798_106_400,
            updated: 1_798_171_200,
            comments: 3,
            address: "https://gitlab.example.com/a/b/-/merge_requests/12".into(),
        };
        assert_eq!(review(&value), Some(expected));
        assert_eq!(person(2, "petrov", "").shown(), "petrov");
        assert_eq!(review(&json!({"title": "no number"})), None);
        let stage = |state: &str| review(&json!({"iid": 1, "state": state})).unwrap().stage;
        assert_eq!(
            ["merged", "closed", "locked"].map(stage),
            [Stage::Merged, Stage::Closed, Stage::Open]
        );
    }

    #[test]
    fn g27_the_marks_of_a_draft_and_the_colors() {
        assert_eq!(without_the_mark("[DRAFT]  one"), "one");
        assert_eq!(without_the_mark("(draft) two"), "two");
        assert_eq!(without_the_mark("Drafts of three"), "Drafts of three");
        assert_eq!(without_the_mark("Чер"), "Чер");
        assert_eq!(color("#0f8"), Some([0, 255, 136]));
        assert_eq!(color("#12"), None);
        assert_eq!(color("red"), None);
        assert_eq!(time(&json!("yesterday")), 0);
    }
}
