//! What a file of a pipeline knows of itself (G53, GT-194, GT-200, docs/decisions/0207): the variables of GitLab CI, the
//! expressions `${{ … }}` of GitHub Actions, the files that a pipeline takes in, and the names that lead nowhere. No schema
//! says any of it, so nothing here waits for one. The names of the stages and of the jobs are in [`super::names`].

mod checks;
mod files;

use std::{ops::Range, sync::LazyLock};

pub use checks::{Fault, Flaw, flaws};
pub use files::{files_at, included};

use super::{Id, Property, Step, Tree, Value, known::fits};

/// Whose pipeline a file has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    GitLab,
    /// A file of `.github/workflows`.
    Workflow,
    /// The file `action.yml` of an action.
    Action,
}

impl Kind {
    pub fn of(path: &str) -> Option<Self> {
        let is = |pattern: &str| fits(pattern, path);
        if is(".gitlab-ci.{yml,yaml}") || is("*.gitlab-ci.{yml,yaml}") {
            Some(Self::GitLab)
        } else if is("**/.github/workflows/*.{yml,yaml}") {
            Some(Self::Workflow)
        } else if is("action.{yml,yaml}") {
            Some(Self::Action)
        } else {
            None
        }
    }
}

/// A name that may stand in an expression or behind `$`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub name: String,
    /// What it is, for the ones that the server gives.
    pub words: Option<&'static str>,
    /// Where the file has it; empty: nowhere.
    pub range: Range<usize>,
    pub is_a_function: bool,
}

/// What stands at a byte: the names before it by their dots, and its own place.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Typed<'a> {
    before: Vec<&'a str>,
    range: Range<usize>,
}

/// The lines of the table: the context, the name, the words.
static KNOWN: LazyLock<Vec<(&'static str, &'static str, &'static str)>> = LazyLock::new(|| {
    let lines = include_str!("known.txt").lines();
    let read = |line: &'static str| {
        let (context, rest) = line.split_once(' ')?;
        let (name, words) = rest.split_once(' ')?;
        Some((context, name, words))
    };
    lines.filter_map(read).collect()
});

fn known(context: &str) -> impl Iterator<Item = Name> {
    let own = KNOWN.iter().filter(move |(of, ..)| *of == context);
    own.map(|(of, name, words)| Name {
        name: (*name).to_owned(),
        words: Some(*words),
        range: 0..0,
        is_a_function: *of == "function",
    })
}

fn is_of_a_name(sign: char) -> bool {
    sign.is_alphanumeric() || matches!(sign, '_' | '-')
}

/// Where a word begins that ends at a byte, and where one ends that begins there.
fn begins(text: &str, at: usize, is_of_it: fn(char) -> bool) -> usize {
    let before = text[..at].chars().rev().take_while(|sign| is_of_it(*sign));
    at - before.map(char::len_utf8).sum::<usize>()
}

fn ends(text: &str, at: usize, is_of_it: fn(char) -> bool) -> usize {
    let after = text[at..].chars().take_while(|sign| is_of_it(*sign));
    at + after.map(char::len_utf8).sum::<usize>()
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |feed| feed + 1)
}

/// The variable at a byte: `$NAME`, `${NAME}`.
fn variable_at(text: &str, at: usize) -> Option<Typed<'_>> {
    let is_of_it = |sign: char| sign.is_ascii_alphanumeric() || sign == '_';
    let start = begins(text, at, is_of_it);
    let before = &text[line_start(text, at)..start];
    let sign = before.strip_suffix('{').unwrap_or(before);
    let is_one = sign.ends_with('$') && !sign.ends_with("$$");
    (is_one && !before.trim_start().starts_with('#')).then(|| Typed {
        before: Vec::new(),
        range: start..ends(text, at, is_of_it),
    })
}

