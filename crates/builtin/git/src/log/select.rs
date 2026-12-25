//! What a person types into the filters of the log (G44, docs/decisions/0197): several branches, one that is left out, what
//! one has after another; several authors; several folders and files. The filter Branch keeps full names and ids with a
//! space between its parts, the other two keep a value a line: none of these is in a name of its kind.

use webcyclone_plugin_api::texts::Message;

use super::{ObjectId, References};
use crate::branch_tree::{HEAD, shown_name};

/// A part of the filter Branch: names of references, HEAD or ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    /// `main`: the commits it reaches.
    Take(&'a str),
    /// `-main`: without the ones it reaches.
    Leave(&'a str),
    /// `main..topic`: what the second one has and the first one has not.
    After { from: &'a str, to: &'a str },
    /// `main...topic`: what only one of the two has.
    Either { one: &'a str, other: &'a str },
}

impl<'a> Part<'a> {
    fn of(word: &'a str) -> Self {
        // A side that is not written is HEAD, as git reads it.
        let or_head = |name: &'a str| if name.is_empty() { HEAD } else { name };
        if let Some(name) = word.strip_prefix(['-', '^']) {
            Self::Leave(or_head(name))
        } else if let Some((one, other)) = word.split_once("...") {
            Self::Either {
                one: or_head(one),
                other: or_head(other),
            }
        } else if let Some((from, to)) = word.split_once("..") {
            Self::After {
                from: or_head(from),
                to: or_head(to),
            }
        } else {
            Self::Take(word)
        }
    }

    /// The same part with other names, as the filter keeps it; `None` when one of them has none.
    pub fn with(&self, mut name: impl FnMut(&str) -> Option<String>) -> Option<String> {
        Some(match self {
            Self::Take(it) => name(it)?,
            Self::Leave(it) => format!("-{}", name(it)?),
            Self::After { from, to } => format!("{}..{}", name(from)?, name(to)?),
            Self::Either { one, other } => format!("{}...{}", name(one)?, name(other)?),
        })
    }
}

/// The parts of the filter Branch as it is kept.
pub fn parts(filter: &str) -> impl Iterator<Item = Part<'_>> {
    filter
        .split(' ')
        .filter(|word| !word.is_empty())
        .map(Part::of)
}

/// The parts of what a person typed: with commas or spaces between them.
pub fn typed_parts(typed: &str) -> impl Iterator<Item = Part<'_>> {
    let words = typed.split(|sign: char| sign == ',' || sign.is_whitespace());
    words.filter(|word| !word.is_empty()).map(Part::of)
}

/// The filter leaves out what a branch reaches: it changes when that branch moves.
pub fn leaves_out(filter: &str) -> bool {
    parts(filter).any(|part| !matches!(part, Part::Take(_)))
}

/// The commits that the walk of the filter does not go into: `-main`, `main..topic`.
pub(super) fn left_out(filter: &str, refs: &References) -> Vec<ObjectId> {
    let names = parts(filter).filter_map(|part| match part {
        Part::Leave(name) | Part::After { from: name, .. } => Some(name),
        Part::Take(_) | Part::Either { .. } => None,
    });
    names.flat_map(|name| refs.commits_of(name)).collect()
}

/// The filter as a person reads and types it: `main, -topic, a..b`.
pub fn shown(filter: &str) -> String {
    let short = |name: &str| {
        let is_id = name.len() >= 40 && name.bytes().all(|byte| byte.is_ascii_hexdigit());
        let name = if is_id { &name[..8] } else { shown_name(name) };
        Some(name.to_owned())
    };
    let parts: Vec<String> = parts(filter).filter_map(|part| part.with(short)).collect();
    parts.join(", ")
}

/// The authors that a person typed with commas between them, by the names of `known`: a name without its case, else a part
/// of one name only; `me` is the one of the configuration.
pub fn authors(typed: &str, known: &[String], me: Option<&str>) -> Result<Vec<String>, Message> {
    let mut chosen: Vec<String> = Vec::new();
    for word in typed
        .split(',')
        .map(str::trim)
        .filter(|word| !word.is_empty())
    {
        let wanted = word.to_lowercase();
        let is_me = |_: &&str| wanted == "me";
        let whole = known.iter().find(|name| name.to_lowercase() == wanted);
        let name = match (whole, me.filter(is_me)) {
            (Some(name), _) => name.clone(),
            (None, Some(me)) => me.to_owned(),
            (None, None) => {
                let mut parts = known
                    .iter()
                    .filter(|it| it.to_lowercase().contains(&wanted));
                match (parts.next(), parts.next()) {
                    (Some(name), None) => name.clone(),
                    (Some(one), Some(other)) => {
                        let several = Message::new("log.filter.author-ambiguous");
                        let several = several.with("name", word).with("one", one.as_str());
                        return Err(several.with("other", other.as_str()));
                    }
                    (None, _) => {
                        return Err(Message::new("log.filter.author-unknown").with("name", word));
                    }
                }
            }
        };
        if !chosen.contains(&name) {
            chosen.push(name);
        }
    }
    Ok(chosen)
}

