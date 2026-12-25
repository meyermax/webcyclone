//! A new pull request of GitHub (G54, GT-196, docs/decisions/0200).

use serde_json::{Value, json};

use super::{
    super::{
        create::{Habits, NewReview},
        http::Method,
        model::Person,
        server::{Server, Trouble, escaped},
    },
    repository,
};

/// Where a repository keeps the text that a pull request begins with.
const TEMPLATES: [&str; 6] = [
    ".github/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
    "pull_request_template.md",
    "PULL_REQUEST_TEMPLATE.md",
    "docs/pull_request_template.md",
    "docs/PULL_REQUEST_TEMPLATE.md",
];

pub(in crate::review) async fn habits(server: &Server, project: &str) -> Result<Habits, Trouble> {
    let answer = server.ask(Method::Get, &repository(project), None).await?;
    let value = answer.value;
    Ok(Habits {
        target: value["default_branch"].as_str().unwrap_or_default().into(),
        // GitHub has no habit about it: the one who merges chooses.
        squash: false,
        removes_source: value["delete_branch_on_merge"].as_bool() == Some(true),
    })
}

/// The template of the repository, when it has one; the several ones of a directory too.
pub(in crate::review) async fn templates(
    server: &Server,
    project: &str,
) -> Result<Vec<String>, Trouble> {
    let mut found = Vec::new();
    let several = format!(
        "{}/contents/.github/PULL_REQUEST_TEMPLATE",
        repository(project)
    );
    match server.ask(Method::Get, &several, None).await {
        Ok(answer) => {
            let files = answer.value.as_array().into_iter().flatten();
            let paths = files.filter_map(|file| file["path"].as_str());
            found.extend(
                paths
                    .filter(|path| path.ends_with(".md"))
                    .map(str::to_owned),
            );
        }
        Err(Trouble::NotFound) => {}
        Err(trouble) => return Err(trouble),
    }
    for path in TEMPLATES {
        match template(server, project, path).await {
            Ok(_) => {
                found.push(path.to_owned());
                break;
            }
            Err(Trouble::NotFound) => {}
            Err(trouble) => return Err(trouble),
        }
    }
    Ok(found)
}

/// The text of a template: a file of the main branch.
pub(in crate::review) async fn template(
    server: &Server,
    project: &str,
    path: &str,
) -> Result<String, Trouble> {
    let path: Vec<String> = path.split('/').map(escaped).collect();
    let path = format!("{}/contents/{}", repository(project), path.join("/"));
    let bytes = server.bytes(&path).await?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Creates it: the number of the new one. The people and the labels go after it, each with a request of its own; what is not
/// taken of them is seen on the page, and does not take the pull request back.
pub(in crate::review) async fn create(
    server: &Server,
    project: &str,
    new: &NewReview,
) -> Result<u64, Trouble> {
    let own = repository(project);
    let path = format!("{own}/pulls");
    let answer = server.ask(Method::Post, &path, Some(&body(new))).await?;
    let number = answer.value["number"].as_u64();
    let number = number.ok_or(Trouble::Unreadable)?;
    for (rest, body) in more(new, number) {
        let _ = server
            .ask(Method::Post, &format!("{own}/{rest}"), Some(&body))
            .await;
    }
    Ok(number)
}

fn body(new: &NewReview) -> Value {
    json!({
        "title": new.title.trim(), "body": new.description.trim(),
        "head": new.source, "base": new.target, "draft": new.is_draft,
    })
}

fn more(new: &NewReview, number: u64) -> Vec<(String, Value)> {
    let logins = |people: &[Person]| -> Vec<String> {
        people.iter().map(|person| person.login.clone()).collect()
    };
    let (assignees, reviewers) = (logins(&new.assignees), logins(&new.reviewers));
    let mut more = Vec::new();
    if !assignees.is_empty() {
        let path = format!("issues/{number}/assignees");
        more.push((path, json!({"assignees": assignees})));
    }
    if !new.labels.is_empty() {
        let path = format!("issues/{number}/labels");
        more.push((path, json!({"labels": new.labels})));
    }
    if !reviewers.is_empty() {
        let path = format!("pulls/{number}/requested_reviewers");
        more.push((path, json!({"reviewers": reviewers})));
    }
    more
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g54_gt196_a_new_pull_request_as_the_server_hears_it() {
        let ann = Person {
            id: 1,
            login: "ann".into(),
            name: "Ann".into(),
        };
        let new = NewReview {
            source: "card".into(),
            target: "main".into(),
            title: " Pay ".into(),
            description: "Why\n".into(),
            is_draft: true,
            reviewers: vec![ann.clone()],
            labels: vec!["bug".into()],
            ..NewReview::default()
        };
        let expected = json!({
            "title": "Pay", "body": "Why", "head": "card", "base": "main", "draft": true,
        });
        assert_eq!(body(&new), expected);
        assert_eq!(
            more(&new, 12),
            [
                ("issues/12/labels".to_owned(), json!({"labels": ["bug"]})),
                (
                    "pulls/12/requested_reviewers".to_owned(),
                    json!({"reviewers": ["ann"]})
                ),
            ]
        );
        assert!(more(&NewReview::default(), 12).is_empty());
    }
}
