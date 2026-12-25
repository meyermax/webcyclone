//! Who signs in, and with which certificate (R28, RN-101): the parts `Security` and `SSLConfiguration` of an environment.
//! They are for the private file, and nothing of them is offered as a variable. `{{$auth.token("name")}}` is the token
//! that the server of a sign-in gives for them.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::Value;

use super::{Answer, Body, Fill, Outgoing, Request, Way, places, send::form};

/// What an environment says beside its values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Secure {
    pub way: Way,
    sign_ins: BTreeMap<String, BTreeMap<String, String>>,
}

impl Secure {
    /// Puts the parts of a file over the ones that are there; the paths of the certificates are from its directory.
    pub(super) fn read(&mut self, name: &str, value: &Value, directory: &Path) {
        if name == "Security" {
            let all = value.get("Auth").and_then(Value::as_object);
            for (id, sign_in) in all.into_iter().flatten() {
                let known = self.sign_ins.entry(id.clone()).or_default();
                let words = sign_in.as_object().into_iter().flatten();
                let words = words.filter_map(|(name, value)| Some((name, value.as_str()?)));
                known.extend(words.map(|(name, value)| (name.to_lowercase(), value.to_owned())));
            }
            return;
        }
        // A path, or an object with it and the form of the file.
        let path = |name: &str| -> Option<PathBuf> {
            let value = value.get(name)?;
            let path = value.as_str().or_else(|| value.get("path")?.as_str())?;
            Some(directory.join(path))
        };
        self.way.certificate = path("clientCertificate").or(self.way.certificate.take());
        self.way.key = path("clientCertificateKey").or(self.way.key.take());
        if let Some(is_checked) = value.get("verifyHostCertificate").and_then(Value::as_bool) {
            self.way.is_unchecked = !is_checked;
        }
    }

    pub(super) fn over(&self, below: &Self) -> Self {
        let mut whole = below.clone();
        whole.sign_ins.extend(self.sign_ins.clone());
        let own = &self.way;
        whole.way = Way {
            certificate: own.certificate.clone().or(whole.way.certificate),
            key: own.key.clone().or(whole.way.key),
            is_unchecked: own.is_unchecked || whole.way.is_unchecked,
            ..Way::default()
        };
        whole
    }

    /// The request for a token. An error is for the person.
    pub fn asks(&self, id: &str, fill: &mut Fill<'_>) -> Result<Outgoing, SignInRefused> {
        let known = self.sign_ins.get(id).ok_or(SignInRefused::Unknown)?;
        let mut unknown = Vec::new();
        let mut said = |name: &str| {
            let filled = fill.fill(known.get(name).map_or("", String::as_str));
            unknown.extend(filled.unknown.into_iter().map(|(name, _)| name));
            filled.text
        };
        let kind = said("grant type").to_lowercase();
        let grant = match kind.replace(['-', '_'], " ").as_str() {
            "" | "client credentials" => "client_credentials",
            "password" => "password",
            _ => return Err(SignInRefused::Grant(kind)),
        };
        let mut pairs = vec![("grant_type", grant.to_owned())];
        let scope = said("scope");
        if !scope.is_empty() {
            pairs.push(("scope", scope));
        }
        if grant == "password" {
            pairs.push(("username", said("username")));
            pairs.push(("password", said("password")));
        }
        let (client, secret) = (said("client id"), said("client secret"));
        let is_in_the_body = said("client credentials") == "in body";
        let address = said("token url");
        if let Some(name) = unknown.into_iter().next() {
            return Err(SignInRefused::Variable(name));
        }
        if address.is_empty() {
            return Err(SignInRefused::NoAddress);
        }
        let kind = "application/x-www-form-urlencoded".to_owned();
        let mut headers = vec![
            ("Content-Type".to_owned(), kind),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        if is_in_the_body {
            pairs.push(("client_id", client));
            pairs.push(("client_secret", secret));
        } else {
            headers.push(super::send::basic(&client, &secret));
        }
        Ok(Outgoing {
            method: "POST".to_owned(),
            address,
            headers,
            body: form(&pairs).into_bytes(),
            way: self.way.clone(),
            ..Outgoing::default()
        })
    }
}

/// Why nobody is asked for a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInRefused {
    /// The environment has none with this name.
    Unknown,
    /// A grant that needs a browser, or none that there is.
    Grant(String),
    /// Nobody knows the value of this variable.
    Variable(String),
    NoAddress,
}

/// The token of an answer and how long it counts; an error is what the server says.
pub fn token_of(answer: &Answer) -> Result<(String, Option<Duration>), String> {
    let read: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
    let said = |name: &str| read.get(name).and_then(Value::as_str);
    let Some(token) = said("access_token").filter(|_| answer.status < 400) else {
        let why = said("error_description").or(said("error"));
        return Err(why.map_or_else(|| answer.status.to_string(), str::to_owned));
    };
    // Some servers write the number as a text.
    let lives = read
        .get("expires_in")
        .and_then(|value| value.as_u64().or_else(|| value.as_str()?.parse().ok()));
    Ok((token.to_owned(), lives.map(Duration::from_secs)))
}

/// `name` of `$auth.token("name")`, with any quotes.
pub(super) fn sign_in_of(variable: &str) -> Option<&str> {
    let given = variable.trim().strip_prefix("$auth.token")?.trim_start();
    let given = given.strip_prefix('(')?.strip_suffix(')')?.trim();
    Some(given.trim_matches(['"', '\'']))
}

