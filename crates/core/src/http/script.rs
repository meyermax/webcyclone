//! The scripts before and after a request (R28, RN-99): `< {% … %}`, `> {% … %}`, `> check.js`. They are JavaScript for the
//! Node.js of the person, as the tools of the project: here is the module that it gets through its input, with what the
//! script knows, and what it leaves. Nothing here starts it.

use std::{collections::BTreeMap, ops::Range, path::Path};

use serde_json::{Map, Value, json};

use super::{Answer, Outgoing};

/// Where the code of a script is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Code(String),
    /// A file, from the directory of the file of requests.
    File(String),
}

/// The scripts of a part of the text, in their order; the range is the one of a request with the signs.
pub fn scripts(text: &str, range: &Range<usize>) -> Vec<Source> {
    let mut scripts = Vec::new();
    let mut rest = &text[range.clone()];
    while !rest.is_empty() {
        let line_end = rest.find('\n').map_or(rest.len(), |at| at + 1);
        let line = rest[..line_end].trim();
        let sign = line.strip_prefix(['<', '>']).map(str::trim_start);
        match sign {
            Some(code) if code.starts_with("{%") => {
                let start = rest.find("{%").unwrap_or_default() + 2;
                let end = rest[start..].find("%}").map(|end| start + end);
                scripts.push(Source::Code(
                    rest[start..end.unwrap_or(rest.len())].to_owned(),
                ));
                rest = &rest[end.map_or(rest.len(), |end| end + 2)..];
            }
            Some(path) if !path.is_empty() => {
                scripts.push(Source::File(path.to_owned()));
                rest = &rest[line_end..];
            }
            _ => rest = &rest[line_end..],
        }
    }
    scripts
}

/// What a script knows.
#[derive(Clone, Copy, Debug)]
pub struct Told<'a> {
    pub request: &'a Outgoing,
    /// `None`: it runs before the request.
    pub answer: Option<&'a Answer>,
    /// `client.global`: they stay until the window closes.
    pub globals: &'a BTreeMap<String, String>,
    /// `request.variables`: they are for this request.
    pub variables: &'a BTreeMap<String, String>,
    pub environment: &'a BTreeMap<String, String>,
}

/// A check of `client.test`; an error is why it does not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Test {
    pub name: String,
    pub error: Option<String>,
}

/// What a script left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Left {
    pub globals: BTreeMap<String, String>,
    pub variables: BTreeMap<String, String>,
    pub tests: Vec<Test>,
    pub log: Vec<String>,
}

/// The names that a script has: the ones of the client of the reference, as much of them as is used.
const BEFORE_THE_CODE: &str = r#"
import { writeSync as $write } from 'node:fs';
const $left = { globals: $told.globals, variables: $told.variables, tests: [], log: [] };
process.on('exit', () => $write(1, '\n' + $mark + JSON.stringify($left) + '\n'));
const $text = value => typeof value === 'string' ? value : JSON.stringify(value) ?? String(value);
const $kept = values => ({
  set: (name, value) => { values[name] = value; },
  get: name => values[name] ?? null,
  isEmpty: () => Object.keys(values).length === 0,
  clear: name => { delete values[name]; },
  clearAll: () => { for (const name of Object.keys(values)) delete values[name]; },
});
const $headers = pairs => {
  const of = name => pairs.filter(([own]) => own.toLowerCase() === String(name).toLowerCase()).map(([, value]) => value);
  return { of, valueOf: name => of(name)[0] ?? null, valuesOf: of };
};
const client = {
  global: $kept($left.globals),
  log: (...values) => { $left.log.push(values.map($text).join(' ')); },
  test: (name, check) => {
    let error = null;
    try { check(); } catch (thrown) { error = String(thrown?.message ?? thrown); }
    $left.tests.push({ name: String(name), error });
  },
  assert: (holds, message) => { if (!holds) throw new Error(message ?? 'the assertion does not hold'); },
  exit: () => process.exit(0),
};
for (const name of ['log', 'info', 'warn', 'error', 'debug']) console[name] = client.log;
const request = {
  method: $told.request.method,
  url: { getRaw: () => $told.request.address, tryGetSubstituted: () => $told.request.address },
  body: { getRaw: () => $told.request.body, tryGetSubstituted: () => $told.request.body },
  headers: {
    all: () => $told.request.headers.map(([name, value]) => ({ name, getRawValue: () => value, tryGetSubstitutedValue: () => value })),
    findByName: name => request.headers.all().find(it => it.name.toLowerCase() === String(name).toLowerCase()) ?? null,
  },
  environment: { get: name => $told.environment[name] ?? null },
  variables: $kept($left.variables),
};
const response = $told.response && {
  status: $told.response.status,
  body: $told.response.isJson ? JSON.parse($told.response.body) : $told.response.body,
  headers: $headers($told.response.headers),
  contentType: { mimeType: $told.response.mimeType, charset: $told.response.charset },
};
"#;

