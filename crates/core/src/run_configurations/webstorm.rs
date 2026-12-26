//! The runs that a project has for WebStorm (RN-15, docs/decisions/0201): the files of `.idea/runConfigurations` and `.run`,
//! and the ones that `.idea/workspace.xml` keeps for the person. They are only read. A kind that this program has no run for
//! is left out, and so is what a run of ours has no field for, such as a Node.js of its own.
//!
//! ```xml
//! <component name="ProjectRunConfigurationManager">
//!   <configuration name="dev" type="js.build_tools.npm" folderName="api">
//!     <package-json value="$PROJECT_DIR$/package.json" />
//!     <command value="run" />
//!     <scripts><script value="start:dev" /></scripts>
//!     <envs><env name="PORT" value="3000" /></envs>
//!   </configuration>
//! </component>
//! ```

use super::model::{Configuration, Kind, Step, Tests};

/// The folders with a file for each run, and the file with the ones of the person.
pub const FOLDERS: [&str; 2] = [".idea/runConfigurations", ".run"];
pub const WORKSPACE: &str = ".idea/workspace.xml";
/// The root of the project in the files.
const ROOT: &str = "$PROJECT_DIR$";

/// An element with what is in it; the texts between the elements are of no use here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Element>,
}

impl Element {
    fn get(&self, name: &str) -> &str {
        let mut all = self.attributes.iter();
        all.find(|(own, _)| own == name)
            .map_or("", |(_, value)| value)
    }

    fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.name == name)
    }

    /// `value` of a child.
    fn value(&self, child: &str) -> &str {
        self.child(child).map_or("", |child| child.get("value"))
    }

    /// `value` of `<option name="…" value="…" />`.
    fn option(&self, name: &str) -> &str {
        let mut options = self.children.iter();
        let option = options.find(|child| child.name == "option" && child.get("name") == name);
        option.map_or("", |option| option.get("value"))
    }

    /// The `value` of each child of a child: `<scripts><script value="…" /></scripts>`.
    fn values(&self, child: &str) -> Vec<String> {
        let all = self.child(child).into_iter().flat_map(|it| &it.children);
        all.map(|it| it.get("value").to_owned()).collect()
    }
}

/// A text of XML without its entities.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        plain += &rest[..at];
        rest = &rest[at + 1..];
        let end = rest.find(';').filter(|end| *end <= 8);
        let sign = end.and_then(|end| match &rest[..end] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            number => {
                let number = number.strip_prefix('#')?;
                let code = match number.strip_prefix('x') {
                    Some(code) => u32::from_str_radix(code, 16),
                    None => number.parse(),
                };
                char::from_u32(code.ok()?)
            }
        });
        match (sign, end) {
            (Some(sign), Some(end)) => {
                plain.push(sign);
                rest = &rest[end + 1..];
            }
            _ => plain.push('&'),
        }
    }
    plain + rest
}

/// The attributes of a tag, after its name.
fn attributes(mut rest: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    while let Some((name, after)) = rest.split_once('=') {
        let after = after.trim_start();
        let Some(quote) = after.chars().next().filter(|sign| "\"'".contains(*sign)) else {
            break;
        };
        let Some((value, after)) = after[1..].split_once(quote) else {
            break;
        };
        found.push((name.trim().to_owned(), plain(value)));
        rest = after;
    }
    found
}

/// Where a tag ends: `>` may stand in a value of an attribute.
fn end_of_the_tag(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, sign) in text.char_indices() {
        match (quote, sign) {
            (None, '>') => return Some(at),
            (None, '"' | '\'') => quote = Some(sign),
            (Some(own), sign) if own == sign => quote = None,
            _ => {}
        }
    }
    None
}

/// The outermost element of a file; `None`: it is no XML. What the file declares of itself, comments and texts are skipped.
fn read_xml(text: &str) -> Option<Element> {
    /// Deeper files are none of WebStorm.
    const DEEPEST: usize = 200;
    let mut open = vec![Element::default()];
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        let skipped = [
            ("<!--", "-->"),
            ("<![CDATA[", "]]>"),
            ("<?", "?>"),
            ("<!", ">"),
        ];
        let skipped = skipped.iter().find(|(start, _)| rest.starts_with(start));
        if let Some((_, end)) = skipped {
            rest = &rest[rest.find(end)? + end.len()..];
            continue;
        }
        let end = end_of_the_tag(rest)?;
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            let own = open.pop().filter(|own| own.name == name.trim_end())?;
            open.last_mut()?.children.push(own);
            continue;
        }
        let (tag, is_closed) = match tag.strip_suffix('/') {
            Some(tag) => (tag, true),
            None => (tag, false),
        };
        let (name, own) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let element = Element {
            name: name.to_owned(),
            attributes: attributes(own),
            children: Vec::new(),
        };
        if is_closed {
            open.last_mut()?.children.push(element);
        } else if open.len() < DEEPEST {
            open.push(element);
        } else {
            return None;
        }
    }
    let document = open.pop().filter(|_| open.is_empty())?;
    document.children.into_iter().next()
}

