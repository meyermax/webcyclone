//! A command of `curl` as a request of a file, and a request as a command (R28, RN-100): what people copy out of the tools
//! of a browser and send each other.

use super::Outgoing;
use crate::downloads::to_base64;

/// The words of a line for a shell: with quotes, `$'…'`, and lines that go on after `\` or, in Windows, `^`.
fn words(line: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut word: Option<String> = None;
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' | '^' if letters.next_if_eq(&'\r').is_some() => {
                letters.next_if_eq(&'\n');
            }
            '\\' | '^' if letters.next_if_eq(&'\n').is_some() => {}
            '\\' => word.get_or_insert_default().extend(letters.next()),
            '\'' => {
                let word = word.get_or_insert_default();
                word.extend(letters.by_ref().take_while(|letter| *letter != '\''));
            }
            '$' if letters.next_if_eq(&'\'').is_some() => {
                let word = word.get_or_insert_default();
                while let Some(letter) = letters.next().filter(|letter| *letter != '\'') {
                    word.push(match letter {
                        '\\' => match letters.next() {
                            Some('n') => '\n',
                            Some('r') => '\r',
                            Some('t') => '\t',
                            Some('u') => {
                                let digits: String = letters.by_ref().take(4).collect();
                                let code = u32::from_str_radix(&digits, 16).ok();
                                code.and_then(char::from_u32).unwrap_or('\u{fffd}')
                            }
                            Some(other) => other,
                            None => break,
                        },
                        letter => letter,
                    });
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                while let Some(letter) = letters.next().filter(|letter| *letter != '"') {
                    match letter {
                        // Before any other letter it stays.
                        '\\' => match letters.next() {
                            Some('\n') | None => {}
                            Some(next) if "\"\\$`".contains(next) => word.push(next),
                            Some(next) => word.extend(['\\', next]),
                        },
                        letter => word.push(letter),
                    }
                }
            }
            letter if letter.is_whitespace() => words.extend(word.take()),
            // The next command is none of ours.
            '|' | ';' | '&' if word.is_none() => break,
            letter => word.get_or_insert_default().push(letter),
        }
    }
    words.extend(word);
    words
}

/// The options with a value that say nothing of the request.
const OTHERS: [&str; 24] = [
    "-o",
    "--output",
    "-m",
    "--max-time",
    "--connect-timeout",
    "--retry",
    "--retry-delay",
    "--retry-max-time",
    "-w",
    "--write-out",
    "-x",
    "--proxy",
    "-c",
    "--cookie-jar",
    "--cacert",
    "--capath",
    "-E",
    "--cert",
    "--key",
    "--resolve",
    "-K",
    "--config",
    "--limit-rate",
    "--ciphers",
];
/// The short options with a value, which may stand in the same word: `-XPOST`.
const SHORT: &str = "XHduFbAeomwxcEKT";

/// What a command asks for.
#[derive(Default)]
struct Asked {
    method: Option<String>,
    address: Option<String>,
    headers: Vec<(String, String)>,
    data: Vec<String>,
    /// The parts of a form: the name, the value, and whether that is a file.
    parts: Vec<(String, String, bool)>,
    is_json: bool,
    is_get: bool,
    follows: bool,
}

impl Asked {
    fn take(&mut self, option: &str, value: String) {
        let header = |name: &str, value: String| (name.to_owned(), value);
        match option {
            "-X" | "--request" => self.method = Some(value),
            "--url" => self.address = Some(value),
            "-H" | "--header" => {
                if let Some((name, value)) = value.split_once(':') {
                    let header = header(name.trim(), value.trim().to_owned());
                    self.headers.push(header);
                }
            }
            "--json" => {
                self.is_json = true;
                self.data.push(value);
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii" => {
                self.data.push(value);
            }
            "--data-urlencode" => self.data.push(encoded(&value)),
            "-F" | "--form" | "--form-string" => {
                if let Some((name, value)) = value.split_once('=') {
                    let file = value
                        .strip_prefix('@')
                        .filter(|_| option != "--form-string");
                    let said = file.unwrap_or(value);
                    // `;type=image/png` after the name of a file.
                    let said = file.map_or(said, |file| file.split(';').next().unwrap_or(file));
                    let said = said.trim_matches('"').to_owned();
                    self.parts.push((name.to_owned(), said, file.is_some()));
                }
            }
            "-u" | "--user" => {
                let pair = to_base64(value.as_bytes());
                self.headers
                    .push(header("Authorization", format!("Basic {pair}")));
            }
            "-b" | "--cookie" => self.headers.push(header("Cookie", value)),
            "-A" | "--user-agent" => self.headers.push(header("User-Agent", value)),
            "-e" | "--referer" => self.headers.push(header("Referer", value)),
            _ => {}
        }
    }

    fn flag(&mut self, option: &str) {
        match option {
            "-I" | "--head" => self.method = Some("HEAD".to_owned()),
            "-G" | "--get" => self.is_get = true,
            "-L" | "--location" => self.follows = true,
            _ => {}
        }
    }

