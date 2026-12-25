//! What may stand at a place of a Dockerfile (R31, LG-071): the instructions, their flags, the stages, the images and the
//! variables.

use std::collections::BTreeSet;

use super::{Dockerfile, Instruction, check::NAMES};
use crate::{
    api::languages::SymbolKind,
    offers::{Offers, Place, is_of_a_name},
};

/// The images that most files begin with: the official ones of Docker Hub.
const IMAGES: [&str; 32] = [
    "alpine",
    "amazoncorretto",
    "busybox",
    "caddy",
    "composer",
    "debian",
    "docker",
    "eclipse-temurin",
    "elasticsearch",
    "golang",
    "gradle",
    "haproxy",
    "httpd",
    "mariadb",
    "maven",
    "memcached",
    "mongo",
    "mysql",
    "nginx",
    "node",
    "openresty/openresty",
    "oven/bun",
    "php",
    "postgres",
    "python",
    "rabbitmq",
    "redis",
    "ruby",
    "rust",
    "scratch",
    "traefik",
    "ubuntu",
];

/// The flags of the instructions with what stands after them.
const FLAGS: [(&str, &[&str]); 5] = [
    ("FROM", &["--platform="]),
    (
        "COPY",
        &[
            "--chmod=",
            "--chown=",
            "--exclude=",
            "--from=",
            "--link",
            "--parents",
        ],
    ),
    (
        "ADD",
        &[
            "--checksum=",
            "--chmod=",
            "--chown=",
            "--exclude=",
            "--keep-git-dir=",
            "--link",
        ],
    ),
    (
        "RUN",
        &[
            "--mount=type=bind,target=",
            "--mount=type=cache,target=",
            "--mount=type=secret,id=",
            "--mount=type=ssh",
            "--mount=type=tmpfs,target=",
            "--network=default",
            "--network=host",
            "--network=none",
            "--security=insecure",
            "--security=sandbox",
        ],
    ),
    (
        "HEALTHCHECK",
        &[
            "--interval=",
            "--retries=",
            "--start-interval=",
            "--start-period=",
            "--timeout=",
        ],
    ),
];
const SIGNALS: [&str; 6] = [
    "SIGHUP", "SIGINT", "SIGKILL", "SIGQUIT", "SIGTERM", "SIGWINCH",
];
/// The variables that are there without an `ARG` of the file.
const KNOWN: [&str; 8] = [
    "BUILDARCH",
    "BUILDOS",
    "BUILDPLATFORM",
    "BUILDVARIANT",
    "TARGETARCH",
    "TARGETOS",
    "TARGETPLATFORM",
    "TARGETVARIANT",
];