/// The name of an expression at a byte: behind `${{` on its line, or in the value of `if`.
fn expression_at(text: &str, at: usize) -> Option<Typed<'_>> {
    let line = &text[line_start(text, at)..at];
    if line.trim_start().starts_with('#') {
        return None;
    }
    let opened = line.rfind("${{").map(|place| place + 3);
    let opened = opened.filter(|opened| !line[*opened..].contains("}}"));
    let is_a_condition = || {
        let own = line.trim_start_matches([' ', '-']);
        let value = own.strip_prefix("if:")?;
        (value.starts_with(' ') && !line.contains("${{")).then_some(line.len() - value.len())
    };
    let opened = opened.or_else(is_a_condition)?;
    // In the quotes of a text of the expression.
    if line[opened..].matches('\'').count() % 2 == 1 {
        return None;
    }
    let start = begins(text, at, is_of_a_name);
    let mut before = Vec::new();
    let mut from = start;
    while text[..from].ends_with('.') {
        let end = from - 1;
        from = begins(text, end, is_of_a_name);
        if from == end {
            return None;
        }
        before.push(&text[from..end]);
    }
    before.reverse();
    Some(Typed {
        before,
        range: start..ends(text, at, is_of_a_name),
    })
}

/// The job that a byte is in, and the step: the last ones that begin before it, since what is typed right now may be in no
/// value yet.
#[derive(Clone, Copy, Debug, Default)]
struct Around<'a> {
    /// The name of the job and what it has; an action has one without a name.
    job: Option<(&'a str, Id)>,
    step: Option<Id>,
}

fn last_before(properties: &[Property], at: usize) -> Option<&Property> {
    let mut before = properties.iter().rev();
    before.find(|property| property.key_range.start <= at)
}

impl<'a> Around<'a> {
    fn of(kind: Kind, tree: &'a Tree, at: usize) -> Self {
        let around = || {
            let section = last_before(tree.object(tree.root()?)?, at)?;
            let job = match (kind, section.key.as_str()) {
                (Kind::GitLab, _) => (section.key.as_str(), section.value),
                (Kind::Workflow, "jobs") => {
                    let job = last_before(tree.object(section.value)?, at)?;
                    (job.key.as_str(), job.value)
                }
                (Kind::Action, "runs") => ("", section.value),
                _ => return None,
            };
            let part = tree.object(job.1).and_then(|own| last_before(own, at));
            let steps = part.filter(|part| part.key == "steps");
            let step = steps.and_then(|steps| {
                let mut before = items(tree, steps.value).iter().rev();
                before.find(|step| tree.nodes[**step].range.start <= at)
            });
            Some(Self {
                job: Some(job),
                step: step.copied(),
            })
        };
        around().unwrap_or_default()
    }

    fn part(&self, tree: &Tree, key: &str) -> Option<Id> {
        tree.get(self.job?.1, key)
    }
}

fn items(tree: &Tree, id: Id) -> &[Id] {
    match &tree.nodes[id].value {
        Value::Array(items) => items,
        _ => &[],
    }
}

/// The value at the end of a way from the root.
fn at_way(tree: &Tree, way: &[&str]) -> Option<Id> {
    let mut keys = way.iter();
    keys.try_fold(tree.root()?, |id, key| tree.get(id, key))
}

/// The keys of an object as names that stand where the keys do.
fn keys(tree: &Tree, id: Option<Id>) -> Vec<Name> {
    let properties = id.and_then(|id| tree.object(id)).unwrap_or_default();
    let names = properties.iter().map(|property| Name {
        name: property.key.clone(),
        words: None,
        range: property.key_range.clone(),
        is_a_function: false,
    });
    names.filter(|name| !name.name.is_empty()).collect()
}

/// The names of a value that is one text or a list of them: `needs: a`, `needs: [a, b]`.
fn texts(tree: &Tree, id: Id) -> Vec<Id> {
    match &tree.nodes[id].value {
        Value::Text(_) => vec![id],
        Value::Array(items) => {
            let texts = items.iter().copied();
            texts.filter(|item| tree.text(*item).is_some()).collect()
        }
        _ => Vec::new(),
    }
}

