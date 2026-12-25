//! What is wrong in a Dockerfile: what `docker build` refuses, and what it takes and does otherwise than it looks.

use std::{collections::BTreeMap, ops::Range};

use super::{Dockerfile, Instruction};

/// The instructions that there are.
pub(super) const NAMES: [&str; 18] = [
    "FROM",
    "RUN",
    "CMD",
    "LABEL",
    "EXPOSE",
    "ENV",
    "ADD",
    "COPY",
    "ENTRYPOINT",
    "VOLUME",
    "USER",
    "WORKDIR",
    "ARG",
    "ONBUILD",
    "STOPSIGNAL",
    "HEALTHCHECK",
    "SHELL",
    "MAINTAINER",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// There is no such instruction.
    Unknown(String),
    /// Something stands before the first `FROM`, where only `ARG` may.
    BeforeFrom,
    /// The instruction says nothing.
    Empty(String),
    /// Of several in a stage only the last one counts.
    NotTheLast(String),
    /// `['npm', 'start']` is a line for the shell: the list needs double quotes.
    SingleQuotes,
    /// Two stages have this name.
    SameName(String),
    /// `--from=2` names a stage that does not come before this one.
    NoSuchStage(String),
    /// No port, or none that there is.
    Port(String),
    /// `WORKDIR app` where no whole path came before it.
    RelativeDirectory,
    /// `MAINTAINER` is given up for a label.
    Maintainer,
}

