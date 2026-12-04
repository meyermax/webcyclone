//! The window of scripts as data (AR-5): packages, and the scripts of each one below it. The core draws it
//! and asks for one level at a time, so a project of thousands of packages costs the frame what is in sight.

use std::collections::BTreeSet;

use webcyclone_plugin_api::{
    diagnostics::Severity,
    icons::{ActionIcon, Icon},
    texts::Message,
    tool_windows::TreeNode,
};

use crate::{
    package::{PACKAGE_JSON, directory_of},
    scan::{MAX_PACKAGES, Snapshot},
    texts,
};

/// The node that says that the project has no `package.json`. Not a path: these end with `package.json`.
pub const EMPTY: &str = "npm:empty";
/// The node that says that a limit left packages out.
pub const MORE: &str = "npm:more";
/// Between the `package.json` of a script and its name in the id of its node.
const SEPARATOR: &str = "::";
/// Up to this many packages are shown expanded.
const EXPANDED: usize = 20;

/// What a node of the window stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Element {
    /// The path of its `package.json`.
    Package(String),
    Script {
        package: String,
        name: String,
    },
    /// A note of the window.
    Other,
}

impl Element {
    pub fn of(id: &str) -> Self {
        let marker = format!("{PACKAGE_JSON}{SEPARATOR}");
        if let Some(at) = id.find(&marker) {
            let end = at + PACKAGE_JSON.len();
            return Self::Script {
                package: id[..end].to_owned(),
                name: id[end + SEPARATOR.len()..].to_owned(),
            };
        }
        match id == PACKAGE_JSON || id.ends_with(&format!("/{PACKAGE_JSON}")) {
            true => Self::Package(id.to_owned()),
            false => Self::Other,
        }
    }
}

/// The id of the node of a script: `packages/web/package.json::build`.
pub fn script_id(package: &str, name: &str) -> String {
    format!("{package}{SEPARATOR}{name}")
}

/// The packages, the root first, the others by their paths; a note when there are none or too many.
/// `running` has the ids of the scripts that run.
pub fn top(snapshot: &Snapshot, running: &BTreeSet<String>) -> Vec<TreeNode> {
    if snapshot.packages.is_empty() {
        let empty = TreeNode {
            detail: Some(texts::text("tree.empty-detail")),
            ..TreeNode::new(EMPTY, Message::new("tree.empty"))
        };
        return vec![empty];
    }
    let mut paths: Vec<&String> = snapshot.packages.keys().collect();
    paths.sort_by_key(|path| (path.as_str() != PACKAGE_JSON, path.as_str()));
    let expanded = paths.len() <= EXPANDED;
    let mut nodes: Vec<TreeNode> = paths
        .into_iter()
        .map(|path| {
            let package = &snapshot.packages[path];
            let directory = directory_of(path);
            let label = package.name.clone().unwrap_or_else(|| {
                let name = directory.rsplit('/').next().filter(|name| !name.is_empty());
                name.unwrap_or(&snapshot.root_name).to_owned()
            });
            let (detail, icon) = match &package.problem {
                Some(problem) => (
                    format!("{path} — {problem}"),
                    Icon::Severity(Severity::Error),
                ),
                None => (path.clone(), Icon::Action(ActionIcon::Package)),
            };
            let has_scripts = !package.scripts.is_empty();
            let busy = package
                .scripts
                .iter()
                .any(|script| running.contains(&script_id(path, &script.name)));
            TreeNode {
                detail: Some(detail),
                icon: Some(icon),
                expandable: has_scripts,
                expanded: expanded && has_scripts,
                busy,
                // Its status in version control (GIT-1).
                path: Some(path.clone()),
                ..TreeNode::new(path.clone(), label)
            }
        })
        .collect();
    if snapshot.truncated {
        let limit = MAX_PACKAGES.to_string();
        nodes.push(TreeNode {
            detail: Some(texts::text("tree.more-detail")),
            icon: Some(Icon::Severity(Severity::Information)),
            ..TreeNode::new(MORE, Message::new("tree.more").with("limit", limit))
        });
    }
    nodes
}

/// The scripts of a package in the order of its file, with what each one runs.
pub fn scripts(snapshot: &Snapshot, package: &str, running: &BTreeSet<String>) -> Vec<TreeNode> {
    let Some(found) = snapshot.packages.get(package) else {
        return Vec::new(); // gone: the window is refreshed
    };
    let scripts = found.scripts.iter().map(|script| {
        let id = script_id(package, &script.name);
        TreeNode {
            detail: Some(script.command.clone()),
            icon: Some(Icon::Action(ActionIcon::Script)),
            busy: running.contains(&id),
            ..TreeNode::new(id, script.name.clone())
        }
    });
    scripts.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run2_the_id_of_a_node_says_what_it_is() {
        let script = |package: &str, name: &str| Element::Script {
            package: package.into(),
            name: name.into(),
        };
        assert_eq!(
            Element::of("package.json"),
            Element::Package("package.json".into())
        );
        assert_eq!(
            Element::of("packages/веб/package.json"),
            Element::Package("packages/веб/package.json".into())
        );
        for (package, name) in [
            ("package.json", "build"),
            ("packages/a/package.json", "lint::fix"),
            ("packages/a/package.json", "test package.json::x"),
            ("a b/package.json", "сборка 'x' \"y\""),
        ] {
            assert_eq!(
                Element::of(&script_id(package, name)),
                script(package, name)
            );
        }
        assert_eq!(Element::of(EMPTY), Element::Other);
        assert_eq!(Element::of(MORE), Element::Other);
        assert_eq!(Element::of("my-package.json"), Element::Other);
    }
}
