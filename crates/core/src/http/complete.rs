//! What may stand at a place of a file `.http` (RN-96): the methods, the addresses the file has already, the headers and
//! their values, the variables, the comments `# @…`. In the body of a request there is nothing to say.

use std::{collections::BTreeSet, ops::Range};

use super::{HttpFile, Request};
use crate::api::languages::SymbolKind;

/// A piece of text for the place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// What a person reads in the list: the whole name.
    pub label: String,
    pub detail: Option<String>,
    pub kind: SymbolKind,
    /// What goes in from [`Offers::start`] on, and which part of it the letters that are typed are compared with.
    pub text: String,
    pub name: String,
}

/// The offers of a place. A name such as `Content-Type` is more than a word of an editor: what is typed up to the last
/// letter that no word has stays as it is, and only the rest is offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offers {
    pub start: usize,
    /// Where the name ends that is there already.
    pub end: usize,
    pub offers: Vec<Offer>,
}

const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "TRACE", "CONNECT",
];

/// The headers of a request: the ones of RFC 9110 and the ones that clients of services send most.
const HEADERS: [&str; 39] = [
    "Accept",
    "Accept-Charset",
    "Accept-Encoding",
    "Accept-Language",
    "Access-Control-Request-Headers",
    "Access-Control-Request-Method",
    "Authorization",
    "Cache-Control",
    "Connection",
    "Content-Disposition",
    "Content-Encoding",
    "Content-Language",
    "Content-Length",
    "Content-Type",
    "Cookie",
    "Date",
    "Expect",
    "Forwarded",
    "From",
    "Host",
    "Idempotency-Key",
    "If-Match",
    "If-Modified-Since",
    "If-None-Match",
    "If-Range",
    "If-Unmodified-Since",
    "Max-Forwards",
    "Origin",
    "Pragma",
    "Prefer",
    "Proxy-Authorization",
    "Range",
    "Referer",
    "User-Agent",
    "X-Api-Key",
    "X-Correlation-ID",
    "X-Forwarded-For",
    "X-Request-ID",
    "X-Requested-With",
];

const MEDIA_TYPES: [&str; 16] = [
    "*/*",
    "application/graphql",
    "application/json",
    "application/octet-stream",
    "application/pdf",
    "application/x-ndjson",
    "application/x-www-form-urlencoded",
    "application/xml",
    "image/jpeg",
    "image/png",
    "image/svg+xml",
    "multipart/form-data",
    "text/css",
    "text/event-stream",
    "text/html",
    "text/plain",
];

/// The values of the headers that have a few.
const VALUES: [(&str, &[&str]); 7] = [
    ("Accept", &MEDIA_TYPES),
    ("Accept-Encoding", &["br", "deflate", "gzip", "identity"]),
    ("Authorization", &["Basic ", "Bearer ", "Digest "]),
    (
        "Cache-Control",
        &["max-age=0", "no-cache", "no-store", "only-if-cached"],
    ),
    ("Connection", &["close", "keep-alive"]),
    ("Content-Encoding", &["br", "deflate", "gzip"]),
    ("Content-Type", &MEDIA_TYPES),
];

/// The values that are made up when a request is sent, as [`super::Fill`] knows them.
const MADE_UP: [&str; 10] = [
    "$isoTimestamp",
    "$random.alphabetic(10)",
    "$random.alphanumeric(10)",
    "$random.email",
    "$random.hexadecimal(10)",
    "$random.integer(0, 100)",
    "$random.uuid",
    "$randomInt",
    "$timestamp",
    "$uuid",
];

/// The comments that change how a request is sent, with what stands after them.
const TAGS: [&str; 5] = [
    "connection-timeout ",
    "name ",
    "no-log",
    "no-redirect",
    "timeout ",
];

