//! What the registry of a project has: the packages whose names are like what a person typed, and the versions of a package
//! (R26, RN-87, docs/decisions/0202). The package manager of the project is asked, as for the latest versions
//! ([`crate::package_versions`]): what was typed goes only where an install of it goes. Here are its commands and what its
//! answers say. Nothing is started here, and what a registry says is foreign: only a name that is one and a version that is
//! one come out of it, for they go into the text.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Deserializer, Value};

use crate::package_versions::{Manager, version};

/// Less of a name is not asked about: everything is like one letter.
const LETTERS: usize = 2;
/// More is no name of a package.
const LONGEST: usize = 214;
/// So many packages one search may bring.
const PACKAGES: &str = "50";
/// A longer description is cut.
const DESCRIPTION: usize = 300;

/// Whether it is the name of a package, and so a folder of `node_modules` and nothing above it.
pub fn is_a_name(name: &str) -> bool {
    let is_part = |part: &str| {
        let is_good =
            |sign: char| sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_' | '.' | '~');
        !part.is_empty() && !part.starts_with('.') && part.chars().all(is_good)
    };
    match name.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(scope, name)| is_part(scope) && is_part(name)),
        None => is_part(name),
    }
}

/// Whether a registry may be asked about it, a whole name or the beginning of one: it has letters enough, and it is no
/// option of the command it becomes an argument of.
pub fn may_be_asked(typed: &str) -> bool {
    let is_good = |sign: char| {
        sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_' | '.' | '~' | '@' | '/')
    };
    let letters = typed.chars().filter(char::is_ascii_alphanumeric).count();
    letters >= LETTERS
        && typed.len() <= LONGEST
        && typed.starts_with(|sign: char| sign.is_ascii_alphanumeric() || sign == '@')
        && typed.chars().all(is_good)
}

/// A package that a search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    /// The latest one.
    pub version: Option<String>,
    pub description: Option<String>,
}

/// What a registry has of a package.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Versions {
    /// In the order of the answer.
    pub all: Vec<String>,
    /// `latest`, `next` and the others, with their versions.
    pub tags: BTreeMap<String, String>,
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unanswered {
    /// The registry does not know it: the package, or how to search.
    Unknown,
    /// The manager said this code, such as `ENOTFOUND`.
    Code(String),
    /// It said nothing that a program can read.
    Nothing,
}

type Command = (&'static str, Vec<String>);

impl Manager {
    /// The program, which is its name for the person too.
    pub fn program(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm { .. } => "pnpm",
            Self::Yarn | Self::YarnBerry => "yarn",
        }
    }

    /// The command that looks for packages by the beginning of a name; `None`: the manager has none.
    pub fn search(self, typed: &str) -> Option<Command> {
        let arguments = match self {
            Self::Npm => vec!["search", "--json", "--searchlimit", PACKAGES, typed],
            // Its limit has another name in each of its versions.
            Self::Pnpm { .. } => vec!["search", "--json", typed],
            Self::Yarn | Self::YarnBerry => return None,
        };
        Some(self.with(&arguments))
    }

    /// The command that says which versions a package has.
    pub fn versions(self, name: &str) -> Command {
        self.with(&match self {
            Self::Npm | Self::Pnpm { .. } => vec!["view", "--json", name, "versions", "dist-tags"],
            Self::Yarn => vec!["info", "--json", name],
            Self::YarnBerry => {
                let fields = "versions,dist-tags";
                vec!["npm", "info", name, "--fields", fields, "--json"]
            }
        })
    }

    fn with(self, arguments: &[&str]) -> Command {
        let arguments = arguments.iter().map(|word| (*word).to_owned());
        (self.program(), arguments.collect())
    }
}

/// The JSON that a manager wrote: one or several, one after another, maybe behind a line of its own words.
fn values(output: &str) -> Vec<Value> {
    let mut starts = output.match_indices(['{', '[']).map(|(at, _)| at);
    let all = |at: usize| -> Vec<Value> {
        let read = Deserializer::from_str(&output[at..]).into_iter();
        read.map_while(Result::ok).collect()
    };
    // A few of the brackets may be in its words.
    let found = starts.by_ref().take(8).map(all);
    found
        .into_iter()
        .find(|all| !all.is_empty())
        .unwrap_or_default()
}

/// Why it failed, out of `{"error": {"code": "E404"}}`; Yarn 1 has no code.
fn why(values: &[Value]) -> Unanswered {
    let code = values.iter().find_map(|value| {
        let code = value.get("error")?.get("code")?.as_str()?;
        let is_plain = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
        (code.len() <= 64 && code.chars().all(is_plain)).then_some(code)
    });
    match code {
        Some(code) if code.ends_with("404") => Unanswered::Unknown,
        Some(code) => Unanswered::Code(code.to_owned()),
        None => Unanswered::Nothing,
    }
}

