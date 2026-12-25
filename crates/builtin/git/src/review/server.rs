//! A server of a hosting as the person logged in to it (G27, docs/decisions/0200): its address, the token, the requests
//! and why one of them failed. What the servers say and how is in `gitlab.rs`.

use std::{fmt, future::poll_fn, pin::pin, sync::Arc, task::Poll};

use serde_json::Value;
use webcyclone_plugin_api::{hosting::Kind, processes::Processes};

use super::{
    http::{self, Body, Method, NoAnswer, Request, Response},
    model::Person,
};

/// What proves who the person is. It is written nowhere: not in the journal, not in a file, not in an answer to an agent.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// `None`: a text that cannot be a token, such as one with a space in it.
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
        let is_token =
            !text.is_empty() && text.chars().all(|character| character.is_ascii_graphic());
        is_token.then(|| Self(text.to_owned()))
    }

    /// For the keychain and the header of a request.
    pub(super) fn secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Token(…)")
    }
}

/// Why a request gave nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The server was not reached, in the words of `curl`.
    NoConnection(String),
    /// There is no `curl`.
    NoProgram(String),
    /// The server does not take the token: it is wrong, revoked or out of its time.
    WrongToken,
    /// The token is taken, but it may not do this.
    Forbidden(String),
    /// There is no such thing, or the person must not know of it.
    NotFound,
    /// The server refused in its own words.
    Refused { status: u16, words: String },
    /// The answer is not one of the hosting: another program lives at the address.
    Unreadable,
    /// The address that the person wrote is not the one of the server of the project: the token was not sent there.
    AnotherServer,
    /// The branch of a new review did not get to the server; a notification says why (G30).
    NotPushed,
    /// The person stopped it.
    Stopped,
}

impl From<NoAnswer> for Trouble {
    fn from(reason: NoAnswer) -> Self {
        match reason {
            NoAnswer::NoProgram(words) => Self::NoProgram(words),
            NoAnswer::NoConnection(words) => Self::NoConnection(words),
            NoAnswer::Unreadable => Self::Unreadable,
            NoAnswer::Malformed => Self::NotFound,
        }
    }
}

/// A server and the person on it.
#[derive(Clone)]
pub struct Server {
    pub kind: Kind,
    /// Who the person is there; nobody yet while they log in.
    pub(super) me: Person,
    /// `https://gitlab.example.com`, without a slash at the end; a server may live under a path.
    pub address: String,
    token: Token,
    processes: Arc<dyn Processes>,
}

/// The answer of a server: its text as JSON, and where the next page is.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Answer {
    pub value: Value,
    pub next: Option<u32>,
}

impl Server {
    pub fn new(kind: Kind, address: &str, token: Token, processes: Arc<dyn Processes>) -> Self {
        Self {
            kind,
            me: Person::default(),
            address: address.trim_end_matches('/').to_owned(),
            token,
            processes,
        }
    }

    pub(super) fn of(mut self, me: Person) -> Self {
        self.me = me;
        self
    }

