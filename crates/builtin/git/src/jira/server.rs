//! What a server of Jira is asked (G55, docs/decisions/0200). The addresses are the ones of its version 2, which the servers of
//! Atlassian and the ones of a company both have.

use std::sync::Arc;

use serde_json::{Value, json};
use webcyclone_plugin_api::{Host, processes::Processes};

use super::{Account, Card, Progress, Step};
use crate::review::{
    http::{self, Body, Method, Request, Response},
    server::{Trouble, escaped},
};

/// So many issues are in a list.
const LISTED: usize = 50;
/// The fields of an issue that a card shows.
const FIELDS: &str = "summary,status,issuetype,assignee";

pub(super) struct Server {
    address: String,
    login: String,
    token: String,
    processes: Arc<dyn Processes>,
}

impl Server {
    pub(super) fn new(account: &Account, token: String, host: &Host) -> Self {
        Self {
            address: account.address.clone(),
            login: account.login.clone(),
            token,
            processes: host.processes.clone(),
        }
    }

    /// The name of the person who has the token.
    pub(super) async fn me(&self) -> Result<String, Trouble> {
        let me = self.ask("myself").await?;
        let name = me["displayName"].as_str().or(me["name"].as_str());
        name.map(str::to_owned).ok_or(Trouble::Unreadable)
    }

    pub(super) async fn card(&self, key: &str) -> Result<Card, Trouble> {
        let issue = self.ask(&format!("issue/{key}?fields={FIELDS}")).await?;
        card(&self.address, &issue).ok_or(Trouble::Unreadable)
    }

    /// The issues of a query. The servers of Atlassian have only the new address of the search, the ones of a company only
    /// the old one.
    pub(super) async fn issues(&self, query: &str) -> Result<Vec<Card>, Trouble> {
        let asked = format!("jql={}&fields={FIELDS}&maxResults={LISTED}", escaped(query));
        let found = match self.ask(&format!("search/jql?{asked}")).await {
            Err(Trouble::NotFound) => self.ask(&format!("search?{asked}")).await?,
            found => found?,
        };
        let found = found["issues"].as_array().ok_or(Trouble::Unreadable)?;
        let cards = found.iter().filter_map(|issue| card(&self.address, issue));
        Ok(cards.collect())
    }

    /// The steps that the person may take with an issue now.
    pub(super) async fn steps(&self, key: &str) -> Result<Vec<Step>, Trouble> {
        let found = self.ask(&format!("issue/{}/transitions", escaped(key)));
        steps(&found.await?).ok_or(Trouble::Unreadable)
    }

    pub(super) async fn take(&self, key: &str, step: &str) -> Result<(), Trouble> {
        let path = format!("issue/{}/transitions", escaped(key));
        let body = json!({"transition": {"id": step}});
        self.send(Method::Post, &path, Body::Json(body.to_string()))
            .await
            .map(|_| ())
    }

    async fn ask(&self, path: &str) -> Result<Value, Trouble> {
        self.send(Method::Get, path, Body::Nothing).await
    }

    async fn send(&self, method: Method, path: &str, body: Body) -> Result<Value, Trouble> {
        let mut request = Request {
            method,
            address: format!("{}/rest/api/2/{path}", self.address),
            headers: vec![("Accept", "application/json".into())],
            user: None,
            body,
        };
        match self.login.is_empty() {
            true => {
                let header = ("Authorization", format!("Bearer {}", self.token));
                request.headers.push(header);
            }
            false => request.user = Some((self.login.clone(), self.token.clone())),
        }
        answer(http::send(&self.processes, request).await?)
    }
}

fn answer(response: Response) -> Result<Value, Trouble> {
    let value = serde_json::from_slice::<Value>(&response.body);
    let words = || {
        let value = value.as_ref().ok()?;
        let general = value["errorMessages"].as_array().into_iter().flatten();
        // What is wrong with each field, such as one that a step needs.
        let of_fields = value["errors"].as_object().into_iter().flatten();
        let all = general.chain(of_fields.map(|(_, words)| words));
        let all: Vec<&str> = all.filter_map(Value::as_str).collect();
        Some(all.join("; "))
    };
    match response.status {
        // It did what it was asked for and has nothing to say.
        204 => Ok(Value::Null),
        200..=299 => value.map_err(|_| Trouble::Unreadable),
        // The page of a login: a token that is not taken is answered so by some servers.
        300..=399 => Err(Trouble::Unreadable),
        401 => Err(Trouble::WrongToken),
        403 => Err(Trouble::Forbidden(words().unwrap_or_default())),
        404 => Err(Trouble::NotFound),
        status => Err(Trouble::Refused {
            status,
            words: words().unwrap_or_default(),
        }),
    }
}