/// What may stand at a byte of the text. `images`: the ones that the computer and the project know.
pub fn offers(
    text: &str,
    file: &Dockerfile,
    at: usize,
    images: &BTreeSet<String>,
) -> Option<Offers> {
    let line_start = text[..at].rfind('\n').map_or(0, |at| at + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |end| at + end);
    let line = &text[line_start..at];
    if line.trim_start().starts_with('#') {
        return None;
    }
    let place = Place {
        at,
        rest: &text[at..line_end],
    };
    let typed = line.rsplit([' ', '\t']).next().unwrap_or(line);
    if let Some(name) = variable(typed) {
        let names = variables(text, file, at).into_iter();
        let is_closed =
            !typed[..typed.len() - name.len()].ends_with('{') || place.rest.starts_with('}');
        let end = if is_closed { "" } else { "}" };
        let names = names.map(|name| (name.clone(), format!("{name}{end}")));
        return place.of(name, names, SymbolKind::Variable, is_of_a_variable);
    }
    // The instruction that began in a line before goes on here.
    // The spaces at the end of a line are a part of it here.
    let mut all = file.instructions.iter();
    let instruction =
        all.rfind(|it| it.keyword.end < at && !text[it.range.end.min(at)..at].contains('\n'));
    let Some(instruction) = instruction else {
        return instructions(place, typed);
    };
    let before = instruction.words.iter().filter(|word| word.end < at);
    let before: Vec<&str> = before.map(|word| &text[word.clone()]).collect();
    if let Some(stage) = typed.strip_prefix("--from=") {
        let stages = stages(text, file, instruction);
        return place.of(stage, same(stages), SymbolKind::Module, is_of_an_image);
    }
    if typed.starts_with("--") || (typed.starts_with('-') && before.is_empty()) {
        let (_, flags) = FLAGS.iter().find(|(name, _)| *name == instruction.name)?;
        let flags = flags.iter().map(|flag| (*flag).to_owned());
        return place.of(typed, same(flags), SymbolKind::Property, is_of_a_name);
    }
    match (instruction.name.as_str(), &before[..]) {
        ("FROM", []) => {
            let own = stages(text, file, instruction).into_iter();
            let known = images.iter().cloned();
            // A name without a tag that the computer has with one stands after it.
            let usual = IMAGES.into_iter().filter(|name| !images.contains(*name));
            let all = own.chain(known).chain(usual.map(str::to_owned));
            place.of(typed, same(all), SymbolKind::Module, is_of_an_image)
        }
        ("FROM", [_]) => {
            let as_ = [("AS".to_owned(), "AS ".to_owned())];
            place.of(typed, as_, SymbolKind::Keyword, is_of_a_name)
        }
        ("ONBUILD", []) => instructions(place, typed),
        ("HEALTHCHECK", []) => {
            let two = ["CMD ", "NONE"].map(|it| (it.trim().to_owned(), it.to_owned()));
            place.of(typed, two, SymbolKind::Keyword, is_of_a_name)
        }
        ("STOPSIGNAL", []) => {
            let signals = SIGNALS.map(str::to_owned);
            place.of(typed, same(signals), SymbolKind::Constant, is_of_a_name)
        }
        _ => None,
    }
}