/// What may stand at a byte of the text. `variables`: the names of the environments.
pub fn offers(
    text: &str,
    file: &HttpFile,
    at: usize,
    variables: &BTreeSet<String>,
) -> Option<Offers> {
    let line_start = text[..at].rfind('\n').map_or(0, |at| at + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |end| at + end);
    let (typed, rest) = (&text[line_start..at], &text[at..line_end]);
    let place = Place { at, rest };
    if let Some(open) = typed.rfind("{{")
        && !typed[open..].contains("}}")
    {
        let name = typed[open + 2..].trim_start();
        return place.variables(name, file, variables);
    }
    let comment = typed.trim_start();
    if let Some(comment) = comment
        .strip_prefix("//")
        .or_else(|| comment.strip_prefix('#'))
    {
        let tag = comment.trim_start().strip_prefix('@')?;
        let tags = TAGS.map(|tag| (tag.trim().to_owned(), tag.to_owned()));
        return place.of(tag, tags, SymbolKind::Keyword, is_of_a_name);
    }
    let request = file.at(at);
    let first = request.map(first_line_of);
    match (request, first) {
        (Some(request), Some(first)) if first < line_start => {
            // An empty line ends the headers.
            let above = &text[first..line_start];
            if above.lines().any(|line| line.trim().is_empty()) {
                return None;
            }
            match typed.split_once(':') {
                None => place.headers(typed, request),
                Some((name, value)) => place.values(name.trim(), value),
            }
        }
        // The line of the request, or a line over it that says nothing yet.
        _ => match typed.trim_start().split_once([' ', '\t']) {
            None if typed.trim_start().contains(['/', ':', '.']) => {
                place.addresses(typed.trim_start(), file)
            }
            None => {
                let methods = METHODS.map(|method| (method.to_owned(), format!("{method} ")));
                place.of(
                    typed.trim_start(),
                    methods,
                    SymbolKind::Keyword,
                    is_of_a_name,
                )
            }
            Some((_, address)) => place.addresses(address.trim_start(), file),
        },
    }
}

/// Where the method or the address begins.
fn first_line_of(request: &Request) -> usize {
    match request.method.text.is_empty() {
        true => request.address.range.start,
        false => request.method.range.start,
    }
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '-' | '_' | '$' | '.')
}

/// The caret, with what stands after it in its line.
struct Place<'a> {
    at: usize,
    rest: &'a str,
}

