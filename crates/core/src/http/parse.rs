//! What a file `.http` says: its requests, each with where it is in the text, and its variables. It is read as it is typed,
//! so a request that is not finished is a request, and nothing is an error here.

use std::ops::Range;

/// A piece of the text and what it says: the parts of an address that goes on in the next lines are together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub range: Range<usize>,
}

/// A header, or a variable of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: Piece,
    pub value: Piece,
}

/// A part of what is sent after the headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// As it is in the text, with its variables.
    Text(Piece),
    /// `< path`: what is in a file; `<@ path`: with its variables.
    File { path: Piece, has_variables: bool },
}

/// What the comments `# @…` over a request say about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub no_redirect: bool,
    /// The answer is not kept in the history.
    pub no_log: bool,
    /// The cookies of the answers before are not sent, and the ones of this answer are not kept.
    pub no_cookie_jar: bool,
    /// Seconds.
    pub timeout: Option<u32>,
    pub connection_timeout: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// After `###`, or of `# @name`.
    pub name: Option<Piece>,
    /// Empty when the line begins with the address: it is `GET` then.
    pub method: Piece,
    pub address: Piece,
    pub headers: Vec<Field>,
    pub body: Vec<Body>,
    pub tags: Tags,
    /// `< {% … %}` before the request and `> {% … %}` after it, with their signs.
    pub before: Option<Range<usize>>,
    pub after: Option<Range<usize>>,
    /// `>> path`, or `>>! path` over a file that is there.
    pub saves_to: Option<(Piece, bool)>,
    /// From its `###`, or the first line, to the next one.
    pub range: Range<usize>,
}

impl Request {
    /// The method as it is sent.
    pub fn verb(&self) -> &str {
        match self.method.text.as_str() {
            "" => "GET",
            method => method,
        }
    }

    /// What a person calls it: its name, else what it asks.
    pub fn title(&self) -> String {
        match &self.name {
            Some(name) => name.text.clone(),
            None => format!("{} {}", self.verb(), self.address.text),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpFile {
    pub requests: Vec<Request>,
    /// `@name = value`, in the order of the text.
    pub variables: Vec<Field>,
}

impl HttpFile {
    /// The request a place of the text is in.
    pub fn at(&self, offset: usize) -> Option<&Request> {
        let mut requests = self.requests.iter();
        requests.rfind(|request| request.range.start <= offset && offset <= request.range.end)
    }
}

/// A line without its break, and where it is.
#[derive(Clone, Copy)]
struct Line<'a> {
    text: &'a str,
    start: usize,
}

impl<'a> Line<'a> {
    fn end(&self) -> usize {
        self.start + self.text.len()
    }

    /// A part of the line without the spaces around it.
    fn piece(&self, part: &'a str) -> Piece {
        let trimmed = part.trim();
        // Both are parts of the same text.
        let start = self.start + (trimmed.as_ptr() as usize - self.text.as_ptr() as usize);
        Piece {
            text: trimmed.to_owned(),
            range: start..start + trimmed.len(),
        }
    }

    fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    fn is_indented(&self) -> bool {
        self.text.starts_with([' ', '\t']) && !self.is_blank()
    }

    /// What a comment says; a line `###` is none.
    fn comment(&self) -> Option<&'a str> {
        let text = self.text.trim_start();
        let rest = text.strip_prefix("//").or_else(|| text.strip_prefix('#'))?;
        (!self.is_separator()).then_some(rest)
    }

    fn is_separator(&self) -> bool {
        self.text.starts_with("###")
    }
}

fn lines(text: &str) -> Vec<Line<'_>> {
    let mut start = 0;
    let lines = text.split_inclusive('\n').map(|line| {
        let whole = Line {
            text: line.trim_end_matches(['\n', '\r']),
            start,
        };
        start += line.len();
        whole
    });
    lines.collect()
}

/// Reads a file.
pub fn parse(text: &str) -> HttpFile {
    let lines = lines(text);
    let mut file = HttpFile::default();
    let mut from = 0;
    while from < lines.len() {
        let next = lines[from + 1..].iter().position(Line::is_separator);
        let to = next.map_or(lines.len(), |next| from + 1 + next);
        let end = lines.get(to).map_or(text.len(), |line| line.start);
        let request = request(&lines[from..to], text, end, &mut file.variables);
        file.requests.extend(request);
        from = to;
    }
    file
}

