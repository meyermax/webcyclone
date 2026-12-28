//! The latest versions of the packages of a project (N29, NV-26, docs/decisions/0186). The package manager of the project is
//! asked, never a registry: it knows by itself where a closed package lives and how to sign in there, and a name goes only
//! where an install of it goes. Here is which manager it is, its command, and what its answer says. Nothing is started
//! here.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

/// More names in a command are not asked about.
const MOST: usize = 500;
/// A longer version is none.
const LONGEST: usize = 64;

/// Who installs the packages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Npm,
    /// `whole`: a workspace, asked about all of its projects.
    Pnpm {
        whole: bool,
    },
    /// Yarn 1.
    Yarn,
    /// Yarn from 2 on: it has another command, which wants the names.
    YarnBerry,
}

/// The files beside `package.json` that say it.
const WORKSPACE_OF_PNPM: &str = "pnpm-workspace.yaml";
const SETTINGS_OF_YARN: &str = ".yarnrc.yml";

impl Manager {
    /// The one of a project: its `package.json` names it, or its lock file does; npm when nobody says. `has`: whether a file
    /// is in the root of the project. `None`: one that says nothing a program can read.
    pub fn of(package_json: &str, has: impl Fn(&str) -> bool) -> Option<Self> {
        let read: Value = serde_json::from_str(package_json).ok()?;
        Self::named(read.get("packageManager").and_then(Value::as_str), has)
    }

    /// The same with what the field `packageManager` says, for a file that may be half typed.
    pub fn named(named: Option<&str>, has: impl Fn(&str) -> bool) -> Option<Self> {
        let pnpm = || Self::Pnpm {
            whole: has(WORKSPACE_OF_PNPM),
        };
        match named.and_then(|named| named.split_once('@')) {
            Some(("npm", _)) => return Some(Self::Npm),
            Some(("pnpm", _)) => return Some(pnpm()),
            Some(("yarn", version)) if version.starts_with("1.") => return Some(Self::Yarn),
            Some(("yarn", _)) => return Some(Self::YarnBerry),
            Some(_) => return None,
            None => {}
        }
        match () {
            () if has("pnpm-lock.yaml") => Some(pnpm()),
            () if has("yarn.lock") && has(SETTINGS_OF_YARN) => Some(Self::YarnBerry),
            () if has("yarn.lock") => Some(Self::Yarn),
            () if has("bun.lock") || has("bun.lockb") => None,
            () => Some(Self::Npm),
        }
    }

    /// The program and its arguments, for the root of the project.
    pub fn command(self, names: &BTreeSet<String>) -> (&'static str, Vec<String>) {
        let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        match self {
            Self::Npm => ("npm", words(&["outdated", "--json"])),
            Self::Pnpm { whole } => {
                let mut arguments: Vec<String> = words(&["outdated", "--format", "json"]);
                arguments.extend(whole.then(|| "--recursive".to_owned()));
                ("pnpm", arguments)
            }
            Self::Yarn => ("yarn", words(&["outdated", "--json"])),
            Self::YarnBerry => {
                let mut arguments: Vec<String> = words(&["npm", "info"]);
                arguments.extend(names.iter().take(MOST).cloned());
                arguments.extend(words(&["--fields", "version", "--json"]));
                ("yarn", arguments)
            }
        }
    }

    /// The latest versions out of what the command wrote; `None`: it could not say. `code` is the one it ended with: the
    /// managers end with 1 when something is out of date, as they do when they fail. Of the packages that are not in the
    /// answer of npm, pnpm and Yarn 1 the installed version is the latest.
    pub fn latest(self, output: &str, code: Option<i32>) -> Option<BTreeMap<String, String>> {
        match self {
            Self::Npm | Self::Pnpm { .. } => of_an_object(output, code),
            Self::Yarn => of_a_table(output, code),
            Self::YarnBerry => {
                let found = lines(output).filter_map(|line| {
                    let name = line.get("name")?.as_str()?.to_owned();
                    Some((name, version(line.get("version")?)?))
                });
                let found: BTreeMap<_, _> = found.collect();
                (!found.is_empty()).then_some(found)
            }
        }
    }

    /// Whether a package that the answer leaves out has its latest version.
    pub fn leaves_out_the_latest(self) -> bool {
        self != Self::YarnBerry
    }
}

