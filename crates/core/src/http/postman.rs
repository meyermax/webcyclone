//! A collection and an environment of Postman as the files of the client (R28, RN-100). Both programs write a variable as
//! `{{name}}`; the scripts of Postman are left out, and how many there were is said.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

/// What a file of Postman gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Imported {
    /// The text of a file `.http`, and how many requests had scripts.
    Collection { text: String, scripts: usize },
    /// The texts of `http-client.env.json` and, for the values that are secret, of the private file beside it.
    Environment {
        open: String,
        private: Option<String>,
    },
}

/// Reads a file that Postman exported. An error is for the person: why it is none.
pub fn from_postman(text: &str) -> Result<Imported, String> {
    let read: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if let Some(items) = read.get("item").and_then(Value::as_array) {
        let mut writer = Writer::default();
        for variable in list(&read, "variable") {
            let (Some(name), value) = (said(variable, "key"), said(variable, "value")) else {
                continue;
            };
            let value = one_line(value.unwrap_or_default());
            writer.text.push_str(&format!("@{name} = {value}\n"));
        }
        writer.items(items, &[], read.get("auth"));
        return Ok(Imported::Collection {
            text: writer.text,
            scripts: writer.scripts,
        });
    }
    let Some(values) = read.get("values").and_then(Value::as_array) else {
        return Err("a collection or an environment that Postman exported is expected".to_owned());
    };
    let name = said(&read, "name").unwrap_or("postman");
    let (mut open, mut private) = (Map::new(), Map::new());
    for value in values {
        let is_off = value.get("enabled") == Some(&Value::Bool(false));
        let Some(key) = said(value, "key").filter(|_| !is_off) else {
            continue;
        };
        let is_a_secret = said(value, "type") == Some("secret");
        let to = if is_a_secret { &mut private } else { &mut open };
        let own = value.get("value").cloned().unwrap_or_default();
        to.insert(key.to_owned(), own);
    }
    let written = |values: Map<String, Value>| {
        let whole = json!({ name: values });
        format!("{whole:#}\n")
    };
    Ok(Imported::Environment {
        open: written(open),
        private: (!private.is_empty()).then(|| written(private)),
    })
}

fn said<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name)?.as_str()
}

fn list<'a>(value: &'a Value, name: &str) -> impl Iterator<Item = &'a Value> {
    let list = value.get(name).and_then(Value::as_array);
    // A person may turn a header, a part or a variable off.
    let list = list.into_iter().flatten();
    list.filter(|it| it.get("disabled") != Some(&Value::Bool(true)))
}

fn one_line(text: &str) -> String {
    text.split(['\r', '\n']).collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Writer {
    text: String,
    scripts: usize,
}

impl Writer {
    /// The requests of a folder, with the names of the folders around it. The folders hand their sign-in down.
    fn items(&mut self, items: &[Value], above: &[&str], auth: Option<&Value>) {
        for item in items {
            let name = said(item, "name").unwrap_or_default();
            let own = item.get("auth").filter(|auth| !auth.is_null());
            let mut names = above.to_vec();
            names.push(name);
            if let Some(inside) = item.get("item").and_then(Value::as_array) {
                self.items(inside, &names, own.or(auth));
            } else if let Some(request) = item.get("request") {
                let has_a_script = list(item, "event").any(|event| {
                    let lines = event.pointer("/script/exec").and_then(Value::as_array);
                    let lines = lines.into_iter().flatten().filter_map(Value::as_str);
                    lines.into_iter().any(|line| !line.trim().is_empty())
                });
                self.scripts += usize::from(has_a_script);
                self.request(&names.join(" / "), request, own.or(auth));
            }
        }
    }

    fn request(&mut self, name: &str, request: &Value, auth: Option<&Value>) {
        // A request may be only its address.
        let address = request.as_str().or_else(|| match request.get("url") {
            Some(Value::String(address)) => Some(address),
            Some(url) => said(url, "raw"),
            None => None,
        });
        let method = said(request, "method").unwrap_or("GET");
        let own = request.get("auth").filter(|auth| !auth.is_null());
        let mut headers: Vec<(String, String)> = list(request, "header")
            .filter_map(|header| Some((said(header, "key")?, said(header, "value")?)))
            .map(|(name, value)| (name.to_owned(), one_line(value)))
            .collect();
        let mut address = one_line(address.unwrap_or_default());
        sign_in(own.or(auth), &mut headers, &mut address);
        let body = request.get("body").and_then(body_of);
        if let Some((Some(kind), _)) = &body
            && !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".to_owned(), kind.clone()));
        }
        let break_ = if self.text.is_empty() { "" } else { "\n" };
        self.text.push_str(&format!(
            "{break_}### {}\n{method} {address}\n",
            one_line(name)
        ));
        for (name, value) in headers {
            self.text.push_str(&format!("{name}: {value}\n"));
        }
        if let Some((_, body)) = body.filter(|(_, body)| !body.is_empty()) {
            self.text.push_str(&format!("\n{}\n", body.trim_end()));
        }
        // The names of Postman for what is made up.
        for (theirs, ours) in [("{{$guid}}", "{{$uuid}}"), ("{{$randomUUID}}", "{{$uuid}}")] {
            self.text = self.text.replace(theirs, ours);
        }
    }
}

