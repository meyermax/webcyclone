//! The program that a run is (R3, R18, docs/decisions/0201). Reads the disk: not on the thread that draws.

use std::path::{Path, PathBuf};

use webcyclone_plugin_api::processes::{EnvironmentVariable, ProcessCommand};

use super::model::{Configuration, Kind};
use crate::test_runs::words;

/// What a run needs to know of the project.
pub struct Around<'a> {
    /// The root of the project.
    pub root: &'a Path,
    /// Node.js, Bun or Deno that the person chose; empty: the first Node.js in their `PATH`.
    pub node: &'a str,
    /// The package manager of a directory: `npm`, `pnpm`, `yarn` or `bun`.
    pub manager: &'a dyn Fn(&Path) -> String,
}

/// Why a run is no program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// A field that it needs is empty: its key.
    Empty(&'static str),
    /// This file or directory is not there.
    Missing(PathBuf),
    /// Tests and several runs at once are started otherwise.
    NoProgram,
}

/// The nearest directory with a `package.json` above a file, up to the root of the project; else the root.
fn package_above(file: &Path, root: &Path) -> PathBuf {
    let above = file.ancestors().skip(1);
    let mut above = above.take_while(|directory| directory.starts_with(root));
    let found = above.find(|directory| directory.join("package.json").is_file());
    found.unwrap_or(root).to_owned()
}

/// The option with which Node.js runs a file of TypeScript when the project has a program for it: Node.js itself takes the
/// types away since its version 22.18, and does not know decorators nor the paths of `tsconfig.json`.
fn loader(file: &Path, directory: &Path, options: &[String]) -> Option<&'static str> {
    let extension = file.extension().and_then(|extension| extension.to_str());
    if !matches!(extension, Some("ts" | "tsx" | "mts" | "cts" | "jsx")) {
        return None;
    }
    // The person says how themselves.
    let is_said = |option: &String| {
        let name = option.split('=').next().unwrap_or(option);
        matches!(
            name,
            "--import" | "--require" | "-r" | "--loader" | "--experimental-loader"
        )
    };
    if options.iter().any(is_said) {
        return None;
    }
    let is_there = |package: &str| {
        let mut above = directory.ancestors();
        above.any(|directory| directory.join("node_modules").join(package).is_dir())
    };
    let known = [
        ("tsx", "--import=tsx"),
        ("ts-node", "--require=ts-node/register"),
    ];
    known
        .into_iter()
        .find_map(|(package, option)| is_there(package).then_some(option))
}

