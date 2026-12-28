//! The runs of a project and their list (docs/decisions/0201). The texts of a run are as the person types them: options and
//! arguments are lines that are cut into words when the run starts.

use std::collections::BTreeSet;

/// In a text of a run: what the person types when it starts (RN-19).
pub const PROMPT: &str = "$Prompt$";
/// So many temporary runs are kept: the oldest one makes room (RN-07).
pub const LIMIT_OF_TEMPORARY: usize = 5;

/// Which tests a run has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tests {
    /// A file or a directory, from the root of the project; empty: all of the project.
    pub path: String,
    /// The names of a suite or of a test from the outermost suite on; empty: everything that `path` has. `*` in a name
    /// stands for what only the run knows of it, `\*` for the sign.
    pub names: Vec<String>,
    /// The names are the ones of a suite.
    pub is_suite: bool,
}

/// What a run is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A file of JavaScript or TypeScript (RN-10, RN-91).
    Node {
        /// From the root of the project, or a whole path.
        file: String,
        /// The options of Node.js itself.
        options: String,
        arguments: String,
    },
    /// Scripts of a `package.json` (RN-11).
    Npm {
        /// The directory of the `package.json`, from the root of the project; empty: the root.
        package: String,
        script: String,
        arguments: String,
        /// `NODE_OPTIONS` of the script.
        options: String,
    },
    Tests(Tests),
    /// A line for the shell of the person.
    Command {
        line: String,
    },
    /// Several runs at once, by their names (RN-17).
    Compound {
        runs: Vec<String>,
    },
}

impl Kind {
    /// What the files and the lists call it.
    pub fn id(&self) -> &'static str {
        match self {
            Self::Node { .. } => "node",
            Self::Npm { .. } => "npm",
            Self::Tests(_) => "tests",
            Self::Command { .. } => "command",
            Self::Compound { .. } => "compound",
        }
    }

    /// A new one of a kind, with nothing in it.
    pub fn empty(id: &str) -> Option<Self> {
        let nothing = String::new;
        Some(match id {
            "node" => Self::Node {
                file: nothing(),
                options: nothing(),
                arguments: nothing(),
            },
            "npm" => Self::Npm {
                package: nothing(),
                script: nothing(),
                arguments: nothing(),
                options: nothing(),
            },
            "tests" => Self::Tests(Tests::default()),
            "command" => Self::Command { line: nothing() },
            "compound" => Self::Compound { runs: Vec::new() },
            _ => return None,
        })
    }
}

/// What is done before a run (RN-16).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Another run, to its end.
    Run(String),
    /// A script of the `package.json` of a directory.
    Script { package: String, script: String },
}

/// A run with its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Configuration {
    /// One run of a project has it.
    pub name: String,
    pub kind: Kind,
    /// Where the program runs, from the root of the project; empty: where its kind wants it.
    pub directory: String,
    /// The variables that the program gets besides the ones it has anyway.
    pub environment: Vec<(String, String)>,
    pub before: Vec<Step>,
    /// A second start does not end the first one (RN-18).
    pub may_repeat: bool,
    /// The folder of the list it stands in; empty: in none.
    pub folder: String,
    /// It was made by a run from the code and goes when others come (RN-07).
    pub is_temporary: bool,
    /// It is a file of the project, which goes into version control (RN-14).
    pub is_shared: bool,
    /// It is a file of WebStorm, which is only read (RN-15, [`super::webstorm`]): a change makes it a run of the person.
    pub is_of_webstorm: bool,
}

impl Configuration {
    pub fn new(name: impl Into<String>, kind: Kind) -> Self {
        Self {
            name: name.into(),
            kind,
            directory: String::new(),
            environment: Vec::new(),
            before: Vec::new(),
            may_repeat: false,
            folder: String::new(),
            is_temporary: false,
            is_shared: false,
            is_of_webstorm: false,
        }
    }

    /// The run of a script that stands before another one.
    pub fn of_a_script(package: &str, script: &str) -> Self {
        let kind = Kind::Npm {
            package: package.to_owned(),
            script: script.to_owned(),
            arguments: String::new(),
            options: String::new(),
        };
        Self::new(script, kind)
    }

    /// The texts that may have macros in them (RN-19): not the names of a script or of a test.
    pub fn texts_mut(&mut self) -> Vec<&mut String> {
        let mut texts = match &mut self.kind {
            Kind::Node {
                file,
                options,
                arguments,
            } => vec![file, options, arguments],
            Kind::Npm {
                arguments, options, ..
            } => vec![arguments, options],
            Kind::Command { line } => vec![line],
            Kind::Tests(_) | Kind::Compound { .. } => Vec::new(),
        };
        texts.push(&mut self.directory);
        texts.extend(self.environment.iter_mut().map(|(_, value)| value));
        texts
    }

