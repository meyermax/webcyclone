//! The names that a file of settings gives to its own parts and uses in other ones (R31, LG-064, docs/decisions/0207): the
//! services that a service of Compose waits for, the stages and the jobs of GitLab CI, the jobs of a workflow of GitHub. No
//! schema knows them: they are offered where they are used, and lead to where they stand.

use std::ops::Range;

use super::{Id, Step, Tree, Value, known::fits};

/// A part with its name and the place of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub range: Range<usize>,
}

/// The parts that a value may name: by the file, and by the way to the value.
pub fn parts_for(path: &str, tree: &Tree, value: Id) -> Vec<Part> {
    let way = tree.path(value);
    let way: Vec<&str> = way
        .iter()
        .map(|step| match step {
            Step::Key(key) => key.as_str(),
            Step::Item(_) => "",
        })
        .collect();
    let is = |patterns: &[&str]| patterns.iter().any(|pattern| fits(pattern, path));
    if crate::docker::is_compose(path) {
        return of_compose(tree, &way);
    }
    if is(&[".gitlab-ci.{yml,yaml}", "*.gitlab-ci.{yml,yaml}"]) {
        return of_gitlab(tree, &way);
    }
    if is(&["**/.github/workflows/*.{yml,yaml}"])
        && let ["jobs", own, "needs", ..] = way[..]
    {
        return but(keys(tree, &["jobs"]), own);
    }
    Vec::new()
}

fn of_compose(tree: &Tree, way: &[&str]) -> Vec<Part> {
    match way {
        ["services", own, "depends_on", ..] => but(keys(tree, &["services"]), own),
        ["services", own, "extends"] | ["services", own, "extends", "service"] => {
            but(keys(tree, &["services"]), own)
        }
        ["services", _, "networks", ..] => keys(tree, &["networks"]),
        ["services", _, "volumes", "", "source"] | ["services", _, "volumes", ""] => {
            keys(tree, &["volumes"])
        }
        ["services", _, "secrets", ..] => keys(tree, &["secrets"]),
        ["services", _, "configs", ..] => keys(tree, &["configs"]),
        _ => Vec::new(),
    }
}

/// The words of GitLab CI at the root of a file: everything else is a job.
const NO_JOBS: [&str; 12] = [
    "after_script",
    "before_script",
    "cache",
    "default",
    "image",
    "include",
    "pages",
    "services",
    "spec",
    "stages",
    "variables",
    "workflow",
];

fn of_gitlab(tree: &Tree, way: &[&str]) -> Vec<Part> {
    let jobs = |with_hidden: bool| {
        let jobs = keys(tree, &[]).into_iter();
        let jobs = jobs.filter(|job| !NO_JOBS.contains(&job.name.as_str()));
        let jobs = jobs.filter(|job| with_hidden || !job.name.starts_with('.'));
        jobs.collect::<Vec<Part>>()
    };
    match way {
        [_, "stage"] => stages(tree),
        [own, "extends", ..] => but(jobs(true), own),
        [own, "needs", ""] | [own, "needs", "", "job"] | [own, "dependencies", ..] => {
            but(jobs(false), own)
        }
        _ => Vec::new(),
    }
}

/// The ones of the list `stages`, or the ones that GitLab has without it, which stand nowhere.
fn stages(tree: &Tree) -> Vec<Part> {
    let list = tree.root().and_then(|root| tree.get(root, "stages"));
    let Some(Value::Array(items)) = list.map(|list| &tree.nodes[list].value) else {
        let usual = [".pre", "build", "test", "deploy", ".post"].into_iter();
        let nowhere = usual.map(|name| Part {
            name: name.to_owned(),
            range: 0..0,
        });
        return nowhere.collect();
    };
    let named = items.iter().filter_map(|item| {
        Some(Part {
            name: tree.text(*item)?.to_owned(),
            range: tree.nodes[*item].range.clone(),
        })
    });
    named.collect()
}

