//! The numbers of tasks and the addresses in the message of a commit as links (G13, GT-201, docs/decisions/0197). A
//! pattern of the setting `git.issue-links` is a regular expression and, after ` ;; `, the address it opens, where `$0`
//! is the whole number and `$1` … `$9` the groups:
//!
//! ```toml
//! [git]
//! issue-links = ['[A-Z]+-\d+ ;; https://jira.example.com/browse/$0']
//! ```

use std::{
    ops::Range,
    sync::{Arc, LazyLock},
};

use regex::{Captures, Regex, RegexBuilder};
use webcyclone_plugin_api::{
    diagnostics::Severity,
    manifest::Contribution,
    notifications::Notification,
    settings::Setting,
    values::{Value, ValueKind},
};

use crate::{Git, operations::Told};

pub const SETTING: &str = "git.issue-links";
/// A pattern of the setting that cannot be used.
pub const WRONG: &str = "git.wrong-issue-link";
/// The system did not take an address.
pub const NOT_OPENED: &str = "git.link-not-opened";

/// What stands between a pattern and its address.
const ADDRESS: &str = ";;";
/// More patterns are not looked for: each of them is tried on each row in sight.
const MOST: usize = 20;
/// What the size of a compiled expression may be: a person may write anything.
const SIZE: usize = 1 << 20;

/// An address as it stands in a text; what ends the sentence around it is cut off later.
static WEB: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"(?i)\bhttps?://[^\s<>"'`]+"#).ok());

pub(crate) fn contributions() -> Vec<Contribution> {
    vec![
        Setting {
            key: SETTING.into(),
            kind: ValueKind::Texts,
            default: Value::Texts(Vec::new()),
            description_key: "settings.issue-links".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        notification(WRONG, "outcomes.wrong-issue-link"),
        notification(NOT_OPENED, "outcomes.link-not-opened"),
    ]
}

fn notification(id: &str, text_key: &str) -> Contribution {
    Notification {
        id: id.into(),
        severity: Severity::Warning,
        text_key: text_key.into(),
        actions: Vec::new(),
    }
    .into()
}

impl Git {
    /// The patterns as the setting has them now.
    pub(crate) fn issues(&self) -> Arc<Issues> {
        let written = match self.host.settings.get(SETTING.into()) {
            Ok(Value::Texts(written)) => written,
            _ => Vec::new(),
        };
        self.log.issues(written)
    }

    /// The person changed the setting: the log has the new links, and what cannot be used is said.
    pub(crate) fn issues_changed(&self) {
        self.log.draw_again();
        if let Some(pattern) = self.issues().wrong().first() {
            self.tell(Told::new(WRONG).with("pattern", pattern.as_str()));
        }
    }
}

#[derive(Clone, Debug)]
struct Pattern {
    expression: Regex,
    address: String,
}

impl Pattern {
    /// `None`: no regular expression, or no address of the web after it.
    fn of(written: &str) -> Option<Self> {
        let (expression, address) = written.rsplit_once(ADDRESS)?;
        let (expression, address) = (expression.trim(), address.trim());
        let is_of_the_web = ["https://", "http://"]
            .iter()
            .any(|scheme| address.len() > scheme.len() && address.starts_with(scheme));
        if expression.is_empty() || !is_of_the_web || address.contains(char::is_whitespace) {
            return None;
        }
        let expression = RegexBuilder::new(expression)
            .size_limit(SIZE)
            .dfa_size_limit(SIZE)
            .build()
            .ok()?;
        Some(Self {
            expression,
            address: address.to_owned(),
        })
    }

    /// The address of what was found.
    fn address_of(&self, found: &Captures<'_>) -> String {
        let mut address = String::with_capacity(self.address.len());
        let mut rest = self.address.as_str();
        while let Some(at) = rest.find('$') {
            address.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            match rest.chars().next().and_then(|digit| digit.to_digit(10)) {
                Some(group) => {
                    let group = found.get(group as usize);
                    write_part(&mut address, group.map_or("", |group| group.as_str()));
                    rest = &rest[1..];
                }
                None => address.push('$'),
            }
        }
        address.push_str(rest);
        address
    }
}

/// A part of a message in an address: what would end the path there, or begin a query, is written by its bytes.
fn write_part(address: &mut String, part: &str) {
    for byte in part.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => address.push(byte.into()),
            b'-' | b'.' | b'_' | b'~' | b'/' | b':' | b'@' => address.push(byte.into()),
            _ => address.push_str(&format!("%{byte:02X}")),
        }
    }
}

/// The patterns of the setting.
#[derive(Clone, Debug, Default)]
pub struct Issues {
    patterns: Vec<Pattern>,
    /// The ones that cannot be used, as the person wrote them.
    wrong: Vec<String>,
}

impl Issues {
    pub fn of(written: &[String]) -> Self {
        let mut issues = Self::default();
        let written = written.iter().filter(|written| !written.trim().is_empty());
        for written in written.take(MOST) {
            match Pattern::of(written) {
                Some(pattern) => issues.patterns.push(pattern),
                None => issues.wrong.push(written.clone()),
            }
        }
        issues
    }

    pub fn wrong(&self) -> &[String] {
        &self.wrong
    }

