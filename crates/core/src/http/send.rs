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
use crate::{
    downloads::{system_curl, to_base64, unique},
    system_programs::find_system_program,
    writes,
};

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
    pub way: Way,
}

/// How the connection is made: what the headers do not say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    /// `Authorization: Digest name password`: the program answers what the server asks with.
    pub digest: Option<(String, String)>,
    /// The certificate of the client and its key, for a server that wants to know who comes.
    pub certificate: Option<PathBuf>,
    pub key: Option<PathBuf>,
    /// The certificate of the server is not looked at: `verifyHostCertificate` is off in the environment.
    pub is_unchecked: bool,
    /// The file with the cookies of the client.
    pub cookies: Option<PathBuf>,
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
    let mut headers: Vec<(String, String)> = headers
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
    let mut way = Way::default();
    let digest = headers.iter().find_map(digest_of);
    if digest.is_some() {
        way.digest = digest;
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
    }
    let headers: Vec<_> = headers.into_iter().map(signed_in).collect();
    let address = whole_address(&address, value_of(&headers, "host"));
    Ok(Outgoing {
        method: request.verb().to_owned(),
        address: address.ok_or(Refusal::NoAddress)?,
        headers,
        body,
        tags: request.tags.clone(),
        way,
    })
}

/// `Authorization: Digest name password`.
fn digest_of((name, value): &(String, String)) -> Option<(String, String)> {
    if !name.eq_ignore_ascii_case("authorization") {
        return None;
    }
    let (way, given) = value.trim().split_once([' ', '\t'])?;
    let (user, password) = given.trim().split_once([' ', '\t'])?;
    // A line that a program made already: `Digest username="anna", realm=…`.
    let is_plain = way.eq_ignore_ascii_case("digest") && !given.contains("=\"");
    is_plain.then(|| (user.to_owned(), password.trim().to_owned()))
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

/// The header of a sign-in with a name and a password.
pub(super) fn basic(user: &str, password: &str) -> (String, String) {
    let pair = to_base64(format!("{user}:{password}").as_bytes());
    ("Authorization".to_owned(), format!("Basic {pair}"))
}

/// The pairs of a form: `a=1&b=x%20y`.
pub(super) fn form(pairs: &[(&str, String)]) -> String {
    let pairs = pairs.iter().map(|(name, value)| {
        let bytes = value.bytes().map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        });
        format!("{name}={}", bytes.collect::<String>())
    });
    pairs.collect::<Vec<_>>().join("&")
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