/// A path of a file as a run of ours has it: from the root of the project.
fn path(text: &str) -> String {
    let path = text.strip_prefix(ROOT).unwrap_or(text);
    match path.len() == text.len() {
        true => text.to_owned(),
        false => path.trim_start_matches('/').to_owned(),
    }
}

/// The root in the middle of a line of words.
fn line(text: &str) -> String {
    text.replace(ROOT, "$ProjectFileDir$")
}

/// The directory of a `package.json`.
fn package(text: &str) -> String {
    let path = path(text);
    let directory = path.strip_suffix("package.json").unwrap_or(&path);
    directory.trim_end_matches('/').to_owned()
}

fn scripts_of(element: &Element) -> String {
    element.values("scripts").join(" ")
}

/// The tests of Jest, Vitest and Mocha.
fn tests(element: &Element) -> Tests {
    // Mocha calls it otherwise.
    let kind = match element.value("scope-kind") {
        "" => element.value("test-kind"),
        kind => kind,
    };
    let of = |child: &str| path(element.value(child));
    let whole = |path: String| Tests {
        path,
        ..Tests::default()
    };
    match kind {
        "DIRECTORY" => whole(of("test-directory")),
        "TEST_FILE" => whole(of("test-file")),
        "SUITE" | "TEST" => {
            let is_suite = kind == "SUITE";
            let mut names = element.values("suite-names");
            names.extend(element.values("test-names"));
            Tests {
                path: of("test-file"),
                // A name is a text here; ours has a sign for what only the run knows.
                names: names
                    .iter()
                    .map(|name| name.replace('\\', "\\\\").replace('*', "\\*"))
                    .collect(),
                is_suite,
            }
        }
        // All of them, from the directory that they run in.
        _ => whole(of("working-dir")),
    }
}

fn kind_of(element: &Element) -> Option<Kind> {
    Some(match element.get("type") {
        "NodeJSConfigurationType" => {
            let file = path(element.get("path-to-js-file"));
            let directory = path(element.get("working-dir"));
            // It is written from the working directory.
            let is_whole = file.starts_with('/') || directory.is_empty();
            let is_of_the_root = element.get("path-to-js-file").starts_with(ROOT);
            Kind::Node {
                file: match is_whole || is_of_the_root {
                    true => file,
                    false => format!("{directory}/{file}"),
                },
                options: line(element.get("node-parameters")),
                arguments: line(element.get("application-parameters")),
            }
        }
        "js.build_tools.npm" => {
            // `install`, `ci` and the others are no scripts.
            let command = element.value("command");
            if !matches!(command, "" | "run" | "run-script") {
                let arguments = line(element.value("arguments"));
                let line = format!("npm {command} {arguments}");
                return Some(Kind::Command {
                    line: line.trim_end().to_owned(),
                });
            }
            Kind::Npm {
                package: package(element.value("package-json")),
                script: scripts_of(element),
                arguments: line(element.value("arguments")),
                options: line(element.value("node-options")),
            }
        }
        "JavaScriptTestRunnerJest"
        | "JavaScriptTestRunnerVitest"
        | "mocha-javascript-test-runner" => Kind::Tests(tests(element)),
        "ShConfigurationType" => {
            let own = line(element.option("SCRIPT_TEXT"));
            let line = match element.option("EXECUTE_SCRIPT_FILE") == "true" || own.is_empty() {
                true => {
                    let file = path(element.option("SCRIPT_PATH"));
                    let options = line(element.option("SCRIPT_OPTIONS"));
                    let quoted = file.replace('\'', r"'\''");
                    format!("sh '{quoted}' {options}").trim_end().to_owned()
                }
                false => own,
            };
            Kind::Command { line }
        }
        "CompoundRunConfigurationType" => {
            let runs = element.children.iter().filter(|it| it.name == "toRun");
            Kind::Compound {
                runs: runs.map(|it| it.get("name").to_owned()).collect(),
            }
        }
        _ => return None,
    })
}