/// The names in the lists of `package.json`, without the packages that come from a directory or an address: no registry
/// knows a version of them.
pub fn names(package_json: &str) -> BTreeSet<String> {
    let read: Value = serde_json::from_str(package_json).unwrap_or_default();
    let lists = ["dependencies", "devDependencies", "optionalDependencies"];
    let lists = lists.iter().filter_map(|list| read.get(list)?.as_object());
    let is_from_elsewhere = |wanted: &str| {
        let kinds = ["file:", "link:", "portal:", "workspace:", "git", "http"];
        kinds.iter().any(|kind| wanted.starts_with(kind)) || wanted.contains('/')
    };
    let all = lists.flatten();
    let all = all.filter(|(name, wanted)| {
        // An argument of a command that begins with a dash is an option.
        !name.starts_with('-') && !wanted.as_str().is_none_or(is_from_elsewhere)
    });
    all.map(|(name, _)| name.clone()).collect()
}

/// A version as the registries have them: it stands in a text for the person.
pub(crate) fn version(value: &Value) -> Option<String> {
    let version = value.as_str()?;
    let is_plain =
        |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '-' | '+');
    let is_one = version.starts_with(|letter: char| letter.is_ascii_digit())
        && version.len() <= LONGEST
        && version.chars().all(is_plain);
    is_one.then(|| version.to_owned())
}

/// `{"react": {"current": "18.2.0", "latest": "19.1.0"}}` of npm and pnpm; a package that several projects of a workspace
/// have may have a list.
fn of_an_object(output: &str, code: Option<i32>) -> Option<BTreeMap<String, String>> {
    if output.trim().is_empty() {
        return (code == Some(0)).then(BTreeMap::new);
    }
    // pnpm may write a line of its own before the answer.
    let start = output.find('{')?;
    let read: Value = serde_json::from_str(output[start..].trim()).ok()?;
    let read = read.as_object()?;
    let latest = |found: &Value| {
        let one = found
            .as_array()
            .and_then(|all| all.first())
            .unwrap_or(found);
        version(one.get("latest")?)
    };
    let all = read.iter();
    let found: BTreeMap<_, _> = all
        .filter_map(|(name, found)| Some((name.clone(), latest(found)?)))
        .collect();
    // `{"error": {"code": "ENOTFOUND"}}`: there was no answer.
    let is_an_error = found.is_empty() && read.contains_key("error");
    (!is_an_error).then_some(found)
}

fn lines(output: &str) -> impl Iterator<Item = Value> {
    output
        .lines()
        .filter_map(|line| serde_json::from_str(line.trim()).ok())
}

