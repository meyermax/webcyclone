//! What GitHub is asked and how it answers (G54, GT-195, GT-196, docs/decisions/0200): the person, the list of the pull
//! requests by its search, the people and the labels for the filters. The page of one is in [`page`], what people say in
//! [`talk`], a new one in [`new`]. A server of a company (GitHub Enterprise) has the same programs under a path of its own.

use serde_json::Value;

use super::{
    gitlab::{color, time},
    http::Method,
    model::{Filter, Label, Mine, Page, Person, Review, Stage},
    server::{Server, Trouble, escaped},
};

pub(super) mod new;
pub(super) mod page;
pub(super) mod talk;

const PER_PAGE: u32 = 50;

/// `repos/owner/shop`: the slash between the two is one of the address.
fn repository(project: &str) -> String {
    let parts: Vec<String> = project.split('/').map(escaped).collect();
    format!("repos/{}", parts.join("/"))
}

pub(super) async fn me(server: &Server) -> Result<Person, Trouble> {
    let answer = server.ask(Method::Get, "user", None).await?;
    person(&answer.value).ok_or(Trouble::Unreadable)
}

/// The list: only the search of GitHub knows all the filters.
pub(super) async fn reviews(
    server: &Server,
    project: &str,
    me: &str,
    filter: &Filter,
    page: u32,
) -> Result<Page, Trouble> {
    let question = escaped(&question(project, me, filter));
    let path = format!(
        "search/issues?q={question}&sort=updated&order=desc&per_page={PER_PAGE}&page={page}"
    );
    let answer = server.ask(Method::Get, &path, None).await?;
    let all = answer.value["items"]
        .as_array()
        .ok_or(Trouble::Unreadable)?;
    Ok(Page {
        reviews: all.iter().filter_map(found).collect(),
        next: answer.next,
    })
}

/// `is:pr repo:owner/shop is:open review-requested:ann card`.
fn question(project: &str, me: &str, filter: &Filter) -> String {
    let mut words = vec!["is:pr".to_owned(), format!("repo:{project}")];
    let state = match filter.stage {
        Some(Stage::Open) => Some("is:open"),
        Some(Stage::Merged) => Some("is:merged"),
        Some(Stage::Closed) => Some("is:closed is:unmerged"),
        None => None,
    };
    words.extend(state.map(str::to_owned));
    let of_mine = |mine: Mine| (filter.mine == Some(mine)).then(|| me.to_owned());
    let people = [
        ("author", of_mine(Mine::Own).or(filter.author.clone())),
        (
            "assignee",
            of_mine(Mine::Assigned).or(filter.assignee.clone()),
        ),
        (
            "review-requested",
            of_mine(Mine::ToReview).or(filter.reviewer.clone()),
        ),
    ];
    for (name, value) in people {
        words.extend(value.map(|value| format!("{name}:{value}")));
    }
    if let Some(label) = &filter.label {
        words.push(format!("label:\"{}\"", label.replace('"', "")));
    }
    let text = filter.text.trim();
    if !text.is_empty() {
        words.push(text.to_owned());
    }
    words.join(" ")
}

/// A row of the search: it does not say the branches.
fn found(value: &Value) -> Option<Review> {
    let is_merged = value["pull_request"]["merged_at"].is_string();
    let mut review = common(value)?;
    if is_merged {
        review.stage = Stage::Merged;
    }
    Some(review)
}

/// What a row of the search and a pull request have both.
fn common(value: &Value) -> Option<Review> {
    let text = |name: &str| value[name].as_str().unwrap_or_default().to_owned();
    let people = |name: &str| -> Vec<Person> {
        let people = value[name].as_array().into_iter().flatten();
        people.filter_map(person).collect()
    };
    let labels = value["labels"].as_array().into_iter().flatten();
    Some(Review {
        number: value["number"].as_u64()?,
        title: text("title"),
        stage: match value["state"].as_str()? {
            "closed" => Stage::Closed,
            _ => Stage::Open,
        },
        is_draft: value["draft"].as_bool() == Some(true),
        author: person(&value["user"]).unwrap_or_default(),
        assignees: people("assignees"),
        reviewers: people("requested_reviewers"),
        labels: labels.filter_map(label).collect(),
        created: time(&value["created_at"]),
        updated: time(&value["updated_at"]),
        comments: value["comments"].as_u64().unwrap_or_default() as u32,
        address: text("html_url"),
        ..Review::default()
    })
}

