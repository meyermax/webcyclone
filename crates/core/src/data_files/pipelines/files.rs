//! The files that a pipeline names: `include` of GitLab, `uses: ./…` of GitHub, and the ones of Compose.

use super::{super::known::fits, Id, Kind, Tree, Value, items, way};

/// A path of the project from the root of the repository: without the first `/` and `./`.
fn from_the_root(path: &str) -> Option<String> {
    let path = path.trim_start_matches("./").trim_start_matches('/');
    let is_one = !path.is_empty()
        && !path.contains("://")
        && !path.contains(['*', '$'])
        && !path.split('/').any(|name| name == "..");
    is_one.then(|| path.to_owned())
}

/// A path beside a file: `../a.yml` is in the directory above.
fn beside(file: &str, path: &str) -> Option<String> {
    if path.is_empty() || path.starts_with('/') || path.contains("://") || path.contains('$') {
        return None;
    }
    let mut names: Vec<&str> = file.split('/').collect();
    names.pop();
    for name in path.split('/') {
        match name {
            "" | "." => {}
            ".." => drop(names.pop()?),
            name => names.push(name),
        }
    }
    Some(names.join("/"))
}

/// The files that the value at a byte may lead to, the first that is there is the one. Another project and another server
/// are not asked.
pub fn files_at(path: &str, tree: &Tree, at: usize) -> Vec<String> {
    let Some(id) = tree.at(at) else {
        return Vec::new();
    };
    let Some(named) = tree.text(id) else {
        return Vec::new();
    };
    let way = way(tree, id);
    let way: Vec<&str> = way.iter().map(String::as_str).collect();
    if crate::docker::is_compose(path) {
        let is_a_file = matches!(
            way[..],
            ["include", ""]
                | ["include", "", "path"]
                | ["services", _, "extends", "file"]
                | ["services", _, "env_file"]
                | ["services", _, "env_file", ""]
                | ["services", _, "env_file", "", "path"]
                | ["configs" | "secrets", _, "file"]
        );
        let found = is_a_file.then(|| beside(path, named)).flatten();
        return found.into_iter().collect();
    }
    match Kind::of(path) {
        Some(Kind::GitLab) => {
            let of_a_job = way.iter().position(|key| *key == "include");
            let is_a_file = matches!(
                way.get(of_a_job.unwrap_or(way.len())..),
                Some(
                    ["include"] | ["include", ""] | ["include", "local"] | ["include", "", "local"]
                )
            );
            let found = is_a_file.then(|| from_the_root(named)).flatten();
            found.into_iter().collect()
        }
        Some(_) if way.last() == Some(&"uses") && named.starts_with("./") => {
            let Some(own) = from_the_root(named) else {
                return Vec::new();
            };
            if fits("*.{yml,yaml}", &own) {
                return vec![own];
            }
            let names = ["action.yml", "action.yaml", "Dockerfile"].into_iter();
            names.map(|name| format!("{own}/{name}")).collect()
        }
        _ => Vec::new(),
    }
}

/// The files of the project that a file of GitLab takes in, and whether it takes something from elsewhere too.
pub fn included(tree: &Tree) -> (Vec<String>, bool) {
    let include = tree.root().and_then(|root| tree.get(root, "include"));
    let Some(include) = include else {
        return (Vec::new(), false);
    };
    let one: Vec<Id> = match &tree.nodes[include].value {
        Value::Array(_) => items(tree, include).to_vec(),
        _ => vec![include],
    };
    let of_it = |id: &Id| {
        let own = tree.text(*id);
        let own = own.or_else(|| tree.text(tree.get(*id, "local")?));
        own.and_then(from_the_root)
    };
    let files: Vec<String> = one.iter().filter_map(of_it).collect();
    let has_others = files.len() < one.len();
    (files, has_others)
}
