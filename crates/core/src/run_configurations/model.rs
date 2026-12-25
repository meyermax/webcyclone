//! The runs of a project and their list (docs/decisions/0201). The texts of a run are as the person types them: options and
//! arguments are lines that are cut into words when the run starts.

use std::collections::BTreeSet;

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
}

impl List {
    pub fn get(&self, name: &str) -> Option<&Configuration> {
        self.all.iter().find(|it| it.name == name)
    }

    pub fn selected(&self) -> Option<&Configuration> {
        self.get(self.selected.as_deref()?)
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
        let is_same = |it: &&Configuration| it.kind == wanted.kind;
        let known = self.all.iter().find(is_same).map(|it| it.name.clone());
        let name = known.unwrap_or_else(|| {
            let name = self.free_name(&wanted.name);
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
            selected: None,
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
        assert_eq!(started(&list, "all").unwrap(), ["server", "web"]);
        list.selected = Some("web".into());
        list.remove("web");
        assert_eq!(started(&list, "all").unwrap(), ["server"]);
        assert_eq!(list.selected.as_deref(), Some("server"));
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