fn card(address: &str, issue: &Value) -> Option<Card> {
    let key = issue["key"].as_str()?.to_owned();
    let fields = &issue["fields"];
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let status = &fields["status"];
    Some(Card {
        address: format!("{address}/browse/{key}"),
        key,
        title: text(&fields["summary"]),
        kind: text(&fields["issuetype"]["name"]),
        status: text(&status["name"]),
        progress: match status["statusCategory"]["key"].as_str() {
            Some("done") => Progress::Done,
            Some("indeterminate") => Progress::InProgress,
            _ => Progress::ToDo,
        },
        assignee: text(&fields["assignee"]["displayName"]),
    })
}

fn steps(answer: &Value) -> Option<Vec<Step>> {
    let steps = answer["transitions"].as_array()?.iter();
    let steps = steps.filter_map(|step| {
        Some(Step {
            id: step["id"].as_str()?.to_owned(),
            title: step["name"].as_str()?.to_owned(),
            status: step["to"]["name"].as_str().unwrap_or_default().to_owned(),
        })
    });
    Some(steps.collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn g55_gt202_a_card_as_the_server_says_it() {
        let issue = json!({
            "key": "SHOP-12",
            "fields": {
                "summary": "Pay by card", "issuetype": {"name": "Task"},
                "status": {"name": "In Review", "statusCategory": {"key": "indeterminate"}},
                "assignee": {"displayName": "Anna"},
            },
        });
        let expected = Card {
            key: "SHOP-12".into(),
            title: "Pay by card".into(),
            kind: "Task".into(),
            status: "In Review".into(),
            progress: Progress::InProgress,
            assignee: "Anna".into(),
            address: "http://localhost/browse/SHOP-12".into(),
        };
        assert_eq!(card("http://localhost", &issue), Some(expected));
        let mut done = issue.clone();
        done["fields"]["status"]["statusCategory"]["key"] = "done".into();
        done["fields"]["assignee"] = Value::Null;
        let done = card("http://localhost", &done).unwrap();
        assert_eq!((done.progress, &*done.assignee), (Progress::Done, ""));
        assert_eq!(
            card("http://localhost", &json!({"errorMessages": []})),
            None
        );
    }

    #[test]
    fn g55_gt202_why_there_is_no_card() {
        let of = |status, body: &str| {
            answer(Response {
                status,
                headers: Vec::new(),
                body: body.into(),
            })
        };
        assert_eq!(of(200, "{}"), Ok(json!({})));
        assert_eq!(of(204, ""), Ok(Value::Null));
        assert_eq!(of(200, "<html>"), Err(Trouble::Unreadable));
        assert_eq!(of(302, ""), Err(Trouble::Unreadable));
        assert_eq!(of(401, ""), Err(Trouble::WrongToken));
        assert_eq!(of(404, "{}"), Err(Trouble::NotFound));
        let said = of(400, "{\"errorMessages\": [\"One\", \"Two\"]}");
        let refused = Trouble::Refused {
            status: 400,
            words: "One; Two".into(),
        };
        assert_eq!(said, Err(refused));
        let of_a_field = of(
            400,
            "{\"errorMessages\": [], \"errors\": {\"resolution\": \"Needed\"}}",
        );
        let refused = Trouble::Refused {
            status: 400,
            words: "Needed".into(),
        };
        assert_eq!(of_a_field, Err(refused));
    }

    #[test]
    fn r33_rn116_the_steps_of_an_issue() {
        let answer = json!({"transitions": [
            {"id": "21", "name": "Start Progress", "to": {"name": "In Progress"}},
            {"id": "31", "name": "Done"}, {"name": "without an id"},
        ]});
        let step = |id: &str, title: &str, status: &str| Step {
            id: id.into(),
            title: title.into(),
            status: status.into(),
        };
        let expected = vec![
            step("21", "Start Progress", "In Progress"),
            step("31", "Done", ""),
        ];
        assert_eq!(steps(&answer), Some(expected));
        assert_eq!(steps(&json!({"errorMessages": []})), None);
    }
}
