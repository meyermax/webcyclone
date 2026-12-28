//! The names of new packages and the versions of any in `package.json` (R26, RN-87, docs/decisions/0202): the completion list
//! has them when a person asked for it with its keys, never while they type. The package manager of the project asks its
//! registry, so what is typed goes only where an install of it goes; only in a trusted project, with the setting of the
//! latest versions on, and not before there are two letters of a name. What is installed is in the list at once
//! ([`super::plugin`]), this comes into the same list later.

use std::{collections::BTreeSet, ops::Range as Offsets, path::PathBuf, sync::Arc, time::Duration};

use rust_i18n::t;
use webcyclone_core::{
    Runtime, SystemProcesses,
    api::languages::{CompletionDetails, CompletionItem, SymbolKind},
    is_for_agent,
    package_registry::{self, Package, Unanswered, Versions, may_be_asked},
    package_versions::Manager,
};

use super::{
    installed::{self, Install},
    list::{self, At},
    manager::{self, Asked, Failed},
    plugin::is_its,
    range::Version,
};
use crate::{
    editor::{
        code_view::settings::is_on,
        completion::own::Own,
        follow_the_front,
        language::{COMPLETE, complete_with, completion::Item, package::latest::SETTING},
    },
    window::State,
};

/// So long a person waits for a registry.
const LONGEST: Duration = Duration::from_secs(20);

/// What the registry is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum About {
    /// The packages whose names are like this one, without the ones the file has.
    Names {
        typed: String,
        there: BTreeSet<String>,
    },
    /// The versions of the package, for a range that begins so.
    Versions { name: String, typed: String },
    /// Nothing: it is less than two letters of a name.
    TooLittle,
}

/// What came of it.
#[derive(Debug)]
pub(in crate::editor) struct Found {
    pub items: Vec<Item>,
    /// What is said when the list has nothing to show.
    pub note: String,
    /// It is said over a list too: the registry did not answer.
    pub has_failed: bool,
}

/// Basic Completion in a list of packages, when the registry may be asked: whether it was. Only the keys, the menu and Find
/// Action come here, no plugin does.
pub(in crate::editor) fn run(s: &mut State, command: &str) -> bool {
    if command != COMPLETE || is_for_agent() {
        return false;
    }
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    let Some((start, question)) = question(s) else {
        return false;
    };
    complete_with(&mut s.editor, start, question.found());
    true
}

/// Where the string of a list of packages begins that the caret is in.
pub(in crate::editor) fn start_at(text: &str, caret: usize) -> Option<usize> {
    Some(match list::at(text, caret)? {
        At::Name(at) | At::Version(_, at) => at.start,
    })
}

/// The question for the place of the caret, with where its string begins.
fn question(s: &State) -> Option<(usize, Question)> {
    let project = s.project.as_ref()?;
    let tab = s.editor.front()?;
    let paths = &s.editor.link.as_ref()?.paths;
    // A file of another project has another package manager.
    let file = Some(&tab.name).filter(|name| is_its(name) && !PathBuf::from(name).is_absolute());
    let file = paths.absolute(file?).ok()?;
    let may_ask = project.trust.is_trusted() && is_on(&project.settings, SETTING);
    if tab.language != super::plugin::LANGUAGE || !may_ask {
        return None;
    }
    let text = &tab.snapshot;
    let caret = text.floor_char_boundary(tab.edit.focus);
    let (at, about) = about(text, caret)?;
    let question = Question {
        about,
        directory: file.parent()?.to_owned(),
        root: paths.root().to_owned(),
        processes: project.processes.clone(),
        runtime: project.runtime.clone(),
    };
    Some((at.start, question))
}

/// What to ask for at the caret; `None`: it is no place for it, or no registry knows what is written there.
fn about(text: &str, caret: usize) -> Option<(Offsets<usize>, About)> {
    Some(match list::at(text, caret)? {
        At::Name(at) => {
            let typed = text[at.start..caret].to_owned();
            let others = list::dependencies(text).into_iter();
            let others = others.filter(|other| other.name_at != at);
            let about = match may_be_asked(&typed) {
                true => About::Names {
                    typed,
                    there: others.map(|other| other.name).collect(),
                },
                false => About::TooLittle,
            };
            (at, about)
        }
        At::Version(name, at) => {
            // `workspace:*`, a folder, an address, a branch of a repository: the name is known to nobody outside.
            let is_of_a_registry = !text[at.clone()].contains([':', '/']);
            let is_known = is_of_a_registry && list::is_a_name(&name) && may_be_asked(&name);
            let typed = text[at.start..caret].to_owned();
            // One version or the beginning of it: `>=1 <3` is written by hand.
            let version = typed.strip_prefix(['^', '~']).unwrap_or(&typed);
            let is_of_one = |sign: char| sign.is_ascii_alphanumeric() || ".-+".contains(sign);
            let is_known = is_known && version.chars().all(is_of_one);
            (at, is_known.then_some(About::Versions { name, typed })?)
        }
    })
}