/// The `curl` that sends the requests: the one of the system, never one of the project.
pub fn curl(project: Option<&Path>) -> Result<PathBuf, String> {
    let path = std::env::var_os("PATH");
    find_system_program("curl", &system_curl(), path.as_deref(), project)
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
        let is_followed =
            !request.tags.no_redirect && matches!(answer.status, 301..=303 | 307 | 308);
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
        // Nor does it learn who the person is another way.
        (request.way.digest, request.way.certificate, request.way.key) = (None, None, None);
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
    writes::create_dir_all(directory, Some(0o700))?;
    let path = directory.join(format!("request-{}", unique()));
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = writes::open(options.write(true).create_new(true), &path)?;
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
    let way = &request.way;
    if let Some((user, password)) = &way.digest {
        lines.push("digest".into());
        lines.push(format!("user = {}", quoted(&format!("{user}:{password}"))));
    }
    let files = [("cert", &way.certificate), ("key", &way.key)];
    for (option, path) in files {
        if let Some(path) = path {
            let path = path
                .to_str()
                .ok_or("the path of the certificate is no text")?;
            lines.push(format!("{option} = {}", quoted(path)));
        }
    }
    // A file with the certificate and its key together (PKCS 12); curl takes it for PEM until it is told.
    let kind = way.certificate.as_ref().and_then(|path| path.extension());
    if kind.is_some_and(|it| it.eq_ignore_ascii_case("p12") || it.eq_ignore_ascii_case("pfx")) {
        lines.push("cert-type = \"P12\"".into());
    }
    if way.is_unchecked {
        lines.push("insecure".into());
    }
    if let Some(path) = way.cookies.as_ref().filter(|_| !request.tags.no_cookie_jar) {
        let path = path.to_str().ok_or("the path of the cookies is no text")?;
        lines.push(format!("cookie = {}", quoted(path)));
        lines.push(format!("cookie-jar = {}", quoted(path)));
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
    writes::create_dir_all(directory, Some(0o700)).map_err(|error| error.to_string())?;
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
                return Err("the request was cancelled".to_owned());
            }
            // An answer that is too long is not read to its end: curl ends then, too.
            if let Some(status) = child.0.try_wait().map_err(|error| error.to_string())? {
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
    let said = said.map(
        |said| match said.strip_prefix('(').and_then(|it| it.split_once(") ")) {
            Some((_, said)) => said,
            None => said,
        },
    );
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
        let headers =
            headers.map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()));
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

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        io::{BufRead as _, BufReader},
        net::TcpListener,
        sync::{Arc, Mutex},
    };

    use super::{super::parse, *};

    /// A server of the test on this computer: it writes down what it is asked and answers as it is told.
    struct Server {
        site: String,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Server {
        fn new(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let site = format!("http://{}", listener.local_addr().unwrap());
            let asked = Arc::new(Mutex::new(Vec::new()));
            let writes = asked.clone();
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut head = String::new();
                    while !head.ends_with("\r\n\r\n") {
                        if reader.read_line(&mut head).unwrap_or(0) == 0 {
                            break;
                        }
                    }
                    let lines = head.lines();
                    let mut lengths = lines.filter_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse()
                            .ok()
                    });
                    let mut body = vec![0; lengths.next().unwrap_or(0)];
                    let _ = reader.read_exact(&mut body);
                    let whole = format!("{head}{}", String::from_utf8_lossy(&body));
                    let said = answer(&whole);
                    writes.lock().unwrap().push(whole);
                    let _ = stream.write_all(&said);
                }
            });
            Self { site, asked }
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
    }

    fn says(head: &str, body: &str) -> Vec<u8> {
        let length = body.len();
        format!("HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
            .into_bytes()
    }

    fn curl() -> PathBuf {
        ["/usr/bin/curl", "/bin/curl"]
            .map(PathBuf::from)
            .into_iter()
            .find(|curl| curl.is_file())
            .expect("curl of the system")
    }

    fn ready(text: &str, directory: &Path) -> Result<Outgoing, Refusal> {
        let file = parse(text);
        let environment = BTreeMap::new();
        let mut fill = Fill {
            file: &file.variables,
            environment: &environment,
            chance: Default::default(),
        };
        outgoing(&file.requests[0], &mut fill, directory)
    }

    fn sent(text: &str) -> Result<Answer, String> {
        let directory = tempfile::tempdir().unwrap();
        let request = ready(text, directory.path()).unwrap();
        let answer = send(&curl(), &request, directory.path(), &|| false);
        let left = fs::read_dir(directory.path()).unwrap().count();
        assert_eq!(left, 0, "nothing of the request stays on the disk");
        answer
    }

    /// R27, RN-97: the request comes to the server as it is written, and nothing that is not; the answer has its status, its
    /// headers, its body and its time.
    #[test]
    fn r27_rn97_a_request_and_its_answer() {
        let server = Server::new(|_| {
            says(
                "201 Created\r\nX-Id: 7\r\nContent-Type: Text/Plain; charset=utf-8",
                "готово",
            )
        });
        let text = format!(
            "@id = 5\nPOST {}/users/{{{{id}}}}?q=a b&я\nX-Quote: \"a\\b\"\nX-Empty:\nAuthorization: Basic anna pass word\n\n\
             {{\"name\": \"Анна\",\n\t\"id\": {{{{id}}}}}}\n",
            server.site
        );
        let answer = sent(&text).unwrap();
        assert_eq!((answer.status, answer.reason.as_str()), (201, "Created"));
        assert_eq!(
            (answer.version.as_str(), answer.header("x-id")),
            ("HTTP/1.1", Some("7"))
        );
        assert_eq!(answer.content_type().as_deref(), Some("text/plain"));
        assert_eq!(answer.body, "готово".as_bytes());
        assert!(answer.took > Duration::ZERO && answer.redirects.is_empty());
        assert_eq!((answer.is_cut, &answer.broken), (false, &None));

        let asked = server.asked().remove(0);
        let (head, body) = asked.split_once("\r\n\r\n").unwrap();
        let lines: Vec<&str> = head.lines().collect();
        assert_eq!(lines[0], "POST /users/5?q=a%20b&%D1%8F HTTP/1.1");
        let basic = format!("Authorization: Basic {}", to_base64(b"anna:pass word"));
        for line in [
            "X-Quote: \"a\\b\"",
            "X-Empty:",
            "User-Agent: WebCyclone",
            &basic,
        ] {
            assert!(lines.contains(&line), "{line}: {lines:?}");
        }
        assert!(
            !head.contains("Content-Type") && !head.contains("Expect"),
            "{head}"
        );
        assert_eq!(body, "{\"name\": \"Анна\",\n\t\"id\": 5}");
    }

    /// R27, RN-97: a redirect after a POST is a GET without the body, and another site gets no secrets; with `@no-redirect`
    /// the first answer is the answer.
    #[test]
    fn r27_rn97_the_redirects() {
        let there = Server::new(|_| says("200 OK", "there"));
        let to = there.site.clone();
        let here = Server::new(move |asked| match asked.starts_with("POST /one") {
            true => says("302 Found\r\nLocation: /two", ""),
            false => says(
                &format!("307 Temporary Redirect\r\nLocation: {to}/three"),
                "",
            ),
        });
        let text = |tag: &str| {
            format!(
                "{tag}\nPOST {}/one\nAuthorization: Bearer secret\nX-Own: 1\n\nbody\n",
                here.site
            )
        };
        let answer = sent(&text("")).unwrap();
        assert_eq!(
            (answer.status, answer.body.as_slice()),
            (200, &b"there"[..])
        );
        assert_eq!(answer.address, format!("{}/three", there.site));
        let before = [
            (302, format!("{}/one", here.site)),
            (307, format!("{}/two", here.site)),
        ];
        assert_eq!(answer.redirects, before);
        let second = &here.asked()[1];
        assert!(
            second.starts_with("GET /two") && second.contains("Bearer secret"),
            "{second}"
        );
        assert!(second.ends_with("\r\n\r\n"), "without the body");
        let third = &there.asked()[0];
        assert!(
            third.contains("X-Own: 1") && !third.contains("secret"),
            "{third}"
        );

        let answer = sent(&text("# @no-redirect")).unwrap();
        assert_eq!(
            (answer.status, answer.header("Location")),
            (302, Some("/two"))
        );
    }

    /// R27, SEC-2: another site, another port and another protocol do not learn who the person is; the same site does.
    #[test]
    fn r27_sec2_another_site_gets_no_secrets() {
        let names = [
            "Authorization",
            "Cookie",
            "Host",
            "Proxy-Authorization",
            "X-Own",
        ];
        let request = Outgoing {
            method: "GET".into(),
            address: "https://a.com/one".into(),
            headers: names.map(|name| (name.to_owned(), "1".to_owned())).into(),
            way: Way {
                digest: Some(("anna".into(), "word".into())),
                certificate: Some("/own.pem".into()),
                key: Some("/own.key".into()),
                ..Way::default()
            },
            ..Outgoing::default()
        };
        let same = redirected(request.clone(), 307, "https://A.com/two".into());
        assert_eq!((&same.headers, &same.way), (&request.headers, &request.way));
        for address in [
            "https://b.com/two",
            "http://a.com/two",
            "https://a.com:8443/two",
        ] {
            let other = redirected(request.clone(), 307, address.into());
            let left = other.headers.iter().map(|(name, _)| name.as_str());
            assert_eq!(left.collect::<Vec<_>>(), ["X-Own"], "{address}");
            assert_eq!(other.way, Way::default(), "{address}");
        }
    }

    /// R28, RN-101: curl is told the kind of a certificate that is no PEM.
    #[test]
    fn r28_rn101_the_kind_of_a_certificate() {
        for (path, is_packed) in [
            ("/k/own.p12", true),
            ("/k/OWN.PFX", true),
            ("/k/own.pem", false),
            ("/k/p12", false),
        ] {
            let request = Outgoing {
                method: "GET".into(),
                address: "https://a.com".into(),
                way: Way {
                    certificate: Some(path.into()),
                    ..Way::default()
                },
                ..Outgoing::default()
            };
            let told = config(&request, &Sent::Nothing).unwrap();
            let lines: Vec<&str> = told.lines().collect();
            assert!(lines.contains(&format!("cert = \"{path}\"").as_str()));
            assert_eq!(lines.contains(&"cert-type = \"P12\""), is_packed, "{path}");
        }
    }

    /// R27: what the person tells curl for its own use is not in a request.
    #[cfg(unix)]
    #[test]
    fn r27_rn97_the_settings_of_curl_are_not_read() {
        let server = Server::new(|_| says("200 OK", ""));
        let home = tempfile::tempdir().unwrap();
        let settings = "header = \"X-Of-The-Person: 1\"\n";
        fs::write(home.path().join(".curlrc"), settings).unwrap();
        let program = home.path().join("curl");
        let script = format!(
            "#!/bin/sh\nCURL_HOME='{}' exec '{}' \"$@\"\n",
            home.path().display(),
            curl().display()
        );
        fs::write(&program, script).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        fs::set_permissions(&program, mode).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let request = ready(&format!("GET {}\n", server.site), directory.path()).unwrap();
        let answer = send(&program, &request, directory.path(), &|| false).unwrap();
        assert_eq!(answer.status, 200);
        let asked = server.asked().remove(0);
        assert!(!asked.contains("X-Of-The-Person"), "{asked}");
    }

    /// R27: a file goes as it is, also between texts; the lines between the parts end as the protocol wants them.
    #[test]
    fn r27_rn97_the_files_of_a_body() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("a.bin"), [0, 159, 1]).unwrap();
        fs::write(directory.path().join("b.json"), "{{id}}").unwrap();
        let head = "@id = 5\nPOST a.com\nContent-Type: multipart/form-data; boundary=x\n\n";
        let request = ready(
            &format!("{head}--x\nName: a\n\n< ./a.bin\n--x--\n"),
            directory.path(),
        );
        assert_eq!(
            request.unwrap().body,
            b"--x\r\nName: a\r\n\0\x9f\x01\r\n--x--"
        );
        let request = ready("@id = 5\nPOST a.com\n\n<@ b.json\n", directory.path()).unwrap();
        assert_eq!(
            (request.address.as_str(), request.body.as_slice()),
            ("http://a.com", &b"5"[..])
        );
        let gone = ready("POST a.com\n\n< gone.txt\n", directory.path()).unwrap_err();
        assert!(matches!(gone, Refusal::File(path, _) if path.ends_with("gone.txt")));

        let server = Server::new(|_| says("200 OK", ""));
        fs::write(directory.path().join("c.bin"), [b'a', 0, b'b']).unwrap();
        let text = format!("PUT {}/c\n\n< c.bin\n", server.site);
        let request = ready(&text, directory.path()).unwrap();
        send(&curl(), &request, directory.path(), &|| false).unwrap();
        assert!(
            server.asked()[0].ends_with("\r\n\r\na\0b"),
            "{:?}",
            server.asked()
        );
        assert_eq!(
            fs::read_dir(directory.path()).unwrap().count(),
            3,
            "the body went"
        );
    }

    /// R27: what is not sent, and why.
    #[test]
    fn r27_rn98_a_request_that_is_not_sent() {
        let why = |text: &str| ready(text, Path::new("/")).unwrap_err();
        let unknown = why("GET {{host}}/{{id}}\nX-A: {{host}}\n");
        assert_eq!(unknown, Refusal::Unknown(vec!["host".into(), "id".into()]));
        assert_eq!(why("@a =\nGET {{a}}\n"), Refusal::NoAddress);
        assert_eq!(why("GET /only/a/path\n"), Refusal::NoAddress);
        assert_eq!(why("GET a.com\nX A: 1\n"), Refusal::Header("X A".into()));
        let of_a_host = ready("GET /path\nHost: b.com\n", Path::new("/")).unwrap();
        assert_eq!(of_a_host.address, "http://b.com/path");

        // A line of its own in a value would be a header that nobody wrote.
        let file = parse("GET a.com\nX-A: {{a}}\n");
        for value in ["1\nX-B: 2", "1\rX-B: 2", "1\0"] {
            let environment = BTreeMap::from([("a".to_owned(), value.to_owned())]);
            let mut fill = Fill {
                file: &file.variables,
                environment: &environment,
                chance: Default::default(),
            };
            let refused = outgoing(&file.requests[0], &mut fill, Path::new("/")).unwrap_err();
            assert_eq!(refused, Refusal::Header("X-A".into()), "{value:?}");
        }
    }

    /// R27: a server that is not there is told in its words, a cancelled request ends at once, and what the person says to
    /// curl for its own use does not count.
    #[test]
    fn r27_rn97_a_request_without_an_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let error = sent(&format!("GET http://127.0.0.1:{port}\n")).unwrap_err();
        assert!(error.contains("connect"), "{error}");
        let error = sent("GET file:///etc/hosts\n").unwrap_err();
        assert!(error.to_lowercase().contains("protocol"), "{error}");

        let slow = Server::new(|_| {
            thread::sleep(Duration::from_secs(3));
            says("200 OK", "")
        });
        let directory = tempfile::tempdir().unwrap();
        let request = ready(&format!("GET {}\n", slow.site), directory.path()).unwrap();
        let began = Instant::now();
        let is_late = || began.elapsed() > Duration::from_millis(200);
        let error = send(&curl(), &request, directory.path(), &is_late).unwrap_err();
        assert_eq!(error, "the request was cancelled");
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    /// R27: the words before the answer are none, and a body may begin like a head.
    #[test]
    fn r27_rn97_the_head_of_an_answer() {
        let said = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/2 404 \r\nserver: a:b\r\n\r\nHTTP/1.1 200 OK\r\n\r\n";
        let answer = read(said).unwrap();
        assert_eq!(
            (
                answer.status,
                answer.reason.as_str(),
                answer.version.as_str()
            ),
            (404, "", "HTTP/2")
        );
        assert_eq!(answer.header("Server"), Some("a:b"));
        assert_eq!(answer.body, b"HTTP/1.1 200 OK\r\n\r\n");
        assert_eq!(read(b"curl"), None);
    }
}