fn is_of_a_variable(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

fn is_of_an_image(letter: char) -> bool {
    !letter.is_whitespace()
}

/// The text that goes in is the one that is read.
fn same(names: impl IntoIterator<Item = String>) -> impl Iterator<Item = (String, String)> {
    names.into_iter().map(|name| (name.clone(), name))
}

fn instructions(place: Place<'_>, typed: &str) -> Option<Offers> {
    // `MAINTAINER` is given up: it is known, and not offered.
    let names = NAMES.into_iter().filter(|name| *name != "MAINTAINER");
    let is_small = !typed.is_empty() && typed.chars().all(char::is_lowercase);
    let names = names.map(|name| {
        let written = match is_small {
            true => name.to_lowercase(),
            false => name.to_owned(),
        };
        (written.clone(), format!("{written} "))
    });
    place.of(typed, names, SymbolKind::Keyword, is_of_a_name)
}

/// The part of the name of a variable that is typed: after `$` or `${`.
fn variable(typed: &str) -> Option<&str> {
    let name = &typed[typed.rfind('$')? + 1..];
    let name = name.strip_prefix('{').unwrap_or(name);
    name.chars().all(is_of_a_variable).then_some(name)
}

/// The variables of `ARG` and `ENV` that a place sees: the ones of its stage before it, and the ones over the first `FROM`.
fn variables(text: &str, file: &Dockerfile, at: usize) -> BTreeSet<String> {
    let own = file
        .at(at)
        .or(file.instructions.last())
        .and_then(|it| it.stage);
    let before = file.instructions.iter().filter(|it| {
        let is_seen = it.stage.is_none() || it.stage == own;
        is_seen && it.range.end < at && ["ARG", "ENV"].contains(&it.name.as_str())
    });
    let names = before.flat_map(|it| it.words.iter());
    let names = names.map(|word| text[word.clone()].split('=').next().unwrap_or_default());
    let names = names.filter(|name| !name.is_empty() && name.chars().all(is_of_a_variable));
    names.chain(KNOWN).map(str::to_owned).collect()
}

/// The names of the stages before the one of an instruction.
fn stages(text: &str, file: &Dockerfile, instruction: &Instruction) -> Vec<String> {
    let before = instruction.stage.unwrap_or_default();
    let stages = file.stages.iter().take(before);
    let names = stages.filter_map(|stage| stage.name.clone());
    names.map(|name| text[name].to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::{super::parse, *};

    fn at(marked: &str, images: &[&str]) -> Vec<String> {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let images = images.iter().map(|name| (*name).to_owned()).collect();
        let found = offers(&text, &parse(&text), at, &images);
        let offers = found.map(|found| found.offers).unwrap_or_default();
        offers.into_iter().map(|offer| offer.text).collect()
    }

    /// R31, LG-071: the instructions where a line begins, in the letters that are typed, and what follows some of them.
    #[test]
    fn r31_lg071_the_instructions() {
        let all = at("FROM a\n|", &[]);
        assert!(all.contains(&"RUN ".to_owned()) && !all.contains(&"MAINTAINER ".to_owned()));
        assert!(at("fr|", &[]).contains(&"from ".to_owned()));
        assert!(at("FROM a\nONBUILD R|", &[]).contains(&"RUN ".to_owned()));
        assert_eq!(at("FROM a |", &[]), ["AS "]);
        assert_eq!(at("FROM a\nHEALTHCHECK |", &[]), ["CMD ", "NONE"]);
        assert!(at("FROM a\nSTOPSIGNAL SIG|", &[]).contains(&"SIGTERM".to_owned()));
        assert!(at("FROM a\nRUN npm |", &[]).is_empty());
        assert!(at("# FR|", &[]).is_empty());
        // The second line of an instruction begins none.
        assert!(at("FROM a\nRUN a \\\n  R|", &[]).is_empty());
    }

    /// R31, LG-071: the images of the computer with their tags, the stages that come before, the flags.
    #[test]
    fn r31_lg071_the_images_and_the_stages() {
        let known = ["node:20-alpine", "node:22", "team/api:1"];
        let images = at("FROM n|", &known);
        assert!(images.contains(&"node:22".to_owned()) && images.contains(&"nginx".to_owned()));
        assert_eq!(at("FROM node:|", &known), ["20-alpine", "22"]);
        let two = "FROM a AS deps\nFROM b AS build\n";
        assert_eq!(at(&format!("{two}COPY --from=|"), &[]), ["deps"]);
        assert_eq!(at(&format!("{two}FROM |"), &[])[..2], ["deps", "build"]);
        assert_eq!(at("FROM a\nCOPY --ch|", &[]).len(), 6);
        assert_eq!(at("FROM --|", &[]), ["platform="]);
        let mounts = at("FROM a\nRUN --mount=type=|", &[]);
        assert_eq!(mounts.len(), 5);
        assert!(mounts.contains(&"cache,target=".to_owned()));
    }

    /// R31, LG-071: the variables that the place sees; the bracket is closed once.
    #[test]
    fn r31_lg071_the_variables() {
        let text = "ARG TAG=1\nFROM a:$TAG\nENV HOST=b PORT=1\nFROM c\nARG OWN\nRUN echo ";
        let own = |typed: &str| {
            let offers = at(&format!("{text}{typed}"), &[]).into_iter();
            let own = offers.filter(|it| !it.contains("BUILD") && !it.contains("TARGET"));
            own.collect::<Vec<_>>()
        };
        assert_eq!(own("$|"), ["OWN", "TAG"]);
        assert_eq!(own("a-${|"), ["OWN}", "TAG}"]);
        assert_eq!(own("${T|}"), ["OWN", "TAG"]);
        assert!(at("FROM --platform=$|", &[]).contains(&"BUILDPLATFORM".to_owned()));
    }
}
