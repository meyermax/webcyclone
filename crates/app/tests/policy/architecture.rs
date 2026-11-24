//! AR-1 and AR-3: which of our crates may depend on which, checked on `cargo metadata`.
//!
//! The rules cover normal, build and dev dependencies alike. Tests that need several crates, such
//! as a built-in plugin together with the registry, live in `crates/app/tests`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::Value;

use crate::workspace::{self, list, text};

const PLUGIN_API: &str = "webcyclone-plugin-api";
const PLUGIN_API_BINDGEN: &str = "webcyclone-plugin-api-bindgen";
const CORE: &str = "webcyclone-core";
const UI: &str = "webcyclone-ui";
const EDITOR: &str = "webcyclone-editor";
const PLUGIN_HOST: &str = "webcyclone-plugin-host";
const CONTROL_API: &str = "webcyclone-control-api";
const APP: &str = "webcyclone-app";
const APP_BENCHMARK: &str = "webcyclone-app-benchmark";

const BUILTIN_DIR: &str = "crates/builtin/";

/// Crates that work without a user interface: GPUI is not in their dependency graph at all.
const WITHOUT_GPUI: [&str; 2] = [PLUGIN_API, CORE];

/// Crates for the developers only: they are not a part of the application.
const TOOLS: [&str; 2] = [PLUGIN_API_BINDGEN, APP_BENCHMARK];

/// Which of our crates a crate may depend on.
#[derive(Debug, PartialEq)]
enum Allowed {
    Only(&'static [&'static str]),
    Everything,
}

fn allowed(krate: &Crate) -> Option<Allowed> {
    Some(match krate.name.as_str() {
        PLUGIN_API | PLUGIN_API_BINDGEN | APP_BENCHMARK => Allowed::Only(&[]),
        CORE => Allowed::Only(&[PLUGIN_API]),
        UI => Allowed::Only(&[CORE]),
        EDITOR => Allowed::Only(&[CORE, UI]),
        // Placeholders until stages 4 and 5.
        PLUGIN_HOST | CONTROL_API => Allowed::Only(&[]),
        APP => Allowed::Everything,
        _ if krate.is_builtin() => Allowed::Only(&[PLUGIN_API]),
        _ => return None,
    })
}

#[derive(Debug, Clone)]
struct Crate {
    name: String,
    /// Directory relative to the workspace root, with `/` as the separator.
    dir: String,
    /// Our crates this crate depends on.
    own_dependencies: Vec<OwnDependency>,
    features: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone)]
struct OwnDependency {
    name: String,
    optional: bool,
}

impl Crate {
    fn is_builtin(&self) -> bool {
        self.dir.starts_with(BUILTIN_DIR)
    }

    /// The feature of the application that switches this built-in plugin on.
    fn builtin_feature(&self) -> String {
        let dir = self.dir.trim_start_matches(BUILTIN_DIR);
        format!("builtin-{}", dir.replace('_', "-"))
    }
}

/// The members of the workspace.
fn crates(metadata: &Value) -> Vec<Crate> {
    let packages = workspace::members(metadata);
    let names: BTreeSet<_> = packages.iter().map(|p| text(p, "name")).collect();
    let root = text(metadata, "workspace_root");

    packages
        .iter()
        .map(|package| Crate {
            name: text(package, "name").to_owned(),
            dir: text(package, "manifest_path")
                .trim_start_matches(root)
                .trim_end_matches("Cargo.toml")
                .replace('\\', "/")
                .trim_matches('/')
                .to_owned(),
            own_dependencies: list(package, "dependencies")
                .iter()
                .filter(|dependency| names.contains(text(dependency, "name")))
                .map(|dependency| OwnDependency {
                    name: text(dependency, "name").to_owned(),
                    optional: dependency["optional"] == Value::Bool(true),
                })
                .collect(),
            features: package["features"]
                .as_object()
                .expect("features is a map")
                .iter()
                .map(|(feature, enables)| {
                    let enables = enables.as_array().expect("a feature enables a list");
                    let enables = enables.iter().filter_map(Value::as_str);
                    (feature.clone(), enables.map(str::to_owned).collect())
                })
                .collect(),
        })
        .collect()
}

