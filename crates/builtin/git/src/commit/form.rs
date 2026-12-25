//! The form of a message (G39, GT-43, docs/decisions/0196): how long its subject and the lines of its body are, and the
//! empty line between them. The window says what is wrong under the field and commits all the same;
//! `git.reformat-message` puts right what can be.

use webcyclone_plugin_api::{
    manifest::Contribution,
    settings::Setting,
    texts::Message,
    values::{Value, ValueKind},
};

use super::Commit;
use crate::Git;

pub const REFORMAT: &str = "git.reformat-message";
/// How many characters the subject and a line of the body have at most; 0, any number.
pub const SUBJECT: &str = "git.subject-limit";
pub const BODY: &str = "git.body-limit";
const USUAL: usize = 72;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub subject: usize,
    pub body: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            subject: USUAL,
            body: USUAL,
        }
    }
}

pub(crate) fn settings() -> Vec<Contribution> {
    let number = |key: &str, description_key: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind: ValueKind::Integer,
            default: Value::Integer(USUAL as i64),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    vec![
        number(SUBJECT, "settings.subject-limit"),
        number(BODY, "settings.body-limit"),
    ]
}

/// What is not right in a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remark {
    LongSubject {
        length: usize,
        limit: usize,
    },
    /// The body begins in the line after the subject: git takes both for the subject.
    NoEmptyLine,
    /// How many lines of the body are too long, and the first of them, from one.
    LongLines {
        count: usize,
        first: usize,
        limit: usize,
    },
}

impl Remark {
    /// Whether [`reformatted`] puts it right.
    pub fn is_of_the_form(self) -> bool {
        !matches!(self, Self::LongSubject { .. })
    }

    pub fn message(self) -> Message {
        match self {
            Self::LongSubject { length, limit } => Message::new("commit.remarks.long-subject")
                .with("length", length.to_string())
                .with("limit", limit.to_string()),
            Self::NoEmptyLine => Message::new("commit.remarks.no-empty-line"),
            Self::LongLines {
                count: 1,
                first,
                limit,
            } => Message::new("commit.remarks.long-line")
                .with("line", first.to_string())
                .with("limit", limit.to_string()),
            Self::LongLines {
                count,
                first,
                limit,
            } => Message::new("commit.remarks.long-lines")
                .with("count", count.to_string())
                .with("line", first.to_string())
                .with("limit", limit.to_string()),
        }
    }
}

fn is_too_long(line: &str, limit: usize) -> bool {
    limit > 0 && line.trim_end().chars().count() > limit
}

/// Whether a line of the body can be made shorter: not a hint, nor a word without a space, such as an address, nor code
/// set off by its indentation.
fn can_wrap(line: &str, limit: usize) -> bool {
    let is_code = line.starts_with("    ") || line.starts_with('\t');
    is_too_long(line, limit) && !line.starts_with('#') && !is_code && wrapped(line, limit).len() > 1
}

/// Where the subject is and what comes after it.
fn parts(message: &str) -> Option<(usize, Vec<&str>)> {
    let lines: Vec<&str> = message.lines().collect();
    let subject = lines.iter().position(|line| !line.trim().is_empty())?;
    Some((subject, lines))
}

pub fn remarks(message: &str, limits: Limits) -> Vec<Remark> {
    let Some((subject, lines)) = parts(message) else {
        return Vec::new();
    };
    let mut remarks = Vec::new();
    if is_too_long(lines[subject], limits.subject) {
        remarks.push(Remark::LongSubject {
            length: lines[subject].trim_end().chars().count(),
            limit: limits.subject,
        });
    }
    let after = lines.get(subject + 1);
    if after.is_some_and(|line| !line.trim().is_empty() && !line.starts_with('#')) {
        remarks.push(Remark::NoEmptyLine);
    }
    let body = lines.iter().enumerate().skip(subject + 1);
    let mut long = body.filter(|(_, line)| can_wrap(line, limits.body));
    if let Some((first, _)) = long.next() {
        remarks.push(Remark::LongLines {
            count: 1 + long.count(),
            first: first + 1,
            limit: limits.body,
        });
    }
    remarks
}

