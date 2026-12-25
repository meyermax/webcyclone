//! Sends a request and takes what the server answers (RN-97). `curl` of the system does it, as for the downloads
//! (docs/decisions/0025): there is no HTTP of our own. What it has to do goes to it through its input: the arguments of a
//! program are seen by everybody on the computer, and a header may be a secret. It reads no configuration of the person,
//! goes to `http` and `https` only, and a redirect is a request of its own here, so that the methods and the secrets go
//! where they belong.
//!
//! Everything here waits: it is for a thread that may.

use std::{
    fs,
    io::{self, Read, Write as _},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{Body, Fill, Request, Tags};
use crate::downloads::{to_base64, unique};

/// More of an answer is not kept.
pub const LONGEST_ANSWER: usize = 32 * 1024 * 1024;
/// The redirects that are followed.
const REDIRECTS: usize = 20;
/// How long the server has for the connection and for the answer when the request does not say it, in seconds.
const CONNECTION: u32 = 60;
const WHOLE: u32 = 60;
/// A line of the configuration of curl may not be longer than 10 MB.
const LONGEST_LINE: usize = 4 * 1024 * 1024;

/// A request with its values, ready to be sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outgoing {
    pub method: String,
    pub address: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub tags: Tags,
}

/// Why a request is not sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The variables that nobody knows.
    Unknown(Vec<String>),
    /// A file of the body is not read: its path and why.
    File(PathBuf, String),
    /// There is no address.
    NoAddress,
    /// A letter that a header cannot have.
    Header(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// The address that answered: the last one of the redirects.
    pub address: String,
    pub status: u16,
    /// `OK`; empty for a protocol without it.
    pub reason: String,
    /// `HTTP/1.1`.
    pub version: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The answer is longer than [`LONGEST_ANSWER`].
    pub is_cut: bool,
    /// The answer did not come to its end: why.
    pub broken: Option<String>,
    pub took: Duration,
    /// The addresses before, each with its status.
    pub redirects: Vec<(u16, String)>,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        value_of(&self.headers, name)
    }

    /// `text/html` of `text/html; charset=utf-8`.
    pub fn content_type(&self) -> Option<String> {
        let whole = self.header("content-type")?;
        let kind = whole.split(';').next().unwrap_or_default().trim();
        (!kind.is_empty()).then(|| kind.to_ascii_lowercase())
    }
}

fn value_of<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let mut headers = headers.iter();
    let found = headers.find(|(own, _)| own.eq_ignore_ascii_case(name));
    found.map(|(_, value)| value.as_str())
}

/// Puts the values into a request; the paths of its files are from `directory`, the one of its own file.
pub fn outgoing(
    request: &Request,
    fill: &mut Fill<'_>,
    directory: &Path,
) -> Result<Outgoing, Refusal> {
    let mut unknown: Vec<String> = Vec::new();
    let mut put = |text: &str| {
        let filled = fill.fill(text);
        for (name, _) in filled.unknown {
            if !unknown.contains(&name) {
                unknown.push(name);
            }
        }
        filled.text
    };
    let address = put(&request.address.text);
    let headers = request.headers.iter();
    let headers = headers.filter(|header| !header.name.text.is_empty());
    let headers: Vec<(String, String)> = headers
        .map(|header| (put(&header.name.text), put(&header.value.text)))
        .collect();
    let is_in_parts = value_of(&headers, "content-type")
        .is_some_and(|kind| kind.to_ascii_lowercase().starts_with("multipart/"));
    let mut body = Vec::new();
    for part in &request.body {
        // Two parts stand on lines of their own.
        if !body.is_empty() {
            body.extend(if is_in_parts { &b"\r\n"[..] } else { b"\n" });
        }
        match part {
            Body::Text(text) => {
                let text = put(&text.text);
                match is_in_parts {
                    true => body.extend(text.replace('\n', "\r\n").into_bytes()),
                    false => body.extend(text.into_bytes()),
                }
            }
            Body::File {
                path,
                has_variables,
            } => {
                let path = directory.join(put(&path.text));
                let not_read = |error: String| Refusal::File(path.clone(), error);
                let bytes = fs::read(&path).map_err(|error| not_read(error.to_string()))?;
                match has_variables {
                    true => {
                        let text = String::from_utf8(bytes)
                            .map_err(|_| not_read("it is no text in UTF-8".to_owned()))?;
                        body.extend(put(&text).into_bytes());
                    }
                    false => body.extend(bytes),
                }
            }
        }
    }
    if !unknown.is_empty() {
        return Err(Refusal::Unknown(unknown));
    }
    let is_wrong = |text: &str| text.contains(['\n', '\r', '\0']);
    if let Some((name, _)) = headers
        .iter()
        .find(|(name, value)| is_wrong(name) || is_wrong(value) || name.contains(' '))
    {
        return Err(Refusal::Header(name.clone()));
    }
    let headers: Vec<_> = headers.into_iter().map(signed_in).collect();
    let address = whole_address(&address, value_of(&headers, "host"));
    Ok(Outgoing {
        method: request.verb().to_owned(),
        address: address.ok_or(Refusal::NoAddress)?,
        headers,
        body,
        tags: request.tags.clone(),
    })
}