/// AR-1, AR-3: the dependencies between our crates that the architecture does not allow.
fn direction_violations(crates: &[Crate]) -> Vec<String> {
    let mut violations = Vec::new();
    for krate in crates {
        let Some(allowed) = allowed(krate) else {
            violations.push(format!(
                "{} ({}) has no dependency rule: add one to crates/app/tests/policy/architecture.rs",
                krate.name, krate.dir
            ));
            continue;
        };
        let Allowed::Only(allowed) = allowed else {
            continue;
        };
        for dependency in &krate.own_dependencies {
            if !allowed.contains(&dependency.name.as_str()) {
                let allowed = match allowed {
                    [] => "none of our crates".to_owned(),
                    allowed => allowed.join(", "),
                };
                violations.push(format!(
                    "{} must not depend on {}; allowed: {allowed}",
                    krate.name, dependency.name
                ));
            }
        }
    }
    violations
}

/// AR-1: the application uses every crate, and each built-in plugin has its own default feature.
fn app_violations(crates: &[Crate]) -> Vec<String> {
    let Some(app) = crates.iter().find(|krate| krate.name == APP) else {
        return vec![format!("{APP} is not in the workspace")];
    };
    let no_features = Vec::new();
    let default = app.features.get("default").unwrap_or(&no_features);

    let mut violations = Vec::new();
    for krate in crates.iter().filter(|krate| krate.name != APP) {
        let name = &krate.name;
        let uses: Vec<_> = app
            .own_dependencies
            .iter()
            .filter(|dependency| dependency.name == *name)
            .collect();
        if TOOLS.contains(&name.as_str()) {
            if !uses.is_empty() {
                violations.push(format!("{APP} must not depend on the tool {name}"));
            }
            continue;
        }
        if uses.is_empty() {
            violations.push(format!("{APP} does not depend on {name}"));
        }
        if !krate.is_builtin() {
            continue;
        }

        if uses.iter().any(|dependency| !dependency.optional) {
            violations.push(format!(
                "{APP} must declare the built-in plugin {name} as an optional dependency"
            ));
        }
        let feature = krate.builtin_feature();
        let enables = app.features.get(&feature);
        if enables.is_none_or(|enables| *enables != [format!("dep:{name}")]) {
            violations.push(format!(
                "{APP} must have the feature `{feature} = [\"dep:{name}\"]`, found: {enables:?}"
            ));
        }
        if !default.contains(&feature) {
            violations.push(format!("`{feature}` is not a default feature of {APP}"));
        }
        for (other, enables) in &app.features {
            let enabled = enables.iter().any(|enabled| {
                enabled.trim_start_matches("dep:") == name
                    || (other != "default" && *enabled == feature)
            });
            if enabled && *other != feature {
                violations.push(format!(
                    "the feature `{other}` of {APP} must not switch the built-in plugin {name} on"
                ));
            }
        }
    }
    violations
}

/// The shortest dependency path from each crate of `WITHOUT_GPUI` to a GPUI crate, if there is one.
fn gpui_violations(metadata: &Value) -> Vec<String> {
    let names: BTreeMap<_, _> = list(metadata, "packages")
        .iter()
        .map(|package| (text(package, "id"), text(package, "name")))
        .collect();
    let nodes: BTreeMap<_, _> = list(&metadata["resolve"], "nodes")
        .iter()
        .map(|node| (text(node, "id"), list(node, "deps")))
        .collect();

    let mut violations = Vec::new();
    for start in WITHOUT_GPUI {
        let Some((&id, _)) = names.iter().find(|(_, name)| **name == start) else {
            violations.push(format!("{start} is not in the workspace"));
            continue;
        };
        let mut queue = VecDeque::from([vec![id]]);
        let mut seen = BTreeSet::from([id]);
        while let Some(path) = queue.pop_front() {
            let last = path[path.len() - 1];
            if is_gpui(names[last]) {
                let path: Vec<_> = path.iter().map(|id| names[id]).collect();
                violations.push(format!(
                    "{start} must work without GPUI: {}",
                    path.join(" -> ")
                ));
                break;
            }
            for dependency in nodes[last] {
                let id = text(dependency, "pkg");
                if seen.insert(id) {
                    queue.push_back([path.as_slice(), &[id]].concat());
                }
            }
        }
    }
    violations
}