    /// The parts of a text that open something, from its start, and what they open. An address of the web wins over a
    /// number in it, an earlier pattern over a later one.
    pub fn links(&self, text: &str) -> Vec<(Range<usize>, String)> {
        let mut links: Vec<(Range<usize>, String)> = Vec::new();
        for found in WEB.iter().flat_map(|web| web.find_iter(text)) {
            let address = without_the_end(found.as_str());
            let range = found.start()..found.start() + address.len();
            links.push((range, address.to_owned()));
        }
        for pattern in &self.patterns {
            for found in pattern.expression.captures_iter(text) {
                let Some(range) = found.get(0).map(|whole| whole.range()) else {
                    continue;
                };
                let is_free = |(taken, _): &(Range<usize>, String)| {
                    range.end <= taken.start || taken.end <= range.start
                };
                if !range.is_empty() && links.iter().all(is_free) {
                    links.push((range, pattern.address_of(&found)));
                }
            }
        }
        links.sort_by_key(|(range, _)| range.start);
        links
    }
}

/// An address without the signs that end the sentence it stands in, and without a bracket that was opened before it.
fn without_the_end(address: &str) -> &str {
    let mut address = address;
    loop {
        let cut = address.trim_end_matches(['.', ',', ';', ':', '!', '?']);
        let count = |sign: char| cut.matches(sign).count();
        let is_opened_before = [('(', ')'), ('[', ']'), ('{', '}')]
            .iter()
            .any(|(open, close)| cut.ends_with(*close) && count(*close) > count(*open));
        let cut = match is_opened_before {
            true => &cut[..cut.len() - 1],
            false => cut,
        };
        if cut.len() == address.len() {
            return address;
        }
        address = cut;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(written: &[&str], text: &str) -> Vec<String> {
        let written: Vec<String> = written.iter().map(|it| (*it).to_owned()).collect();
        let issues = Issues::of(&written);
        assert!(issues.wrong().is_empty(), "{issues:?}");
        let links = issues.links(text).into_iter();
        links
            .map(|(range, address)| format!("{} -> {address}", &text[range]))
            .collect()
    }

    const JIRA: &str = r"[A-Z]+-\d+ ;; https://jira.example.com/browse/$0";

    /// G13, GT-201: a number of a task opens the address of its pattern.
    #[test]
    fn g13_gt201_the_numbers_of_tasks_are_links() {
        let text = "PAY-12: правка (see PAY-7), pay-1";
        let found = [
            "PAY-12 -> https://jira.example.com/browse/PAY-12",
            "PAY-7 -> https://jira.example.com/browse/PAY-7",
        ];
        assert_eq!(links(&[JIRA], text), found);
        assert!(links(&[], text).is_empty(), "no pattern of its own");
        // The groups, and a dollar that is none.
        let groups = r"(\w+)#(\d+)(x)? ;; http://host/$1/$2$3?cost=$&all=$0";
        assert_eq!(
            links(&[groups], "web#5"),
            ["web#5 -> http://host/web/5?cost=$&all=web%235"]
        );
        // The first pattern wins where two of them meet.
        let digits = r"\d+ ;; https://other/$0";
        assert_eq!(
            links(&[JIRA, digits], "PAY-12 and 34"),
            [
                "PAY-12 -> https://jira.example.com/browse/PAY-12",
                "34 -> https://other/34"
            ]
        );
        assert!(links(&[r"x* ;; https://other/$0"], "abc").is_empty());
    }

    /// G13: what a message puts into an address is a part of its path and nothing else.
    #[test]
    fn g13_a_message_adds_no_query_to_an_address() {
        assert_eq!(
            links(&[r"\[(.+)\] ;; https://host/$1"], "[a b?c&d#e%/ж]"),
            ["[a b?c&d#e%/ж] -> https://host/a%20b%3Fc%26d%23e%25/%D0%B6"]
        );
    }

    /// G13: an address in a message is a link without a setting, whole, and without the end of its sentence.
    #[test]
    fn g13_the_addresses_in_a_message_are_links() {
        let at = |text: &str| links(&[JIRA], text);
        assert_eq!(
            at("See https://jira.example.com/browse/PAY-7?a=1#top."),
            ["https://jira.example.com/browse/PAY-7?a=1#top -> \
                 https://jira.example.com/browse/PAY-7?a=1#top"]
        );
        assert_eq!(
            at("(http://a.b/c_(d)),"),
            ["http://a.b/c_(d) -> http://a.b/c_(d)"]
        );
        assert_eq!(at("[HTTPS://A.b/]!"), ["HTTPS://A.b/ -> HTTPS://A.b/"]);
        assert!(at("ftp://a.b/c and xhttp://a.b").is_empty());
    }

    /// G13: a pattern without an expression, with a wrong one, or without an address of the web is told, not used.
    #[test]
    fn g13_the_patterns_that_cannot_be_used() {
        let wrong = [
            "[A-Z]+",
            "[A-Z ;; https://host/$0",
            ";; https://host/$0",
            "a ;; file:///etc/passwd",
            "a ;; javascript:alert(1)",
            "a ;; https://",
            "a ;; https://host/a b",
        ];
        let mut written = wrong.map(str::to_owned).to_vec();
        written.push("  ".into());
        written.push(JIRA.into());
        let issues = Issues::of(&written);
        assert_eq!(issues.wrong(), wrong);
        assert_eq!(issues.links("A-1").len(), 1);
        let many = vec![JIRA.to_owned(); MOST + 5];
        assert_eq!(Issues::of(&many).patterns.len(), MOST);
    }
}