    fn has_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(own, _)| own.eq_ignore_ascii_case(name))
    }
}

/// `name=a b` is `name=a%20b`.
fn encoded(value: &str) -> String {
    let (name, value) = match value.split_once('=') {
        Some((name, value)) => (format!("{name}="), value),
        None => (String::new(), value),
    };
    let mut text = name.trim_start_matches('=').to_owned();
    for byte in value.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                text.push(char::from(byte));
            }
            _ => text.push_str(&format!("%{byte:02X}")),
        }
    }
    text
}

/// Whether a text is a command of `curl`.
pub fn is_curl(text: &str) -> bool {
    let text = text.trim_start().trim_start_matches("$ ");
    text.strip_prefix("curl")
        .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

/// The request of a command, as a file says it. `None`: it is no command of `curl`, or it names no address.
pub fn from_curl(text: &str) -> Option<String> {
    if !is_curl(text) {
        return None;
    }
    let text = text.trim_start().trim_start_matches("$ ");
    let mut words = words(text).into_iter().skip(1);
    let mut asked = Asked::default();
    while let Some(word) = words.next() {
        if let Some(long) = word.strip_prefix("--") {
            // `--request=POST` is known to other programs only, and people write it all the same.
            let (name, value) = match long.split_once('=') {
                Some((name, value)) => (format!("--{name}"), Some(value.to_owned())),
                None => (word.clone(), None),
            };
            let takes = [
                "--request",
                "--url",
                "--header",
                "--json",
                "--data",
                "--data-raw",
                "--data-binary",
                "--data-ascii",
                "--data-urlencode",
                "--form",
                "--form-string",
                "--user",
                "--cookie",
                "--user-agent",
                "--referer",
            ];
            if takes.contains(&name.as_str()) || OTHERS.contains(&name.as_str()) {
                let value = value.or_else(|| words.next());
                asked.take(&name, value.unwrap_or_default());
            } else {
                asked.flag(&name);
            }
        } else if let Some(short) = word.strip_prefix('-').filter(|short| !short.is_empty()) {
            // `-sSL`, and the last one may have its value here or in the next word.
            for (at, letter) in short.char_indices() {
                let option = format!("-{letter}");
                if SHORT.contains(letter) {
                    let rest = &short[at + letter.len_utf8()..];
                    let value = match rest.is_empty() {
                        true => words.next(),
                        false => Some(rest.to_owned()),
                    };
                    asked.take(&option, value.unwrap_or_default());
                    break;
                }
                asked.flag(&option);
            }
        } else {
            asked.address.get_or_insert(word);
        }
    }
    written(asked)
}

fn written(mut asked: Asked) -> Option<String> {
    let mut address = asked.address.take()?;
    let mut data = asked.data.join("&");
    if asked.is_get && !data.is_empty() {
        address.push(if address.contains('?') { '&' } else { '?' });
        address.push_str(&std::mem::take(&mut data));
    }
    let has_body = !data.is_empty() || !asked.parts.is_empty();
    let method = asked.method.clone().unwrap_or_else(|| {
        let method = if has_body { "POST" } else { "GET" };
        method.to_owned()
    });
    if asked.is_json {
        for name in ["Content-Type", "Accept"] {
            if !asked.has_header(name) {
                let kind = "application/json".to_owned();
                asked.headers.push((name.to_owned(), kind));
            }
        }
    }
    let boundary = "WebCycloneBoundary";
    if !asked.parts.is_empty() {
        asked
            .headers
            .retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        let kind = format!("multipart/form-data; boundary={boundary}");
        asked.headers.push(("Content-Type".to_owned(), kind));
    } else if has_body && !asked.has_header("Content-Type") {
        let kind = "application/x-www-form-urlencoded".to_owned();
        asked.headers.push(("Content-Type".to_owned(), kind));
    }
    let mut text = String::new();
    if !asked.follows {
        text.push_str("# @no-redirect\n");
    }
    text.push_str(&format!("{method} {}\n", address.trim()));
    for (name, value) in &asked.headers {
        text.push_str(&format!("{name}: {value}\n"));
    }
    if !asked.parts.is_empty() {
        text.push('\n');
        for (name, value, is_a_file) in &asked.parts {
            text.push_str(&format!("--{boundary}\n"));
            let file = value.rsplit('/').next().unwrap_or(value);
            let named = match is_a_file {
                true => format!("; filename=\"{file}\"\n\n< {value}\n"),
                false => format!("\n\n{value}\n"),
            };
            text.push_str(&format!(
                "Content-Disposition: form-data; name=\"{name}\"{named}"
            ));
        }
        text.push_str(&format!("--{boundary}--\n"));
    } else if let Some(file) = data.strip_prefix('@') {
        text.push_str(&format!("\n< {file}\n"));
    } else if !data.is_empty() {
        text.push_str(&format!("\n{data}\n"));
    }
    Some(text)
}

/// In quotes, unless a shell takes it as it is.
fn quoted(word: &str) -> String {
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "-_./:=@%+,".contains(letter);
    match !word.is_empty() && word.chars().all(is_plain) {
        true => word.to_owned(),
        false => format!("'{}'", word.replace('\'', "'\\''")),
    }
}

/// The command that sends a request as the client does. A body that is no text is left out, and that is said.
pub fn to_curl(request: &Outgoing) -> String {
    let mut lines = vec![format!("curl {}", quoted(&request.address))];
    let has_body = !request.body.is_empty();
    let usual = if has_body { "POST" } else { "GET" };
    match request.method.as_str() {
        "HEAD" => lines.push("--head".to_owned()),
        method if method != usual => lines.push(format!("--request {}", quoted(method))),
        _ => {}
    }
    if !request.tags.no_redirect {
        lines.push("--location".to_owned());
    }
    for (name, value) in &request.headers {
        // curl takes a header without a value away, and one with `;` has none.
        let header = match value.is_empty() {
            true => format!("{name};"),
            false => format!("{name}: {value}"),
        };
        lines.push(format!("--header {}", quoted(&header)));
    }
    match std::str::from_utf8(&request.body) {
        Ok("") => {}
        // `--data` would take `@name` for a file.
        Ok(text) => lines.push(format!("--data-raw {}", quoted(text))),
        Err(_) => lines.push("--data-binary @body".to_owned()),
    }
    lines.join(" \\\n  ")
}

#[cfg(test)]
mod tests {
    use super::{super::parse, *};

    /// R28, RN-100: what a browser copies: quotes of three kinds, lines that go on, flags that say nothing here.
    #[test]
    fn r28_rn100_a_command_of_a_browser() {
        let command = r#"curl 'https://example.com/api?a=1&b=2' \
  -H 'accept: application/json' \
  -H "x-name: \"a\" $HOME" \
  --data-raw $'{"name":"it\'s\u0041\n"}' \
  --compressed -sSL | jq ."#;
        let expected = "\
POST https://example.com/api?a=1&b=2
accept: application/json
x-name: \"a\" $HOME
Content-Type: application/x-www-form-urlencoded

{\"name\":\"it'sA
\"}
";
        assert_eq!(from_curl(command).as_deref(), Some(expected));
        let read = parse(expected);
        assert_eq!(read.requests[0].headers.len(), 3);
        assert_eq!(from_curl("curls http://a"), None);
        assert_eq!(from_curl("curl -s"), None);
    }

    /// R28, RN-100: the options that make a request otherwise: the method, a form, a sign-in, a query.
    #[test]
    fn r28_rn100_the_options_of_a_command() {
        let of = |command: &str| from_curl(command).unwrap();
        assert_eq!(
            of("curl -XDELETE -u anna:secret -L http://a/b"),
            "DELETE http://a/b\nAuthorization: Basic YW5uYTpzZWNyZXQ=\n"
        );
        assert_eq!(
            of("$ curl -G -d a=1 --data-urlencode 'b=x y' 'http://a?c'"),
            "# @no-redirect\nGET http://a?c&a=1&b=x%20y\n"
        );
        assert_eq!(
            of("curl --json '{}' --request PUT --url http://a --max-time 5"),
            "# @no-redirect\nPUT http://a\nContent-Type: application/json\nAccept: application/json\n\n{}\n"
        );
        assert!(of("curl -d @body.json http://a").ends_with("\n\n< body.json\n"));
        let form = of("curl -F name=Anna -F 'file=@img/a.png;type=image/png' http://a");
        assert!(form.contains("name=\"name\"\n\nAnna\n--"), "{form}");
        assert!(
            form.contains("filename=\"a.png\"\n\n< img/a.png\n--"),
            "{form}"
        );
        assert_eq!(parse(&form).requests[0].body.len(), 3);
    }

    /// R28, RN-100: a request as a command is the same request when it comes back.
    #[test]
    fn r28_rn100_a_request_as_a_command() {
        let mut request = Outgoing {
            method: "POST".into(),
            address: "http://a/b?c=1&d".into(),
            headers: vec![
                ("X-A".into(), "it's".into()),
                ("Content-Type".into(), "text/plain".into()),
            ],
            body: b"@a 'b'".to_vec(),
            ..Outgoing::default()
        };
        let command = to_curl(&request);
        let expected = "curl 'http://a/b?c=1&d' \\\n  --location \\\n  --header 'X-A: it'\\''s' \\\n  --header 'Content-Type: text/plain' \\\n  --data-raw '@a '\\''b'\\'''";
        assert_eq!(command, expected);
        let words = words(&command);
        assert_eq!(words.last().unwrap(), "@a 'b'");
        request.method = "GET".into();
        request.body.clear();
        request.tags.no_redirect = true;
        request.headers.clear();
        assert_eq!(to_curl(&request), "curl 'http://a/b?c=1&d'");
        request.body = vec![0xff];
        assert!(to_curl(&request).contains("--request GET \\\n  --data-binary @body"));
    }
}
