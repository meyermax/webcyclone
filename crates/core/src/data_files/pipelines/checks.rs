//! What is wrong with the names of a pipeline: a stage, a job or a step that is not there, jobs that wait for each other.
//! Only what the file itself says is measured: with `include` a name may be in another file, and an expression may be
//! anything, so nothing is said of them.

use std::{collections::HashMap, ops::Range};

use super::{
    super::{names, yaml},
    Around, Id, Kind, Property, Tree, Value, at_way, inputs, is_of_a_name, items, matrix, steps,
    texts,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    NoStage(String),
    NoJob(String),
    /// The needed job is in a later stage.
    LaterStage(String),
    /// Jobs that wait for each other, in their order: `a → b → a`.
    Circle(String),
    /// A job of GitLab has nothing to do.
    NoScript(String),
    /// A job of GitHub runs nowhere.
    NoRunner(String),
    /// A job that is there and that this one does not need.
    NotNeeded(String),
    NoStep(String),
    /// The second step with an id.
    SameStep(String),
    NoValueOfTheMatrix(String),
    NoInput(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flaw {
    pub range: Range<usize>,
    pub fault: Fault,
}

/// More of them nobody reads.
const MOST: usize = 200;

pub fn flaws(kind: Kind, text: &str, tree: &Tree) -> Vec<Flaw> {
    let mut found = match kind {
        Kind::GitLab => of_gitlab(tree),
        Kind::Workflow => of_a_workflow(tree),
        Kind::Action => Vec::new(),
    };
    if kind != Kind::GitLab {
        found.extend(of_the_expressions(kind, text, tree));
    }
    found.sort_by_key(|flaw| flaw.range.start);
    found.truncate(MOST);
    found
}

/// What a job names: the value and the name in it.
type Named<'a> = Vec<(Id, &'a str)>;

/// The jobs that a value names: a text, a list of texts, a list of objects with the key `job`. The ones of another project
/// or pipeline and the ones that may be missing are left out.
fn jobs_of(tree: &Tree, value: Option<Id>) -> Named<'_> {
    let Some(value) = value else {
        return Vec::new();
    };
    let ids = match &tree.nodes[value].value {
        Value::Array(items) => items.clone(),
        _ => vec![value],
    };
    let of_one = |id: Id| {
        if let Some(name) = tree.text(id) {
            return Some((id, name));
        }
        let is_elsewhere = ["project", "pipeline"].map(|key| tree.get(id, key).is_some());
        let optional = tree.get(id, "optional").map(|id| &tree.nodes[id].value);
        if is_elsewhere.contains(&true) || optional == Some(&Value::Boolean(true)) {
            return None;
        }
        let job = tree.get(id, "job")?;
        Some((job, tree.text(job)?))
    };
    let named = ids.into_iter().filter_map(of_one);
    // A variable may be any name.
    named.filter(|(_, name)| !name.contains('$')).collect()
}

fn add(found: &mut Vec<Flaw>, tree: &Tree, id: Id, fault: Fault) {
    let range = tree.nodes[id].range.clone();
    found.push(Flaw { range, fault });
}

/// What every job names under a key.
fn named_by<'a>(tree: &'a Tree, jobs: &[&'a Property], key: &str) -> Vec<(&'a str, Named<'a>)> {
    let of_one = |job: &&'a Property| {
        let job: &'a Property = job;
        (job.key.as_str(), jobs_of(tree, tree.get(job.value, key)))
    };
    jobs.iter().map(of_one).collect()
}