fn is_gpui(package: &str) -> bool {
    package == "gpui" || package.starts_with("gpui-") || package.starts_with("gpui_")
}

fn assert_none(violations: Vec<String>) {
    assert!(
        violations.is_empty(),
        "the architecture rules are broken:\n  {}",
        violations.join("\n  ")
    );
}

#[test]
fn ar1_ar3_our_crates_depend_on_each_other_only_as_the_architecture_allows() {
    assert_none(direction_violations(&crates(&workspace::metadata())));
}

#[test]
fn ar1_the_app_puts_each_builtin_plugin_behind_its_own_default_feature() {
    let crates = crates(&workspace::metadata());
    assert!(crates.iter().any(Crate::is_builtin), "{crates:?}");
    assert_none(app_violations(&crates));
}

#[test]
fn ar1_core_and_plugin_api_do_not_depend_on_gpui() {
    let metadata = workspace::metadata();
    assert!(
        list(&metadata, "packages")
            .iter()
            .any(|package| is_gpui(text(package, "name"))),
        "GPUI is in the graph of the whole workspace, otherwise this test checks nothing"
    );
    assert_none(gpui_violations(&metadata));
}

#[test]
fn the_stage_0_prototype_is_not_in_the_workspace() {
    let crates = crates(&workspace::metadata());
    assert!(
        crates.iter().all(|krate| krate.dir.starts_with("crates/")),
        "{crates:?}"
    );
}

/// The checks themselves: each kind of violation is found and named.
mod detection {
    use super::*;

    fn krate(name: &str, dir: &str, own_dependencies: &[&str]) -> Crate {
        Crate {
            name: name.to_owned(),
            dir: dir.to_owned(),
            own_dependencies: own_dependencies
                .iter()
                .map(|name| OwnDependency {
                    name: (*name).to_owned(),
                    optional: name.starts_with("webcyclone-builtin-"),
                })
                .collect(),
            features: BTreeMap::new(),
        }
    }

    fn themes(own_dependencies: &[&str]) -> Crate {
        krate(
            "webcyclone-builtin-themes",
            "crates/builtin/themes",
            own_dependencies,
        )
    }

    fn app(own_dependencies: &[&str], features: &[(&str, &[&str])]) -> Crate {
        Crate {
            features: features
                .iter()
                .map(|(feature, enables)| {
                    let enables = enables.iter().map(|name| (*name).to_owned());
                    ((*feature).to_owned(), enables.collect())
                })
                .collect(),
            ..krate(APP, "crates/app", own_dependencies)
        }
    }

    #[test]
    fn ar1_a_core_crate_that_depends_on_a_builtin_plugin_is_reported() {
        for name in [PLUGIN_API, CORE, UI, EDITOR, PLUGIN_HOST, CONTROL_API] {
            let violations =
                direction_violations(&[krate(name, "crates/x", &["webcyclone-builtin-themes"])]);
            assert_eq!(violations.len(), 1, "{violations:?}");
            let expected = format!("{name} must not depend on webcyclone-builtin-themes");
            assert!(violations[0].starts_with(&expected), "{violations:?}");
        }
    }

    #[test]
    fn ar3_a_builtin_plugin_that_bypasses_the_plugin_api_is_reported() {
        assert!(direction_violations(&[themes(&[PLUGIN_API])]).is_empty());
        for name in [CORE, UI, EDITOR, APP, "webcyclone-builtin-project-tree"] {
            assert_eq!(
                direction_violations(&[themes(&[PLUGIN_API, name])]),
                [format!(
                    "webcyclone-builtin-themes must not depend on {name}; allowed: webcyclone-plugin-api"
                )]
            );
        }
    }

