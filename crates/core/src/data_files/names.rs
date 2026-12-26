//! The names that a file of settings gives to its own parts and uses in other ones (R31, LG-064, docs/decisions/0207): the
//! services that a service of Compose waits for, the stages and the jobs of GitLab CI, the jobs of a workflow of GitHub. No
//! schema knows them: they are offered where they are used, and lead to where they stand.

use std::ops::Range;

use super::{Id, Step, Tree, Value, pipelines::Kind, yaml::without_quotes};

/// A part with its name and the place of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub range: Range<usize>,
}

/// A step of a way; an item of a list has no name.
fn name_of(step: &Step) -> &str {
    match step {
        Step::Key(key) => key,
        Step::Item(_) => "",
    }
}

/// The parts that a value may name: by the file, and by the way to the value.
pub fn parts_for(path: &str, tree: &Tree, value: Id) -> Vec<Part> {
    let way = tree.path(value);
    let way: Vec<&str> = way.iter().map(name_of).collect();
    parts_at(path, tree, &way, is_of_a_reference(tree, value))
}

/// The same for a new item of a list.
pub fn parts_for_an_item(path: &str, tree: &Tree, list: Id) -> Vec<Part> {
    let way = tree.path(list);
    let way: Vec<&str> = way.iter().map(name_of).chain([""]).collect();
    parts_at(path, tree, &way, false)
}

