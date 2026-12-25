//! What GitLab is asked when a merge request is created (G30, docs/decisions/0200).

use serde_json::{Value, json};

use super::super::{
    create::{Habits, NewReview},
    http::Method,
    model::Person,
    server::{Server, Trouble, escaped},
};

/// The main branch of the project, and what it does with the commits and the branch of a merge request.
pub(in crate::review) async fn habits(
    server: &Server,
    project: &str,
) -> Result<Habits, Trouble> {
    let path = format!("projects/{}", escaped(project));
    let answer = server.ask(Method::Get, &path, None).await?;
    Ok(habits_of(&answer.value))
}

fn habits_of(value: &Value) -> Habits {
    let target = value["default_branch"].as_str().unwrap_or_default();
    // `never`, `always`, `default_on`, `default_off`.
    let squash = value["squash_option"].as_str();
    Habits {
        target: target.to_owned(),
        squash: matches!(squash, Some("always" | "default_on")),
        removes_source: value["remove_source_branch_after_merge"].as_bool() == Some(true),
    }
}

/// The names of the templates of a description, the ones of the groups too.
pub(in crate::review) async fn templates(
    server: &Server,
    project: &str,
) -> Result<Vec<String>, Trouble> {
    let path = format!(
        "projects/{}/templates/merge_requests?per_page=100",
        escaped(project)
    );
    let answer = server.ask(Method::Get, &path, None).await?;
    let all = answer.value.as_array().ok_or(Trouble::Unreadable)?.iter();
    let names = all.filter_map(|one| one["name"].as_str().or(one["key"].as_str()));
    Ok(names.map(str::to_owned).collect())
}

/// The text of a template.
pub(in crate::review) async fn template(
    server: &Server,
    project: &str,
    name: &str,
) -> Result<String, Trouble> {
    let path = format!(
        "projects/{}/templates/merge_requests/{}",
        escaped(project),
        escaped(name)
    );
    let answer = server.ask(Method::Get, &path, None).await?;
    let text = answer.value["content"].as_str();
    text.map(str::to_owned).ok_or(Trouble::Unreadable)
}

/// Creates it: the number of the new one.
pub(in crate::review) async fn create(
    server: &Server,
    project: &str,
    new: &NewReview,
) -> Result<u64, Trouble> {
    let path = format!("projects/{}/merge_requests", escaped(project));
    let answer = server.ask(Method::Post, &path, Some(&body(new))).await?;
    answer.value["iid"].as_u64().ok_or(Trouble::Unreadable)
}

fn body(new: &NewReview) -> Value {
    let ids = |people: &[Person]| -> Vec<u64> { people.iter().map(|person| person.id).collect() };
    let title = match new.is_draft {
        true => format!("Draft: {}", new.title.trim()),
        false => new.title.trim().to_owned(),
    };
    json!({
        "source_branch": new.source,
        "target_branch": new.target,
        "title": title,
        "description": new.description.trim(),
        "assignee_ids": ids(&new.assignees),
        "reviewer_ids": ids(&new.reviewers),
        "labels": new.labels.join(","),
        "squash": new.squash,
        "remove_source_branch": new.removes_source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g30_gt189_a_new_merge_request_as_the_server_hears_it() {
        let person = |id| Person {
            id,
            login: "ann".into(),
            name: String::new(),
        };
        let new = NewReview {
            source: "card".into(),
            target: "main".into(),
            title: " Pay by card ".into(),
            description: "Why\n".into(),
            is_draft: true,
            squash: true,
            removes_source: false,
            assignees: vec![person(1)],
            reviewers: vec![person(2), person(3)],
            labels: vec!["bug".into(), "shop".into()],
        };
        let expected = json!({
            "source_branch": "card", "target_branch": "main", "title": "Draft: Pay by card",
            "description": "Why", "assignee_ids": [1], "reviewer_ids": [2, 3],
            "labels": "bug,shop", "squash": true, "remove_source_branch": false,
        });
        assert_eq!(body(&new), expected);
        let ready = NewReview {
            is_draft: false,
            ..new
        };
        assert_eq!(body(&ready)["title"], "Pay by card");
    }

    #[test]
    fn g30_gt189_the_habits_of_a_project() {
        let of = |option: &str| {
            habits_of(&json!({
                "default_branch": "develop", "squash_option": option,
                "remove_source_branch_after_merge": true,
            }))
        };
        let always = of("always");
        assert_eq!(always.target, "develop");
        assert!(always.squash && always.removes_source);
        assert!(of("default_on").squash);
        assert!(!of("default_off").squash && !of("never").squash);
        assert_eq!(habits_of(&json!({})), Habits::default());
    }
}