    /// Whether the person has to say something before it starts: [`PROMPT`].
    pub fn asks(&self) -> bool {
        let mut run = self.clone();
        run.texts_mut().iter().any(|text| text.contains(PROMPT))
    }

    /// Whether somebody keeps the run for its person: a file of the project or of WebStorm.
    pub fn is_a_file(&self) -> bool {
        self.is_shared || self.is_of_webstorm
    }

    /// Whether a run of the code is this one, whatever options the person gave it: the same script, file or test.
    fn is_the_same_code(&self, other: &Self) -> bool {
        match (&self.kind, &other.kind) {
            (Kind::Node { file, .. }, Kind::Node { file: other, .. }) => file == other,
            (
                Kind::Npm {
                    package, script, ..
                },
                Kind::Npm {
                    package: other,
                    script: other_script,
                    ..
                },
            ) => (package, script) == (other, other_script),
            (one, other) => one == other,
        }
    }

    /// The names of the runs that this one starts or waits for.
    fn others(&self) -> impl Iterator<Item = &str> {
        let steps = self.before.iter().filter_map(|step| match step {
            Step::Run(name) => Some(name.as_str()),
            Step::Script { .. } => None,
        });
        let own: &[String] = match &self.kind {
            Kind::Compound { runs } => runs,
            _ => &[],
        };
        steps.chain(own.iter().map(String::as_str))
    }
}

/// The runs of a project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub all: Vec<Configuration>,
    /// The one that the keys run; `None`: the file in front (RN-04).
    pub selected: Option<String>,
    /// What a new run of a kind begins with (RN-13): at most one of a kind, whose name says nothing.
    pub templates: Vec<Configuration>,
    /// The names of the runs that start when the project opens (RN-22). Only the person says it, no file of the project.
    pub at_start: Vec<String>,
    /// The lines that the person typed into Run Anything (RN-27), the last one first.
    pub recent: Vec<String>,
}

/// So many lines are kept in [`List::recent`].
const LIMIT_OF_RECENT: usize = 20;

impl List {
    pub fn get(&self, name: &str) -> Option<&Configuration> {
        self.all.iter().find(|it| it.name == name)
    }

    pub fn selected(&self) -> Option<&Configuration> {
        self.get(self.selected.as_deref()?)
    }

    /// A new run with what the template of its kind has where the run says nothing itself.
    pub fn from_the_template(&self, new: Configuration) -> Configuration {
        let mut templates = self.templates.iter();
        let Some(template) = templates.find(|it| it.kind.id() == new.kind.id()) else {
            return new;
        };
        let or = |own: &str, other: &str| if own.is_empty() { other } else { own }.to_owned();
        let kind = match (new.kind, &template.kind) {
            (
                Kind::Node {
                    file,
                    options,
                    arguments,
                },
                Kind::Node {
                    options: other,
                    arguments: words,
                    ..
                },
            ) => Kind::Node {
                file,
                options: or(&options, other),
                arguments: or(&arguments, words),
            },
            (
                Kind::Npm {
                    package,
                    script,
                    arguments,
                    options,
                },
                Kind::Npm {
                    arguments: words,
                    options: other,
                    ..
                },
            ) => Kind::Npm {
                package,
                script,
                arguments: or(&arguments, words),
                options: or(&options, other),
            },
            (kind, _) => kind,
        };
        let is_new = new.environment.is_empty();
        Configuration {
            kind,
            directory: or(&new.directory, &template.directory),
            environment: match is_new {
                true => template.environment.clone(),
                false => new.environment,
            },
            before: match new.before.is_empty() {
                true => template.before.clone(),
                false => new.before,
            },
            may_repeat: new.may_repeat || template.may_repeat,
            ..new
        }
    }

    /// A name that nobody has: `api`, `api (1)`.
    pub fn free_name(&self, wanted: &str) -> String {
        let mut names = (1..).map(|number| format!("{wanted} ({number})"));
        match self.get(wanted) {
            None => wanted.to_owned(),
            Some(_) => names
                .find(|name| self.get(name).is_none())
                .unwrap_or_default(),
        }
    }