impl Place<'_> {
    /// The offers that begin with what is typed up to its last word. `offered`: what a person reads and what goes in.
    fn of(
        &self,
        typed: &str,
        offered: impl IntoIterator<Item = (String, String)>,
        kind: SymbolKind,
        is_inside: fn(char) -> bool,
    ) -> Option<Offers> {
        let is_of_a_word = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
        let cut = typed.rfind(|letter| !is_of_a_word(letter));
        // After the letter itself, which may be longer than a byte.
        let cut = cut.map_or(0, |at| {
            at + typed[at..].chars().next().map_or(0, char::len_utf8)
        });
        let before = &typed[..cut];
        let offers = offered.into_iter().filter_map(|(label, text)| {
            let begins = text.get(..cut)?.eq_ignore_ascii_case(before);
            let text = text[cut..].to_owned();
            (begins && !text.is_empty()).then(|| Offer {
                detail: None,
                kind,
                name: label.get(cut..).unwrap_or_default().to_owned(),
                text,
                label,
            })
        });
        let offers: Vec<Offer> = offers.collect();
        let after = self.rest.find(|letter| !is_inside(letter));
        (!offers.is_empty()).then(|| Offers {
            start: self.at - (typed.len() - cut),
            end: self.at + after.unwrap_or(self.rest.len()),
            offers,
        })
    }

    fn variables(&self, typed: &str, file: &HttpFile, known: &BTreeSet<String>) -> Option<Offers> {
        let own: BTreeSet<&str> = file
            .variables
            .iter()
            .map(|it| it.name.text.as_str())
            .collect();
        let shared = known.iter().map(String::as_str);
        let shared = shared.filter(|name| !own.contains(name));
        let names = own.iter().copied().chain(shared).chain(MADE_UP);
        let after = self.rest.trim_start_matches(is_of_a_name).trim_start();
        let end = if after.starts_with("}}") { "" } else { "}}" };
        let names = names.map(|name| (name.to_owned(), format!("{name}{end}")));
        let mut offers = self.of(typed, names, SymbolKind::Variable, is_of_a_name)?;
        for offer in &mut offers.offers {
            // The last one of a name counts, as when it is sent.
            let field = file
                .variables
                .iter()
                .rfind(|it| it.name.text == offer.label);
            offer.detail = field.map(|field| field.value.text.clone());
        }
        Some(offers)
    }

    fn headers(&self, typed: &str, request: &Request) -> Option<Offers> {
        let has_value = self.rest.trim_start_matches(is_of_a_name).starts_with(':');
        let is_there = |name: &str| {
            let mut headers = request.headers.iter();
            headers.any(|header| {
                let is_here =
                    header.name.range.contains(&self.at) || header.name.range.end == self.at;
                !is_here && header.name.text.eq_ignore_ascii_case(name)
            })
        };
        let names = HEADERS.into_iter().filter(|name| !is_there(name));
        let names = names.map(|name| {
            let text = match has_value {
                true => name.to_owned(),
                false => format!("{name}: "),
            };
            (name.to_owned(), text)
        });
        self.of(
            typed.trim_start(),
            names,
            SymbolKind::Property,
            is_of_a_name,
        )
    }

    fn values(&self, name: &str, typed: &str) -> Option<Offers> {
        let mut known = VALUES.iter();
        let (_, values) = known.find(|(header, _)| header.eq_ignore_ascii_case(name))?;
        // `text/html, application/json`: the last one.
        let typed = typed.rsplit(',').next().unwrap_or(typed).trim_start();
        let values = values.iter();
        let values = values.map(|value| (value.trim().to_owned(), (*value).to_owned()));
        self.of(typed, values, SymbolKind::Constant, |letter| {
            !matches!(letter, ',' | ';' | ' ')
        })
    }

    /// The addresses of the other requests, and the beginnings of any.
    fn addresses(&self, typed: &str, file: &HttpFile) -> Option<Offers> {
        if typed.contains([' ', '\t']) {
            return None;
        }
        let others = file.requests.iter().filter(|request| {
            let own = &request.address.range;
            !(own.start <= self.at && self.at <= own.end)
        });
        let others = others.map(|request| request.address.text.clone());
        let known: BTreeSet<String> = others.filter(|address| !address.is_empty()).collect();
        let beginnings = ["http://", "https://"].map(str::to_owned).into_iter();
        let all = known.into_iter().chain(beginnings);
        let all = all.map(|address| (address.clone(), address));
        self.of(typed, all, SymbolKind::Text, |letter| {
            !letter.is_whitespace()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{super::parse, *};

    /// The texts that are offered at `|`, and what stands there from the start of the name to its end.
    fn at(marked: &str, variables: &[&str]) -> Option<(Vec<String>, String)> {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let variables = variables.iter().map(|name| (*name).to_owned()).collect();
        let found = offers(&text, &parse(&text), at, &variables)?;
        let texts = found.offers.iter().map(|offer| offer.text.clone());
        Some((texts.collect(), text[found.start..found.end].to_owned()))
    }

    fn starting(marked: &str, typed: &str) -> Vec<String> {
        let (texts, _) = at(marked, &[]).unwrap();
        texts
            .into_iter()
            .filter(|text| text.starts_with(typed))
            .collect()
    }

    /// R27, RN-96: a method where a request begins, also after `###` and over the first request; then the addresses of the
    /// other requests, and after a part of one only the rest of it.
    #[test]
    fn r27_rn96_the_methods_and_the_addresses() {
        assert_eq!(starting("P|", "P"), ["POST ", "PUT ", "PATCH "]);
        assert_eq!(starting("GET http://a\n\n### two\nD|", "D"), ["DELETE "]);
        assert_eq!(starting("@a = 1\nT|", "T"), ["TRACE "]);
        let two = "GET {{host}}/items\n\n###\nPOST {{host}}/users\n\n###\n";
        let address = |typed: &str| at(&format!("{two}{typed}"), &[]).unwrap().0;
        let whole = ["{{host}}/items", "{{host}}/users", "http://", "https://"];
        assert_eq!(address("PUT |"), whole);
        assert_eq!(address("PUT {{host}}/i|"), ["items", "users"]);
        assert_eq!(address("{{host}}/|"), ["items", "users"]);
        assert_eq!(at(&format!("{two}PUT http://a HTTP/1.1 |"), &[]), None);
        // The address of the request itself is no news.
        assert_eq!(at("GET http://a/b|", &[]), None);
    }

    /// R27, RN-96: a header by any part of its name, without the ones that are there; the values of the ones that have a
    /// few. A header with a value keeps it.
    #[test]
    fn r27_rn96_the_headers_and_their_values() {
        assert_eq!(starting("GET a\nCont|", "Content-T"), ["Content-Type: "]);
        let (texts, _) = at("GET a\ncontent-|", &[]).unwrap();
        let rests = [
            "Disposition: ",
            "Encoding: ",
            "Language: ",
            "Length: ",
            "Type: ",
        ];
        assert_eq!(texts, rests);
        let there = "GET a\nAccept: b\nA|";
        assert!(!at(there, &[]).unwrap().0.contains(&"Accept: ".to_owned()));
        let (texts, old) = at("GET a\nAcc|ept: text/html\n", &[]).unwrap();
        assert!(texts.contains(&"Accept".to_owned()), "{texts:?}");
        assert_eq!(old, "Accept");

        let json = at("GET a\nContent-Type: application/|xml; q=1", &[]).unwrap();
        assert!(json.0.contains(&"json".to_owned()), "{json:?}");
        assert_eq!(json.1, "xml");
        let second = at("GET a\naccept: text/html, te|", &[]).unwrap();
        assert!(second.0.contains(&"text/plain".to_owned()), "{second:?}");
        assert_eq!(
            starting("GET a\nAuthorization: |", "B"),
            ["Basic ", "Bearer "]
        );
        assert_eq!(at("GET a\nX-Own: |", &[]), None);
    }

    /// R27, RN-96, RN-98: the variables of the file, of the environments and the ones that are made up; the brackets are
    /// closed once.
    #[test]
    fn r27_rn98_the_variables() {
        let text = "@id = 5\n@host = a\nGET http://{{|";
        let (texts, _) = at(text, &["host", "key", "user.name"]).unwrap();
        assert_eq!(texts[..4], ["host}}", "id}}", "key}}", "user.name}}"]);
        assert!(texts.contains(&"$uuid}}".to_owned()));
        let (texts, old) = at("GET http://{{ us|e }}/", &["user"]).unwrap();
        assert_eq!((texts[0].as_str(), old.as_str()), ("user", "use"));
        let (texts, _) = at("GET http://{{user.|", &["user.name", "user.id", "key"]).unwrap();
        assert_eq!(texts, ["id}}", "name}}"]);
        let file = parse("@id = 5\n");
        let found = offers("@id = 5\n{{", &file, 10, &BTreeSet::new()).unwrap();
        assert_eq!(found.offers[0].detail.as_deref(), Some("5"));
        // Also in a body, where nothing else is offered.
        assert!(at("POST a\n\n{\"a\": \"{{|\"}", &[]).is_some());
        assert_eq!(at("POST a\n\nAcc|", &[]), None);
    }

    /// R27, RN-96: what a comment says about its request; any other comment is a text.
    #[test]
    fn r27_rn96_the_comments_of_a_request() {
        assert_eq!(starting("# @no-|\nGET a", ""), ["log", "redirect"]);
        assert_eq!(starting("// @t|", "t"), ["timeout "]);
        assert_eq!(at("# Acc|", &[]), None);
    }

    /// R27, RN-98: every value that is offered as made up is one that a request is filled with.
    #[test]
    fn r27_rn98_what_is_offered_is_known() {
        let none = std::collections::BTreeMap::new();
        let mut fill = super::super::Fill {
            file: &[],
            environment: &none,
            chance: super::super::Chance::default(),
        };
        for name in MADE_UP {
            let filled = fill.fill(&format!("{{{{{name}}}}}"));
            assert!(filled.unknown.is_empty(), "{name}");
        }
    }
}
