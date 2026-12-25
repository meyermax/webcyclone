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
/// What a built-in plugin sees of the views it draws itself (docs/decisions/0052).
const VIEW_API: &str = "webcyclone-view-api";
const PLUGIN_HOST: &str = "webcyclone-plugin-host";
/// The converter of TypeScript of third-party plugins (docs/decisions/0072): the host of plugins uses it.
const PLUGIN_TYPESCRIPT: &str = "webcyclone-plugin-typescript";
const CONTROL_API: &str = "webcyclone-control-api";
/// The repository of the configuration (docs/decisions/0094).
const CONFIG_REPOSITORY: &str = "webcyclone-config-repository";
const APP: &str = "webcyclone-app";

const BUILTIN_DIR: &str = "crates/builtin/";

/// Crates for the developers only: they are not a part of the application.
const TOOLS: [&str; 1] = [PLUGIN_API_BINDGEN];

/// What a built-in plugin may depend on besides `webcyclone-plugin-api`, as pairs of a plugin and a
/// crate. A third-party crate may have the state of the whole process, such as the grammars or the
/// current language, and a plugin changes the core through it (AR-3). A line here needs a decision
/// (docs/decisions/0016).
const ALLOWED_TO_PLUGINS: &[(&str, &str)] = &[
    // JSON-RPC of the language server: no state of the process (docs/decisions/0025).
    ("webcyclone-builtin-lsp", "serde_json"),
    // Find in Files and the rules of `.gitignore`, matched in texts that the core gives (docs/decisions/0028).
    ("webcyclone-builtin-search", "ignore"),
    ("webcyclone-builtin-search", "regex"),
    // Reads the repository of the project: no state of the process with the features it has (docs/decisions/0050,
    // 0051, 0053).
    ("webcyclone-builtin-git", "gix"),
    // The dates of the log in the time zone of the user (docs/decisions/0059): the version of the editor, in the
    // graph of the plugin through `gix` already.
    ("webcyclone-builtin-git", "jiff"),
    // The field "Text or hash" of the log as a regular expression (UI-26, docs/decisions/0151): the crate of Find in
    // Files; a compiled expression has no state of the process.
    ("webcyclone-builtin-git", "regex"),
    // The window Git draws its log and its console itself, on Rune (stage R, docs/decisions/0155, 0157): only in the
    // module `views`, as GPUI was.
    ("webcyclone-builtin-git", "rune"),
    // The answers of GitLab and GitHub (G27, docs/decisions/0200): the crate of the plugin of the language servers.
    ("webcyclone-builtin-git", "serde_json"),
    // The model of the screen of the terminal (docs/decisions/0050, 0051, 0055).
    ("webcyclone-builtin-terminal", "alacritty_terminal"),
    // Paths and links in the text of the screen (RUN-3, docs/decisions/0055).
    ("webcyclone-builtin-terminal", "regex"),
    // The view of the terminal on Rune, in its module `views` (stage R, docs/decisions/0155, 0160): the grid of
    // `terminal-grid`. What changes the process — the windows, the menus, the clipboard — goes through the services
    // of the core (crates/builtin/clippy.toml).
    ("webcyclone-builtin-terminal", "rune"),
];

/// Our own copy of Rune (docs/decisions/0166): the only packages on this disk that are not ours, with their
/// directories. Another one needs a decision of its own.
const THIRD_PARTY_COPIES: [(&str, &str); 1] = [
    // The code editor of rune-kit.
    ("rune-kit-core", "third_party/rune/crates/rune-kit-core"),
];

/// Which of our crates a crate may depend on.
#[derive(Debug, PartialEq)]
enum Allowed {
    Only(&'static [&'static str]),
    Everything,
}