/// `auth` of a request: `{"type": "bearer", "bearer": [{"key": "token", "value": "…"}]}`, or an object in the older form.
fn sign_in(auth: Option<&Value>, headers: &mut Vec<(String, String)>, address: &mut String) {
    let Some((auth, kind)) = auth.and_then(|auth| Some((auth, said(auth, "type")?))) else {
        return;
    };
    let given: BTreeMap<&str, &str> = match auth.get(kind) {
        Some(Value::Array(values)) => values
            .iter()
            .filter_map(|value| Some((said(value, "key")?, said(value, "value")?)))
            .collect(),
        Some(Value::Object(values)) => values
            .iter()
            .filter_map(|(name, value)| Some((name.as_str(), value.as_str()?)))
            .collect(),
        _ => return,
    };
    let given = |name: &str| given.get(name).copied().unwrap_or_default();
    let mut add = |name: &str, value: String| headers.push((name.to_owned(), one_line(&value)));
    match kind {
        "bearer" => add("Authorization", format!("Bearer {}", given("token"))),
        "basic" | "digest" => {
            let way = if kind == "basic" { "Basic" } else { "Digest" };
            let pair = format!("{way} {} {}", given("username"), given("password"));
            add("Authorization", pair);
        }
        "apikey" if given("in") == "query" => {
            let sign = if address.contains('?') { '&' } else { '?' };
            address.push_str(&format!("{sign}{}={}", given("key"), given("value")));
        }
        "apikey" => add(given("key"), given("value").to_owned()),
        _ => {}
    }
}