    /// Sends a request to the programs of the server: `path` begins after the address of all of them.
    pub(super) async fn ask(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Trouble> {
        answer(self.send(method, path, body).await?)
    }

    /// The bytes of a file, whatever they are.
    pub(super) async fn bytes(&self, path: &str) -> Result<Vec<u8>, Trouble> {
        let (api, mut headers) = self.programs();
        // GitHub gives a file inside of JSON unless it is asked for as it is.
        for (name, value) in &mut headers {
            if *name == "Accept" {
                *value = "application/vnd.github.raw+json".into();
            }
        }
        let request = Request {
            method: Method::Get,
            address: format!("{api}/{path}"),
            headers,
            user: None,
            body: Body::Nothing,
        };
        let response = http::send(&self.processes, request).await?;
        match response.status {
            200..300 => Ok(response.body),
            _ => match answer(response) {
                Err(trouble) => Err(trouble),
                Ok(_) => Err(Trouble::Unreadable),
            },
        }
    }

    /// Sends a file; `path`: as in [`Self::ask`].
    pub(super) async fn upload(&self, path: &str, file: &str) -> Result<Value, Trouble> {
        let (api, headers) = self.programs();
        let request = Request {
            method: Method::Post,
            address: format!("{api}/{path}"),
            headers,
            user: None,
            body: Body::File(file.to_owned()),
        };
        Ok(answer(http::send(&self.processes, request).await?)?.value)
    }

    /// Asks the server in GraphQL, whose address is beside the ones of the other requests.
    pub(super) async fn graph(&self, question: &Value) -> Result<Value, Trouble> {
        let (api, headers) = self.programs();
        let address = match self.kind {
            Kind::GitLab => format!("{}/api/graphql", self.address),
            Kind::GitHub => format!("{}/graphql", api.trim_end_matches("/v3")),
        };
        let request = Request {
            method: Method::Post,
            address,
            headers,
            user: None,
            body: Body::Json(question.to_string()),
        };
        Ok(answer(http::send(&self.processes, request).await?)?.value)
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Response, Trouble> {
        let (api, headers) = self.programs();
        let request = Request {
            method,
            address: format!("{api}/{path}"),
            headers,
            user: None,
            body: body.map_or(Body::Nothing, |body| Body::Json(body.to_string())),
        };
        Ok(http::send(&self.processes, request).await?)
    }

    /// Where the programs of the server are, and what every request says of the person.
    fn programs(&self) -> (String, Vec<(&'static str, String)>) {
        match self.kind {
            Kind::GitLab => (
                format!("{}/api/v4", self.address),
                vec![("PRIVATE-TOKEN", self.token.secret().to_owned())],
            ),
            Kind::GitHub => (
                // The programs of github.com have a host of their own, the ones of a server of a company a path.
                match self.address.as_str() {
                    "https://github.com" => "https://api.github.com".into(),
                    own => format!("{own}/api/v3"),
                },
                vec![
                    ("Authorization", format!("Bearer {}", self.token.secret())),
                    ("Accept", "application/vnd.github+json".into()),
                    ("X-GitHub-Api-Version", "2022-11-28".into()),
                    ("User-Agent", "WebCyclone".into()),
                ],
            ),
        }
    }
}

fn answer(response: Response) -> Result<Answer, Trouble> {
    let value = match response.body.is_empty() {
        // `204 No Content`.
        true => Some(Value::Null),
        false => serde_json::from_slice(&response.body).ok(),
    };
    let words = || words(value.as_ref().unwrap_or(&Value::Null));
    match response.status {
        200..300 => Ok(Answer {
            next: next_page(&response),
            value: value.ok_or(Trouble::Unreadable)?,
        }),
        // A redirect is not followed: the page of a login, or another address of the server.
        300..=399 => Err(Trouble::Unreadable),
        401 => Err(Trouble::WrongToken),
        403 => Err(Trouble::Forbidden(words())),
        404 => Err(Trouble::NotFound),
        status => Err(Trouble::Refused {
            status,
            words: words(),
        }),
    }
}

/// GitLab has the number of the next page in a header of its own, GitHub only its address in `Link`.
fn next_page(response: &Response) -> Option<u32> {
    if let Some(next) = response.header("x-next-page") {
        return next.parse().ok();
    }
    let mut links = response.header("link")?.split(',');
    let next = links.find(|link| link.contains("rel=\"next\""))?;
    let address = next.split_once('<')?.1.split_once('>')?.0;
    let mut parameters = address.split_once('?')?.1.split('&');
    parameters
        .find_map(|parameter| parameter.strip_prefix("page="))?
        .parse()
        .ok()
}

/// What a server says of a refusal: a text, a list of them, or the texts of the fields.
fn words(value: &Value) -> String {
    fn all(value: &Value, into: &mut Vec<String>) {
        match value {
            Value::String(text) => into.push(text.clone()),
            Value::Array(values) => values.iter().for_each(|value| all(value, into)),
            Value::Object(fields) => {
                for (name, value) in fields {
                    let mut said = Vec::new();
                    all(value, &mut said);
                    into.extend(said.into_iter().map(|text| format!("{name} {text}")));
                }
            }
            _ => {}
        }
    }
    let mut said = Vec::new();
    for name in ["message", "error_description", "error"] {
        all(&value[name], &mut said);
        if !said.is_empty() {
            break;
        }
    }
    // GitHub says the fields apart: `errors: [{message}]`.
    if let Some(errors) = value["errors"].as_array() {
        let errors = errors.iter().filter_map(|error| error["message"].as_str());
        said.extend(errors.map(str::to_owned));
    }
    said.join("; ")
}

/// Two requests at the same time.
pub(super) async fn both<A, B>(
    one: impl Future<Output = A>,
    other: impl Future<Output = B>,
) -> (A, B) {
    let (mut one, mut other) = (pin!(one), pin!(other));
    let (mut first, mut second) = (None, None);
    poll_fn(|context| {
        if first.is_none()
            && let Poll::Ready(answer) = one.as_mut().poll(context)
        {
            first = Some(answer);
        }
        if second.is_none()
            && let Poll::Ready(answer) = other.as_mut().poll(context)
        {
            second = Some(answer);
        }
        match (first.take(), second.take()) {
            (Some(one), Some(other)) => Poll::Ready((one, other)),
            (one, other) => {
                (first, second) = (one, other);
                Poll::Pending
            }
        }
    })
    .await
}

/// A part of an address: everything but the letters, the digits and `-._~` is written by its bytes, `/` too.
pub(crate) fn escaped(part: &str) -> String {
    let mut escaped = String::with_capacity(part.len());
    for byte in part.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                escaped.push(char::from(byte));
            }
            byte => escaped.push_str(&format!("%{byte:02X}")),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn of(status: u16, headers: &[(&str, &str)], body: &str) -> Result<Answer, Trouble> {
        let headers = headers.iter();
        answer(Response {
            status,
            headers: headers
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            body: body.into(),
        })
    }

    #[test]
    fn g27_an_answer_and_the_next_page() {
        let next = |headers: &[(&str, &str)]| of(200, headers, "[]").unwrap().next;
        assert_eq!(next(&[("x-next-page", "3")]), Some(3));
        assert_eq!(next(&[("x-next-page", "")]), None, "the last one");
        let links = "<https://a.example/b?per_page=9&page=1>; rel=\"prev\", <https://a.example/b?per_page=9&page=5>; rel=\"next\"";
        assert_eq!(next(&[("link", links)]), Some(5));
        assert_eq!(
            next(&[("link", "<https://a.example?page=1>; rel=\"prev\"")]),
            None
        );
        assert_eq!(of(204, &[], "").unwrap().value, Value::Null);
        assert_eq!(of(200, &[], "<html>"), Err(Trouble::Unreadable));
        assert_eq!(of(302, &[], ""), Err(Trouble::Unreadable));
    }

    #[test]
    fn g27_why_a_server_refuses() {
        assert_eq!(of(401, &[], "{}"), Err(Trouble::WrongToken));
        assert_eq!(of(404, &[], "{}"), Err(Trouble::NotFound));
        let scope = r#"{"error": "insufficient_scope", "error_description": "The request requires higher privileges"}"#;
        let expected = "The request requires higher privileges".to_owned();
        assert_eq!(of(403, &[], scope), Err(Trouble::Forbidden(expected)));
        let said = |body: Value| match of(409, &[], &body.to_string()) {
            Err(Trouble::Refused { status: 409, words }) => words,
            other => panic!("{other:?}"),
        };
        assert_eq!(said(json!({"message": ["One", "two"]})), "One; two");
        let fields = json!({"message": {"title": ["can't be blank"]}});
        assert_eq!(said(fields), "title can't be blank");
        let errors = json!({"message": "Validation Failed", "errors": [{"message": "No commits"}]});
        assert_eq!(said(errors), "Validation Failed; No commits");
        assert_eq!(
            of(502, &[], "<html>"),
            Err(Trouble::Refused {
                status: 502,
                words: String::new()
            })
        );
    }

    /// The token is not in what a program or a journal prints.
    #[test]
    fn g27_a_token_says_itself_nowhere() {
        let token = Token::new(" glpat-secret\n").unwrap();
        assert_eq!(token.secret(), "glpat-secret");
        assert_eq!(format!("{token:?}"), "Token(…)");
        for wrong in ["", "  ", "a b", "a\nb", "é"] {
            assert_eq!(Token::new(wrong), None, "{wrong:?}");
        }
    }
}