    /// The run of the code that a person pressed Run at: the one that does the same already, or a temporary one. It is
    /// selected. Its name.
    pub fn of_the_code(&mut self, wanted: Configuration) -> String {
        let mut all = self.all.iter();
        let known = all.find(|it| it.is_the_same_code(&wanted));
        let name = known.map(|it| it.name.clone()).unwrap_or_else(|| {
            let name = self.free_name(&wanted.name);
            let wanted = self.from_the_template(wanted);
            self.all.push(Configuration {
                name: name.clone(),
                is_temporary: true,
                ..wanted
            });
            let temporary = self.all.iter().filter(|it| it.is_temporary).count();
            for _ in LIMIT_OF_TEMPORARY..temporary {
                if let Some(oldest) = self.all.iter().position(|it| it.is_temporary) {
                    self.all.remove(oldest);
                }
            }
            name
        });
        self.selected = Some(name.clone());
        name
    }

    /// A line that the person typed and ran.
    pub fn typed(&mut self, line: &str) {
        self.recent.retain(|it| it != line);
        self.recent.insert(0, line.to_owned());
        self.recent.truncate(LIMIT_OF_RECENT);
    }

    /// Takes a run away; the runs that name it go without it.
    pub fn remove(&mut self, name: &str) {
        self.all.retain(|it| it.name != name);
        self.rename_uses(name, None);
        if self.selected.as_deref() == Some(name) {
            self.selected = self.all.first().map(|it| it.name.clone());
        }
    }

    /// A run has another name: the ones that name it follow.
    pub fn renamed(&mut self, before: &str, after: &str) {
        self.rename_uses(before, Some(after));
        if self.selected.as_deref() == Some(before) {
            self.selected = Some(after.to_owned());
        }
    }

    fn rename_uses(&mut self, before: &str, after: Option<&str>) {
        self.at_start.retain_mut(|name| match after {
            _ if *name != before => true,
            Some(after) => {
                after.clone_into(name);
                true
            }
            None => false,
        });
        for it in &mut self.all {
            it.before.retain_mut(|step| match (step, after) {
                (Step::Run(name), after) if *name == before => {
                    after.map(|after| after.clone_into(name)).is_some()
                }
                _ => true,
            });
            if let Kind::Compound { runs } = &mut it.kind {
                runs.retain_mut(|name| match after {
                    _ if *name != before => true,
                    Some(after) => {
                        after.clone_into(name);
                        true
                    }
                    None => false,
                });
            }
        }
    }

    /// The runs that starting `name` starts in the end: itself, or the ones of a compound, each once. The name of a run that
    /// is not there is an error.
    pub fn started_by(&self, name: &str) -> Result<Vec<&Configuration>, String> {
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        self.gather(name, &mut seen, &mut found)?;
        Ok(found)
    }