/// The keys of the object at the end of a way.
fn keys(tree: &Tree, way: &[&str]) -> Vec<Part> {
    let found = way
        .iter()
        .try_fold(tree.root(), |at, key| Some(tree.get(at?, key)));
    let object = found.flatten().and_then(|id| tree.object(id));
    let keys = object.unwrap_or_default().iter().map(|property| Part {
        name: property.key.clone(),
        range: property.key_range.clone(),
    });
    keys.filter(|part| !part.name.is_empty()).collect()
}

/// A part does not name itself.
fn but(mut parts: Vec<Part>, own: &str) -> Vec<Part> {
    parts.retain(|part| part.name != own);
    parts
}

/// The place of the part that a value or a key at a byte names.
pub fn part_at(path: &str, tree: &Tree, at: usize) -> Option<Range<usize>> {
    let (value, name) = match tree.key_at(at) {
        Some((_, property)) => (property.value, property.key.as_str()),
        None => {
            let id = tree.at(at)?;
            (id, tree.text(id)?)
        }
    };
    let mut parts = parts_for(path, tree, value).into_iter();
    let part = parts.find(|part| part.name == name && !part.range.is_empty())?;
    // A key of the list of the parts themselves leads nowhere.
    (!part.range.contains(&at)).then_some(part.range)
}

#[cfg(test)]
mod tests {
    use super::{super::yaml, *};

    /// The names for the value at `|`, or for the first key of an object there.
    fn names(path: &str, marked: &str) -> Vec<String> {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let file = yaml::parse(&text);
        let document = file.at(at).unwrap();
        let place = yaml::place(&text, document, at).unwrap();
        let id = place.values.or(place.keys.map(|(id, _)| id)).unwrap();
        let parts = parts_for(path, &document.tree, id).into_iter();
        parts.map(|part| part.name).collect()
    }

    /// R31: a service names the other services, the networks and the volumes of its file.
    #[test]
    fn r31_l4_the_names_of_a_file_of_compose() {
        let compose = |marked: &str| names("compose.yaml", marked);
        let file = "services:\n  api:\n    depends_on:\n      - |\n  db:\n    image: x\n  web:\nvolumes:\n  data:\n";
        assert_eq!(compose(file), ["db", "web"]);
        assert_eq!(compose(&file.replace("- |", "|")), ["db", "web"]);
        assert_eq!(compose(&file.replace("depends_on", "volumes")), ["data"]);
        assert_eq!(compose(&file.replace("depends_on", "ports")), [""; 0]);
        assert_eq!(names("a.yaml", file), [""; 0]);
    }

    /// LG-064: the stages and the jobs of GitLab CI; hidden jobs are only for `extends`.
    #[test]
    fn l4_lg064_the_names_of_gitlab_ci() {
        let gitlab = |marked: &str| names(".gitlab-ci.yml", marked);
        let file = "stages: [lint, ship]\n.base:\n  image: x\nimage: node\none:\n  stage: |\ntwo:\n  needs: [one]\n";
        assert_eq!(gitlab(file), ["lint", "ship"]);
        assert_eq!(
            gitlab(&file.replace("stage: |", "extends: |")),
            [".base", "two"]
        );
        assert_eq!(
            gitlab(&file.replace("stage: |", "needs:\n    - |")),
            ["two"]
        );
        let without = file.replace("stages: [lint, ship]\n", "");
        assert_eq!(gitlab(&without).len(), 5);
        let workflow = "jobs:\n  one:\n    needs: |\n  two:\n";
        assert_eq!(names(".github/workflows/ci.yml", workflow), ["two"]);
    }

    #[test]
    fn l4_lg063_a_name_leads_to_its_part() {
        let text = "stages: [lint]\none:\n  stage: lint\n  needs: [two]\ntwo:\n  extends: none\n";
        let tree = yaml::parse(text).documents.remove(0).tree;
        let part = |what: &str| {
            let at = text.rfind(what).unwrap();
            let range = part_at(".gitlab-ci.yml", &tree, at)?;
            Some((range.start, text[range].to_owned()))
        };
        assert_eq!(part("lint"), Some((9, "lint".to_owned())));
        assert_eq!(
            part("two]"),
            Some((text.find("two:").unwrap(), "two".to_owned()))
        );
        assert_eq!(part("none"), None);
        assert_eq!(part("two:"), None);
    }
}