/// What a script of the `package.json` of a directory says; `None`: it has none, or the file cannot be read.
pub fn script_of(package: &Path, script: &str) -> Option<String> {
    let manifest = std::fs::read_to_string(package.join("package.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&manifest).ok()?;
    let text = manifest["scripts"][script].as_str()?;
    Some(text.to_owned())
}

/// The program of a run, with the directory and the variables.
pub fn program_of(
    configuration: &Configuration,
    around: &Around<'_>,
) -> Result<ProcessCommand, Wrong> {
    let root = around.root;
    let own = &configuration.directory;
    let chosen = (!own.is_empty()).then(|| root.join(own));
    if let Some(directory) = chosen.as_ref().filter(|directory| !directory.is_dir()) {
        return Err(Wrong::Missing(directory.clone()));
    }
    let mut environment = Vec::new();
    let (program, arguments, directory) = match &configuration.kind {
        Kind::Node {
            file,
            options,
            arguments,
        } => {
            if file.trim().is_empty() {
                return Err(Wrong::Empty("file"));
            }
            let file = root.join(file.trim());
            if !file.is_file() {
                return Err(Wrong::Missing(file));
            }
            let directory = chosen.unwrap_or_else(|| package_above(&file, root));
            let node = match around.node.trim() {
                "" => "node",
                node => node,
            };
            let name = Path::new(node).file_stem().and_then(|name| name.to_str());
            // Bun and Deno run TypeScript themselves; Deno asks before it reads a file when nothing is allowed.
            let mut all: Vec<String> = match name {
                Some("bun") => vec!["run".into()],
                Some("deno") => vec!["run".into(), "--allow-all".into()],
                _ => Vec::new(),
            };
            let is_node = all.is_empty();
            let options = words(options);
            let loader = is_node
                .then(|| loader(&file, &directory, &options))
                .flatten();
            all.extend(options);
            all.extend(loader.map(str::to_owned));
            all.push(file.to_string_lossy().into_owned());
            all.extend(words(arguments));
            (node.to_owned(), all, directory)
        }
        Kind::Npm {
            package,
            script,
            arguments,
            options,
        } => {
            if script.trim().is_empty() {
                return Err(Wrong::Empty("script"));
            }
            // An empty path would add a slash to the root.
            let package = match package.trim() {
                "" => root.to_owned(),
                package => root.join(package),
            };
            let manifest = package.join("package.json");
            if !manifest.is_file() {
                return Err(Wrong::Missing(manifest));
            }
            let manager = (around.manager)(&package);
            let mut all = vec!["run".to_owned(), script.trim().to_owned()];
            let own = words(arguments);
            // The others give the script what stands after its name.
            if manager == "npm" && !own.is_empty() {
                all.push("--".into());
            }
            all.extend(own);
            if !options.trim().is_empty() {
                environment.push(EnvironmentVariable::set("NODE_OPTIONS", options.trim()));
            }
            (manager, all, chosen.unwrap_or(package))
        }
        Kind::Command { line } => {
            if line.trim().is_empty() {
                return Err(Wrong::Empty("command"));
            }
            // By its name: the terminal starts it with the `PATH` of the shell of the person.
            let all = vec!["-c".to_owned(), line.clone()];
            (
                "sh".to_owned(),
                all,
                chosen.unwrap_or_else(|| root.to_owned()),
            )
        }
        Kind::Tests(_) | Kind::Compound { .. } => return Err(Wrong::NoProgram),
    };
    let own = configuration.environment.iter();
    environment.extend(own.map(|(name, value)| EnvironmentVariable::set(name, value)));
    Ok(ProcessCommand {
        directory: Some(directory.to_string_lossy().into_owned()),
        environment,
        ..ProcessCommand::new(program, arguments)
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    struct Project(tempfile::TempDir, &'static str);

    impl Project {
        fn new(files: &[&str]) -> Self {
            let project = Self(tempfile::tempdir().unwrap(), "");
            for file in files {
                let file = project.0.path().join(file);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, "{}").unwrap();
            }
            project
        }

        fn command(&self, configuration: &Configuration) -> Result<ProcessCommand, Wrong> {
            let around = Around {
                root: self.0.path(),
                node: self.1,
                manager: &|directory| match directory.ends_with("web") {
                    true => "pnpm".into(),
                    false => "npm".into(),
                },
            };
            program_of(configuration, &around)
        }

        /// The directory from the root, the program and its arguments, with `ROOT` for the root.
        fn said(&self, kind: Kind) -> String {
            let command = self.command(&Configuration::new("a", kind)).unwrap();
            let root = self.0.path().to_string_lossy().into_owned();
            let directory = command.directory.unwrap();
            let words = [vec![directory, command.program], command.arguments].concat();
            words.join(" ").replace(&root, "ROOT")
        }
    }

    fn node(file: &str, options: &str) -> Kind {
        Kind::Node {
            file: file.into(),
            options: options.into(),
            arguments: "--port 1 'a b'".into(),
        }
    }

    /// RN-10, RN-91: a file runs in the directory of its package, TypeScript with the program that the project has for it,
    /// unless the person says how.
    #[test]
    fn r3_rn10_the_program_of_a_file() {
        let project = Project::new(&[
            "package.json",
            "a.js",
            "api/package.json",
            "api/src/main.ts",
            "api/node_modules/tsx/package.json",
            "b.ts",
        ]);
        let said = |file: &str, options: &str| project.said(node(file, options));
        assert_eq!(said("a.js", ""), "ROOT node ROOT/a.js --port 1 a b");
        assert_eq!(
            said("api/src/main.ts", "--trace-warnings"),
            "ROOT/api node --trace-warnings --import=tsx ROOT/api/src/main.ts --port 1 a b"
        );
        assert_eq!(
            said("api/src/main.ts", "--require ./hook.js"),
            "ROOT/api node --require ./hook.js ROOT/api/src/main.ts --port 1 a b"
        );
        assert_eq!(said("b.ts", ""), "ROOT node ROOT/b.ts --port 1 a b");
        let wrong = |kind| project.command(&Configuration::new("a", kind)).unwrap_err();
        assert_eq!(wrong(node(" ", "")), Wrong::Empty("file"));
        let missing = project.0.path().join("c.js");
        assert_eq!(wrong(node("c.js", "")), Wrong::Missing(missing));
        assert_eq!(wrong(Kind::Compound { runs: Vec::new() }), Wrong::NoProgram);
    }

    /// RN-90: Bun and Deno run a file with their own command, and need no program for TypeScript.
    #[test]
    fn r18_rn90_the_other_runtimes() {
        let mut project = Project::new(&["package.json", "a.ts", "node_modules/tsx/package.json"]);
        let said = |project: &Project| project.said(node("a.ts", "--watch"));
        project.1 = "/opt/node";
        assert!(said(&project).starts_with("ROOT /opt/node --watch --import=tsx ROOT/a.ts"));
        project.1 = "/opt/bun";
        assert_eq!(
            said(&project),
            "ROOT /opt/bun run --watch ROOT/a.ts --port 1 a b"
        );
        project.1 = "/opt/deno";
        assert_eq!(
            said(&project),
            "ROOT /opt/deno run --allow-all --watch ROOT/a.ts --port 1 a b"
        );
    }

    /// RN-11, RN-12: a script runs where its `package.json` is, with the manager of that directory; the variables and the
    /// directory of the person come over it.
    #[test]
    fn r3_rn11_the_program_of_a_script() {
        let project = Project::new(&["package.json", "web/package.json", "other/a"]);
        let script = |package: &str, arguments: &str| Kind::Npm {
            package: package.into(),
            script: "dev".into(),
            arguments: arguments.into(),
            options: String::new(),
        };
        assert_eq!(project.said(script("", "")), "ROOT npm run dev");
        assert_eq!(
            project.said(script("", "--port 1")),
            "ROOT npm run dev -- --port 1"
        );
        assert_eq!(
            project.said(script("web", "--port 1")),
            "ROOT/web pnpm run dev --port 1"
        );
        let own = Configuration {
            directory: "other".into(),
            environment: vec![("PORT".into(), "1".into())],
            ..Configuration::new(
                "a",
                Kind::Npm {
                    package: "web".into(),
                    script: "dev".into(),
                    arguments: String::new(),
                    options: "--inspect".into(),
                },
            )
        };
        let command = project.command(&own).unwrap();
        assert!(command.directory.unwrap().ends_with("/other"));
        assert_eq!(
            command.environment,
            [
                EnvironmentVariable::set("NODE_OPTIONS", "--inspect"),
                EnvironmentVariable::set("PORT", "1"),
            ]
        );
        let gone = project.0.path().join("gone");
        let without = Configuration {
            directory: "gone".into(),
            ..own
        };
        assert_eq!(project.command(&without), Err(Wrong::Missing(gone)));
        let line = Kind::Command {
            line: "ls | wc".into(),
        };
        assert_eq!(project.said(line), "ROOT sh -c ls | wc");
    }
}