/// The lines of Yarn 1; the packages are in the one of the kind `table`.
fn of_a_table(output: &str, code: Option<i32>) -> Option<BTreeMap<String, String>> {
    let is_of = |line: &Value, kind: &str| line.get("type").and_then(Value::as_str) == Some(kind);
    let Some(table) = lines(output).find(|line| is_of(line, "table")) else {
        let is_well = code == Some(0) && !lines(output).any(|line| is_of(&line, "error"));
        return is_well.then(BTreeMap::new);
    };
    let data = table.get("data")?;
    let head = data.get("head")?.as_array()?;
    let place = |name: &str| head.iter().position(|title| title == name);
    let (name, latest) = (place("Package")?, place("Latest")?);
    let rows = data.get("body")?.as_array()?.iter();
    let found = rows.filter_map(|row| {
        let name = row.get(name)?.as_str()?.to_owned();
        Some((name, version(row.get(latest)?)?))
    });
    Some(found.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions(of: &[(&str, &str)]) -> Option<BTreeMap<String, String>> {
        let all = of.iter();
        Some(
            all.map(|(name, version)| ((*name).into(), (*version).into()))
                .collect(),
        )
    }

    /// N29, NV-26: `package.json` says who installs, then the lock file does.
    #[test]
    fn n29_nv26_the_package_manager_of_a_project() {
        let of = |json: &str, files: &[&str]| Manager::of(json, |file| files.contains(&file));
        let named = |name: &str| format!("{{\"packageManager\": \"{name}\"}}");
        assert_eq!(of("{}", &[]), Some(Manager::Npm));
        assert_eq!(of("{}", &["package-lock.json"]), Some(Manager::Npm));
        let pnpm = |whole| Some(Manager::Pnpm { whole });
        assert_eq!(of("{}", &["pnpm-lock.yaml"]), pnpm(false));
        let whole = ["pnpm-lock.yaml", "pnpm-workspace.yaml"];
        assert_eq!(of("{}", &whole), pnpm(true));
        assert_eq!(of("{}", &["yarn.lock"]), Some(Manager::Yarn));
        let berry = ["yarn.lock", ".yarnrc.yml"];
        assert_eq!(of("{}", &berry), Some(Manager::YarnBerry));
        assert_eq!(of("{}", &["bun.lock"]), None);
        // The name in `package.json` is more than a file that somebody left.
        assert_eq!(of(&named("pnpm@9.1.0"), &["yarn.lock"]), pnpm(false));
        assert_eq!(of(&named("yarn@1.22.22"), &[]), Some(Manager::Yarn));
        assert_eq!(of(&named("yarn@4.5.0"), &[]), Some(Manager::YarnBerry));
        assert_eq!(of(&named("bun@1.2.0"), &["yarn.lock"]), None);
        assert_eq!(of("not a JSON", &[]), None);
    }

    /// N29, NV-26: only the packages of a registry are asked about, and none is an option of the command.
    #[test]
    fn n29_nv26_the_names_that_are_asked_about() {
        let json = r#"{"dependencies": {"react": "^18", "@shop/ui": "workspace:*", "own": "file:../own", "fork": "me/fork"},
            "devDependencies": {"vite": "5", "--registry=http://evil": "1"}, "peerDependencies": {"vue": "3"}}"#;
        let names = names(json);
        assert_eq!(names.iter().collect::<Vec<_>>(), ["react", "vite"]);
        let words = |manager: Manager| {
            let (program, arguments) = manager.command(&names);
            format!("{program} {}", arguments.join(" "))
        };
        assert_eq!(words(Manager::Npm), "npm outdated --json");
        let pnpm = Manager::Pnpm { whole: true };
        assert_eq!(words(pnpm), "pnpm outdated --format json --recursive");
        assert_eq!(words(Manager::Yarn), "yarn outdated --json");
        let berry = "yarn npm info react vite --fields version --json";
        assert_eq!(words(Manager::YarnBerry), berry);
    }

    /// N29, NV-26: the answers of npm and pnpm; without one nothing is known.
    #[test]
    fn n29_nv26_the_answer_of_npm() {
        let npm = Manager::Npm;
        let answer = r#"{"react": {"current": "18.2.0", "wanted": "18.3.1", "latest": "19.1.0"},
            "vite": [{"latest": "6.0.0"}, {"latest": "6.0.0"}], "fork": {"latest": "git"}, "odd": {"latest": "1 <a>"}}"#;
        let expected = versions(&[("react", "19.1.0"), ("vite", "6.0.0")]);
        assert_eq!(npm.latest(answer, Some(1)), expected);
        assert_eq!(npm.latest("{}", Some(0)), versions(&[]));
        assert_eq!(npm.latest("\n", Some(0)), versions(&[]));
        for (output, code) in [
            ("", Some(1)),
            ("", None),
            (
                r#"{"error": {"code": "ENOTFOUND", "summary": "no net"}}"#,
                Some(1),
            ),
            (" ERR_PNPM_NO_IMPORTER", Some(1)),
        ] {
            assert_eq!(npm.latest(output, code), None, "{output}");
        }
        // A package may have the name `error`.
        let named = r#"{"error": {"latest": "2.0.0"}}"#;
        assert_eq!(npm.latest(named, Some(1)), versions(&[("error", "2.0.0")]));
    }

    /// N29, NV-26: the table of Yarn 1 and the lines of the later ones.
    #[test]
    fn n29_nv26_the_answers_of_yarn() {
        let table = "{\"type\":\"info\",\"data\":\"Color legend\"}\n{\"type\":\"table\",\"data\":{\"head\":[\"Package\",\"Current\",\"Wanted\",\"Latest\"],\"body\":[[\"react\",\"18.2.0\",\"18.3.1\",\"19.1.0\"],[\"fork\",\"1.0.0\",\"exotic\",\"exotic\"]]}}\n";
        let expected = versions(&[("react", "19.1.0")]);
        assert_eq!(Manager::Yarn.latest(table, Some(1)), expected);
        assert_eq!(Manager::Yarn.latest("", Some(0)), versions(&[]));
        // Nothing was said and it failed, or was ended: that is no answer.
        assert_eq!(Manager::Yarn.latest("", Some(1)), None);
        assert_eq!(Manager::Yarn.latest("", None), None);
        let error = "{\"type\":\"error\",\"data\":\"getaddrinfo ENOTFOUND\"}\n";
        assert_eq!(Manager::Yarn.latest(error, Some(1)), None);
        let berry = "{\"name\":\"react\",\"version\":\"19.1.0\"}\nnoise\n";
        assert_eq!(Manager::YarnBerry.latest(berry, Some(0)), expected);
        assert_eq!(Manager::YarnBerry.latest("noise", Some(1)), None);
        assert!(!Manager::YarnBerry.leaves_out_the_latest());
    }
}