fn allowed(krate: &Crate) -> Option<Allowed> {
    Some(match krate.name.as_str() {
        PLUGIN_API | PLUGIN_API_BINDGEN => Allowed::Only(&[]),
        CORE => Allowed::Only(&[PLUGIN_API]),
        // Rune and the plugin API, nothing of the core: a plugin with views depends on it (docs/decisions/0052, 0155).
        VIEW_API => Allowed::Only(&[PLUGIN_API]),
        // The window on Rune with the modules of the stations of stage R, the editor among them (docs/decisions/0155).
        UI => Allowed::Only(&[CORE, VIEW_API]),
        // The host of third-party plugins (docs/decisions/0071): the API it bridges to WASM; the core for its tests
        // (a plugin of the host in the registry), and for the lifecycle of stage 4. The core does not depend on it.
        // The converter of TypeScript makes the JavaScript of a draft (docs/decisions/0076).
        PLUGIN_HOST => Allowed::Only(&[PLUGIN_API, CORE, PLUGIN_TYPESCRIPT]),
        // The control API (docs/decisions/0092): the error, the codes and the rules of the core; not the host (AR-1).
        CONTROL_API => Allowed::Only(&[CORE, CONFIG_REPOSITORY]),
        // The repository of the configuration on the system git (docs/decisions/0094): the error and the codes.
        CONFIG_REPOSITORY => Allowed::Only(&[CORE]),
        // The error of the contract and its positions; the core does not see it (AR-1).
        PLUGIN_TYPESCRIPT => Allowed::Only(&[PLUGIN_API]),
        APP => Allowed::Everything,
        // The views of a plugin are in its module `views` (crates/app/tests/policy/views.rs).
        _ if krate.is_builtin() => Allowed::Only(&[PLUGIN_API, VIEW_API]),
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
    /// The names of all others, whatever they are for and on whatever platform.
    other_dependencies: BTreeSet<String>,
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

    /// The name a crate in this directory must have (docs/decisions/0006).
    fn expected_name(&self) -> String {
        let dir = self.dir.trim_start_matches("crates/");
        format!("webcyclone-{}", dir.replace(['/', '_'], "-"))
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
    // A crate of somebody else may have the name of ours.
    let is_own = |dependency: &&Value| {
        dependency["source"].is_null() && names.contains(text(dependency, "name"))
    };

    packages
        .iter()
        .map(|package| {
            let (own, other): (Vec<_>, Vec<_>) =
                list(package, "dependencies").iter().partition(is_own);
            Crate {
                name: text(package, "name").to_owned(),
                dir: directory(package, root),
                own_dependencies: own
                    .iter()
                    .map(|dependency| OwnDependency {
                        name: text(dependency, "name").to_owned(),
                        optional: dependency["optional"] == Value::Bool(true),
                    })
                    .collect(),
                other_dependencies: other
                    .iter()
                    .map(|dependency| text(dependency, "name").to_owned())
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
            }
        })
        .collect()
}

/// The directory of a package relative to the workspace root, with `/` as the separator. A package outside of
/// the workspace keeps its absolute path.
fn directory(package: &Value, root: &str) -> String {
    let path = text(package, "manifest_path");
    let relative = path
        .strip_prefix(root)
        .filter(|path| path.starts_with(['/', '\\']))
        .map_or(path, |path| &path[1..]);
    let dir = relative.trim_end_matches("Cargo.toml").replace('\\', "/");
    dir.trim_end_matches('/').to_owned()
}

/// Whether a package on this disk is one of the copies, by its name and its directory.
fn is_copy(package: &Value, root: &str) -> bool {
    let dir = directory(package, root);
    THIRD_PARTY_COPIES.contains(&(text(package, "name"), &dir))
}

/// AR-1, AR-3: the packages on this disk that the rules do not see. Through such a package a plugin would
/// reach the core, or the core a plugin.
fn foreign_packages(metadata: &Value) -> Vec<String> {
    let members = workspace::members(metadata);
    let root = text(metadata, "workspace_root");
    let packages = list(metadata, "packages").iter();
    packages
        .filter(|package| package["source"].is_null() && !members.contains(package))
        .filter(|package| !is_copy(package, root))
        .map(|package| {
            format!(
                "{} ({}) is neither a member of the workspace nor from a registry: make it a member",
                text(package, "name"),
                text(package, "manifest_path")
            )
        })
        .collect()
}

/// AR-1: what is wrong with the copies of third-party crates. All are there, none is a member, and
/// nothing they are built from is on this disk except the copies themselves: a copy behind which one of our crates
/// hides would be a bridge around every other rule.
fn copy_violations(metadata: &Value) -> Vec<String> {
    let packages = list(metadata, "packages");
    let members = workspace::members(metadata);
    let root = text(metadata, "workspace_root");
    let by_id: BTreeMap<_, _> = packages
        .iter()
        .map(|package| (text(package, "id"), package))
        .collect();
    let nodes: BTreeMap<_, _> = list(&metadata["resolve"], "nodes")
        .iter()
        .map(|node| (text(node, "id"), list(node, "deps")))
        .collect();

    let mut violations = Vec::new();
    for (name, dir) in THIRD_PARTY_COPIES {
        let found = packages
            .iter()
            .find(|package| text(package, "name") == name && directory(package, root) == dir);
        let Some(copy) = found else {
            violations.push(format!("{name} is not built from {dir}"));
            continue;
        };
        if members.contains(&copy) {
            violations.push(format!(
                "{name} must not be a member of the workspace: exclude third_party"
            ));
        }
        // An optional or a test dependency is not in the graph.
        let mut declared = BTreeSet::new();
        for dependency in list(copy, "dependencies") {
            let dependency_name = text(dependency, "name");
            let is_local = dependency["source"].is_null() || is_ours(dependency_name);
            if is_local && declared.insert(dependency_name) {
                violations.push(format!("{name} must not depend on {dependency_name}"));
            }
        }
        // [patch] may put one of our crates behind any crate of the registry.
        let id = text(copy, "id");
        let mut queue = VecDeque::from([vec![id]]);
        let mut seen = BTreeSet::from([id]);
        while let Some(path) = queue.pop_front() {
            for dependency in nodes[path[path.len() - 1]] {
                let id = text(dependency, "pkg");
                if !seen.insert(id) {
                    continue;
                }
                let path = [path.as_slice(), &[id]].concat();
                let package = by_id[id];
                if package["source"].is_null() && !is_copy(package, root) {
                    let local = text(package, "name");
                    let path: Vec<_> = path.iter().map(|id| text(by_id[id], "name")).collect();
                    if !declared.contains(local) {
                        violations.push(format!(
                            "{name} must not be built from {local}: {}",
                            path.join(" -> ")
                        ));
                    }
                    continue;
                }
                queue.push_back(path);
            }
        }
    }
    violations
}

fn is_ours(package: &str) -> bool {
    package.starts_with("webcyclone-")
}

/// The names that do not say where the crate is.
fn name_violations(crates: &[Crate]) -> Vec<String> {
    let wrong = crates
        .iter()
        .filter(|krate| krate.name != krate.expected_name());
    wrong
        .map(|krate| {
            let expected = krate.expected_name();
            format!("{} ({}) must be called {expected}", krate.name, krate.dir)
        })
        .collect()
}

/// AR-3: what built-in plugins depend on besides our crates.
fn plugin_violations(crates: &[Crate]) -> Vec<String> {
    let mut violations = Vec::new();
    for krate in crates.iter().filter(|krate| krate.is_builtin()) {
        for dependency in &krate.other_dependencies {
            let name = krate.name.as_str();
            if !ALLOWED_TO_PLUGINS.contains(&(name, dependency)) {
                violations.push(format!(
                    "the built-in plugin {name} must not depend on {dependency}: \
                     see ALLOWED_TO_PLUGINS in crates/app/tests/policy/architecture.rs"
                ));
            }
        }
    }
    violations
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
                switches_on(enabled, name) || (other != "default" && *enabled == feature)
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

/// Whether an entry of a feature switches an optional dependency on: `name`, `dep:name` or `name/feature`.
/// The weak form, `name?/feature`, does not.
fn switches_on(entry: &str, dependency: &str) -> bool {
    let entry = entry.strip_prefix("dep:").unwrap_or(entry);
    entry.split_once('/').map_or(entry, |(name, _)| name) == dependency
}

/// The shortest dependency path from each of `crates` to a GPUI crate, if there is one.
fn gpui_violations(metadata: &Value, crates: &[&str]) -> Vec<String> {
    let names: BTreeMap<_, _> = list(metadata, "packages")
        .iter()
        .map(|package| (text(package, "id"), text(package, "name")))
        .collect();
    let nodes: BTreeMap<_, _> = list(&metadata["resolve"], "nodes")
        .iter()
        .map(|node| (text(node, "id"), list(node, "deps")))
        .collect();

    let mut violations = Vec::new();
    for &start in crates {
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
fn ar1_ar3_every_local_package_is_a_member_of_the_workspace_or_a_known_copy() {
    assert_none(foreign_packages(&workspace::metadata()));
}

#[test]
fn ar1_rs11_the_copies_of_third_party_crates_know_nothing_about_ours() {
    assert_none(copy_violations(&workspace::metadata()));
}

#[test]
fn ar3_the_builtin_plugins_depend_on_the_plugin_api_only() {
    let crates = crates(&workspace::metadata());
    // Else the test would look at nothing.
    let app = crates.iter().find(|krate| krate.name == APP).expect(APP);
    assert!(app.other_dependencies.contains("rune"), "{app:?}");
    assert_none(plugin_violations(&crates));
    for (plugin, dependency) in ALLOWED_TO_PLUGINS {
        let mut crates = crates.iter();
        let krate = crates.find(|krate| krate.name == *plugin);
        assert!(
            krate.is_some_and(|krate| krate.other_dependencies.contains(*dependency)),
            "{plugin} does not depend on {dependency}: remove the line from ALLOWED_TO_PLUGINS"
        );
    }
}

#[test]
fn the_crates_are_called_by_their_directories() {
    assert_none(name_violations(&crates(&workspace::metadata())));
}

#[test]
fn ar1_the_app_puts_each_builtin_plugin_behind_its_own_default_feature() {
    let crates = crates(&workspace::metadata());
    assert!(crates.iter().any(Crate::is_builtin), "{crates:?}");
    assert_none(app_violations(&crates));
}

/// RU-1 (stage R, docs/decisions/0155): there is no GPUI in the branch. No package of it is in the lock file of the
/// workspace or of another workspace of the repository, no manifest names a crate of it, there is no copy of it in
/// `third_party`, and no member of the workspace reaches it.
#[test]
fn ru1_the_branch_has_no_gpui() {
    let root = workspace::root();
    let found = gpui_in_files(&root);
    assert_none(found);
    let metadata = workspace::metadata();
    let members: Vec<&str> = workspace::members(&metadata)
        .into_iter()
        .map(|package| text(package, "name"))
        .collect();
    assert!(
        members.contains(&UI) && members.contains(&APP),
        "the window and the program are members: {members:?}"
    );
    assert_none(gpui_violations(&metadata, &members));
}

/// The files of the repository that name GPUI: the manifests and the lock files (the directories of builds aside),
/// and what `third_party` has.
fn gpui_in_files(root: &std::path::Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut files = Vec::new();
    manifests(root, &mut files);
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let shown = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .display()
            .to_string();
        let is_lock = file.ends_with("Cargo.lock");
        for line in text.lines().map(str::trim) {
            let named = if is_lock {
                line.strip_prefix("name = \"")
                    .map(|rest| rest.trim_end_matches('"'))
            } else {
                // A key of a table of dependencies, or the package a renamed one is.
                let key = line
                    .split(['=', '.'])
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .trim_matches('"');
                let renamed = line
                    .split("package = \"")
                    .nth(1)
                    .map(|rest| rest.split('"').next().unwrap_or_default());
                renamed.filter(|name| is_gpui(name)).or(Some(key))
            };
            if let Some(name) = named.filter(|name| is_gpui(name)) {
                found.push(format!("{shown} names {name}: `{line}`"));
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(root.join("third_party")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_gpui(&name) {
                found.push(format!("third_party/{name} is there"));
            }
        }
    }
    found
}

/// The manifests and the lock files under `dir`, the directories of builds and of git aside.
fn manifests(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if !matches!(name.to_str(), Some("target" | ".git" | "node_modules")) {
                manifests(&path, files);
            }
        } else if matches!(name.to_str(), Some("Cargo.toml" | "Cargo.lock")) {
            files.push(path);
        }
    }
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
            other_dependencies: BTreeSet::new(),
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
        for name in [
            PLUGIN_API,
            CORE,
            UI,
            PLUGIN_HOST,
            PLUGIN_TYPESCRIPT,
            CONTROL_API,
            VIEW_API,
        ] {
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
        assert!(direction_violations(&[themes(&[PLUGIN_API, VIEW_API])]).is_empty());
        for name in [CORE, UI, APP, "webcyclone-builtin-project-tree"] {
            assert_eq!(
                direction_violations(&[themes(&[PLUGIN_API, name])]),
                [format!(
                    "webcyclone-builtin-themes must not depend on {name}; allowed: webcyclone-plugin-api, \
                     webcyclone-view-api"
                )]
            );
        }
    }

    /// AR-3 (docs/decisions/0052): the crate a plugin draws its views with reaches nothing of the core, and the
    /// core sees it.
    #[test]
    fn ar3_the_view_api_depends_on_the_plugin_api_only() {
        let view_api = |own: &[&str]| krate(VIEW_API, "crates/view_api", own);
        assert!(direction_violations(&[view_api(&[PLUGIN_API])]).is_empty());
        assert!(direction_violations(&[krate(UI, "crates/ui", &[CORE, VIEW_API])]).is_empty());
        for name in [CORE, UI, APP] {
            assert_eq!(
                direction_violations(&[view_api(&[PLUGIN_API, name])]),
                [format!(
                    "{VIEW_API} must not depend on {name}; allowed: {PLUGIN_API}"
                )]
            );
        }
    }

    /// AR-1, AR-5 (docs/decisions/0071): the host of plugins sees the plugin API and the core, nothing that draws;
    /// the core does not see the host.
    #[test]
    fn ar1_the_core_does_not_see_the_host_of_plugins() {
        let host = |own: &[&str]| krate(PLUGIN_HOST, "crates/plugin_host", own);
        assert!(direction_violations(&[host(&[PLUGIN_API, CORE, PLUGIN_TYPESCRIPT])]).is_empty());
        assert_eq!(
            direction_violations(&[host(&[PLUGIN_API, UI])]),
            [format!(
                "{PLUGIN_HOST} must not depend on {UI}; allowed: {PLUGIN_API}, {CORE}, {PLUGIN_TYPESCRIPT}"
            )]
        );
        assert_eq!(
            direction_violations(&[krate(CORE, "crates/core", &[PLUGIN_API, PLUGIN_HOST])]),
            [format!(
                "{CORE} must not depend on {PLUGIN_HOST}; allowed: {PLUGIN_API}"
            )]
        );
    }

    /// AR-1 (docs/decisions/0072): the converter of TypeScript sees the plugin API only, and the core does not see
    /// the converter.
    #[test]
    fn ar1_the_converter_of_typescript_and_the_core_do_not_see_each_other() {
        let converter = |own: &[&str]| krate(PLUGIN_TYPESCRIPT, "crates/plugin_typescript", own);
        assert!(direction_violations(&[converter(&[PLUGIN_API])]).is_empty());
        assert_eq!(
            direction_violations(&[converter(&[PLUGIN_API, CORE])]),
            [format!(
                "{PLUGIN_TYPESCRIPT} must not depend on {CORE}; allowed: {PLUGIN_API}"
            )]
        );
        assert_eq!(
            direction_violations(&[krate(CORE, "crates/core", &[PLUGIN_API, PLUGIN_TYPESCRIPT])]),
            [format!(
                "{CORE} must not depend on {PLUGIN_TYPESCRIPT}; allowed: {PLUGIN_API}"
            )]
        );
    }

    /// A package as `cargo metadata` describes it.
    fn package(name: &str, dir: &str, source: Option<&str>, dependencies: &[Value]) -> Value {
        serde_json::json!({
            "id": name,
            "name": name,
            "manifest_path": format!("{dir}/Cargo.toml"),
            "source": source,
            "dependencies": dependencies,
            "features": {},
        })
    }

    fn dependency(name: &str, source: Option<&str>, kind: Option<&str>) -> Value {
        serde_json::json!({ "name": name, "source": source, "kind": kind, "optional": false })
    }

    const REGISTRY: Option<&str> = Some("registry+https://github.com/rust-lang/crates.io-index");

    fn workspace_of(packages: &[Value]) -> Value {
        serde_json::json!({
            "packages": packages,
            "workspace_members": [PLUGIN_API, CORE, "webcyclone-builtin-themes"],
            "workspace_root": "/work",
        })
    }

    #[test]
    fn ar1_ar3_a_bridge_outside_the_workspace_is_reported() {
        let core = package(CORE, "/work/crates/core", None, &[]);
        let registry = package("serde", "/registry/serde", REGISTRY, &[]);
        let git = package("zed", "/git/zed", Some("git+https://example.com/zed"), &[]);
        let good = [core, registry, git];
        assert_eq!(foreign_packages(&workspace_of(&good)), [""; 0]);

        for (name, dir) in [
            // Excluded from the workspace, next to it, instead of a crate of the registry.
            ("bridge", "/work/prototype/bridge"),
            ("bridge", "/elsewhere/bridge"),
            ("serde", "/elsewhere/serde"),
            // One more copy, a copy somewhere else, another package where a copy must be.
            ("rune-edit", "/work/third_party/rune/crates/rune-edit"),
            ("rune-kit-core", "/work/third_party/rune-kit-core"),
            (
                "rune-kit-core",
                "/elsewhere/third_party/rune/crates/rune-kit-core",
            ),
            (
                "rune-kit-core",
                "/work-2/third_party/rune/crates/rune-kit-core",
            ),
            ("bridge", "/work/third_party/rune/crates/rune-kit-core"),
            // The copies of the time of GPUI are not known here.
            ("ropey", "/work/third_party/ropey"),
            ("gpui-base", "/work/third_party/gpui-base-2"),
            ("gpui-base", "/work/prototype/third_party/gpui-base"),
            ("gpui-base", "/elsewhere/third_party/gpui-base"),
            ("gpui-base", "/work-2/third_party/gpui-base"),
            ("bridge", "/work/third_party/gpui-base"),
        ] {
            let mut packages = good.to_vec();
            packages.push(package(name, dir, None, &[]));
            let violations = foreign_packages(&workspace_of(&packages));
            assert_eq!(violations.len(), 1, "{violations:?}");
            let expected = format!("{name} ({dir}/Cargo.toml) is neither a member");
            assert!(violations[0].starts_with(&expected), "{violations:?}");
        }
    }

    /// The packages, and what each of them is built from.
    fn with_graph(packages: &[Value], graph: &[(&str, &[&str])]) -> Value {
        let mut metadata = workspace_of(packages);
        let nodes: Vec<_> = graph
            .iter()
            .map(|(name, dependencies)| {
                let deps: Vec<_> = dependencies
                    .iter()
                    .map(|id| serde_json::json!({ "pkg": id }))
                    .collect();
                serde_json::json!({ "id": name, "deps": deps })
            })
            .collect();
        metadata["resolve"] = serde_json::json!({ "nodes": nodes });
        metadata
    }

    #[test]
    fn ar1_rs11_a_copy_of_a_third_party_crate_that_is_not_one_is_reported() {
        const DIR: &str = "/work/third_party/rune/crates/rune-kit-core";
        let copy = |dependencies: &[Value]| package("rune-kit-core", DIR, None, dependencies);
        let others = [
            package(CORE, "/work/crates/core", None, &[]),
            package(
                "rune",
                "/git/rune",
                Some("git+https://example.com/rune"),
                &[],
            ),
            package("bridge", "/elsewhere/bridge", None, &[]),
        ];
        let check = |copy: Value, copy_deps: &[&str], rune_deps: &[&str]| {
            let mut packages = others.to_vec();
            packages.push(copy);
            let graph: [(&str, &[&str]); 4] = [
                (CORE, &[]),
                ("bridge", &[]),
                ("rune", rune_deps),
                ("rune-kit-core", copy_deps),
            ];
            copy_violations(&with_graph(&packages, &graph))
        };
        assert_eq!(check(copy(&[]), &["rune"], &[]), [""; 0]);

        // Not there: from the repository of Rune again, or from another directory.
        for (dir, source) in [
            ("/git/rune-kit-core", Some("git+https://example.com/rune")),
            ("/elsewhere/rune-kit-core", None),
            ("/work/third_party/rune-kit-core", None),
        ] {
            assert_eq!(
                check(package("rune-kit-core", dir, source, &[]), &[], &[]),
                ["rune-kit-core is not built from third_party/rune/crates/rune-kit-core"]
            );
        }

        // A dependency that is declared, of any kind and whether it is built or not.
        for kind in [None, Some("dev"), Some("build")] {
            for (name, source) in [(CORE, None), ("bridge", None), (CORE, REGISTRY)] {
                let copy = copy(&[dependency(name, source, kind)]);
                assert_eq!(
                    check(copy, &[], &[]),
                    [format!("rune-kit-core must not depend on {name}")]
                );
            }
        }

        // One that is declared and built is told once.
        assert_eq!(
            check(copy(&[dependency("bridge", None, None)]), &["bridge"], &[]),
            ["rune-kit-core must not depend on bridge"]
        );

        // A dependency that [patch] puts behind a crate of another source.
        for (copy_deps, rune_deps, path) in [
            (&["bridge"], &[][..], "rune-kit-core -> bridge"),
            (
                &["rune"],
                &[CORE],
                "rune-kit-core -> rune -> webcyclone-core",
            ),
        ] {
            let last = path.rsplit(" -> ").next().unwrap();
            assert_eq!(
                check(copy(&[]), copy_deps, rune_deps),
                [format!(
                    "rune-kit-core must not be built from {last}: {path}"
                )]
            );
        }

        let mut metadata = with_graph(&[copy(&[])], &[("rune-kit-core", &[])]);
        assert_eq!(copy_violations(&metadata), [""; 0]);
        metadata["workspace_members"] = serde_json::json!(["rune-kit-core"]);
        assert_eq!(
            copy_violations(&metadata),
            ["rune-kit-core must not be a member of the workspace: exclude third_party"]
        );
    }

    #[test]
    fn ar3_a_builtin_plugin_with_a_foreign_dependency_is_reported() {
        let themes = |dependencies: &[Value]| {
            let dir = "/work/crates/builtin/themes";
            let themes = package("webcyclone-builtin-themes", dir, None, dependencies);
            let api = package(PLUGIN_API, "/work/crates/plugin_api", None, &[]);
            plugin_violations(&crates(&workspace_of(&[api, themes])))
        };
        assert_eq!(themes(&[dependency(PLUGIN_API, None, None)]), [""; 0]);
        for kind in [None, Some("dev"), Some("build")] {
            for (name, source) in [
                ("gpui-kit", REGISTRY),
                ("rust-i18n", REGISTRY),
                ("bridge", None),
                // Not ours, though it is called so.
                (PLUGIN_API, REGISTRY),
            ] {
                let violations = themes(&[dependency(name, source, kind)]);
                assert_eq!(violations.len(), 1, "{violations:?}");
                let expected = format!(
                    "the built-in plugin webcyclone-builtin-themes must not depend on {name}:"
                );
                assert!(violations[0].starts_with(&expected), "{violations:?}");
            }
        }
    }

    #[test]
    fn a_crate_that_is_not_called_by_its_directory_is_reported() {
        for (name, dir, expected) in [
            (CORE, "crates/core", CORE),
            (
                PLUGIN_API_BINDGEN,
                "crates/plugin_api/bindgen",
                PLUGIN_API_BINDGEN,
            ),
            (
                "themes-plugin",
                "crates/builtin/themes",
                "webcyclone-builtin-themes",
            ),
            (
                "webcyclone-project-tree",
                "crates/builtin/project_tree",
                "webcyclone-builtin-project-tree",
            ),
        ] {
            let violations = name_violations(&[krate(name, dir, &[])]);
            let wrong =
                (name != expected).then(|| format!("{name} ({dir}) must be called {expected}"));
            assert_eq!(violations, wrong.into_iter().collect::<Vec<_>>());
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

        let mut not_optional = good.clone();
        not_optional.own_dependencies[0].optional = false;
        for entry in [
            name,
            "dep:webcyclone-builtin-themes",
            "webcyclone-builtin-themes/x",
        ] {
            let mut extra = good.clone();
            extra.features.insert("extra".into(), vec![entry.into()]);
            assert_eq!(
                app_violations(&[extra, themes(&[])]),
                [format!(
                    "the feature `extra` of {APP} must not switch the built-in plugin {name} on"
                )]
            );
        }
        // Says something about the plugin only if it is on.
        let mut weak = good.clone();
        let entry = "webcyclone-builtin-themes?/x";
        weak.features.insert("extra".into(), vec![entry.into()]);
        assert!(app_violations(&[weak, themes(&[])]).is_empty());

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
            for krate_name in [PLUGIN_API, CORE, UI, PLUGIN_HOST, CONTROL_API, VIEW_API] {
                let violations = direction_violations(&[krate(krate_name, "crates/x", &[name])]);
                assert_eq!(violations.len(), 1, "{violations:?}");
            }
            for used in [PLUGIN_API, CORE, UI, APP, "webcyclone-builtin-themes"] {
                let violations = direction_violations(&[krate(name, "crates/tool", &[used])]);
                assert_eq!(violations.len(), 1, "{violations:?}");
            }
        }
    }

    #[test]
    fn ru1_ar1_gpui_behind_another_dependency_is_reported_with_the_path() {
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
            gpui_violations(&metadata, &[PLUGIN_API, CORE]),
            ["webcyclone-core must work without GPUI: webcyclone-core -> helper -> gpui-pre"]
        );
    }

    /// RU-1: a manifest that names a crate of GPUI, a renamed one, a package of GPUI in a lock file and a copy in
    /// `third_party` are found; the words elsewhere are not.
    #[test]
    fn ru1_gpui_in_a_manifest_a_lock_file_or_third_party_is_found() {
        let root = tempfile::tempdir().unwrap();
        let write = |path: &str, text: &str| {
            let file = root.path().join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        write(
            "Cargo.toml",
            "[dependencies]\nrune = \"1\"\n# gpui-kit was here\n",
        );
        write(
            "crates/a/Cargo.toml",
            "[dependencies]\ngpui-kit.workspace = true\n",
        );
        write(
            "crates/b/Cargo.toml",
            "[dependencies]\nkit = { package = \"gpui-component\", version = \"1\" }\n",
        );
        write(
            "Cargo.lock",
            "[[package]]\nname = \"gpui\"\nversion = \"1\"\n",
        );
        write("target/debug/Cargo.toml", "[dependencies]\ngpui = \"1\"\n");
        write("third_party/gpui-base/README.md", "");
        let mut found = gpui_in_files(root.path());
        found.sort();
        assert_eq!(
            found,
            [
                "Cargo.lock names gpui: `name = \"gpui\"`",
                "crates/a/Cargo.toml names gpui-kit: `gpui-kit.workspace = true`",
                "crates/b/Cargo.toml names gpui-component: `kit = { package = \"gpui-component\", version = \"1\" }`",
                "third_party/gpui-base is there",
            ]
        );
    }
}