/// The steps of the job that have an id: the id and its place.
fn steps(tree: &Tree, around: Around<'_>) -> Vec<Name> {
    let all = around.part(tree, "steps");
    let all = all.map(|all| items(tree, all)).unwrap_or_default().iter();
    let ids = all.filter_map(|step| {
        let id = tree.get(*step, "id")?;
        Some(Name {
            name: tree.text(id)?.to_owned(),
            words: None,
            range: tree.nodes[id].range.clone(),
            is_a_function: false,
        })
    });
    ids.collect()
}

/// The keys of the matrix of a job with the ones that `include` adds; `None`: an expression makes them.
fn matrix(tree: &Tree, around: Around<'_>) -> Option<Vec<Name>> {
    let strategy = around.part(tree, "strategy")?;
    let matrix = tree.get(strategy, "matrix")?;
    tree.object(matrix)?;
    let mut names = keys(tree, Some(matrix));
    names.retain(|name| !matches!(name.name.as_str(), "include" | "exclude"));
    if let Some(include) = tree.get(matrix, "include") {
        let Value::Array(added) = &tree.nodes[include].value else {
            return None;
        };
        for name in added.iter().flat_map(|own| keys(tree, Some(*own))) {
            if !names.iter().any(|known| known.name == name.name) {
                names.push(name);
            }
        }
    }
    Some(names)
}

/// The inputs of a workflow or of an action; `None`: nothing says of any.
fn inputs(kind: Kind, tree: &Tree) -> Option<Vec<Name>> {
    let ways: &[&[&str]] = match kind {
        Kind::Action => &[&["inputs"]],
        _ => &[
            &["on", "workflow_dispatch", "inputs"],
            &["on", "workflow_call", "inputs"],
        ],
    };
    let found: Vec<Id> = ways.iter().filter_map(|way| at_way(tree, way)).collect();
    let names = found.iter().flat_map(|id| keys(tree, Some(*id)));
    (!found.is_empty()).then(|| names.collect())
}

/// The names behind `context.` that the expressions of the file have already, but the one at a byte, which is typed now:
/// nothing else says which secrets there are.
fn used(text: &str, context: &str, typed: usize) -> Vec<Name> {
    let mut names: Vec<Name> = Vec::new();
    for (at, _) in text.match_indices(&format!("{context}.")) {
        let start = at + context.len() + 1;
        let is_a_word = !text[..at].ends_with(|sign: char| is_of_a_name(sign) || sign == '.');
        let end = ends(text, start, is_of_a_name);
        let name = &text[start..end];
        if (start..=end).contains(&typed) {
            continue;
        }
        if is_a_word && !name.is_empty() && !names.iter().any(|known| known.name == name) {
            names.push(Name {
                name: name.to_owned(),
                words: None,
                range: 0..0,
                is_a_function: false,
            });
        }
    }
    names
}

/// What a step writes into `GITHUB_OUTPUT`: `echo "name=value" >> "$GITHUB_OUTPUT"`.
fn outputs_of_a_step(text: &str, tree: &Tree, step: Id) -> Vec<Name> {
    let Some(run) = tree.get(step, "run") else {
        return Vec::new();
    };
    let range = tree.nodes[run].range.clone();
    let mut names: Vec<Name> = Vec::new();
    let mut start = range.start;
    for line in text[range].split_inclusive('\n') {
        let written = line
            .split_once("echo ")
            .filter(|_| line.contains("GITHUB_OUTPUT"));
        if let Some((before, rest)) = written {
            let own = rest.trim_start_matches(['"', '\'', ' ']);
            let from = start + before.len() + "echo ".len() + (rest.len() - own.len());
            let end = ends(text, from, is_of_a_name);
            if end > from && text[end..].starts_with('=') {
                names.push(Name {
                    name: text[from..end].to_owned(),
                    words: None,
                    range: from..end,
                    is_a_function: false,
                });
            }
        }
        start += line.len();
    }
    names
}

/// The variables that a place sees, the nearest first.
fn variables(tree: &Tree, key: &str, around: Around<'_>) -> Vec<Name> {
    let of_the_file = tree.root().and_then(|root| tree.get(root, key));
    let of_the_step = around.step.and_then(|step| tree.get(step, key));
    let places = [of_the_step, around.part(tree, key), of_the_file];
    let mut names: Vec<Name> = Vec::new();
    for name in places.into_iter().flat_map(|place| keys(tree, place)) {
        if !names.iter().any(|known| known.name == name.name) {
            names.push(name);
        }
    }
    names
}