/// Who can be assigned: the people of the repository.
pub(super) async fn people(server: &Server, project: &str) -> Result<Vec<Person>, Trouble> {
    let path = format!("{}/assignees?per_page=100", repository(project));
    let answer = server.ask(Method::Get, &path, None).await?;
    let all = answer.value.as_array().ok_or(Trouble::Unreadable)?;
    Ok(all.iter().filter_map(person).collect())
}

pub(super) async fn labels(server: &Server, project: &str) -> Result<Vec<Label>, Trouble> {
    let path = format!("{}/labels?per_page=100", repository(project));
    let answer = server.ask(Method::Get, &path, None).await?;
    let all = answer.value.as_array().ok_or(Trouble::Unreadable)?;
    Ok(all.iter().filter_map(label).collect())
}

/// The open pull request of a branch of the repository itself.
pub(super) async fn of_a_branch(
    server: &Server,
    project: &str,
    branch: &str,
) -> Result<Option<u64>, Trouble> {
    let owner = project.split('/').next().unwrap_or_default();
    let head = escaped(&format!("{owner}:{branch}"));
    let path = format!(
        "{}/pulls?state=open&per_page=1&head={head}",
        repository(project)
    );
    let answer = server.ask(Method::Get, &path, None).await?;
    Ok(answer.value[0]["number"].as_u64())
}

/// The lists say the login only; the name is in the answer about the person themself.
fn person(value: &Value) -> Option<Person> {
    Some(Person {
        id: value["id"].as_u64()?,
        login: value["login"].as_str()?.to_owned(),
        name: value["name"].as_str().unwrap_or_default().to_owned(),
    })
}

fn label(value: &Value) -> Option<Label> {
    Some(Label {
        name: value["name"].as_str()?.to_owned(),
        color: value["color"].as_str().and_then(color),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn g54_gt196_the_list_is_asked_for_by_its_filters() {
        let of = |filter: Filter| question("shop/site", "ann", &filter);
        assert_eq!(of(Filter::default()), "is:pr repo:shop/site is:open");
        let mine = Filter {
            mine: Some(Mine::ToReview),
            stage: Some(Stage::Closed),
            // The quick filter is stronger.
            reviewer: Some("bob".into()),
            author: Some("eve".into()),
            label: Some("good \"first\"".into()),
            text: " card ".into(),
            ..Filter::default()
        };
        assert_eq!(
            of(mine),
            "is:pr repo:shop/site is:closed is:unmerged author:eve review-requested:ann \
             label:\"good first\" card"
        );
        let all = Filter {
            stage: None,
            ..Filter::default()
        };
        assert_eq!(of(all), "is:pr repo:shop/site");
        assert_eq!(repository("shop/my site"), "repos/shop/my%20site");
    }

    #[test]
    fn g54_gt196_a_row_as_the_search_says_it() {
        let mut row = json!({
            "number": 12, "title": "Pay by card", "state": "closed", "draft": false,
            "user": {"id": 5, "login": "petrov"}, "assignees": [{"id": 7, "login": "ann"}],
            "labels": [{"name": "bug", "color": "d73a4a"}], "comments": 3,
            "created_at": "2026-12-20T10:00:00Z", "updated_at": "2026-12-21T10:00:00Z",
            "html_url": "http://localhost/shop/site/pull/12",
            "pull_request": {"merged_at": "2026-12-21T10:00:00Z"},
        });
        let merged = found(&row).unwrap();
        assert_eq!((merged.number, merged.stage), (12, Stage::Merged));
        assert_eq!(merged.author.shown(), "petrov", "there is no name");
        assert_eq!(merged.labels[0].color, Some([0xd7, 0x3a, 0x4a]));
        assert_eq!(merged.updated - merged.created, 24 * 3600);
        row["pull_request"]["merged_at"] = Value::Null;
        assert_eq!(found(&row).unwrap().stage, Stage::Closed);
        assert_eq!(found(&json!({"title": "No number"})), None);
    }
}
