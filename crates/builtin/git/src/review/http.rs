//! Requests to the server of a hosting (G27, docs/decisions/0200), with the program `curl` of the system: it knows the
//! certificates and the proxies of the system, and the program has no client of its own (docs/decisions/0025).
//!
//! What the request is — its address, its headers with the token, its body — goes to `curl` through its input as a
//! configuration (`--config -`), never as arguments: the arguments of a process are seen by every program of the person.
//! No request follows a redirect: a token goes to the server it was given for and to no other.

use std::sync::Arc;

use webcyclone_plugin_api::processes::{ProcessCommand, ProcessOutput, Processes};

/// The contribution of the processes of `curl`.
pub const PROCESS: &str = "git.server";

/// More than this in one answer ends the request: a page of a list or the text of a difference is never so big.
const MAX_ANSWER: usize = 64 * 1024 * 1024;

/// Seconds: to connect, and for the whole request.
const CONNECT: &str = "15";
const WHOLE: &str = "60";

/// Where the systems keep `curl`; a system without the known path finds it by its name.
const PROGRAM: &str = if cfg!(windows) {
    "curl.exe"
} else {
    "/usr/bin/curl"
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    fn word(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

/// A request to a server. The token is one of the headers, so a request says itself nowhere (no `Debug`).
#[derive(Clone)]
pub struct Request {
    pub method: Method,
    pub address: String,
    pub headers: Vec<(&'static str, String)>,
    /// The name and the word of a server that asks for both.
    pub user: Option<(String, String)>,
    pub body: Body,
}

#[derive(Clone)]
pub enum Body {
    Nothing,
    Json(String),
    /// The file with this path, as the field `file` of a form.
    File(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    /// The names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let found = headers.find(|(own, _)| own == name);
        found.map(|(_, value)| value.as_str())
    }
}

/// Why there is no answer at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoAnswer {
    /// `curl` is not there or does not start.
    NoProgram(String),
    /// In the words of `curl`: the host is not found, the certificate is not trusted, the time is over.
    NoConnection(String),
    /// The answer is no answer of HTTP, or it is too big.
    Unreadable,
    /// The address or a header has a character that would begin another line.
    Malformed,
}

/// Sends a request and waits for its answer. Dropping the future ends the request.
pub async fn send(processes: &Arc<dyn Processes>, request: Request) -> Result<Response, NoAnswer> {
    let input = configuration(&request).ok_or(NoAnswer::Malformed)?;
    let command = ProcessCommand {
        program: PROGRAM.into(),
        arguments: arguments(),
        directory: None,
        environment: Vec::new(),
        argv0: None,
        terminal: None,
    };
    let number = processes.start(PROCESS.into(), command).await;
    let number = number.map_err(|error| NoAnswer::NoProgram(error.message))?;
    let mut running = Running {
        processes,
        number,
        has_ended: false,
    };
    let written = processes.write(number, input.into_bytes());
    written.map_err(|error| NoAnswer::NoProgram(error.message))?;
    let _ = processes.close_input(number);
    let (mut answer, mut said) = (Vec::new(), Vec::new());
    let code = loop {
        let output = processes.read(number).await;
        match output.map_err(|error| NoAnswer::NoProgram(error.message))? {
            ProcessOutput::Standard(bytes) => answer.extend(bytes),
            ProcessOutput::Error(bytes) => said.extend(bytes),
            ProcessOutput::Exited(code) => break code,
        }
        if answer.len() > MAX_ANSWER || said.len() > MAX_ANSWER {
            return Err(NoAnswer::Unreadable);
        }
    };
    running.has_ended = true;
    if code != Some(0) {
        return Err(NoAnswer::NoConnection(words(&String::from_utf8_lossy(
            &said,
        ))));
    }
    response(answer).ok_or(NoAnswer::Unreadable)
}

/// Ends the process of a request that nobody waits for any more.
struct Running<'a> {
    processes: &'a Arc<dyn Processes>,
    number: u32,
    has_ended: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if !self.has_ended {
            let _ = self.processes.kill(self.number);
        }
    }
}

fn arguments() -> Vec<String> {
    let arguments = [
        // The first argument or none: no `.curlrc` of the person changes what is sent.
        "--disable",
        "--silent",
        "--show-error",
        // The status and the headers before the body.
        "--include",
        "--suppress-connect-headers",
        "--compressed",
        // `labels[]` is a name, not a pattern.
        "--globoff",
        "--proto",
        "=https,http",
        "--connect-timeout",
        CONNECT,
        "--max-time",
        WHOLE,
        "--config",
        "-",
    ];
    arguments.map(str::to_owned).to_vec()
}

/// The request as `curl` reads it; `None` when a part of it would begin another line.
fn configuration(request: &Request) -> Option<String> {
    let has_a_line = |text: &str| text.chars().any(char::is_control);
    let headers = &request.headers;
    if has_a_line(&request.address) || headers.iter().any(|(_, value)| has_a_line(value)) {
        return None;
    }
    let mut lines = vec![
        format!("url = {}", quoted(&request.address)),
        format!("request = {}", quoted(request.method.word())),
    ];
    let header = |name: &str, value: &str| {
        let header = format!("{name}: {value}");
        format!("header = {}", quoted(&header))
    };
    lines.extend(headers.iter().map(|(name, value)| header(name, value)));
    if let Some((name, word)) = &request.user {
        // The first colon parts the two.
        if has_a_line(name) || has_a_line(word) || name.contains(':') {
            return None;
        }
        lines.push("basic".into());
        lines.push(format!("user = {}", quoted(&format!("{name}:{word}"))));
    }
    match &request.body {
        Body::Nothing => {}
        Body::Json(body) => {
            lines.push(header("Content-Type", "application/json"));
            // `data-raw`: a body that begins with `@` names no file.
            lines.push(format!("data-raw = {}", quoted(body)));
        }
        Body::File(path) if has_a_line(path) => return None,
        Body::File(path) => {
            // In quotes of its own: a comma or a semicolon would end the name.
            let form = format!("file=@{}", quoted(path));
            lines.push(format!("form = {}", quoted(&form)));
        }
    }
    lines.push(String::new());
    Some(lines.join("\n"))
}

