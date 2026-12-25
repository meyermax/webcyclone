//! What the shell of a tab says of its commands (U29, UI-151, docs/decisions/0190): the marks of OSC 133, which many
//! shells write — themselves, as fish does, or by the script that the terminal gives them ([`crate::integration`]).

use crate::limits::RawMark;

/// A mark in the output, at its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// A new prompt begins.
    Prompt,
    /// The prompt is drawn again, such as after another width of the window.
    PromptAgain,
    /// The prompt ends: from here on the person types.
    Input,
    /// The command begins to run and writes its output; the command, when the shell says it.
    Output(Option<String>),
}

/// What the script of the terminal says besides, and only it: the token of the tab, which no output knows, is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Own {
    /// The shell reads a line and has the key that asks for the completions ([`ASK`]).
    Reads,
    Completions(Completions),
}

/// The key that asks the script for the completions at the cursor: no keyboard has it.
pub const ASK: &[u8] = b"\x1b[7747~";

/// The answer of the shell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Completions {
    /// What is before the cursor, and the word at its end that a match replaces.
    pub line: String,
    pub word: String,
    pub matches: Vec<Match>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub kind: Kind,
    /// As it stands in the line, with the quotes that the shell needs.
    pub text: String,
    /// What the shell says of it, or nothing.
    pub about: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Command,
    File,
    Directory,
    /// An option, a branch and all the rest.
    Word,
    /// A whole line that was run before.
    Line,
}

impl Mark {
    pub fn read(mark: &RawMark) -> Option<Self> {
        if mark.is_own {
            return None;
        }
        let text = String::from_utf8_lossy(&mark.text);
        let mut fields = text.split(';');
        Some(match fields.next()? {
            "A" => Self::Prompt,
            "P" => Self::PromptAgain,
            "B" => Self::Input,
            "C" => {
                let command = fields.find_map(|field| field.strip_prefix("cmdline_url="));
                Self::Output(command.map(decoded))
            }
            _ => return None,
        })
    }
}

impl Own {
    pub fn read(mark: &RawMark, token: &str) -> Option<Self> {
        if !mark.is_own {
            return None;
        }
        let text = String::from_utf8_lossy(&mark.text);
        let mut fields = text.split(';');
        if fields.next() != Some(token) {
            return None;
        }
        match fields.next()? {
            "B" => Some(Self::Reads),
            "C" => {
                let (line, word) = (decoded(fields.next()?), decoded(fields.next()?));
                let matches = fields.filter_map(Match::read);
                Some(Self::Completions(Completions {
                    line,
                    word,
                    matches: matches.collect(),
                }))
            }
            _ => None,
        }
    }
}

impl Match {
    fn read(field: &str) -> Option<Self> {
        let mut parts = field.splitn(3, ',');
        let kind = match parts.next()? {
            "c" => Kind::Command,
            "f" => Kind::File,
            "d" => Kind::Directory,
            "h" => Kind::Line,
            _ => Kind::Word,
        };
        let text = decoded(parts.next()?);
        // It is typed into the shell as it is: a control character is a key there, such as Enter.
        let is_text = !text.is_empty() && !text.contains(char::is_control);
        is_text.then(|| Self {
            kind,
            text,
            about: decoded(parts.next().unwrap_or_default()).replace(char::is_control, " "),
        })
    }
}

/// A field with `%0A` in place of what may not be in a mark.
fn decoded(field: &str) -> String {
    let mut bytes = Vec::with_capacity(field.len());
    let mut rest = field.as_bytes();
    while let [first, after @ ..] = rest {
        let byte = after.get(..2).filter(|_| *first == b'%');
        let byte = byte.and_then(|digits| std::str::from_utf8(digits).ok());
        let byte = byte.and_then(|digits| u8::from_str_radix(digits, 16).ok());
        rest = match byte {
            Some(_) => &after[2..],
            None => after,
        };
        bytes.push(byte.unwrap_or(*first));
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U29, UI-151: the marks of a shell, and a command with what a mark may not have in it.
    #[test]
    fn u29_the_marks_of_a_shell() {
        let read = |text: &str| {
            Mark::read(&RawMark {
                at: 0,
                is_own: false,
                text: text.into(),
            })
        };
        let runs = |command: &str| Some(Mark::Output(Some(command.into())));
        for (text, mark) in [
            ("A", Some(Mark::Prompt)),
            ("A;click_events=1", Some(Mark::Prompt)),
            ("P;k=i", Some(Mark::PromptAgain)),
            ("B", Some(Mark::Input)),
            ("C", Some(Mark::Output(None))),
            (
                "C;cmdline_url=echo %22я%22%3B%0als",
                runs("echo \"я\";\nls"),
            ),
            ("C;aid=7;cmdline_url=100%", runs("100%")),
            ("C;cmdline_url=%zz%4", runs("%zz%4")),
            ("D;127", None),
            ("L", None),
            ("", None),
        ] {
            assert_eq!(read(text), mark, "{text}");
        }
        let own = RawMark {
            at: 0,
            is_own: true,
            text: b"A".to_vec(),
        };
        assert_eq!(Mark::read(&own), None);
    }

    /// U29, UI-150: the answer of the script, which counts with the token of the tab only, and what may be typed of it.
    #[test]
    fn u29_the_completions_of_the_shell() {
        let read = |text: &str, is_own| {
            let mark = RawMark {
                at: 0,
                is_own,
                text: text.into(),
            };
            Own::read(&mark, "key")
        };
        assert_eq!(read("key;B", true), Some(Own::Reads));
        for (text, is_own) in [
            ("other;B", true),
            ("key;B", false),
            ("key", true),
            ("key;C;l", true),
        ] {
            assert_eq!(read(text, is_own), None, "{text}");
        }
        let answer = "key;C;git %3B co;co;w,commit,record%2C changes;d,My\\ Docs/,;f,a.rs;c,cat,;h,git log,\
            ;w,bad%0Acommand,;w,,nothing;w,b,two%0Alines";
        let of = |kind, text: &str, about: &str| Match {
            kind,
            text: text.into(),
            about: about.into(),
        };
        let expected = Completions {
            line: "git ; co".into(),
            word: "co".into(),
            matches: vec![
                of(Kind::Word, "commit", "record, changes"),
                of(Kind::Directory, "My\\ Docs/", ""),
                of(Kind::File, "a.rs", ""),
                of(Kind::Command, "cat", ""),
                of(Kind::Line, "git log", ""),
                of(Kind::Word, "b", "two lines"),
            ],
        };
        assert_eq!(read(answer, true), Some(Own::Completions(expected)));
        // What is said of a match may have commas in it.
        let Some(Own::Completions(said)) = read("key;C;g;g;w,go,one, two,three", true) else {
            panic!("no completions");
        };
        assert_eq!(said.matches, [of(Kind::Word, "go", "one, two,three")]);
        let none = Completions::default();
        assert_eq!(read("key;C;;", true), Some(Own::Completions(none)));
    }
}