/// The steps that are on: other runs and scripts.
fn steps(element: &Element) -> Vec<Step> {
    let method = element.child("method").into_iter();
    let options = method.flat_map(|method| &method.children);
    let options = options.filter(|option| option.get("enabled") != "false");
    let steps = options.filter_map(|option| match option.get("name") {
        "RunConfigurationTask" => {
            let name = option.get("run_configuration_name");
            (!name.is_empty()).then(|| Step::Run(name.to_owned()))
        }
        "NpmBeforeRunTask" => {
            let script = scripts_of(option);
            (!script.is_empty()).then(|| Step::Script {
                package: package(option.value("package-json")),
                script,
            })
        }
        _ => None,
    });
    steps.collect()
}

fn directory(element: &Element, kind: &Kind) -> String {
    let own = match element.get("type") {
        "ShConfigurationType" => element.option("SCRIPT_WORKING_DIRECTORY"),
        _ => element.get("working-dir"),
    };
    // The framework says where its tests run.
    match kind {
        Kind::Tests(_) => String::new(),
        _ => path(own),
    }
}

/// The runs of a file: the one of a file of [`FOLDERS`], all of [`WORKSPACE`]. The templates and the temporary ones are not
/// among them.
pub fn read(text: &str) -> Vec<Configuration> {
    let Some(root) = read_xml(text) else {
        return Vec::new();
    };
    let is_of_runs = |element: &&Element| {
        element.name == "component"
            && matches!(
                element.get("name"),
                "ProjectRunConfigurationManager" | "RunManager"
            )
    };
    // The workspace has it among other components.
    let component = std::iter::once(&root).chain(&root.children);
    let all = component.filter(is_of_runs).flat_map(|it| &it.children);
    let all = all.filter(|it| {
        it.name == "configuration"
            && it.get("default") != "true"
            && it.get("temporary") != "true"
            && !it.get("name").is_empty()
    });
    let runs = all.filter_map(|element| {
        let kind = kind_of(element)?;
        let variables = element.child("envs").into_iter();
        let variables = variables.flat_map(|envs| &envs.children);
        Some(Configuration {
            directory: directory(element, &kind),
            environment: variables
                .map(|env| (env.get("name").to_owned(), line(env.get("value"))))
                .filter(|(name, _)| !name.is_empty())
                .collect(),
            before: steps(element),
            folder: element.get("folderName").to_owned(),
            is_of_webstorm: true,
            ..Configuration::new(element.get("name"), kind)
        })
    });
    runs.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Configuration {
        let component = format!(
            "<?xml version=\"1.0\"?>\n<!-- a > b -->\n<component name=\"ProjectRunConfigurationManager\">\n{text}\n\
             </component>"
        );
        let mut found = read(&component);
        assert_eq!(found.len(), 1, "{text}");
        found.remove(0)
    }

    /// RN-15: a script with its package, variables and steps; what is typed as an entity is a sign.
    #[test]
    fn r16_rn15_a_script_of_webstorm() {
        let run = one(r#"
            <configuration default="false" name="start &quot;dev&quot;" type="js.build_tools.npm" folderName="api">
              <package-json value="$PROJECT_DIR$/apps/api/package.json" />
              <command value="run" />
              <scripts><script value="start:dev" /></scripts>
              <arguments value="--config $PROJECT_DIR$/a.json" />
              <node-interpreter value="project" />
              <node-options value="--inspect" />
              <envs><env name="PORT" value="3000" /><env name="A" value="1 &lt; 2&#10;" /></envs>
              <method v="2">
                <option name="NpmBeforeRunTask" enabled="true">
                  <package-json value="$PROJECT_DIR$/package.json" />
                  <command value="run" />
                  <scripts><script value="build" /></scripts>
                </option>
                <option name="RunConfigurationTask" enabled="true" run_configuration_name="db" run_configuration_type="x" />
                <option name="RunConfigurationTask" enabled="false" run_configuration_name="off" />
              </method>
            </configuration>"#);
        assert_eq!(run.name, "start \"dev\"");
        assert_eq!(run.folder, "api");
        assert!(run.is_of_webstorm && run.is_a_file() && !run.is_shared);
        let kind = Kind::Npm {
            package: "apps/api".into(),
            script: "start:dev".into(),
            arguments: "--config $ProjectFileDir$/a.json".into(),
            options: "--inspect".into(),
        };
        assert_eq!(run.kind, kind);
        let environment = [("PORT", "3000"), ("A", "1 < 2\n")];
        let environment = environment.map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(run.environment, environment);
        let script = Step::Script {
            package: String::new(),
            script: "build".into(),
        };
        assert_eq!(run.before, [script, Step::Run("db".into())]);
    }

    /// RN-15: a file of Node.js, whose path is from the root or from its directory; tests; a compound; a line of the shell.
    #[test]
    fn r16_rn15_the_other_kinds_of_webstorm() {
        let node = one(
            r#"<configuration name="a" type="NodeJSConfigurationType" path-to-js-file="src/main.ts"
                 working-dir="$PROJECT_DIR$/apps/api" node-parameters="--inspect" application-parameters="--x 1" />"#,
        );
        assert_eq!(node.directory, "apps/api");
        let kind = |file: &str, options: &str, arguments: &str| Kind::Node {
            file: file.into(),
            options: options.into(),
            arguments: arguments.into(),
        };
        assert_eq!(
            node.kind,
            kind("apps/api/src/main.ts", "--inspect", "--x 1")
        );
        let node = one(
            r#"<configuration name="a" type="NodeJSConfigurationType" path-to-js-file="$PROJECT_DIR$/b.js"
                 working-dir="$PROJECT_DIR$/apps" />"#,
        );
        assert_eq!(node.kind, kind("b.js", "", ""));

        let jest = one(r#"<configuration name="t" type="JavaScriptTestRunnerJest">
                 <working-dir value="$PROJECT_DIR$" />
                 <scope-kind value="TEST" />
                 <test-file value="$PROJECT_DIR$/src/a.spec.ts" />
                 <test-names><test-name value="Shop" /><test-name value="2 * 2" /></test-names>
               </configuration>"#);
        let tests = Tests {
            path: "src/a.spec.ts".into(),
            names: vec!["Shop".into(), "2 \\* 2".into()],
            is_suite: false,
        };
        assert_eq!(jest.kind, Kind::Tests(tests));
        let all = one(
            r#"<configuration name="t" type="JavaScriptTestRunnerVitest"><scope-kind value="ALL" />
                 <working-dir value="$PROJECT_DIR$/web" /></configuration>"#,
        );
        assert!(matches!(all.kind, Kind::Tests(tests) if tests.path == "web"));

        let compound = one(
            r#"<configuration name="all" type="CompoundRunConfigurationType">
                 <toRun name="api" type="js.build_tools.npm" /><toRun name="web" type="js.build_tools.npm" />
               </configuration>"#,
        );
        assert!(matches!(compound.kind, Kind::Compound { runs } if runs == ["api", "web"]));

        let shell = |own: &str| {
            let text = format!(
                r#"<configuration name="s" type="ShConfigurationType">{own}</configuration>"#
            );
            match one(&text).kind {
                Kind::Command { line } => line,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            shell(r#"<option name="SCRIPT_TEXT" value="ls &amp;&amp; pwd" />"#),
            "ls && pwd"
        );
        // A sign of the markup between the quotes is a letter.
        assert_eq!(
            shell(r#"<option name="SCRIPT_TEXT" value="ls > a.txt" />"#),
            "ls > a.txt"
        );
        let file = r#"<option name="SCRIPT_TEXT" value="" /><option name="SCRIPT_PATH" value="$PROJECT_DIR$/a.sh" />
                      <option name="SCRIPT_OPTIONS" value="-x" />"#;
        assert_eq!(shell(file), "sh 'a.sh' -x");
        let install = r#"<configuration name="i" type="js.build_tools.npm"><command value="ci" /></configuration>"#;
        assert!(matches!(one(install).kind, Kind::Command { line } if line == "npm ci"));
    }

    /// RN-15: of the workspace only the runs that the person kept; what is no XML and what we have no run for is nothing.
    #[test]
    fn r16_rn15_what_is_no_run() {
        let workspace = r#"<project version="4">
            <component name="Other"><configuration name="x" type="js.build_tools.npm" /></component>
            <component name="RunManager" selected="npm.dev">
              <configuration name="dev" type="js.build_tools.npm"><scripts><script value="dev" /></scripts></configuration>
              <configuration name="temporary" type="js.build_tools.npm" temporary="true" />
              <configuration default="true" type="js.build_tools.npm" />
              <configuration default="true" name="a template" type="js.build_tools.npm" />
              <configuration name="page" type="JavascriptDebugType" uri="http://localhost" />
            </component>
          </project>"#;
        let names: Vec<String> = read(workspace).into_iter().map(|run| run.name).collect();
        assert_eq!(names, ["dev"]);
        for text in ["", "{}", "<a>", "<a></b>", "<a b=\"", "<!-- a", "</a>"] {
            assert_eq!(read(text), [], "{text}");
        }
        let deep = "<a>".repeat(100_000);
        assert_eq!(read(&deep), []);
        assert_eq!(read(&(deep + &"</a>".repeat(100_000))), []);
    }
}