/// The packages that a search found, the one that fits best first.
pub fn packages(output: &str) -> Result<Vec<Package>, Unanswered> {
    let values = values(output);
    let list = values.iter().find_map(Value::as_array);
    let list = list.ok_or_else(|| why(&values))?;
    let mut known = BTreeSet::new();
    let found = list.iter().filter_map(|found| {
        let name = found.get("name")?.as_str()?;
        let is_new = is_a_name(name) && known.insert(name);
        let description = found.get("description").and_then(Value::as_str);
        is_new.then(|| Package {
            name: name.to_owned(),
            version: found.get("version").and_then(version),
            description: description.and_then(one_line),
        })
    });
    Ok(found.collect())
}

/// The words of a stranger as one line of a sensible length.
fn one_line(words: &str) -> Option<String> {
    let words: Vec<&str> = words
        .split(|sign: char| sign.is_whitespace() || sign.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let words = words.join(" ");
    let cut = words.char_indices().nth(DESCRIPTION);
    let words = match cut {
        Some((end, _)) => format!("{}…", words[..end].trim_end()),
        None => words,
    };
    (!words.is_empty()).then_some(words)
}

/// The versions of a package.
pub fn versions(output: &str) -> Result<Versions, Unanswered> {
    let values = values(output);
    let found = values.iter().find_map(|value| {
        // Yarn 1 has it in a line of the kind `inspect`.
        let is_inspected = value.get("type").and_then(Value::as_str) == Some("inspect");
        let value = value.get("data").filter(|_| is_inspected).unwrap_or(value);
        let all = match value.get("versions")? {
            Value::Array(all) => all.iter().filter_map(version).collect(),
            // An old npm has the only version without a list.
            one => version(one).into_iter().collect::<Vec<_>>(),
        };
        let tags = value.get("dist-tags").and_then(Value::as_object);
        let tags = tags.into_iter().flatten().filter_map(|(tag, found)| {
            let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "-_.".contains(letter);
            let is_one = !tag.is_empty() && tag.len() <= 64 && tag.chars().all(is_plain);
            Some((tag.clone(), version(found).filter(|_| is_one)?))
        });
        let tags = tags.collect();
        (!all.is_empty()).then_some(Versions { all, tags })
    });
    found.ok_or_else(|| why(&values))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words((program, arguments): Command) -> String {
        format!("{program} {}", arguments.join(" "))
    }

    /// R26, SEC-2: what may go to a registry: two letters of a name and more, and never an option of the command.
    #[test]
    fn r26_sec2_what_may_be_asked() {
        for typed in [
            "re",
            "react",
            "@types/no",
            "@t/a",
            "d3",
            "lodash.merge",
            "a-b",
        ] {
            assert!(may_be_asked(typed), "{typed}");
        }
        for typed in [
            "",
            "r",
            "@t",
            "@t/",
            "-g",
            "--registry=http://evil",
            "../ab",
            "/regular/",
            "two words",
            "a;b",
            "$(ab)",
            "имя",
        ] {
            assert!(!may_be_asked(typed), "{typed}");
        }
        assert!(may_be_asked(&"a".repeat(LONGEST)));
        assert!(!may_be_asked(&"a".repeat(LONGEST + 1)));
    }

    /// R26, RN-87: the commands of each manager; Yarn has no search.
    #[test]
    fn r26_rn87_the_commands_of_the_managers() {
        let pnpm = Manager::Pnpm { whole: true };
        let search = |manager: Manager| manager.search("rea").map(words);
        let npm = "npm search --json --searchlimit 50 rea";
        assert_eq!(search(Manager::Npm).as_deref(), Some(npm));
        assert_eq!(search(pnpm).as_deref(), Some("pnpm search --json rea"));
        assert_eq!(search(Manager::Yarn), None);
        assert_eq!(search(Manager::YarnBerry), None);
        let versions = |manager: Manager| words(manager.versions("@a/b"));
        let npm = "npm view --json @a/b versions dist-tags";
        assert_eq!(versions(Manager::Npm), npm);
        assert_eq!(versions(pnpm), "pnpm view --json @a/b versions dist-tags");
        assert_eq!(versions(Manager::Yarn), "yarn info --json @a/b");
        let berry = "yarn npm info @a/b --fields versions,dist-tags --json";
        assert_eq!(versions(Manager::YarnBerry), berry);
    }

    /// R26, SEC-5: the packages of an answer, in its order, a name once; what is no name of a package does not come out of
    /// it, and the words of a description are one line.
    #[test]
    fn r26_sec5_the_packages_of_a_search() {
        let answer = r#"[

{"name":"zod","version":"4.1.0","description":"Schemas\n\u001b[31m  of   types"}

,

{"name":"@types/zod","version":"latest","description":" "}
,
{"name":"zod","version":"1.0.0"}
,
{"name":"../../evil","version":"1.0.0"}
,
{"name":"a\": \"1\", \"b","version":"1.0.0"}
,
{"version":"1.0.0"}
]"#;
        let found = packages(answer).unwrap();
        let found: Vec<_> = found
            .iter()
            .map(|it| (&*it.name, it.version.as_deref(), it.description.as_deref()))
            .collect();
        let zod = Some("Schemas [31m of types");
        assert_eq!(
            found,
            [("zod", Some("4.1.0"), zod), ("@types/zod", None, None)]
        );
        assert_eq!(packages("\n[]\n"), Ok(Vec::new()));
        let long = format!(
            "[{{\"name\": \"a\", \"description\": \"{}\"}}]",
            "é".repeat(400)
        );
        let long = packages(&long).unwrap().remove(0).description.unwrap();
        assert_eq!(long.chars().count(), DESCRIPTION + 1);
        assert!(long.ends_with('…'));
    }

    /// R26: why there is no answer: a registry without a search or without the package, the code of the manager, nothing.
    #[test]
    fn r26_why_there_is_no_answer() {
        let npm = r#"{"error": {"code": "E404", "summary": "Not Found - GET http://localhost/-/v1/search"}}"#;
        assert_eq!(packages(npm), Err(Unanswered::Unknown));
        assert_eq!(versions(npm), Err(Unanswered::Unknown));
        let pnpm = r#"{"error": {"code": "ERR_PNPM_FETCH_404", "message": "GET"}}"#;
        assert_eq!(versions(pnpm), Err(Unanswered::Unknown));
        let offline = r#"{"error": {"code": "ENOTFOUND", "summary": "no net"}}"#;
        let code = Unanswered::Code("ENOTFOUND".into());
        assert_eq!(packages(offline), Err(code.clone()));
        assert_eq!(versions(offline), Err(code));
        let odd = r#"{"error": {"code": "<b>no</b>"}}"#;
        assert_eq!(packages(odd), Err(Unanswered::Nothing));
        let yarn = r#"{"type":"error","data":"Received invalid response from npm."}"#;
        assert_eq!(versions(yarn), Err(Unanswered::Nothing));
        for nothing in ["", "error: unexpected argument [x]", "{}"] {
            assert_eq!(packages(nothing), Err(Unanswered::Nothing), "{nothing}");
            assert_eq!(versions(nothing), Err(Unanswered::Nothing), "{nothing}");
        }
    }

    /// R26, RN-87: the versions as each manager says them; what is no version does not come out of an answer.
    #[test]
    fn r26_rn87_the_versions_of_a_package() {
        let expected = Versions {
            all: vec!["1.0.0".into(), "2.0.0-beta.1".into()],
            tags: [("latest", "1.0.0"), ("next", "2.0.0-beta.1")]
                .map(|(tag, version)| (tag.to_owned(), version.to_owned()))
                .into(),
        };
        let npm = r#"{"versions": ["1.0.0", "2.0.0-beta.1", "1\", \"x", 3],
            "dist-tags": {"latest": "1.0.0", "next": "2.0.0-beta.1", "odd tag": "1.0.0", "bad": "none"}}"#;
        assert_eq!(versions(npm).as_ref(), Ok(&expected));
        let with_words = format!("Update available [11 to 12]\n{npm}");
        assert_eq!(versions(&with_words).as_ref(), Ok(&expected));
        let yarn = "{\"type\":\"warning\",\"data\":\"a licence\"}\n{\"type\":\"inspect\",\"data\":{\"name\":\"a\",\"versions\":[\"1.0.0\",\"2.0.0-beta.1\"],\"dist-tags\":{\"latest\":\"1.0.0\",\"next\":\"2.0.0-beta.1\"}}}\n{\"type\":\"finished\",\"data\":417}\n";
        assert_eq!(versions(yarn).as_ref(), Ok(&expected));
        let berry = "{\"name\":\"a\",\"versions\":[\"1.0.0\",\"2.0.0-beta.1\"],\"dist-tags\":{\"latest\":\"1.0.0\",\"next\":\"2.0.0-beta.1\"}}\n";
        assert_eq!(versions(berry).as_ref(), Ok(&expected));
        // An old npm says the only version without a list.
        let only = versions(r#"{"versions": "1.0.0", "dist-tags": {"latest": "1.0.0"}}"#);
        assert_eq!(only.unwrap().all, ["1.0.0"]);
        assert_eq!(versions(r#"{"versions": []}"#), Err(Unanswered::Nothing));
    }
}