/// A value of the configuration of `curl`: in double quotes, where a backslash begins `\\`, `\"`, `\n`, `\r` and `\t`.
fn quoted(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// What `curl` said, without its name and the number of its error: `curl: (6) Could not resolve host: a.example`.
fn words(said: &str) -> String {
    let said = said.trim();
    let said = said.strip_prefix("curl: ").unwrap_or(said);
    let after = said
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(") "));
    let said = after.map_or(said, |(_, words)| words);
    said.lines().next().unwrap_or_default().to_owned()
}

/// The status, the headers and the body; the interim answers before the last one (`100 Continue`) are skipped.
fn response(bytes: Vec<u8>) -> Option<Response> {
    let mut from = 0;
    loop {
        let head = &bytes[from..];
        let end = head.windows(4).position(|four| four == b"\r\n\r\n")?;
        let text = String::from_utf8_lossy(&head[..end]).into_owned();
        let mut lines = text.split("\r\n");
        let first = lines.next()?;
        let status = first.strip_prefix("HTTP/")?.split(' ').nth(1)?;
        let status: u16 = status.parse().ok()?;
        from += end + 4;
        if (100..200).contains(&status) {
            continue;
        }
        let headers = lines.filter_map(|line| line.split_once(':'));
        let headers =
            headers.map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_owned()));
        return Some(Response {
            status,
            headers: headers.collect(),
            body: bytes[from..].to_vec(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(address: &str, token: &str, body: Option<&str>) -> Request {
        Request {
            method: Method::Post,
            address: address.into(),
            headers: vec![("PRIVATE-TOKEN", token.into())],
            user: None,
            body: body.map_or(Body::Nothing, |body| Body::Json(body.to_owned())),
        }
    }

    /// GT-181: the token is in no argument of the process, and nothing of the request begins a line of its own.
    #[test]
    fn g27_the_request_goes_through_the_input() {
        let body = "{\"body\": \"one\\ntwo\"}\n@file";
        let input = configuration(&request("https://a.example/b?c[]=d", "secret", Some(body)));
        let expected = "url = \"https://a.example/b?c[]=d\"\nrequest = \"POST\"\n\
             header = \"PRIVATE-TOKEN: secret\"\nheader = \"Content-Type: application/json\"\n\
             data-raw = \"{\\\"body\\\": \\\"one\\\\ntwo\\\"}\\n@file\"\n";
        assert_eq!(input.as_deref(), Some(expected));
        assert!(configuration(&request("https://a.example", "a\nurl = b", None)).is_none());
        assert!(configuration(&request("https://a.example\r\nX: y", "a", None)).is_none());
        // G55: a server that asks for a name too.
        let mut named = request("https://a.example", "secret", None);
        named.user = Some(("a@b.example".into(), "to\"ken".into()));
        let input = configuration(&named).unwrap();
        assert!(
            input.ends_with("basic\nuser = \"a@b.example:to\\\"ken\"\n"),
            "{input}"
        );
        named.user = Some(("a:b".into(), "token".into()));
        assert!(configuration(&named).is_none());
        // G29: a name with a quote or a comma in it is still one file.
        let mut upload = request("https://a.example/uploads", "secret", None);
        upload.body = Body::File("/tmp/a \"b\", c.png".into());
        let input = configuration(&upload).unwrap();
        let form = r#"form = "file=@\"/tmp/a \\\"b\\\", c.png\"""#;
        assert!(input.ends_with(&format!("{form}\n")), "{input}");
        assert!(
            !input.contains("Content-Type"),
            "curl says it with the boundary"
        );
        upload.body = Body::File("/tmp/a\nurl = b".into());
        assert!(configuration(&upload).is_none());
        assert_eq!(arguments().first().map(String::as_str), Some("--disable"));
        assert!(!arguments().iter().any(|one| one.contains("location")));
    }

    #[test]
    fn g27_the_answer_of_curl_is_read() {
        let bytes = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/2 201 \r\nX-Total: 12\r\nlink: <a>; rel=\"next\"\r\n\r\n{}\r\n\r\n";
        let answer = response(bytes.to_vec()).unwrap();
        assert_eq!(answer.status, 201);
        assert_eq!(answer.header("x-total"), Some("12"));
        assert_eq!(answer.header("link"), Some("<a>; rel=\"next\""));
        assert_eq!(answer.header("etag"), None);
        assert_eq!(answer.body, b"{}\r\n\r\n");
        for broken in [
            "",
            "HTTP/1.1 200 OK\r\n",
            "SMTP 200\r\n\r\n",
            "HTTP/1.1 x\r\n\r\n",
        ] {
            assert_eq!(response(broken.into()), None, "{broken}");
        }
        let said = "curl: (6) Could not resolve host: a.example\nmore";
        assert_eq!(words(said), "Could not resolve host: a.example");
        assert_eq!(words("no way\n"), "no way");
    }
}