/// The jobs that wait for each other: said once, at the first job of a circle.
fn circles(tree: &Tree, waits: &[(&str, Named<'_>)], found: &mut Vec<Flaw>) {
    let numbers: HashMap<&str, usize> = waits
        .iter()
        .enumerate()
        .map(|(number, (name, _))| (*name, number))
        .collect();
    for (first, (_, needs)) in waits.iter().enumerate() {
        for (place, name) in needs {
            let Some(next) = numbers.get(name) else {
                continue;
            };
            // The way back to the first one, over later jobs only: a circle with an earlier one was said there.
            let mut came_from: HashMap<usize, usize> = HashMap::from([(*next, first)]);
            let mut waiting = vec![*next];
            while let Some(at) = waiting.pop() {
                if at == first {
                    break;
                }
                for (_, name) in &waits[at].1 {
                    let Some(next) = numbers.get(name).filter(|next| **next >= first) else {
                        continue;
                    };
                    if !came_from.contains_key(next) {
                        came_from.insert(*next, at);
                        waiting.push(*next);
                    }
                }
            }
            let is_a_circle = *next == first || *next > first && came_from.contains_key(&first);
            if !is_a_circle {
                continue;
            }
            let mut names = vec![waits[first].0];
            let mut at = if *next == first {
                first
            } else {
                came_from[&first]
            };
            while at != first {
                names.push(waits[at].0);
                at = came_from[&at];
            }
            names.push(waits[first].0);
            names.reverse();
            add(found, tree, *place, Fault::Circle(names.join(" → ")));
            break;
        }
    }
}

fn of_gitlab(tree: &Tree) -> Vec<Flaw> {
    let mut found = Vec::new();
    let Some(root) = tree.root() else {
        return found;
    };
    let sections = tree.object(root).unwrap_or_default().iter();
    let is_a_job = |section: &&Property| {
        !names::NO_JOBS.contains(&section.key.as_str()) && tree.object(section.value).is_some()
    };
    let jobs: Vec<&Property> = sections.filter(is_a_job).collect();
    let needs = named_by(tree, &jobs, "needs");
    let extends = named_by(tree, &jobs, "extends");
    circles(tree, &needs, &mut found);
    circles(tree, &extends, &mut found);
    if tree.get(root, "include").is_some() {
        return found;
    }
    let stages = names::stages(tree);
    let number_of = |name: &str| match name {
        ".pre" => Some(0),
        ".post" => Some(usize::MAX),
        _ => {
            let number = stages.iter().position(|stage| stage.name == name);
            number.map(|number| number + 1)
        }
    };
    let stage_of = |job: &Property| tree.get(job.value, "stage");
    let is_there = |name: &str| jobs.iter().any(|job| job.key == name);
    for (number, job) in jobs.iter().enumerate() {
        let stage = stage_of(job).and_then(|id| Some((id, tree.text(id)?)));
        let stage = stage.filter(|(_, name)| !name.contains('$'));
        if let Some((id, name)) = stage.filter(|(_, name)| number_of(name).is_none()) {
            add(&mut found, tree, id, Fault::NoStage(name.to_owned()));
        }
        let waits_for = jobs_of(tree, tree.get(job.value, "dependencies"));
        let all = needs[number].1.iter().chain(&extends[number].1);
        for &(id, name) in all.chain(&waits_for) {
            if !is_there(name) {
                add(&mut found, tree, id, Fault::NoJob(name.to_owned()));
            }
        }
        for &(id, name) in &needs[number].1 {
            let other = jobs.iter().find(|job| job.key == name);
            let other = other.and_then(|job| tree.text(stage_of(job)?));
            let numbers = other
                .and_then(number_of)
                .zip(stage.and_then(|(_, own)| number_of(own)));
            if numbers.is_some_and(|(other, own)| other > own) {
                add(&mut found, tree, id, Fault::LaterStage(name.to_owned()));
            }
        }
        let does = ["script", "trigger", "extends", "run"];
        let does_something = does.iter().any(|key| tree.get(job.value, key).is_some());
        if !does_something && !job.key.starts_with('.') {
            found.push(Flaw {
                range: job.key_range.clone(),
                fault: Fault::NoScript(job.key.clone()),
            });
        }
    }
    found
}

fn of_a_workflow(tree: &Tree) -> Vec<Flaw> {
    let mut found = Vec::new();
    let jobs = at_way(tree, &["jobs"]).and_then(|jobs| tree.object(jobs));
    let jobs: Vec<&Property> = jobs.unwrap_or_default().iter().collect();
    let needs = named_by(tree, &jobs, "needs");
    circles(tree, &needs, &mut found);
    for (job, (_, needs)) in jobs.iter().zip(&needs) {
        for &(id, name) in needs {
            if !jobs.iter().any(|job| job.key == name) {
                add(&mut found, tree, id, Fault::NoJob(name.to_owned()));
            }
        }
        let is_written = tree.object(job.value).is_some();
        let runs = ["runs-on", "uses"].map(|key| tree.get(job.value, key).is_some());
        if is_written && runs == [false, false] {
            found.push(Flaw {
                range: job.key_range.clone(),
                fault: Fault::NoRunner(job.key.clone()),
            });
        }
        let own = Around {
            job: Some((job.key.as_str(), job.value)),
            step: None,
        };
        let ids = steps(tree, own);
        for (number, step) in ids.iter().enumerate() {
            if ids[..number].iter().any(|before| before.name == step.name) {
                found.push(Flaw {
                    range: step.range.clone(),
                    fault: Fault::SameStep(step.name.clone()),
                });
            }
        }
    }
    found
}

/// The parts of a value that are expressions: between `${{` and `}}`, or all of a condition without them.
fn expressions(text: &str, tree: &Tree) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    for (id, node) in tree.nodes.iter().enumerate() {
        if tree.text(id).is_none() {
            continue;
        }
        let own = &text[node.range.clone()];
        let mut from = 0;
        while let Some(open) = own[from..].find("${{") {
            let start = from + open + 3;
            let Some(close) = own[start..].find("}}") else {
                break;
            };
            found.push(node.range.start + start..node.range.start + start + close);
            from = start + close;
        }
        let of_a_condition = || {
            let parent = tree.object(node.parent?)?;
            let own = parent.iter().find(|property| property.value == id)?;
            Some(own.key == "if")
        };
        if from == 0 && of_a_condition() == Some(true) {
            found.push(yaml::without_quotes(text, &node.range).0);
        }
    }
    found
}

/// The names of an expression with their dots, `steps.build.outputs.x`, each with its place; the texts of it and the names
/// of its functions are none.
fn chains(text: &str, range: Range<usize>) -> Vec<Vec<Range<usize>>> {
    let mut found: Vec<Vec<Range<usize>>> = Vec::new();
    let mut goes_on = false;
    let mut at = range.start;
    while at < range.end {
        let rest = &text[at..range.end];
        let Some(sign) = rest.chars().next() else {
            break;
        };
        if sign == '\'' {
            at += rest[1..].find('\'').map_or(rest.len(), |end| end + 2);
            goes_on = false;
            continue;
        }
        if !(sign.is_alphanumeric() || sign == '_') {
            // A dot right behind a name.
            goes_on = sign == '.'
                && found
                    .last()
                    .and_then(|last| last.last())
                    .is_some_and(|last| last.end == at);
            at += sign.len_utf8();
            continue;
        }
        let letters = rest.chars().take_while(|sign| is_of_a_name(*sign));
        let end = at + letters.map(char::len_utf8).sum::<usize>();
        let is_called = text[end..range.end].trim_start().starts_with('(');
        match found.last_mut().filter(|_| goes_on) {
            Some(chain) => chain.push(at..end),
            None if !is_called && !sign.is_ascii_digit() => {
                found.push(std::iter::once(at..end).collect())
            }
            None => {}
        }
        goes_on = false;
        at = end;
    }
    found
}

fn of_the_expressions(kind: Kind, text: &str, tree: &Tree) -> Vec<Flaw> {
    let mut found = Vec::new();
    let all_jobs = super::keys(tree, at_way(tree, &["jobs"]));
    let inputs = inputs(kind, tree);
    for range in expressions(text, tree) {
        let around = Around::of(kind, tree, range.start);
        for chain in chains(text, range) {
            let [context, name, ..] = &chain[..] else {
                continue;
            };
            let own = text[name.clone()].to_owned();
            let is_in = |names: &[super::Name]| names.iter().any(|known| known.name == own);
            let fault = match &text[context.clone()] {
                "steps" if around.job.is_some() && !is_in(&steps(tree, around)) => {
                    Fault::NoStep(own)
                }
                "needs" if around.job.is_some() => {
                    let needs = around.part(tree, "needs");
                    let needs = needs.map(|needs| texts(tree, needs)).unwrap_or_default();
                    let is_needed = needs.iter().any(|id| tree.text(*id) == Some(own.as_str()));
                    match (is_needed, is_in(&all_jobs)) {
                        (true, _) => continue,
                        (false, true) => Fault::NotNeeded(own),
                        (false, false) => Fault::NoJob(own),
                    }
                }
                "matrix" if matrix(tree, around).is_some_and(|names| !is_in(&names)) => {
                    Fault::NoValueOfTheMatrix(own)
                }
                "inputs" if inputs.as_ref().is_some_and(|names| !is_in(names)) => {
                    Fault::NoInput(own)
                }
                _ => continue,
            };
            found.push(Flaw {
                range: name.clone(),
                fault,
            });
        }
    }
    // The steps of a job that is only a list of names elsewhere are not known.
    let has_steps = |flaw: &Flaw| {
        let around = Around::of(kind, tree, flaw.range.start);
        let steps = around.part(tree, "steps").map(|all| items(tree, all).len());
        !matches!(flaw.fault, Fault::NoStep(_)) || steps.is_some_and(|steps| steps > 0)
    };
    found.retain(has_steps);
    found
}