fn names_behind(kind: Kind, text: &str, tree: &Tree, at: usize, before: &[&str]) -> Vec<Name> {
    let around = Around::of(kind, tree, at);
    let needed = || {
        let needs = around.part(tree, "needs");
        let needs = needs.map(|needs| texts(tree, needs)).unwrap_or_default();
        let jobs = keys(tree, at_way(tree, &["jobs"]));
        let is_needed = move |job: &Name| {
            let mut needs = needs.iter();
            needs.any(|id| tree.text(*id) == Some(job.name.as_str()))
        };
        jobs.into_iter().filter(is_needed).collect::<Vec<_>>()
    };
    match before {
        [] => {
            let contexts = known("context");
            // An action knows neither the jobs nor the secrets of the workflow that runs it.
            let is_there = |name: &Name| {
                let of_a_workflow = ["needs", "secrets", "vars"].contains(&name.name.as_str());
                kind != Kind::Action || !of_a_workflow
            };
            contexts.filter(is_there).chain(known("function")).collect()
        }
        [context @ ("github" | "runner" | "job" | "strategy")] => known(context).collect(),
        ["env"] => variables(tree, "env", around),
        ["matrix"] => matrix(tree, around).unwrap_or_default(),
        ["inputs"] => inputs(kind, tree).unwrap_or_default(),
        ["steps"] => steps(tree, around),
        ["steps", _] => known("step").collect(),
        ["steps", id, "outputs"] => {
            let all = around.part(tree, "steps");
            let all = all.map(|all| items(tree, all)).unwrap_or_default();
            let has_it = |step: &&Id| {
                let own = tree.get(**step, "id").and_then(|own| tree.text(own));
                own == Some(*id)
            };
            let step = all.iter().find(has_it);
            step.map(|step| outputs_of_a_step(text, tree, *step))
                .unwrap_or_default()
        }
        ["needs"] => needed(),
        ["needs", _] => known("need").collect(),
        ["needs", job, "outputs"] => keys(tree, at_way(tree, &["jobs", job, "outputs"])),
        ["vars"] => used(text, "vars", at),
        ["secrets"] => {
            let mut names = keys(tree, at_way(tree, &["on", "workflow_call", "secrets"]));
            for name in known("secrets").chain(used(text, "secrets", at)) {
                if !names.iter().any(|there| there.name == name.name) {
                    names.push(name);
                }
            }
            names
        }
        _ => Vec::new(),
    }
}

/// What may stand at a byte in an expression of GitHub or behind `$` in a file of GitLab, and what of the text it takes the
/// place of; `None`: it is another place.
pub fn offers(kind: Kind, text: &str, tree: &Tree, at: usize) -> Option<(Range<usize>, Vec<Name>)> {
    if kind == Kind::GitLab {
        let typed = variable_at(text, at)?;
        let mut names = variables(tree, "variables", Around::of(kind, tree, at));
        names.extend(known("gitlab"));
        return Some((typed.range, names));
    }
    let typed = expression_at(text, at)?;
    let names = names_behind(kind, text, tree, at, &typed.before);
    Some((typed.range, names))
}

/// The name at a byte with what is known of it, and its place there.
pub fn name_at(kind: Kind, text: &str, tree: &Tree, at: usize) -> Option<(Range<usize>, Name)> {
    let (range, names) = offers(kind, text, tree, at)?;
    let own = &text[range.clone()];
    let name = names.into_iter().find(|name| name.name == own)?;
    Some((range, name))
}

/// The way from the root to a value; an item of a list is an empty name.
fn way(tree: &Tree, id: Id) -> Vec<String> {
    let steps = tree.path(id).into_iter().map(|step| match step {
        Step::Key(key) => key,
        Step::Item(_) => String::new(),
    });
    steps.collect()
}

#[cfg(test)]
mod tests;