/// The request between two `###`; `None`: there are only comments and variables.
fn request(
    lines: &[Line<'_>],
    text: &str,
    end: usize,
    variables: &mut Vec<Field>,
) -> Option<Request> {
    let mut request = Request {
        range: lines.first()?.start..end,
        ..Request::default()
    };
    let mut at = 0;
    if lines[0].is_separator() {
        let name = lines[0].piece(lines[0].text.trim_start_matches('#'));
        request.name = Some(name).filter(|name| !name.text.is_empty());
        at = 1;
    }
    // What stands over the line of the request.
    loop {
        let line = lines.get(at)?;
        if let Some(comment) = line.comment() {
            tag(line, comment, &mut request);
        } else if let Some(variable) = variable(line) {
            variables.push(variable);
        } else if let Some(script) = script(&lines[at..], "<") {
            request.before = Some(line.start..lines[at + script - 1].end());
            at += script;
            continue;
        } else if !line.is_blank() {
            break;
        }
        at += 1;
    }
    at += first_line(&lines[at..], &mut request);
    // The headers, up to the first empty line.
    while let Some(line) = lines.get(at).filter(|line| !line.is_blank()) {
        if line.is_indented()
            && let Some(header) = request.headers.last_mut()
        {
            let more = line.piece(line.text);
            header.value.text.push(' ');
            header.value.text.push_str(&more.text);
            header.value.range.end = more.range.end;
        } else if line.comment().is_none() {
            // A name that has no colon yet is being typed.
            let (name, value) = line.text.split_once(':').unwrap_or((line.text, ""));
            let value = match value {
                "" => Piece {
                    text: String::new(),
                    range: line.end()..line.end(),
                },
                value => line.piece(value),
            };
            request.headers.push(Field {
                name: line.piece(name),
                value,
            });
        }
        at += 1;
    }
    body(&lines[at..], text, &mut request);
    Some(request)
}

/// `# @name value`.
fn tag(line: &Line<'_>, comment: &str, request: &mut Request) {
    let Some(tag) = comment.trim_start().strip_prefix('@') else {
        return;
    };
    let (name, value) = tag.split_once([' ', '\t', '=']).unwrap_or((tag, ""));
    let value = value.trim_start_matches([' ', '\t', '=']);
    let seconds = || value.split_whitespace().next()?.parse().ok();
    match name.trim() {
        "name" if !value.trim().is_empty() => request.name = Some(line.piece(value)),
        "no-redirect" => request.tags.no_redirect = true,
        "no-log" => request.tags.no_log = true,
        "no-cookie-jar" => request.tags.no_cookie_jar = true,
        "timeout" => request.tags.timeout = seconds(),
        "connection-timeout" => request.tags.connection_timeout = seconds(),
        _ => {}
    }
}

/// `@name = value`.
fn variable(line: &Line<'_>) -> Option<Field> {
    let said = line.text.strip_prefix('@')?;
    let (name, value) = said.split_once('=')?;
    let name = line.piece(name);
    let value = match value.trim() {
        "" => Piece {
            text: String::new(),
            range: line.end()..line.end(),
        },
        _ => line.piece(value),
    };
    (!name.text.is_empty()).then_some(Field { name, value })
}

/// How many lines a script takes that begins in the first one with `sign`; one without an end goes to the last line.
fn script(lines: &[Line<'_>], sign: &str) -> Option<usize> {
    let first = lines.first()?.text.trim_start().strip_prefix(sign)?;
    if !first.trim_start().starts_with("{%") {
        return None;
    }
    let end = lines.iter().position(|line| line.text.contains("%}"));
    Some(end.map_or(lines.len(), |end| end + 1))
}

/// The method, the address, which may go on in the next lines, and the version of the protocol. How many lines it takes.
fn first_line(lines: &[Line<'_>], request: &mut Request) -> usize {
    let line = &lines[0];
    let text = line.text.trim();
    let is_a_method = |word: &str| {
        !word.is_empty() && word.bytes().all(|it| it.is_ascii_uppercase() || it == b'-')
    };
    let (word, rest) = match text.split_once([' ', '\t']) {
        Some((word, rest)) => (word, rest),
        // The end of the line, as a part of it.
        None => (text, &text[text.len()..]),
    };
    let address = match is_a_method(word) {
        true => {
            request.method = line.piece(word);
            rest
        }
        false => text,
    };
    let mut address = line.piece(address);
    let mut taken = 1;
    while let Some(next) = lines.get(taken).filter(|next| next.is_indented()) {
        if next.comment().is_none() {
            let more = next.piece(next.text);
            address.text.push_str(&more.text);
            address.range.end = more.range.end;
        }
        taken += 1;
    }
    if let Some((before, version)) = address.text.rsplit_once([' ', '\t'])
        && version.starts_with("HTTP/")
    {
        address.range.end -= address.text.len() - before.trim_end().len();
        address.text.truncate(before.trim_end().len());
    }
    request.address = address;
    taken
}

/// What is after the empty line: the texts and the files that are sent, and what is done with the answer.
fn body(lines: &[Line<'_>], text: &str, request: &mut Request) {
    let mut at = 0;
    // The lines of a text that goes on.
    let mut open: Option<(usize, usize)> = None;
    let close = |open: &mut Option<(usize, usize)>, request: &mut Request| {
        if let Some((start, end)) = open.take() {
            let whole = &text[start..end];
            request.body.push(Body::Text(Piece {
                text: whole.replace("\r\n", "\n"),
                range: start..end,
            }));
        }
    };
    while let Some(line) = lines.get(at) {
        if let Some(script) = script(&lines[at..], ">") {
            close(&mut open, request);
            let end = lines[at + script - 1].end();
            let start = request
                .after
                .as_ref()
                .map_or(line.start, |after| after.start);
            request.after = Some(start..end);
            at += script;
            continue;
        }
        at += 1;
        let said = line.text;
        if let Some(path) = said.strip_prefix(">>") {
            close(&mut open, request);
            let is_over = path.starts_with('!');
            let path = line.piece(path.trim_start_matches('!'));
            request.saves_to = (!path.text.is_empty()).then_some((path, is_over));
        } else if said.starts_with("<> ") {
            // The answer of an earlier run, which WebStorm writes down here.
            close(&mut open, request);
        } else if let Some(path) = said.strip_prefix("> ") {
            // The file of a script.
            close(&mut open, request);
            if !path.trim().is_empty() {
                let before = request.after.as_ref();
                let start = before.map_or(line.start, |after| after.start);
                request.after = Some(start..line.end());
            }
        } else if let Some(path) = said.strip_prefix('<')
            && path.starts_with([' ', '@'])
            && !path.trim().is_empty()
        {
            close(&mut open, request);
            let has_variables = path.starts_with('@');
            // `<@latin1 path` names an encoding.
            let path = match path.strip_prefix('@') {
                Some(rest) => rest.split_once(' ').map_or("", |(_, path)| path),
                None => path,
            };
            if !path.trim().is_empty() {
                request.body.push(Body::File {
                    path: line.piece(path),
                    has_variables,
                });
            }
        } else if open.is_some() || !line.is_blank() {
            let start = open.map_or(line.start, |(start, _)| start);
            // The empty lines at the end are no part of it.
            let end = match line.is_blank() {
                true => open.map_or(line.start, |(_, end)| end),
                false => line.end(),
            };
            open = Some((start, end));
        }
    }
    close(&mut open, request);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(fields: &[Field]) -> Vec<(&str, &str)> {
        let fields = fields.iter();
        fields
            .map(|field| (field.name.text.as_str(), field.value.text.as_str()))
            .collect()
    }

    /// R27, RN-96: the requests stand between the lines `###`, each with its method, its address, its headers and its body.
    #[test]
    fn r27_rn96_the_requests_of_a_file() {
        let text = "\
@host = https://example.com
# The first one has no method.
{{host}}/users?page=1

### Make a user
# @no-redirect
# @timeout 5
POST {{host}}/users HTTP/1.1
Content-Type: application/json
# X-Off: 1
Accept: text/html,
  application/json

{
  \"name\": \"Анна\"
}


###

// @name health
GET https://example.com
  /health
  ?deep=true
";
        let file = parse(text);
        assert_eq!(fields(&file.variables), [("host", "https://example.com")]);
        let [first, make, health] = &file.requests[..] else {
            panic!("{:?}", file.requests)
        };
        assert_eq!(
            (first.verb(), first.address.text.as_str()),
            ("GET", "{{host}}/users?page=1")
        );
        assert_eq!(
            (first.name.as_ref(), first.title()),
            (None, "GET {{host}}/users?page=1".into())
        );
        assert_eq!((make.verb(), make.title()), ("POST", "Make a user".into()));
        assert_eq!(make.address.text, "{{host}}/users", "without the version");
        assert_eq!(&text[make.address.range.clone()], "{{host}}/users");
        let headers = [
            ("Content-Type", "application/json"),
            ("Accept", "text/html, application/json"),
        ];
        assert_eq!(fields(&make.headers), headers);
        assert_eq!((make.tags.no_redirect, make.tags.timeout), (true, Some(5)));
        let [Body::Text(body)] = &make.body[..] else {
            panic!("{:?}", make.body)
        };
        assert_eq!(body.text, "{\n  \"name\": \"Анна\"\n}");
        assert_eq!(&text[body.range.clone()], body.text);
        assert_eq!(health.title(), "health");
        assert_eq!(health.address.text, "https://example.com/health?deep=true");
        assert_eq!(
            first.tags,
            Tags::default(),
            "what is said over one is not of another"
        );
    }

    /// R27, RN-96: a place of the text is in the request around it, from its `###` to the next one.
    #[test]
    fn r27_rn96_the_request_at_a_place() {
        let text = "GET a.com\n\n### two\nGET b.com\n\n### only words\n# nothing\n";
        let file = parse(text);
        assert_eq!(file.requests.len(), 2, "without an address there is none");
        let at = |word: &str| {
            let request = file.at(text.find(word).unwrap());
            request.map(|request| request.address.text.clone())
        };
        assert_eq!(at("a.com").as_deref(), Some("a.com"));
        assert_eq!(at("two").as_deref(), Some("b.com"));
        assert_eq!(at("nothing"), None);
        assert_eq!(parse(""), HttpFile::default());
    }

    /// R27: files are sent too, one after another with texts; the scripts and what is done with the answer are no part of
    /// the body.
    #[test]
    fn r27_rn97_what_is_sent_and_what_is_not() {
        let text = "\
< {%
  request.variables.set('a', 1)
%}
POST a.com

--edge
< ./photo.png
--edge--
<@ ./body.json
<@latin1 old.txt

> {%
  client.log('###');
%}
>>! out/answer.json
<> 2026-12-25T120000.200.json
";
        let file = parse(text);
        let [request] = &file.requests[..] else {
            panic!("{:?}", file.requests)
        };
        let body = request.body.iter().map(|part| match part {
            Body::Text(text) => format!("text {}", text.text),
            Body::File {
                path,
                has_variables,
            } => format!("file {} {has_variables}", path.text),
        });
        let expected = [
            "text --edge",
            "file ./photo.png false",
            "text --edge--",
            "file ./body.json true",
            "file old.txt true",
        ];
        assert_eq!(body.collect::<Vec<_>>(), expected);
        assert!(text[request.before.clone().unwrap()].starts_with("< {%"));
        assert!(text[request.after.clone().unwrap()].ends_with("%}"));
        let (path, is_over) = request.saves_to.as_ref().unwrap();
        assert_eq!((path.text.as_str(), *is_over), ("out/answer.json", true));
    }

    /// R27: a request is read while it is typed, and Windows ends its lines with two letters.
    #[test]
    fn r27_rn96_a_request_that_is_not_finished() {
        for text in [
            "POST",
            "GET ",
            "POST a.com\nAcc",
            "@",
            "@a",
            "###",
            "< {% a",
            "a.com\n\n> {% b",
        ] {
            let _ = parse(text);
        }
        let typed = parse("POST a.com\nAcc");
        assert_eq!(fields(&typed.requests[0].headers), [("Acc", "")]);
        let windows = parse("GET a.com\r\nAccept: b\r\n\r\none\r\ntwo\r\n");
        let request = &windows.requests[0];
        assert_eq!(request.address.text, "a.com");
        assert_eq!(fields(&request.headers), [("Accept", "b")]);
        let [Body::Text(body)] = &request.body[..] else {
            panic!("{:?}", request.body)
        };
        assert_eq!(body.text, "one\ntwo");
    }
}