    fn gather<'a>(
        &'a self,
        name: &str,
        seen: &mut BTreeSet<String>,
        found: &mut Vec<&'a Configuration>,
    ) -> Result<(), String> {
        // One that is there already, or that has itself in it.
        if !seen.insert(name.to_owned()) {
            return Ok(());
        }
        let own = self.get(name).ok_or_else(|| name.to_owned())?;
        match &own.kind {
            Kind::Compound { runs } => {
                for name in runs {
                    self.gather(name, seen, found)?;
                }
            }
            _ => found.push(own),
        }
        Ok(())
    }

    /// Whether `name` would wait for itself or start itself, if it had `other` in it.
    pub fn is_a_circle(&self, name: &str, other: &str) -> bool {
        let mut left = vec![other];
        let mut seen = BTreeSet::new();
        while let Some(at) = left.pop() {
            if at == name {
                return true;
            }
            if seen.insert(at)
                && let Some(own) = self.get(at)
            {
                left.extend(own.others());
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str) -> Configuration {
        let line = format!("echo {name}");
        Configuration::new(name, Kind::Command { line })
    }

    fn compound(name: &str, runs: &[&str]) -> Configuration {
        let runs = runs.iter().map(|name| (*name).to_owned()).collect();
        Configuration::new(name, Kind::Compound { runs })
    }

    fn names(list: &List) -> Vec<&str> {
        list.all.iter().map(|it| it.name.as_str()).collect()
    }

    /// RN-07: a run from the code is temporary, the same code is the same run, and the oldest of more than five goes; one that
    /// the person kept stays.
    #[test]
    fn r16_rn07_the_runs_of_the_code() {
        let mut list = List::default();
        list.all.push(command("kept"));
        for name in ["a", "b", "c", "d", "e", "f"] {
            assert_eq!(list.of_the_code(command(name)), name);
        }
        assert_eq!(names(&list), ["kept", "b", "c", "d", "e", "f"]);
        assert_eq!(list.selected.as_deref(), Some("f"));
        assert_eq!(list.of_the_code(command("c")), "c");
        assert_eq!(list.all.len(), 6);
        let other = Configuration {
            name: "c".into(),
            ..command("other")
        };
        assert_eq!(list.of_the_code(other), "c (1)");
        assert_eq!(names(&list), ["kept", "c", "d", "e", "f", "c (1)"]);
    }

    /// RN-07: another file of Node.js is another run, whatever else is alike.
    #[test]
    fn r16_rn07_each_file_has_a_run() {
        let node = |file: &str| {
            let kind = Kind::Node {
                file: file.into(),
                options: String::new(),
                arguments: String::new(),
            };
            Configuration::new(file, kind)
        };
        let mut list = List::default();
        for name in ["a.js", "b.js", "a.js"] {
            assert_eq!(list.of_the_code(node(name)), name);
        }
        assert_eq!(names(&list), ["a.js", "b.js"]);
    }

    /// RN-17: a compound starts each of its runs once, also the ones of another compound in it; a name that is gone is told.
    #[test]
    fn r17_rn17_what_a_compound_starts() {
        let mut list = List {
            all: vec![
                command("api"),
                command("web"),
                compound("both", &["api", "web"]),
                compound("all", &["both", "api", "all"]),
            ],
            at_start: vec!["api".into(), "web".into()],
            ..List::default()
        };
        let started = |list: &List, name: &str| {
            let found = list.started_by(name)?.into_iter();
            Ok::<_, String>(found.map(|it| it.name.clone()).collect::<Vec<_>>())
        };
        assert_eq!(started(&list, "api").unwrap(), ["api"]);
        assert_eq!(started(&list, "all").unwrap(), ["api", "web"]);
        assert_eq!(started(&list, "none"), Err("none".to_owned()));
        assert!(list.is_a_circle("both", "all") && !list.is_a_circle("both", "api"));

        list.all[0].name = "server".into();
        list.renamed("api", "server");
        assert_eq!(list.at_start, ["server", "web"]);
        assert_eq!(started(&list, "all").unwrap(), ["server", "web"]);
        list.selected = Some("web".into());
        list.remove("web");
        assert_eq!(started(&list, "all").unwrap(), ["server"]);
        assert_eq!(list.selected.as_deref(), Some("server"));
        assert_eq!(list.at_start, ["server"]);
    }

    /// RN-27: a line that is typed again is the first one, once; the oldest ones go.
    #[test]
    fn r15_rn27_the_recent_lines() {
        let mut list = List::default();
        for number in 0..30 {
            list.typed(&format!("line {number}"));
        }
        list.typed("line 20");
        assert_eq!(list.recent.len(), LIMIT_OF_RECENT);
        assert_eq!(list.recent[..3], ["line 20", "line 29", "line 28"]);
        let again = list.recent.iter().filter(|line| *line == "line 20").count();
        assert_eq!(again, 1);
    }

    /// RN-13: a run of the code begins with the template of its kind, and is the same run after the person changed its options.
    #[test]
    fn r16_rn13_a_new_run_begins_with_the_template() {
        let npm = |script: &str, options: &str| Kind::Npm {
            package: String::new(),
            script: script.into(),
            arguments: String::new(),
            options: options.into(),
        };
        let mut list = List::default();
        list.templates.push(Configuration {
            environment: vec![("PORT".into(), "3000".into())],
            directory: "apps".into(),
            may_repeat: true,
            ..Configuration::new("", npm("", "--inspect"))
        });
        list.of_the_code(Configuration::new("dev", npm("dev", "")));
        let made = list.get("dev").unwrap().clone();
        assert_eq!(made.kind, npm("dev", "--inspect"));
        assert_eq!(made.environment, [("PORT".to_owned(), "3000".to_owned())]);
        assert_eq!(made.directory, "apps");
        assert!(made.may_repeat && made.is_temporary);
        list.all[0].kind = npm("dev", "--other");
        assert_eq!(
            list.of_the_code(Configuration::new("dev", npm("dev", ""))),
            "dev"
        );
        assert_eq!(list.all.len(), 1);
        let own = Configuration {
            directory: "web".into(),
            ..Configuration::new("own", npm("a", "--own"))
        };
        let own = list.from_the_template(own);
        assert_eq!((own.kind, own.directory), (npm("a", "--own"), "web".into()));
        assert_eq!(list.from_the_template(command("x")), command("x"));
    }

    /// RN-16: the steps before a run follow the names too.
    #[test]
    fn r17_rn16_a_step_follows_its_run() {
        let mut list = List::default();
        list.all.push(command("build"));
        let step = |name: &str| Step::Run(name.to_owned());
        list.all.push(Configuration {
            before: vec![step("build")],
            ..command("api")
        });
        assert!(list.is_a_circle("build", "api"));
        list.renamed("build", "make");
        assert_eq!(list.all[1].before, [step("make")]);
        list.remove("make");
        assert!(list.all[0].before.is_empty());
    }
}