/// The name under which a token is among the values of an environment.
pub fn token_name(id: &str) -> String {
    format!("$auth.token({id})")
}

/// The sign-ins whose token a request needs.
pub fn sign_ins(request: &Request) -> BTreeSet<String> {
    let headers = request.headers.iter();
    let headers = headers.flat_map(|header| [&header.name.text, &header.value.text]);
    let body = request.body.iter().filter_map(|part| match part {
        Body::Text(text) => Some(&text.text),
        Body::File { .. } => None,
    });
    let texts = [&request.address.text]
        .into_iter()
        .chain(headers)
        .chain(body);
    let names = texts.flat_map(|text| {
        let places = places(text).into_iter();
        places.filter_map(move |place| sign_in_of(&text[place.start + 2..place.end - 2]))
    });
    names.map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::{
        super::{Chance, Environments, parse},
        *,
    };

    const PRIVATE: &str = r#"{
        "$shared": {"SSLConfiguration": {"clientCertificate": "own.pem", "clientCertificateKey": {"path": "/k/own.key"}}},
        "dev": {
            "password": "p w",
            "SSLConfiguration": {"verifyHostCertificate": false},
            "Security": {"Auth": {
                "shop": {"Type": "OAuth2", "Grant Type": "Client Credentials", "Token URL": "{{host}}/token",
                    "Client ID": "web", "Client Secret": "x", "Scope": "a b"},
                "person": {"Grant Type": "Password", "Token URL": "http://b/token", "Client ID": "web",
                    "Client Secret": "x", "Client Credentials": "in body", "Username": "anna", "Password": "{{password}}"},
                "page": {"Grant Type": "Authorization Code", "Token URL": "http://b"}
            }}
        }
    }"#;

    fn environments() -> Environments {
        let mut environments = Environments::default();
        let open = r#"{"dev": {"host": "http://a"}}"#;
        environments.read(open, Path::new("/shop")).unwrap();
        environments.read(PRIVATE, Path::new("/shop")).unwrap();
        environments
    }

    /// R28, RN-101: the certificates of an environment with the ones of all, from the directory of the file; nothing of the
    /// secrets is a variable.
    #[test]
    fn r28_rn101_the_certificates() {
        let environments = environments();
        let way = environments.secure(Some("dev")).way;
        assert_eq!(way.certificate.as_deref(), Some(Path::new("/shop/own.pem")));
        assert_eq!(way.key.as_deref(), Some(Path::new("/k/own.key")));
        assert!(way.is_unchecked && !environments.secure(None).way.is_unchecked);
        let names: Vec<String> = environments.variables().into_iter().collect();
        assert_eq!(names, ["host", "password"]);
    }

    /// R28, RN-101: the request for a token of each kind; what a browser is needed for is refused.
    #[test]
    fn r28_rn101_the_request_for_a_token() {
        let environments = environments();
        let values = environments.of(Some("dev"));
        let secure = environments.secure(Some("dev"));
        let ask = |id: &str| {
            let mut fill = Fill {
                file: &[],
                environment: &values,
                chance: Chance::default(),
            };
            secure.asks(id, &mut fill)
        };
        let shop = ask("shop").unwrap();
        assert_eq!(
            (shop.method.as_str(), shop.address.as_str()),
            ("POST", "http://a/token")
        );
        assert_eq!(shop.body, b"grant_type=client_credentials&scope=a%20b");
        let basic = ("Authorization".to_owned(), "Basic d2ViOng=".to_owned());
        assert!(shop.headers.contains(&basic));
        assert!(shop.way.is_unchecked);
        let person = ask("person").unwrap();
        let body =
            b"grant_type=password&username=anna&password=p%20w&client_id=web&client_secret=x";
        assert_eq!(person.body, body);
        assert!(!person.headers.contains(&basic));
        let refused = SignInRefused::Grant("authorization code".into());
        assert_eq!(ask("page"), Err(refused));
        assert_eq!(ask("none"), Err(SignInRefused::Unknown));
    }

    /// R28, RN-101: the sign-ins of a request, the token as a value of it, and what a server says of one.
    #[test]
    fn r28_rn101_the_token_of_a_request() {
        let text = "GET http://a/{{$auth.token('b')}}\nAuthorization: Bearer {{ $auth.token(\"shop\") }}\n";
        let file = parse(text);
        let names: Vec<String> = sign_ins(&file.requests[0]).into_iter().collect();
        assert_eq!(names, ["b", "shop"]);
        let values = BTreeMap::from([(token_name("shop"), "t0k".to_owned())]);
        let mut fill = Fill {
            file: &[],
            environment: &values,
            chance: Chance::default(),
        };
        assert_eq!(fill.fill("{{$auth.token(\"shop\")}}").text, "t0k");
        assert_eq!(fill.fill("{{$auth.token(\"other\")}}").unknown.len(), 1);
        let answer = |status, body: &str| Answer {
            status,
            body: body.as_bytes().to_vec(),
            ..Answer::default()
        };
        let good = answer(200, r#"{"access_token": "t", "expires_in": "60"}"#);
        assert_eq!(
            token_of(&good),
            Ok(("t".into(), Some(Duration::from_secs(60))))
        );
        let bad = answer(400, r#"{"error": "invalid_client"}"#);
        assert_eq!(token_of(&bad), Err("invalid_client".into()));
        assert_eq!(token_of(&answer(502, "<html>")), Err("502".into()));
    }
}
