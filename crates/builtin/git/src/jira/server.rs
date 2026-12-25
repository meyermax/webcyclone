//! What a server of Jira is asked (G55, docs/decisions/0200). The addresses are the ones of its version 2, which the servers of
//! Atlassian and the ones of a company both have.

use std::sync::Arc;

use serde_json::Value;
use webcyclone_plugin_api::{Host, processes::Processes};

use super::{Account, Card, Progress};
use crate::review::{
    http::{self, Body, Method, Request, Response},
    server::Trouble,
};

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

    async fn ask(&self, path: &str) -> Result<Value, Trouble> {
        let mut request = Request {
            method: Method::Get,
            address: format!("{}/rest/api/2/{path}", self.address),
            headers: vec![("Accept", "application/json".into())],
            user: None,
            body: Body::Nothing,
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
        let all = value["errorMessages"].as_array()?.iter();
        let all: Vec<&str> = all.filter_map(Value::as_str).collect();
        Some(all.join("; "))
    };
    match response.status {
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
    }
}