/// Everything a question needs away from the thread that draws.
struct Question {
    about: About,
    directory: PathBuf,
    root: PathBuf,
    processes: SystemProcesses,
    runtime: Arc<dyn Runtime>,
}

impl Question {
    async fn found(self) -> Found {
        let nothing = |note: String| Found {
            items: Vec::new(),
            note,
            has_failed: false,
        };
        if self.about == About::TooLittle {
            return nothing(t!("editor.packages.two_letters").into_owned());
        }
        // Where an install of it goes, and who does it.
        let install = installed::install_of(&self.directory, &self.root);
        let program = install.manager.program();
        let Some(manager) = asked_of(&install) else {
            return nothing(t!("editor.packages.not_asked", manager = program).into_owned());
        };
        let command = match &self.about {
            About::Names { typed, .. } => manager.search(typed),
            About::Versions { name, .. } => Some(manager.versions(name)),
            About::TooLittle => None,
        };
        let Some((program, arguments)) = command else {
            return nothing(t!("editor.packages.no_search", manager = program).into_owned());
        };
        let asked = Asked {
            program,
            arguments,
            directory: Some(&install.directory),
            is_waited_for: true,
            longest: LONGEST,
        };
        let answer = manager::answer(&self.processes, &*self.runtime, asked).await;
        let items = match answer {
            // The code says nothing that the answer does not.
            Ok((output, _)) => {
                let items = self.about.items(&output);
                items.map_err(|why| self.about.unanswered(program, why))
            }
            Err(Failed::ToStart) => {
                Err(t!("editor.packages.no_manager", manager = program).into_owned())
            }
            Err(Failed::ToAnswer) => Err(self.about.unanswered(program, Unanswered::Nothing)),
        };
        match items {
            Ok(items) => Found {
                items,
                ..nothing(self.about.nothing_found(program))
            },
            Err(note) => Found {
                has_failed: true,
                ..nothing(note)
            },
        }
    }
}

/// The manager as it is asked; `None`: one that says nothing a program can read. The file may be half typed, so it is not
/// read as a JSON.
fn asked_of(install: &Install) -> Option<Manager> {
    let text = installed::read(&install.directory.join("package.json")).unwrap_or_default();
    let named = list::field(&text, "packageManager");
    let named = serde_json::json!({ "packageManager": named }).to_string();
    Manager::of(&named, |file| install.directory.join(file).is_file())
}

impl About {
    fn items(&self, output: &str) -> Result<Vec<Item>, Unanswered> {
        Ok(match self {
            Self::Names { there, .. } => {
                let found = package_registry::packages(output)?.into_iter();
                let new = found.filter(|package| !there.contains(&package.name));
                new.enumerate().map(|(at, it)| of_a_name(it, at)).collect()
            }
            Self::Versions { typed, .. } => of_versions(package_registry::versions(output)?, typed),
            Self::TooLittle => Vec::new(),
        })
    }

    /// What is said when there is no answer.
    fn unanswered(&self, program: &str, why: Unanswered) -> String {
        match (why, self) {
            (Unanswered::Unknown, Self::Versions { .. }) => return self.nothing_found(program),
            (Unanswered::Unknown, _) => t!("editor.packages.registry_without_search"),
            (Unanswered::Code(code), _) => {
                t!(
                    "editor.packages.no_answer_but",
                    manager = program,
                    code = code
                )
            }
            (Unanswered::Nothing, _) => t!("editor.packages.no_answer", manager = program),
        }
        .into_owned()
    }

    fn nothing_found(&self, program: &str) -> String {
        match self {
            Self::Names { typed, .. } => {
                t!(
                    "editor.packages.nothing_like",
                    manager = program,
                    name = typed
                )
            }
            Self::Versions { name, .. } => {
                t!("editor.packages.no_version", manager = program, name = name)
            }
            Self::TooLittle => t!("editor.packages.two_letters"),
        }
        .into_owned()
    }
}