/// A line cut at its spaces; what goes on is under the text of an item of a list.
fn wrapped(line: &str, limit: usize) -> Vec<String> {
    let line = line.trim_end();
    let own = line.len() - line.trim_start().len();
    let is_item = ["- ", "* ", "+ "]
        .iter()
        .any(|sign| line[own..].starts_with(sign));
    let indent = " ".repeat(own + if is_item { 2 } else { 0 });
    let mut lines: Vec<String> = Vec::new();
    let mut now = line[..own].to_owned();
    // A line has a word before it is cut; the sign of an item is none.
    let mut has_a_word = false;
    for (index, word) in line[own..].split(' ').enumerate() {
        let is_sign = index == 0 && is_item;
        let length = now.chars().count() + 1 + word.chars().count();
        if has_a_word && length > limit {
            lines.push(std::mem::replace(&mut now, indent.clone()));
        } else if index > 0 {
            now.push(' ');
        }
        now.push_str(word);
        has_a_word = !is_sign;
    }
    lines.push(now);
    lines
}

/// The message with an empty line after its subject and the long lines of its body cut at the spaces.
pub fn reformatted(message: &str, limits: Limits) -> String {
    let Some((subject, lines)) = parts(message) else {
        return message.to_owned();
    };
    let mut made: Vec<String> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let begins_the_body = index == subject + 1;
        if begins_the_body && !line.trim().is_empty() && !line.starts_with('#') {
            made.push(String::new());
        }
        match index > subject && can_wrap(line, limits.body) {
            true => made.extend(wrapped(line, limits.body)),
            false => made.push((*line).to_owned()),
        }
    }
    let mut made = made.join("\n");
    if message.ends_with('\n') {
        made.push('\n');
    }
    made
}

impl Git {
    pub(crate) fn limits(&self) -> Limits {
        let number = |key: &str| match self.host.settings.get(key.into()) {
            Ok(Value::Integer(number)) => usize::try_from(number).unwrap_or(0),
            _ => USUAL,
        };
        Limits {
            subject: number(SUBJECT),
            body: number(BODY),
        }
    }
}

impl Commit {
    /// Reformat Commit Message.
    pub fn reformat(&self, limits: Limits) {
        let message = self.lock().message.clone();
        let made = reformatted(&message, limits);
        if made != message {
            self.replace_message(made);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        subject: 10,
        body: 12,
    };

    /// G39, GT-43: what is said of a message: the length of its subject in characters, the line that has to be empty, the
    /// long lines of the body.
    #[test]
    fn g39_gt43_what_is_not_right_in_a_message() {
        let of = |message: &str| remarks(message, LIMITS);
        assert!(of("").is_empty());
        assert!(of("\n\nдесять бук  \n\nкороткая").is_empty());
        let long = Remark::LongSubject {
            length: 11,
            limit: 10,
        };
        assert_eq!(of("одиннадцать"), [long]);
        assert_eq!(of("short\nbody"), [Remark::NoEmptyLine]);
        assert!(of("short\n# a hint").is_empty());
        let lines = |count, first| Remark::LongLines {
            count,
            first,
            limit: 12,
        };
        assert_eq!(of("short\n\nfour words are here"), [lines(1, 3)]);
        let body = "one two three four\nfine\nfive six seven eight";
        assert_eq!(of(&format!("\nshort\n\n{body}")), [lines(2, 4)]);
        let kept = "https://example.org/long\n    code that is long\n# a hint that is long";
        assert!(of(&format!("short\n\n{kept}")).is_empty());
        let none = Limits {
            subject: 0,
            body: 0,
        };
        assert!(remarks(&format!("one two three four\n\n{body}"), none).is_empty());
    }

    /// G39, GT-43: the empty line comes, the long lines are cut at their spaces, an item of a list goes on under its text;
    /// the subject, addresses and code stay, and what is right is not changed.
    #[test]
    fn g39_gt43_a_message_is_reformatted() {
        let of = |message: &str| reformatted(message, LIMITS);
        assert_eq!(of("a long subject\nbody\n"), "a long subject\n\nbody\n");
        assert_eq!(
            of("short\n\none two three four five"),
            "short\n\none two\nthree four\nfive"
        );
        assert_eq!(
            of("short\n\n- one two three four\n  * five six seven"),
            "short\n\n- one two\n  three four\n  * five six\n    seven"
        );
        let kept = "short\n\nhttps://example.org/long\n    code that is long\n\nfine";
        assert_eq!(of(kept), kept);
        assert_eq!(
            of("short\n\n- https://example.org"),
            "short\n\n- https://example.org"
        );
        assert_eq!(of(" \n"), " \n");
        for message in ["short\n\none two three four five", "a\nb"] {
            let once = of(message);
            assert_eq!(of(&once), once);
            assert!(remarks(&once, LIMITS).is_empty());
        }
    }
}