/// The folders and the files that a person typed with commas between them, from the root of the repository.
pub fn paths(typed: &str) -> Vec<String> {
    let mut chosen: Vec<String> = Vec::new();
    for path in typed.split(',').map(str::trim) {
        let path = path.trim_start_matches("./").trim_matches('/');
        if !path.is_empty() && !chosen.iter().any(|it| it == path) {
            chosen.push(path.to_owned());
        }
    }
    chosen
}

/// Several values of a filter as it keeps them; `None` for none.
pub fn kept(values: &[String]) -> Option<String> {
    (!values.is_empty()).then(|| values.join("\n"))
}

/// The values of a filter that keeps several.
pub fn values(filter: &str) -> impl Iterator<Item = &str> {
    filter.split('\n')
}

/// The same as a person reads and types them.
pub fn shown_values(filter: &str) -> String {
    filter.replace('\n', ", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G44, GT-75: branches with commas or spaces between them, one that is left out, what one has after another; a side
    /// that is not written is HEAD.
    #[test]
    fn g44_gt75_the_parts_of_the_branches() {
        use Part::{After, Either, Leave, Take};
        let typed = " main, -topic ^old  a..b ..c d.. e...f,";
        let expected = [
            Take("main"),
            Leave("topic"),
            Leave("old"),
            After { from: "a", to: "b" },
            After {
                from: "HEAD",
                to: "c",
            },
            After {
                from: "d",
                to: "HEAD",
            },
            Either {
                one: "e",
                other: "f",
            },
        ];
        assert_eq!(typed_parts(typed).collect::<Vec<_>>(), expected);
        // Kept: a comma may be in the name of a branch.
        let kept: Vec<_> = parts("refs/heads/a,b -refs/heads/c").collect();
        assert_eq!(kept, [Take("refs/heads/a,b"), Leave("refs/heads/c")]);
        let full = |name: &str| (name != "gone").then(|| format!("refs/heads/{name}"));
        let with: Vec<_> = expected[..4].iter().map(|part| part.with(full)).collect();
        let names = [
            "refs/heads/main",
            "-refs/heads/topic",
            "-refs/heads/old",
            "refs/heads/a..refs/heads/b",
        ];
        assert_eq!(with, names.map(|it| Some(it.to_owned())));
        assert_eq!(
            After {
                from: "a",
                to: "gone"
            }
            .with(full),
            None
        );
        assert!(leaves_out("a -b") && leaves_out("a..b") && leaves_out("a...b"));
        assert!(!leaves_out("refs/heads/a refs/heads/b"));
    }

    /// G44, GT-75: the filter is shown as it may be typed again.
    #[test]
    fn g44_the_branches_are_shown_by_their_short_names() {
        let id = "0123456789".repeat(4);
        let filter = format!("refs/heads/main -refs/remotes/origin/x refs/tags/v1..{id} HEAD");
        assert_eq!(shown(&filter), "main, -origin/x, v1..01234567, HEAD");
        assert_eq!(shown("refs/heads/a...refs/heads/b"), "a...b");
    }

    /// G44, GT-76: an author is found by the name in any case, or by a part of it that nobody else has.
    #[test]
    fn g44_gt76_the_authors_that_were_typed() {
        let known = ["Анна Петрова", "Анна Иванова", "Boris", "Boris Black"].map(str::to_owned);
        let found = |typed: &str| {
            let found = authors(typed, &known, Some("Boris"));
            found.map_err(|error| error.key)
        };
        let names = |names: &[&str]| Ok(names.iter().map(|it| (*it).to_owned()).collect());
        assert_eq!(
            found("анна петрова, black"),
            names(&["Анна Петрова", "Boris Black"])
        );
        assert_eq!(found("boris"), names(&["Boris"]), "the whole name first");
        assert_eq!(found("me, Boris,, ива"), names(&["Boris", "Анна Иванова"]));
        assert_eq!(found(" , "), names(&[]));
        assert_eq!(found("Анна"), Err("log.filter.author-ambiguous".into()));
        assert_eq!(found("Clara"), Err("log.filter.author-unknown".into()));
        assert!(authors("me", &known, None).is_err());
    }

    /// G44, GT-76: folders and files with commas between them; twice the same is one.
    #[test]
    fn g44_gt76_the_paths_that_were_typed() {
        assert_eq!(
            paths(" ./src/, /docs/a b.md,src,, "),
            ["src", "docs/a b.md"]
        );
        assert_eq!(kept(&paths("a, b")).as_deref(), Some("a\nb"));
        assert_eq!(kept(&paths(" / ")), None);
        assert_eq!(values("a\nb").collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(shown_values("a\nb"), "a, b");
    }
}