/// The module for the input of `node --input-type=module -`. `mark` stands before what the script left: nobody else writes it.
pub fn module(code: &str, told: Told<'_>, mark: &str) -> String {
    let pairs = |headers: &[(String, String)]| -> Value {
        let pairs = headers.iter().map(|(name, value)| json!([name, value]));
        pairs.collect()
    };
    let response = told.answer.map(|answer| {
        let body = String::from_utf8_lossy(&answer.body);
        let mime_type = answer.content_type().unwrap_or_default();
        let is_json = mime_type == "application/json" || mime_type.ends_with("+json");
        let is_json = is_json && serde_json::from_str::<Value>(&body).is_ok();
        let kind = answer.header("content-type").unwrap_or_default();
        let charset = kind
            .split(';')
            .find_map(|part| part.trim().strip_prefix("charset="));
        json!({
            "status": answer.status,
            "body": body,
            "isJson": is_json,
            "headers": pairs(&answer.headers),
            "mimeType": mime_type,
            "charset": charset,
        })
    });
    let all = json!({
        "globals": told.globals,
        "variables": told.variables,
        "environment": told.environment,
        "request": {
            "method": told.request.method,
            "address": told.request.address,
            "headers": pairs(&told.request.headers),
            "body": String::from_utf8_lossy(&told.request.body),
        },
        "response": response,
    });
    // JSON is JavaScript. The names with `$` are not for the script.
    let mark = Value::from(mark);
    format!("const $mark = {mark};\nconst $told = {all};{BEFORE_THE_CODE}{code}\n")
}

/// What a script left, out of the output of its program; `None`: it did not begin.
pub fn left(output: &str, mark: &str) -> Option<Left> {
    let line = output
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix(mark))?;
    let read: Value = serde_json::from_str(line).ok()?;
    let nothing = Map::new();
    let values = |name: &str| -> BTreeMap<String, String> {
        let values = read
            .get(name)
            .and_then(Value::as_object)
            .unwrap_or(&nothing);
        let values = values.iter().map(|(name, value)| {
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            (name.clone(), text)
        });
        values.collect()
    };
    let list = |name: &str| {
        read.get(name)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    let tests = list("tests").filter_map(|test| {
        Some(Test {
            name: test.get("name")?.as_str()?.to_owned(),
            error: test.get("error")?.as_str().map(str::to_owned),
        })
    });
    let log = list("log").filter_map(|line| Some(line.as_str()?.to_owned()));
    Some(Left {
        globals: values("globals"),
        variables: values("variables"),
        tests: tests.collect(),
        log: log.collect(),
    })
}

/// Why a script ended with an error: the line of it that says so, without the lines of the program.
pub fn reason(errors: &str, directory: &Path) -> String {
    let own = format!("file://{}/", directory.display());
    let lines = errors
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let mut lines = lines.filter(|line| !line.starts_with("at ") && !line.starts_with("Node.js v"));
    let is_said = |line: &&str| {
        let name = line.split(':').next().unwrap_or_default();
        name.ends_with("Error") && !name.contains(['/', ' '])
    };
    let found = lines.clone().find(is_said).or_else(|| lines.next());
    found
        .unwrap_or("the script ended with an error")
        .replace(&own, "")
}

#[cfg(test)]
mod tests {
    use super::{super::parse, *};

    /// R28, RN-99: the scripts of a request: in its text, of several lines, and in files.
    #[test]
    fn r28_rn99_the_scripts_of_a_request() {
        let text = "\
< {%
  request.variables.set('a', 1)
%}
POST http://a

{}

> {% client.log('b') %}
> check.js
";
        let file = parse(text);
        let request = &file.requests[0];
        let before = scripts(text, request.before.as_ref().unwrap());
        let code = "\n  request.variables.set('a', 1)\n".to_owned();
        assert_eq!(before, [Source::Code(code)]);
        let after = scripts(text, request.after.as_ref().unwrap());
        assert_eq!(after[0], Source::Code(" client.log('b') ".into()));
        assert_eq!(after.last(), Some(&Source::File("check.js".into())));
        // One without its end goes on to the end.
        assert_eq!(scripts("> {% a", &(0..6)), [Source::Code(" a".into())]);
    }

    /// R28, RN-99: what a script knows is data of the module and never its code, and what it left is read by the mark.
    #[test]
    fn r28_rn99_the_module_and_what_it_left() {
        let answer = Answer {
            status: 200,
            headers: vec![(
                "Content-Type".into(),
                "application/json; charset=utf-8".into(),
            )],
            body: br#"{"a": "</script>`${1}"}"#.to_vec(),
            ..Answer::default()
        };
        let globals = BTreeMap::from([("token".to_owned(), "'; process.exit()".to_owned())]);
        let none = BTreeMap::new();
        let told = Told {
            request: &Outgoing::default(),
            answer: Some(&answer),
            globals: &globals,
            variables: &none,
            environment: &none,
        };
        let module = module("client.log(1)", told, "mark:");
        assert!(module.contains(r#""token":"'; process.exit()""#));
        assert!(module.contains(r#""isJson":true"#) && module.contains(r#""charset":"utf-8""#));
        assert!(module.ends_with("client.log(1)\n"));
        let output = "noise\nmark:{\"globals\":{\"a\":1,\"b\":\"x\"},\"variables\":{},\"tests\":[{\"name\":\"t\",\"error\":null},{\"name\":\"u\",\"error\":\"no\"}],\"log\":[\"l\"]}\n";
        let found = left(output, "mark:").unwrap();
        assert_eq!(found.globals["a"], "1");
        assert_eq!(found.tests[1].error.as_deref(), Some("no"));
        assert_eq!(
            (found.tests[0].error.as_ref(), found.log.as_slice()),
            (None, &["l".to_owned()][..])
        );
        assert_eq!(left("nothing", "mark:"), None);
    }

    /// R28, RN-99: of the words of the program the person reads the error.
    #[test]
    fn r28_rn99_the_reason_of_an_error() {
        let errors = "file:///shop/api/[eval1]:40\nfoo()\n^\n\nReferenceError: foo is not defined\n    at file:///shop/api/[eval1]:40:1\n\nNode.js v22.1.0\n";
        let said = reason(errors, Path::new("/shop/api"));
        assert_eq!(said, "ReferenceError: foo is not defined");
        assert_eq!(reason("", Path::new("/")), "the script ended with an error");
    }
}