fn item(label: String, detail: Option<String>, order: usize, own: Own) -> Item {
    let details = CompletionDetails {
        detail: None,
        documentation: None,
        additional_edits: Vec::new(),
    };
    Item {
        item: CompletionItem {
            label,
            kind: SymbolKind::Module,
            detail,
            origin: None,
            filter_text: None,
            // After what is installed, whose order is a number.
            sort_text: Some(format!("r{order:05}")),
            edit: None,
            preselected: false,
            deprecated: false,
            data: String::new(),
        },
        insert: None,
        replace: None,
        details: Some((0, details)),
        stops: None,
        own: Some(own),
    }
}

fn of_a_name(package: Package, order: usize) -> Item {
    let Package {
        name,
        version,
        description,
    } = package;
    let own = Own::Package {
        text: name.clone(),
        version: version.clone(),
    };
    let mut item = item(name, version, order, own);
    if let Some((_, details)) = &mut item.details {
        details.documentation = description;
    }
    item
}

/// The versions as ranges: the latest one in the three ways to write it, or in the one that is begun, then the released ones
/// from the newest, the ones before a release and the tags.
fn of_versions(versions: Versions, typed: &str) -> Vec<Item> {
    let Versions { all, tags } = versions;
    let ways: &[&str] = match typed.chars().next() {
        None => &["^", "~", ""],
        Some('^') => &["^"],
        Some('~') => &["~"],
        Some(_) => &[""],
    };
    let latest = tags.get("latest").cloned();
    let mut known: Vec<(Version, String)> = all
        .into_iter()
        .filter(|version| Some(version) != latest.as_ref())
        .filter_map(|version| Some((Version::of(&version)?, version)))
        .collect();
    known.sort_by(|(a, _), (b, _)| {
        let is_before = |version: &Version| version.is_before_a_release();
        is_before(a).cmp(&is_before(b)).then_with(|| b.cmp(a))
    });
    let tags_of = |version: &str| {
        let tags = tags.iter().filter(|(_, tagged)| *tagged == version);
        let tags: Vec<&str> = tags.map(|(tag, _)| tag.as_str()).collect();
        (!tags.is_empty()).then(|| tags.join(", "))
    };
    let mut rows: Vec<(String, Option<String>)> = Vec::new();
    if let Some(latest) = &latest {
        let ways = ways.iter().map(|way| format!("{way}{latest}"));
        rows.extend(ways.map(|range| (range, tags_of(latest))));
    }
    let way = ways[0];
    rows.extend(known.into_iter().map(|(_, version)| {
        let tags = tags_of(&version);
        (format!("{way}{version}"), tags)
    }));
    rows.extend(
        tags.iter()
            .map(|(tag, version)| (tag.clone(), Some(version.clone()))),
    );
    let rows = rows.into_iter().enumerate();
    let items = rows.map(|(order, (range, detail))| {
        let own = Own::Package {
            text: range.clone(),
            version: None,
        };
        item(range, detail, order, own)
    });
    items.collect()
}