/// `Authorization: Basic name password` as the server wants it.
fn signed_in((name, value): (String, String)) -> (String, String) {
    if !name.eq_ignore_ascii_case("authorization") {
        return (name, value);
    }
    let said = value.trim();
    let given = said.get(..6).filter(|it| it.eq_ignore_ascii_case("basic "));
    let given = given.map(|_| said[6..].trim());
    let pair = given.and_then(|given| match given.split_once([' ', '\t']) {
        Some((user, password)) => Some(format!("{user}:{}", password.trim())),
        None => given.contains(':').then(|| given.to_owned()),
    });
    match pair {
        Some(pair) => (name, format!("Basic {}", to_base64(pair.as_bytes()))),
        None => (name, value),
    }
}

/// The address with its protocol, its host and without letters that no address has. `None`: it says no host.
fn whole_address(address: &str, host: Option<&str>) -> Option<String> {
    let address = address.trim();
    let whole = match (address, host) {
        ("", _) => return None,
        (path, Some(host)) if path.starts_with('/') => format!("http://{host}{path}"),
        (path, None) if path.starts_with('/') => return None,
        (whole, _) if whole.contains("://") => whole.to_owned(),
        (short, _) => format!("http://{short}"),
    };
    let after = whole.find("://").map_or(0, |at| at + 3);
    let path = whole[after..].find(['/', '?', '#']);
    let (site, path) = whole.split_at(path.map_or(whole.len(), |at| after + at));
    let mut address = site.to_owned();
    for letter in path.chars() {
        if letter.is_ascii_graphic() && !"\"<>\\^`{|}".contains(letter) {
            address.push(letter);
        } else {
            let mut bytes = [0; 4];
            for byte in letter.encode_utf8(&mut bytes).bytes() {
                address.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    Some(address)
}

/// Sends a request and follows its redirects. `directory` is one of the application: what curl cannot take through its input
/// is there for as long as it runs. When `cancelled` says so it stops soon.
pub fn send(
    program: &Path,
    request: &Outgoing,
    directory: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<Answer, String> {
    let began = Instant::now();
    let mut request = request.clone();
    let mut redirects = Vec::new();
    loop {
        let (mut answer, next) = once(program, &request, directory, cancelled)?;
        let is_followed = !request.tags.no_redirect && matches!(answer.status, 301..=303 | 307 | 308);
        match next.filter(|_| is_followed && redirects.len() < REDIRECTS) {
            Some(next) => {
                redirects.push((answer.status, request.address.clone()));
                request = redirected(request, answer.status, next);
            }
            None => {
                answer.address = request.address;
                answer.took = began.elapsed();
                answer.redirects = redirects;
                return Ok(answer);
            }
        }
    }
}

/// The request that a redirect asks for: another method loses its body, another site gets no secrets.
fn redirected(mut request: Outgoing, status: u16, address: String) -> Outgoing {
    let is_read = matches!(request.method.as_str(), "GET" | "HEAD");
    if status == 303 && !is_read || matches!(status, 301 | 302) && request.method == "POST" {
        request.method = "GET".to_owned();
        request.body.clear();
        request
            .headers
            .retain(|(name, _)| !name.to_ascii_lowercase().starts_with("content-"));
    }
    if site(&request.address) != site(&address) {
        let is_a_secret = |name: &str| {
            let name = name.to_ascii_lowercase();
            ["authorization", "cookie", "host", "proxy-authorization"].contains(&name.as_str())
        };
        request.headers.retain(|(name, _)| !is_a_secret(name));
    }
    request.address = address;
    request
}

/// The protocol, the host and the port.
fn site(address: &str) -> String {
    let after = address.find("://").map_or(0, |at| at + 3);
    let end = address[after..].find(['/', '?', '#']);
    address[..end.map_or(address.len(), |at| after + at)].to_ascii_lowercase()
}

/// A file with a body, for as long as it is sent.
struct Aside(PathBuf);

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn aside(directory: &Path, body: &[u8]) -> io::Result<Aside> {
    fs::create_dir_all(directory)?;
    let path = directory.join(format!("request-{}", unique()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&path)?;
    let aside = Aside(path);
    file.write_all(body)?;
    Ok(aside)
}

/// One request without its redirects: the answer, and where the server sends to.
fn once(
    program: &Path,
    request: &Outgoing,
    directory: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Answer, Option<String>), String> {
    let is_text = request.body.len() <= LONGEST_LINE && !request.body.contains(&0);
    let text = std::str::from_utf8(&request.body).ok().filter(|_| is_text);
    let aside = match text {
        Some(_) => None,
        None => {
            let aside = aside(directory, &request.body);
            Some(aside.map_err(|error| format!("the body is not written: {error}"))?)
        }
    };
    let body = match (&aside, text) {
        (Some(aside), _) => Sent::File(&aside.0),
        (None, Some("")) if !takes_a_body(&request.method) => Sent::Nothing,
        (None, text) => Sent::Text(text.unwrap_or_default()),
    };
    let told = config(request, &body)?;
    let run = run(program, &told, directory, cancelled)?;
    let report = report(&run.errors);
    let said = |key: &str| {
        let value = report.get(key).and_then(Value::as_str);
        value.filter(|value| !value.is_empty()).map(str::to_owned)
    };
    let problem = match run.is_cut || run.is_fine {
        true => None,
        false => Some(said("errormsg").unwrap_or_else(|| plain(&run.errors))),
    };
    let Some(mut answer) = read(&run.output) else {
        return Err(problem.unwrap_or_else(|| "the server said nothing".to_owned()));
    };
    (answer.is_cut, answer.broken) = (run.is_cut, problem);
    Ok((answer, said("redirect_url")))
}

/// The methods whose request says that its body is empty.
fn takes_a_body(method: &str) -> bool {
    matches!(method, "POST" | "PUT" | "PATCH")
}

enum Sent<'a> {
    Nothing,
    Text(&'a str),
    File(&'a Path),
}

/// What curl has to do, in the form of its configuration.
fn config(request: &Outgoing, body: &Sent<'_>) -> Result<String, String> {
    let has = |name: &str| value_of(&request.headers, name).is_some();
    let mut lines = vec![
        "silent".to_owned(),
        "show-error".into(),
        "include".into(),
        "globoff".into(),
        "path-as-is".into(),
        "suppress-connect-headers".into(),
        "proto = \"=http,https\"".into(),
        "write-out = \"%{stderr}\\n%{json}\"".into(),
        format!("url = {}", quoted(&request.address)),
        format!(
            "max-time = {}",
            request.tags.timeout.filter(|it| *it > 0).unwrap_or(WHOLE)
        ),
        format!(
            "connect-timeout = {}",
            (request.tags.connection_timeout.filter(|it| *it > 0)).unwrap_or(CONNECTION)
        ),
    ];
    match request.method.as_str() {
        "HEAD" => lines.push("head".into()),
        method => lines.push(format!("request = {}", quoted(method))),
    }
    if !has("accept-encoding") {
        lines.push("compressed".into());
    }
    if !has("user-agent") {
        lines.push("user-agent = \"WebCyclone\"".into());
    }
    match body {
        Sent::Nothing => {}
        Sent::Text(text) => lines.push(format!("data-raw = {}", quoted(text))),
        Sent::File(path) => {
            let path = path.to_str().ok_or("the path of the body is no text")?;
            lines.push(format!("data-binary = {}", quoted(&format!("@{path}"))));
        }
    }
    // What curl would add by itself for a body.
    if !matches!(body, Sent::Nothing) {
        lines.push("header = \"Expect:\"".into());
        if !has("content-type") {
            lines.push("header = \"Content-Type:\"".into());
        }
    }
    for (name, value) in &request.headers {
        // A header without a value is one with a semicolon for curl.
        let header = match value.trim() {
            "" => format!("{name};"),
            value => format!("{name}: {value}"),
        };
        lines.push(format!("header = {}", quoted(&header)));
    }
    lines.push(String::new());
    Ok(lines.join("\n"))
}

/// A word of the configuration of curl.
fn quoted(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for letter in text.chars() {
        match letter {
            '"' | '\\' => quoted.extend(['\\', letter]),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            '\u{b}' => quoted.push_str("\\v"),
            _ => quoted.push(letter),
        }
    }
    quoted.push('"');
    quoted
}

/// What a run of curl left.
struct Ran {
    output: Vec<u8>,
    errors: String,
    is_cut: bool,
    is_fine: bool,
}

/// Ends curl when nobody waits for it any more.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(
    program: &Path,
    config: &str,
    directory: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<Ran, String> {
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    // `--disable` counts only as the first one: the configuration of the person is not read.
    let child = Command::new(program)
        .args(["--disable", "--config", "-"])
        .current_dir(directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("the program curl does not start: {error}"))?;
    let mut child = Running(child);
    let input = child.0.stdin.take();
    let output = child.0.stdout.take();
    let errors = child.0.stderr.take();
    let config = config.to_owned();
    thread::scope(|scope| {
        scope.spawn(move || {
            // A curl that ended says itself why.
            let _ = input.map(|mut input| input.write_all(config.as_bytes()));
        });
        let output = scope.spawn(move || up_to(output, LONGEST_ANSWER));
        let errors = scope.spawn(move || up_to(errors, 1024 * 1024));
        let is_fine = loop {
            if cancelled() {
                let _ = child.0.kill();
                let _ = child.0.wait();
                return Err("the request was cancelled".to_owned());
            }
            // The rest of an answer that is too long is not waited for.
            if output.is_finished() && errors.is_finished() || output.is_finished() {
                let ended = child.0.try_wait().map_err(|error| error.to_string())?;
                match ended {
                    Some(status) => break status.success(),
                    None if !errors.is_finished() => {}
                    None => {}
                }
            } else if let Some(status) =
                child.0.try_wait().map_err(|error| error.to_string())?
            {
                break status.success();
            }
            thread::sleep(Duration::from_millis(5));
        };
        let (output, is_cut) = output.join().unwrap_or_default();
        let (errors, _) = errors.join().unwrap_or_default();
        Ok(Ran {
            output,
            errors: String::from_utf8_lossy(&errors).into_owned(),
            is_cut,
            is_fine,
        })
    })
}

/// Reads to the end, or up to a limit; whether there was more. The pipe is closed then: the writer ends.
fn up_to(from: Option<impl Read>, limit: usize) -> (Vec<u8>, bool) {
    let mut bytes = Vec::new();
    let Some(from) = from else {
        return (bytes, false);
    };
    let _ = from.take(limit as u64 + 1).read_to_end(&mut bytes);
    let is_cut = bytes.len() > limit;
    bytes.truncate(limit);
    (bytes, is_cut)
}

/// What curl tells of the request, after the words about its errors.
fn report(errors: &str) -> Value {
    let mut lines = errors.lines().rev();
    let report = lines.find(|line| line.starts_with('{'));
    let report = report.and_then(|line| serde_json::from_str(line).ok());
    report.unwrap_or_default()
}

/// The words of curl without its name and its number.
fn plain(errors: &str) -> String {
    let mut lines = errors.lines();
    let said = lines.find_map(|line| line.strip_prefix("curl: "));
    let said = said.map(|said| match said.strip_prefix('(').and_then(|it| it.split_once(") ")) {
        Some((_, said)) => said,
        None => said,
    });
    said.unwrap_or("curl ended without a word").to_owned()
}

/// The head of the answer and its body. The words before the answer itself (`100 Continue`) are no answer.
fn read(output: &[u8]) -> Option<Answer> {
    let mut rest = output;
    loop {
        let (head, after) = split_head(rest)?;
        let head = String::from_utf8_lossy(head);
        let mut lines = head.lines();
        let first = lines.next()?;
        let mut words = first.splitn(3, ' ');
        let version = words.next().filter(|word| word.starts_with("HTTP/"))?;
        let status: u16 = words.next()?.parse().ok()?;
        if (100..200).contains(&status) && status != 101 {
            rest = after;
            continue;
        }
        let headers = lines.filter_map(|line| line.split_once(':'));
        let headers = headers.map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()));
        return Some(Answer {
            status,
            reason: words.next().unwrap_or_default().trim().to_owned(),
            version: version.to_owned(),
            headers: headers.collect(),
            body: after.to_vec(),
            ..Answer::default()
        });
    }
}

/// The bytes before the first empty line and after it.
fn split_head(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.windows(4).position(|it| it == b"\r\n\r\n")?;
    Some((&bytes[..end], &bytes[end + 4..]))
}