fn parts_at(path: &str, tree: &Tree, way: &[&str], is_a_reference: bool) -> Vec<Part> {
    if crate::docker::is_compose(path) {
        return of_compose(tree, way);
    }
    match (Kind::of(path), way) {
        (Some(Kind::GitLab), _) if is_a_reference => jobs_of_gitlab(tree, true),
        (Some(Kind::GitLab), way) => of_gitlab(tree, way),
        (Some(Kind::Workflow), ["jobs", own, "needs", ..]) => but(keys(tree, &["jobs"]), own),
        _ => Vec::new(),
    }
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
pub(super) const NO_JOBS: [&str; 12] = [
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

/// Whether a value is the job of `!reference [job, key]`.
fn is_of_a_reference(tree: &Tree, value: Id) -> bool {
    let list = tree.nodes[value].parent;
    let list = list.filter(|list| tree.loose.contains(list));
    list.is_some_and(|list| match &tree.nodes[list].value {
        Value::Array(items) => items.first() == Some(&value),
        _ => false,
    })
}

/// The jobs of a file of GitLab; the hidden ones begin with a dot and only give others what they have.
pub fn jobs_of_gitlab(tree: &Tree, with_hidden: bool) -> Vec<Part> {
    let jobs = keys(tree, &[]).into_iter();
    let jobs = jobs.filter(|job| !NO_JOBS.contains(&job.name.as_str()));
    jobs.filter(|job| with_hidden || !job.name.starts_with('.'))
        .collect()
}

/// What a value of a file of GitLab names: a stage or a job. The file it stands in may be another one (G53).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Stage,
    Job { with_hidden: bool },
}

fn asked_of_gitlab(way: &[&str]) -> Option<Asked> {
    match way {
        [_, "stage"] => Some(Asked::Stage),
        [_, "extends", ..] => Some(Asked::Job { with_hidden: true }),
        [_, "needs", ""] | [_, "needs", "", "job"] | [_, "dependencies", ..] => {
            Some(Asked::Job { with_hidden: false })
        }
        _ => None,
    }
}

/// What a value names that may stand in a file which this one takes in; `None`: nothing.
pub fn asked(path: &str, tree: &Tree, value: Id) -> Option<Asked> {
    if Kind::of(path) != Some(Kind::GitLab) {
        return None;
    }
    if is_of_a_reference(tree, value) {
        return Some(Asked::Job { with_hidden: true });
    }
    let way = tree.path(value);
    let way: Vec<&str> = way.iter().map(name_of).collect();
    asked_of_gitlab(&way)
}

/// The same for a new item of a list.
pub fn asked_for_an_item(path: &str, tree: &Tree, list: Id) -> Option<Asked> {
    let way = tree.path(list);
    let way: Vec<&str> = way.iter().map(name_of).chain([""]).collect();
    let is_of_gitlab = Kind::of(path) == Some(Kind::GitLab);
    asked_of_gitlab(&way).filter(|_| is_of_gitlab)
}

/// The parts of a file that is taken in; its stages only when it says which.
pub fn of_another(tree: &Tree, asked: Asked) -> Vec<Part> {
    match asked {
        Asked::Job { with_hidden } => jobs_of_gitlab(tree, with_hidden),
        Asked::Stage => {
            let mut stages = stages(tree);
            stages.retain(|stage| !stage.range.is_empty());
            stages
        }
    }
}

fn of_gitlab(tree: &Tree, way: &[&str]) -> Vec<Part> {
    let own = way.first().copied().unwrap_or_default();
    match asked_of_gitlab(way) {
        Some(Asked::Stage) => stages(tree),
        Some(Asked::Job { with_hidden }) => but(jobs_of_gitlab(tree, with_hidden), own),
        None => Vec::new(),
    }
}

/// The ones of the list `stages`, or the ones that GitLab has without it, which stand nowhere.
pub fn stages(tree: &Tree) -> Vec<Part> {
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

/// The place of the part whose own name a byte is on: the key of a job or of a service, an item of `stages`.
fn own_place(path: &str, tree: &Tree, at: usize) -> Option<Range<usize>> {
    let way_to = |id: Id| -> Vec<Step> { tree.path(id) };
    let kind = Kind::of(path);
    if let Some((object, property)) = tree.key_at(at) {
        let way = way_to(object);
        let is_one = match (kind, &way[..]) {
            (Some(Kind::GitLab), []) => !NO_JOBS.contains(&property.key.as_str()),
            (Some(Kind::Workflow), [Step::Key(own)]) => own == "jobs",
            (_, [Step::Key(own)]) if crate::docker::is_compose(path) => {
                ["services", "volumes", "networks", "secrets", "configs"].contains(&own.as_str())
            }
            _ => false,
        };
        return is_one.then(|| property.key_range.clone());
    }
    let id = tree.at(at)?;
    let way = way_to(id);
    let is_a_stage = matches!(&way[..], [Step::Key(list), Step::Item(_)] if list == "stages");
    let is_a_stage = is_a_stage && kind == Some(Kind::GitLab) && tree.text(id).is_some();
    is_a_stage.then(|| tree.nodes[id].range.clone())
}

/// Every place of the part that a byte is on, without quotes: where it stands, then the values and the keys that name it.
/// Empty: there is no part here.
pub fn places_of(path: &str, text: &str, tree: &Tree, at: usize) -> Vec<Range<usize>> {
    let own = part_at(path, tree, at).or_else(|| own_place(path, tree, at));
    let Some(own) = own else {
        return Vec::new();
    };
    let without = |range: &Range<usize>| without_quotes(text, range).0;
    let name = &text[without(&own)];
    let names_it = |id: Id| {
        let mut parts = parts_for(path, tree, id).into_iter();
        parts.any(|part| part.name == name && part.range == own)
    };
    let mut others = Vec::new();
    for (id, node) in tree.nodes.iter().enumerate() {
        match &node.value {
            Value::Text(word) if word == name && node.range != own && names_it(id) => {
                others.push(without(&node.range));
            }
            Value::Object(properties) => {
                let named = properties.iter().filter(|property| {
                    property.key == name && property.key_range != own && names_it(property.value)
                });
                others.extend(named.map(|property| without(&property.key_range)));
            }
            _ => {}
        }
    }
    // What `<<` brings stands at one place.
    others.sort_by_key(|place| place.start);
    others.dedup();
    std::iter::once(without(&own)).chain(others).collect()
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
        if let Some(list) = place.list {
            let parts = parts_for_an_item(path, &document.tree, list).into_iter();
            return parts.map(|part| part.name).collect();
        }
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
        // On one line, as most people write it.
        for needs in ["[|]", "[two, |]", "[t|]"] {
            let marked = file.replace("stage: |", &format!("needs: {needs}"));
            assert_eq!(gitlab(&marked), ["two"], "{needs}");
        }
        let workflow = "jobs:\n  one:\n    needs: |\n  two:\n";
        assert_eq!(names(".github/workflows/ci.yml", workflow), ["two"]);
    }

    /// GT-194: a job has every place that names it, from any of them; so has a stage.
    #[test]
    fn g53_gt194_the_places_of_a_part() {
        let text = "stages: [lint, 'ship']\n.base:\n  script: [a]\none:\n  stage: ship\n  extends: .base\n\
                    two:\n  needs:\n    - \"one\"\n    - job: one\n  script: !reference [.base, script]\n  \
                    after_script: !reference [.base, two]\n";
        let tree = yaml::parse(text).documents.remove(0).tree;
        let places = |what: &str, forward: usize| -> Vec<(usize, &str)> {
            let at = text.find(what).unwrap() + forward;
            let places = places_of(".gitlab-ci.yml", text, &tree, at).into_iter();
            places.map(|place| (place.start, &text[place])).collect()
        };
        let one = [
            (text.find("one:").unwrap(), "one"),
            (text.find("\"one\"").unwrap() + 1, "one"),
            (text.find("job: one").unwrap() + 5, "one"),
        ];
        assert_eq!(places("one:", 1), one);
        assert_eq!(places("\"one\"", 2), one, "from a name of it");
        let ship = [text.find("ship'").unwrap(), text.find("ship\n").unwrap()];
        assert_eq!(places("ship'", 1), ship.map(|at| (at, "ship")));
        assert_eq!(places("ship\n", 1).len(), 2);
        assert_eq!(places(".base:", 1).len(), 4, "with `!reference`");
        // The second word of a reference is a key of the job, whatever else has its name.
        assert_eq!(places("two:", 1).len(), 1, "nobody names it");
        assert_eq!(places("stages", 1), []);
        assert_eq!(places("script: [a]", 1), []);
    }

    /// GT-194: what `<<` brings to several objects stands at one place.
    #[test]
    fn g53_gt194_a_place_that_is_brought_is_one() {
        let text = "services:\n  db:\n    image: x\n  a:\n    depends_on: &all\n      db: {condition: ready}\n  \
                    b:\n    depends_on:\n      <<: *all\n";
        let tree = yaml::parse(text).documents.remove(0).tree;
        let own = text.find("db:").unwrap();
        let places = places_of("compose.yaml", text, &tree, own + 1).into_iter();
        let starts: Vec<usize> = places.map(|place| place.start).collect();
        assert_eq!(starts, [own, text.rfind("db:").unwrap()]);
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