impl Wrong {
    /// Whether `docker build` stops at it.
    pub fn is_an_error(&self) -> bool {
        matches!(
            self,
            Self::Unknown(_)
                | Self::BeforeFrom
                | Self::Empty(_)
                | Self::NoSuchStage(_)
                | Self::Port(_)
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub range: Range<usize>,
    pub wrong: Wrong,
}

pub fn check(text: &str, file: &Dockerfile) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut say = |range: &Range<usize>, wrong| {
        problems.push(Problem {
            range: range.clone(),
            wrong,
        });
    };
    // By the stage and the name: the one before.
    let mut single: BTreeMap<(Option<usize>, &str), &Instruction> = BTreeMap::new();
    let mut stages: Vec<String> = Vec::new();
    let mut has_a_directory = None;
    let mut is_said = false;
    for instruction in &file.instructions {
        let name = instruction.name.as_str();
        if !NAMES.contains(&name) {
            say(
                &instruction.keyword,
                Wrong::Unknown(text[instruction.keyword.clone()].to_owned()),
            );
            continue;
        }
        if instruction.stage.is_none() && name != "ARG" && !is_said {
            is_said = true;
            say(&instruction.keyword, Wrong::BeforeFrom);
        }
        if instruction.words.is_empty() {
            say(&instruction.keyword, Wrong::Empty(name.to_owned()));
            continue;
        }
        match name {
            "FROM" => {
                let stage = instruction.stage.and_then(|stage| file.stages.get(stage));
                if let Some(range) = stage.and_then(|stage| stage.name.as_ref()) {
                    let own = text[range.clone()].to_lowercase();
                    if stages.contains(&own) {
                        say(range, Wrong::SameName(text[range.clone()].to_owned()));
                    }
                    stages.push(own);
                }
            }
            "CMD" | "ENTRYPOINT" | "HEALTHCHECK" => {
                if let Some(before) = single.insert((instruction.stage, name), instruction) {
                    say(&before.keyword, Wrong::NotTheLast(name.to_owned()));
                }
            }
            "EXPOSE" => {
                for port in &instruction.words {
                    let said = &text[port.clone()];
                    if !said.contains('$') && !is_a_port(said) {
                        say(port, Wrong::Port(said.to_owned()));
                    }
                }
            }
            "WORKDIR" => {
                let path = text[instruction.words[0].clone()].trim_matches(['"', '\'']);
                let is_whole =
                    path.starts_with(['/', '$']) || path.contains(":\\") || path.contains(":/");
                if !is_whole && has_a_directory != Some(instruction.stage) {
                    say(&instruction.words[0], Wrong::RelativeDirectory);
                }
                has_a_directory = Some(instruction.stage);
            }
            "MAINTAINER" => say(&instruction.keyword, Wrong::Maintainer),
            "COPY" => {
                let from = instruction.flags.iter();
                let mut from = from.filter(|(flag, _)| &text[flag.clone()] == "--from");
                if let Some((_, value)) = from.next()
                    && let Ok(number) = text[value.clone()].parse::<usize>()
                    && instruction.stage.is_none_or(|stage| number >= stage)
                {
                    say(value, Wrong::NoSuchStage(number.to_string()));
                }
            }
            _ => {}
        }
        let takes_a_list = ["RUN", "CMD", "ENTRYPOINT", "SHELL", "VOLUME"].contains(&name);
        let (first, last) = (
            &instruction.words[0],
            &instruction.words[instruction.words.len() - 1],
        );
        let whole = &text[first.start..last.end];
        if takes_a_list && whole.starts_with("['") && whole.ends_with("']") {
            say(&(first.start..last.end), Wrong::SingleQuotes);
        }
    }
    problems.sort_by_key(|problem| problem.range.start);
    problems
}

/// `80`, `8000-8010`, `53/udp`.
fn is_a_port(said: &str) -> bool {
    let (ports, protocol) = said.split_once('/').unwrap_or((said, "tcp"));
    let (from, to) = ports.split_once('-').unwrap_or((ports, ports));
    let is_one = |port: &str| port.parse::<u16>().is_ok_and(|port| port > 0);
    is_one(from) && is_one(to) && ["tcp", "udp", "sctp"].contains(&protocol.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::{super::parse, *};

    fn wrong(text: &str) -> Vec<(&str, Wrong)> {
        let problems = check(text, &parse(text)).into_iter();
        problems
            .map(|problem| (&text[problem.range], problem.wrong))
            .collect()
    }

    /// R31, RN-109: what `docker build` refuses.
    #[test]
    fn r31_rn109_the_errors() {
        let text = "RUN a\nUSER b\nFROM c AS one\nRUM d\nCOPY\nCOPY --from=0 a b\nEXPOSE 80 53/udp 0 http $PORT 1-70000\nFROM one\nCOPY --from=0 a b\n";
        let expected = [
            ("RUN", Wrong::BeforeFrom),
            ("RUM", Wrong::Unknown("RUM".into())),
            ("COPY", Wrong::Empty("COPY".into())),
            ("0", Wrong::NoSuchStage("0".into())),
            ("0", Wrong::Port("0".into())),
            ("http", Wrong::Port("http".into())),
            ("1-70000", Wrong::Port("1-70000".into())),
        ];
        assert_eq!(wrong(text), expected);
        assert!(expected.iter().all(|(_, wrong)| wrong.is_an_error()));
    }

    /// R31, RN-109: what is taken and does something else than it looks.
    #[test]
    fn r31_rn109_the_warnings() {
        let text = "\
FROM a AS b
MAINTAINER me
WORKDIR app
WORKDIR deeper
CMD ['npm', 'start']
CMD [\"npm\"]
FROM a AS B
CMD x
WORKDIR /srv
WORKDIR api
";
        let expected = [
            ("MAINTAINER", Wrong::Maintainer),
            ("app", Wrong::RelativeDirectory),
            ("CMD", Wrong::NotTheLast("CMD".into())),
            ("['npm', 'start']", Wrong::SingleQuotes),
            ("B", Wrong::SameName("B".into())),
        ];
        assert_eq!(wrong(text), expected);
        assert!(!expected.iter().any(|(_, wrong)| wrong.is_an_error()));
        let good = "ARG V=1\nFROM node:$V AS deps\nWORKDIR $HOME\nFROM deps\nENTRYPOINT [\"a\"]\nCMD [\"b\"]\n";
        assert!(wrong(good).is_empty(), "{:?}", wrong(good));
    }
}