    #[test]
    fn ar1_a_crate_without_a_rule_is_reported() {
        let violations = direction_violations(&[krate("webcyclone-new", "crates/new", &[])]);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(
            violations[0].starts_with("webcyclone-new (crates/new) has no dependency rule"),
            "{violations:?}"
        );
    }

    #[test]
    fn ar1_a_builtin_plugin_that_cannot_be_switched_off_is_reported() {
        let name = "webcyclone-builtin-themes";
        let dep: &[&str] = &["dep:webcyclone-builtin-themes"];
        let good = app(
            &[name],
            &[("default", &["builtin-themes"]), ("builtin-themes", dep)],
        );
        assert!(app_violations(&[good.clone(), themes(&[])]).is_empty());

        let mut not_optional = good;
        not_optional.own_dependencies[0].optional = false;
        let broken: [(Crate, &str); 5] = [
            (not_optional, "as an optional dependency"),
            (
                app(&[name], &[("default", &[]), ("builtin-themes", dep)]),
                "is not a default feature",
            ),
            (
                app(&[name], &[("default", &["builtin-themes"])]),
                "must have the feature `builtin-themes",
            ),
            (
                app(
                    &[name],
                    &[
                        ("default", &["builtin-themes"]),
                        ("builtin-themes", dep),
                        ("extra", &["builtin-themes"]),
                    ],
                ),
                "the feature `extra`",
            ),
            (
                app(
                    &[],
                    &[("default", &["builtin-themes"]), ("builtin-themes", dep)],
                ),
                "does not depend on webcyclone-builtin-themes",
            ),
        ];
        for (app, expected) in broken {
            let violations = app_violations(&[app, themes(&[])]);
            assert_eq!(violations.len(), 1, "{violations:?}");
            assert!(violations[0].contains(expected), "{violations:?}");
        }
    }

    #[test]
    fn ar1_the_app_does_not_depend_on_a_tool_and_no_crate_does() {
        for name in TOOLS {
            let tool = krate(name, "crates/tool", &[]);
            assert!(app_violations(&[app(&[], &[]), tool.clone()]).is_empty());
            assert_eq!(
                app_violations(&[app(&[name], &[]), tool]),
                [format!("webcyclone-app must not depend on the tool {name}")]
            );
            for krate_name in [PLUGIN_API, CORE, UI, EDITOR, PLUGIN_HOST, CONTROL_API] {
                let violations = direction_violations(&[krate(krate_name, "crates/x", &[name])]);
                assert_eq!(violations.len(), 1, "{violations:?}");
            }
            for used in [
                PLUGIN_API,
                CORE,
                UI,
                EDITOR,
                APP,
                "webcyclone-builtin-themes",
            ] {
                let violations = direction_violations(&[krate(name, "crates/tool", &[used])]);
                assert_eq!(violations.len(), 1, "{violations:?}");
            }
        }
    }

    #[test]
    fn ar1_gpui_behind_another_dependency_of_the_core_is_reported_with_the_path() {
        let package = |name: &str| serde_json::json!({ "id": name, "name": name });
        let node = |name: &str, deps: &[&str]| {
            let deps: Vec<_> = deps
                .iter()
                .map(|id| serde_json::json!({ "pkg": id }))
                .collect();
            serde_json::json!({ "id": name, "deps": deps })
        };
        let metadata = serde_json::json!({
            "packages": [package(PLUGIN_API), package(CORE), package("helper"), package("gpui-pre")],
            "resolve": { "nodes": [
                node(PLUGIN_API, &[]),
                node(CORE, &[PLUGIN_API, "helper"]),
                node("helper", &["gpui-pre"]),
                node("gpui-pre", &[]),
            ] },
        });
        assert_eq!(
            gpui_violations(&metadata),
            ["webcyclone-core must work without GPUI: webcyclone-core -> helper -> gpui-pre"]
        );
    }
}