/// What an item puts in the string that begins at `start`: it goes to `end` at most, and a new name brings the version that
/// was found with it, `"react": "^19.1.0"`, unless one is there or something of the old name stays.
pub(in crate::editor) fn put(
    content: &str,
    start: usize,
    end: usize,
    text: &str,
    version: Option<&str>,
) -> Option<(Offsets<usize>, String)> {
    let string = match list::at(content, start)? {
        At::Name(at) | At::Version(_, at) => at,
    };
    let end = end.clamp(start, string.end);
    let after = content[string.end..].strip_prefix('"');
    let is_alone = after.is_some_and(|after| !after.trim_start().starts_with(':'));
    let version = version.filter(|_| is_alone && end == string.end);
    let text = match version {
        Some(version) => format!("{text}\": \"^{version}"),
        None => text.to_owned(),
    };
    Some((start..end, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(items: &[Item]) -> Vec<(&str, &str)> {
        let rows = items.iter().map(|it| &it.item);
        rows.map(|it| (&*it.label, it.detail.as_deref().unwrap_or_default()))
            .collect()
    }

    fn about_at(marked: &str) -> Option<About> {
        let caret = marked.find('|').expect("a caret");
        about(&marked.replacen('|', "", 1), caret).map(|(_, about)| about)
    }

    /// R26, RN-87, SEC-2: what the registry is asked for: what is typed of a name, without the packages of the file; the
    /// versions of a package that comes from a registry. A name of a folder, a workspace or a repository goes nowhere.
    #[test]
    fn r26_rn87_what_is_asked_for() {
        let names = |typed: &str, there: &[&str]| About::Names {
            typed: typed.into(),
            there: there.iter().map(|name| (*name).to_owned()).collect(),
        };
        let versions = |name: &str, typed: &str| About::Versions {
            name: name.into(),
            typed: typed.into(),
        };
        let of = |list: &str| about_at(&format!("{{\"dependencies\": {{{list}}}}}"));
        assert_eq!(of(r#""zod": "4", "re|""#), Some(names("re", &["zod"])));
        assert_eq!(
            of(r#""re|act": "19", "zod": "4""#),
            Some(names("re", &["zod"]))
        );
        assert_eq!(of(r#""@types/no|""#), Some(names("@types/no", &[])));
        assert_eq!(of(r#""r|""#), Some(About::TooLittle));
        assert_eq!(of(r#""|""#), Some(About::TooLittle));
        assert_eq!(of(r#""react": "|""#), Some(versions("react", "")));
        assert_eq!(of(r#""react": "^1|8""#), Some(versions("react", "^1")));
        assert_eq!(of(r#""react": "la|""#), Some(versions("react", "la")));
        for nothing in [
            r#""@shop/ui": "work|space:*""#,
            r#""own": "|file:../own""#,
            r#""fork": "|me/fork""#,
            r#""q": "|""#,
            r#""../up": "|""#,
            r#""react": ">=1|""#,
            r#""react": "1 |""#,
            r#""react"|: "1""#,
        ] {
            assert_eq!(of(nothing), None, "{nothing}");
        }
        assert_eq!(about_at(r#"{"name": "sho|p"}"#), None);
        assert_eq!(about_at(r#"{"scripts": {"bui|ld": "vite"}}"#), None);
    }

    /// R26, RN-87: the latest version first, in each way to write a range or in the one that is begun, then the others from
    /// the newest, the ones before a release behind them, the tags at the end.
    #[test]
    fn r26_rn87_the_order_of_the_versions() {
        let versions = Versions {
            all: [
                "9.0.0",
                "10.0.0",
                "11.0.0-beta.2",
                "10.1.0",
                "odd",
                "11.0.0-beta.10",
            ]
            .map(str::to_owned)
            .into(),
            tags: [
                ("latest", "10.0.0"),
                ("next", "11.0.0-beta.10"),
                ("rc", "10.0.0"),
            ]
            .map(|(tag, version)| (tag.to_owned(), version.to_owned()))
            .into(),
        };
        let of = |typed: &str| of_versions(versions.clone(), typed);
        let latest = "latest, rc";
        assert_eq!(
            labels(&of("")),
            [
                ("^10.0.0", latest),
                ("~10.0.0", latest),
                ("10.0.0", latest),
                ("^10.1.0", ""),
                ("^9.0.0", ""),
                ("^11.0.0-beta.10", "next"),
                ("^11.0.0-beta.2", ""),
                ("latest", "10.0.0"),
                ("next", "11.0.0-beta.10"),
                ("rc", "10.0.0"),
            ]
        );
        for (typed, first) in [
            ("~1", ["~10.0.0", "~10.1.0"]),
            ("^", ["^10.0.0", "^10.1.0"]),
            ("1", ["10.0.0", "10.1.0"]),
            ("n", ["10.0.0", "10.1.0"]),
        ] {
            let items = of(typed);
            let found: Vec<_> = labels(&items).iter().map(|(label, _)| *label).collect();
            assert_eq!(found[..2], first, "{typed}");
        }
    }

    /// R26: a new name brings its version, with the quotes between; one that has a version, or whose rest stays, does not.
    #[test]
    fn r26_a_new_name_brings_its_version() {
        let put_at = |marked: &str, is_whole: bool| {
            let caret = marked.find('|').expect("a caret");
            let text = format!("{{\"dependencies\": {{{}}}}}", marked.replacen('|', "", 1));
            let caret = caret + "{\"dependencies\": {".len();
            let start = start_at(&text, caret).expect("a string");
            // Tab takes the word with the quote after it.
            let end = if is_whole { text.len() - 2 } else { caret };
            let (range, new) = put(&text, start, end, "react", Some("19.1.0")).unwrap();
            let all = format!("{}{new}{}", &text[..range.start], &text[range.end..]);
            all["{\"dependencies\": {".len()..all.len() - 2].to_owned()
        };
        let with_version = r#""react": "^19.1.0""#;
        assert_eq!(put_at(r#""re|""#, false), with_version);
        assert_eq!(put_at(r#""re|dux""#, true), with_version);
        assert_eq!(put_at(r#""re|dux""#, false), r#""reactdux""#);
        assert_eq!(put_at(r#""re|" : "1""#, false), r#""react" : "1""#);
        let is_open = put("{\"dependencies\": {\"re", 19, 21, "react", Some("19.1.0"));
        assert_eq!(is_open, Some((19..21, "react".into())));
        assert_eq!(put("{}", 1, 1, "react", None), None);
    }
}