/// The type of a body, when the way it is written says it, and the body.
fn body_of(body: &Value) -> Option<(Option<String>, String)> {
    let mode = said(body, "mode")?;
    let own = body.get(mode)?;
    Some(match mode {
        "raw" => {
            let language = body
                .pointer("/options/raw/language")
                .and_then(Value::as_str);
            let kind = match language {
                Some("json") => Some("application/json"),
                Some("xml") => Some("application/xml"),
                Some("html") => Some("text/html"),
                Some("text") => Some("text/plain"),
                _ => None,
            };
            (kind.map(str::to_owned), own.as_str()?.replace("\r\n", "\n"))
        }
        "urlencoded" => {
            let pairs = list(body, mode).filter_map(|pair| {
                let value = said(pair, "value").unwrap_or_default();
                Some(format!("{}={value}", said(pair, "key")?))
            });
            let kind = "application/x-www-form-urlencoded".to_owned();
            (Some(kind), pairs.collect::<Vec<_>>().join("&"))
        }
        "formdata" => {
            let boundary = "WebCycloneBoundary";
            let mut text = String::new();
            for part in list(body, mode) {
                let name = said(part, "key").unwrap_or_default();
                let source = match part.get("src") {
                    Some(Value::Array(all)) => all.first().and_then(Value::as_str),
                    Some(Value::String(one)) => Some(one.as_str()),
                    _ => None,
                };
                text.push_str(&format!(
                    "--{boundary}\nContent-Disposition: form-data; name=\"{name}\""
                ));
                match source {
                    Some(path) => {
                        let file = path.rsplit('/').next().unwrap_or(path);
                        text.push_str(&format!("; filename=\"{file}\"\n\n< {path}\n"));
                    }
                    None => {
                        let value = said(part, "value").unwrap_or_default();
                        text.push_str(&format!("\n\n{value}\n"));
                    }
                }
            }
            text.push_str(&format!("--{boundary}--"));
            (
                Some(format!("multipart/form-data; boundary={boundary}")),
                text,
            )
        }
        "graphql" => {
            let query = said(own, "query").unwrap_or_default();
            let variables = said(own, "variables").unwrap_or_default();
            let variables: Value = serde_json::from_str(variables).unwrap_or(json!({}));
            let whole = json!({ "query": query, "variables": variables });
            (Some("application/json".to_owned()), format!("{whole:#}"))
        }
        "file" => (None, format!("< {}", said(own, "src")?)),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{super::parse, *};

    fn text_of(collection: &Value) -> (String, usize) {
        match from_postman(&collection.to_string()).unwrap() {
            Imported::Collection { text, scripts } => (text, scripts),
            other => panic!("{other:?}"),
        }
    }

    /// R28, RN-100: the requests of the folders with their names, the sign-in that they have from above, the variables.
    #[test]
    fn r28_rn100_a_collection_of_postman() {
        let collection = json!({
            "info": { "name": "Shop" },
            "variable": [{ "key": "host", "value": "http://a" }, { "key": "off", "value": "1", "disabled": true }],
            "auth": { "type": "bearer", "bearer": [{ "key": "token", "value": "{{token}}" }] },
            "item": [
                { "name": "Users", "item": [
                    { "name": "List", "request": {
                        "method": "GET",
                        "url": { "raw": "{{host}}/users" },
                        "header": [{ "key": "X-Id", "value": "{{$guid}}" }, { "key": "No", "value": "1", "disabled": true }]
                    }, "event": [{ "listen": "test", "script": { "exec": ["pm.test()"] } }] },
                    { "name": "Add", "request": {
                        "method": "POST",
                        "url": "{{host}}/users",
                        "auth": { "type": "basic", "basic": { "username": "anna", "password": "x" } },
                        "body": { "mode": "raw", "raw": "{\r\n}", "options": { "raw": { "language": "json" } } }
                    } }
                ] },
                { "name": "Plain", "request": "http://b" }
            ]
        });
        let expected = "\
@host = http://a

### Users / List
GET {{host}}/users
X-Id: {{$uuid}}
Authorization: Bearer {{token}}

### Users / Add
POST {{host}}/users
Authorization: Basic anna x
Content-Type: application/json

{
}

### Plain
GET http://b
Authorization: Bearer {{token}}
";
        let (text, scripts) = text_of(&collection);
        assert_eq!((text.as_str(), scripts), (expected, 1));
        assert_eq!(parse(&text).requests.len(), 3);
    }

    /// R28, RN-100: the bodies that Postman has fields for.
    #[test]
    fn r28_rn100_the_bodies_of_postman() {
        let of = |body: Value| {
            let request = json!({ "method": "POST", "url": "http://a", "body": body });
            text_of(&json!({ "item": [{ "name": "a", "request": request }] })).0
        };
        let pairs = json!([{ "key": "a", "value": "1" }, { "key": "b", "value": "2" }]);
        let form = of(json!({ "mode": "urlencoded", "urlencoded": pairs }));
        assert!(form.ends_with("urlencoded\n\na=1&b=2\n"), "{form}");
        let parts = json!([{ "key": "a", "value": "1" }, { "key": "f", "type": "file", "src": "/x/b.png" }]);
        let form = of(json!({ "mode": "formdata", "formdata": parts }));
        assert!(
            form.contains("filename=\"b.png\"\n\n< /x/b.png\n--"),
            "{form}"
        );
        assert_eq!(parse(&form).requests[0].body.len(), 3);
        let query = json!({ "query": "{ a }", "variables": "{\"b\": 1}" });
        let query = of(json!({ "mode": "graphql", "graphql": query }));
        assert!(
            query.contains("\"query\": \"{ a }\"") && query.contains("\"b\": 1"),
            "{query}"
        );
    }

    /// R28, RN-100: the secret values of an environment go into the private file; a file of something else is told.
    #[test]
    fn r28_rn100_an_environment_of_postman() {
        let environment = json!({ "name": "dev", "values": [
            { "key": "host", "value": "http://a", "enabled": true },
            { "key": "token", "value": "x", "type": "secret" },
            { "key": "old", "value": "1", "enabled": false }
        ] });
        let read = from_postman(&environment.to_string()).unwrap();
        let expected = Imported::Environment {
            open: "{\n  \"dev\": {\n    \"host\": \"http://a\"\n  }\n}\n".into(),
            private: Some("{\n  \"dev\": {\n    \"token\": \"x\"\n  }\n}\n".into()),
        };
        assert_eq!(read, expected);
        assert!(from_postman("{}").is_err() && from_postman("[").is_err());
    }
}
